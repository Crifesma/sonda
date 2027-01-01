//! Experimental per-file Oxc evidence. No project loading or code execution.
use super::{Source, SourceLanguage};
use anyhow::Result;
use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use rusqlite::{Connection, params};

mod index;
mod modules;
mod refs;
mod review;
mod store;
mod unused;
use index::Index;

fn analyze(path: &str, text: &str) -> Option<Index> {
    let allocator = Allocator::default();
    let language = SourceType::from_path(path).ok()?;
    let parsed = Parser::new(&allocator, text, language).parse();
    if parsed.fatal_error || !parsed.diagnostics.is_empty() {
        return None;
    }
    let built = SemanticBuilder::new()
        .with_build_nodes(true)
        .with_check_syntax_error(true)
        .build(&parsed.program);
    if !built.diagnostics.is_empty() {
        return None;
    }
    let mut index = Index::collect(&built.semantic);
    index.modules = modules::Facts::collect(&parsed.program);
    Some(index)
}

pub(super) fn publish(
    conn: &Connection,
    sources: &[Source],
    edges: &mut Vec<super::Edge>,
    location: Option<(&std::path::Path, &std::path::Path)>,
) -> Result<()> {
    let mut calls = modules::Calls::default();
    let cache = location.and_then(|(home, root)| store::Store::open(home, root));
    conn.execute_batch("CREATE TABLE web_analysis(path TEXT PRIMARY KEY, parsed INTEGER NOT NULL, symbols INTEGER, refs INTEGER, scopes INTEGER,reused INTEGER);")?;
    Index::schema(conn)?;
    let mut add = conn.prepare("INSERT INTO web_analysis VALUES(?,?,?,?,?,?)")?;
    for source in sources {
        if matches!(
            source.language,
            SourceLanguage::JavaScript | SourceLanguage::TypeScript | SourceLanguage::Tsx
        ) {
            let (index, reused) = store::load(cache.as_ref(), source);
            let valid = index.is_some();
            let item = index.unwrap_or_default();
            calls.add(source, &item);
            item.insert(conn, &source.path)?;
            add.execute(params![
                source.path,
                valid,
                item.bindings.len() as i64,
                item.references as i64,
                item.parents.len() as i64,
                reused
            ])?;
        }
    }
    calls.resolve(sources, edges);
    if let Some(store) = cache {
        store.finish();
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
        &mut Vec::new(),
        None,
    )?;
    let stats: (i64, i64, i64) = db.query_row(
        "SELECT count(*),sum(parsed),sum(symbols) FROM web_analysis",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!(stats, (2, 1, 3));
    Ok(())
}
