//! Experimental per-file Oxc evidence. No project loading or code execution.
use super::{Source, SourceLanguage};
use anyhow::Result;
use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use rusqlite::{Connection, params};

#[derive(Debug, Default, PartialEq)]
struct Index {
    symbols: usize,
    references: usize,
    scopes: usize,
}

fn analyze(path: &str, text: &str) -> Option<Index> {
    let allocator = Allocator::default();
    let language = SourceType::from_path(path).ok()?;
    let parsed = Parser::new(&allocator, text, language).parse();
    if parsed.fatal_error || !parsed.diagnostics.is_empty() {
        return None;
    }
    let built = SemanticBuilder::new()
        .with_check_syntax_error(true)
        .build(&parsed.program);
    if !built.diagnostics.is_empty() {
        return None;
    }
    let scoping = built.semantic.scoping();
    Some(Index {
        symbols: scoping.symbols_len(),
        references: scoping.references_len(),
        scopes: scoping.scopes_len(),
    })
}

pub(super) fn publish(conn: &Connection, sources: &[Source]) -> Result<()> {
    conn.execute_batch("CREATE TABLE web_analysis(path TEXT PRIMARY KEY, parsed INTEGER NOT NULL, symbols INTEGER, refs INTEGER, scopes INTEGER);")?;
    let mut add = conn.prepare("INSERT INTO web_analysis VALUES(?,?,?,?,?)")?;
    for source in sources {
        if matches!(
            source.language,
            SourceLanguage::JavaScript | SourceLanguage::TypeScript | SourceLanguage::Tsx
        ) {
            let index = analyze(&source.path, &source.text);
            let valid = index.is_some();
            let item = index.unwrap_or_default();
            add.execute(params![
                source.path,
                valid,
                item.symbols as i64,
                item.references as i64,
                item.scopes as i64
            ])?;
        }
    }
    Ok(())
}

#[test]
fn records_partial_coverage_without_rejecting_the_base_graph() -> Result<()> {
    let db = Connection::open_in_memory()?;
    let make = |name: &str, source: &str, language| Source {
        path: name.into(),
        hash: String::new(),
        language,
        text: source.into(),
    };
    publish(
        &db,
        &[
            make(
                "ok.ts",
                "const n=1;function f(n:number){return n}",
                SourceLanguage::TypeScript,
            ),
            make("bad.ts", "const =", SourceLanguage::TypeScript),
            make("skip.cs", "class C {}", SourceLanguage::CSharp),
        ],
    )?;
    let stats: (i64, i64, i64) = db.query_row(
        "SELECT count(*),sum(parsed),sum(symbols) FROM web_analysis",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!(stats, (2, 1, 3));
    Ok(())
}
