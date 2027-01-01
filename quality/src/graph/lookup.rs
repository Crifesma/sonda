//! Historical lookups only. Local Oxc IDs have meaning within one file.
use super::{Connection, Result, bail, markdown_escape, params};
#[cfg(all(test, feature = "oxc-lab"))]
use super::{GraphBuild, Source, SourceLanguage, hex_digest, publish_graph};

const BASE: &str = "SELECT path,kind,line FROM symbols WHERE name=?1 OR qualified=?1 ORDER BY path,line,kind LIMIT ?2";
const DEFINITIONS: &str =
    "SELECT path,kind,byte FROM web_bindings WHERE name=?1 ORDER BY path,byte LIMIT ?2";
const REFERENCES: &str = "SELECT r.path,r.role, r.byte,b.byte,coalesce(o.name,'—')
 FROM web_refs r JOIN web_bindings b ON b.path=r.path AND b.id=r.target
 LEFT JOIN web_bindings o ON o.path=r.path AND o.id=r.owner
 WHERE b.name=?1 AND (?3=0 OR r.role='call') ORDER BY r.path,r.byte,b.byte LIMIT ?2";

pub(super) fn available(conn: &Connection) -> Result<bool> {
    Ok(conn.table_exists(None, "web_bindings")?)
}

pub(super) fn rows(conn: &Connection, op: &str, symbol: &str, limit: usize) -> Result<String> {
    let web = available(conn)?;
    let mut lines = Vec::new();
    match op {
        "definitions" => {
            definitions(conn, BASE, symbol, limit, "línea", &mut lines)?;
            if web {
                definitions(conn, DEFINITIONS, symbol, limit, "byte", &mut lines)?;
            }
        }
        "references" | "callers" => lines = combined(conn, symbol, op, limit)?,
        _ => bail!("Consulta desconocida: usa definitions, references, callers o dependencies"),
    }
    let mut out = format!("## {} · `{}`\n\n", op, markdown_escape(symbol));
    if web {
        out.push_str("Web: bytes locales desde cero. C#: líneas desde uno. Los homónimos no se fusionan.\n\n");
    }
    if lines.is_empty() {
        out.push_str("Sin coincidencias en este índice parcial.\n");
    }
    for line in lines.iter().take(limit) {
        out.push_str(line);
    }
    if lines.len() > limit {
        out.push_str("Resultados truncados.\n");
    }
    Ok(out)
}

fn definitions(
    conn: &Connection,
    sql: &str,
    symbol: &str,
    limit: usize,
    unit: &str,
    lines: &mut Vec<String>,
) -> Result<()> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query(params![symbol, (limit + 1) as i64])?;
    while let Some(r) = rows.next()? {
        lines.push(format!(
            "- `{}` · {} · {unit} {}\n",
            markdown_escape(&r.get::<_, String>(0)?),
            markdown_escape(&r.get::<_, String>(1)?),
            r.get::<_, i64>(2)?
        ));
    }
    Ok(())
}

#[cfg(all(test, feature = "oxc-lab"))]
#[test]
fn local_ids_never_cross_files() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let db = tmp.path().join("index");
    let files = [
        "function f(){} function g(){f(); return f;}",
        "function other(){} other();",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, text)| Source {
        path: format!("{i}.ts"),
        language: SourceLanguage::TypeScript,
        text: text.into(),
        hash: hex_digest(text.as_bytes()),
    })
    .collect::<Vec<_>>();
    publish_graph(&db, &files, &GraphBuild::default(), None)?;
    let conn = Connection::open(db)?;
    assert!(rows(&conn, "definitions", "f", 10)?.contains("0.ts"));
    let calls = rows(&conn, "callers", "f", 10)?;
    assert!(calls.contains("`g`"));
    assert!(!calls.contains("1.ts"));
    assert_eq!(calls.matches("0.ts").count(), 1);
    assert!(rows(&conn, "references", "f", 1)?.contains("truncados"));
    assert!(!rows(&conn, "references", "f' OR 1=1", 10)?.contains("0.ts"));
    Ok(())
}

pub(super) fn roslyn(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='semantic_edges' AND type IN ('table','view'))",[],|r|r.get(0))?)
}

fn dotnet_rows(conn: &Connection, symbol: &str, op: &str, limit: usize) -> Result<Vec<String>> {
    let mut statement=conn.prepare("SELECT file,line,kind,source_symbol,target_symbol FROM semantic_edges
        WHERE (target_symbol=?1 OR target_symbol IN (SELECT qualified FROM symbols WHERE name=?1 AND kind='method'))
        AND kind!='contains' AND (?2=0 OR kind='calls')
        ORDER BY file,line,kind,source_symbol,target_symbol LIMIT ?3")?;
    let mut records = statement.query(params![symbol, op == "callers", (limit + 1) as i64])?;
    let mut lines = Vec::new();
    while let Some(row) = records.next()? {
        let text = |n: usize| row.get::<_, String>(n).map(|s| markdown_escape(&s));
        lines.push(format!(
            "- C# · `{}:{}` · {} · `{}` → `{}`\n",
            text(0)?,
            row.get::<_, i64>(1)?,
            text(2)?,
            text(3)?,
            text(4)?
        ));
    }
    Ok(lines)
}

fn web_rows(conn: &Connection, symbol: &str, op: &str, limit: usize) -> Result<Vec<String>> {
    let mut lines = Vec::new();
    let mut stmt = conn.prepare(REFERENCES)?;
    let mut rows = stmt.query(params![symbol, (limit + 1) as i64, op == "callers"])?;
    while let Some(r) = rows.next()? {
        lines.push(format!(
            "- Web · `{}` · {} · byte {} · definición en byte {} · función: `{}`\n",
            markdown_escape(&r.get::<_, String>(0)?),
            markdown_escape(&r.get::<_, String>(1)?),
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            markdown_escape(&r.get::<_, String>(4)?)
        ));
    }
    Ok(lines)
}

fn combined(conn: &Connection, symbol: &str, op: &str, limit: usize) -> Result<Vec<String>> {
    let web = available(conn)?;
    let dotnet = roslyn(conn)?;
    if !dotnet && !web {
        bail!("Esta consulta requiere Roslyn u oxc-lab con --graph");
    }
    let mut groups = Vec::new();
    if dotnet {
        groups.push(dotnet_rows(conn, symbol, op, limit)?.into_iter());
    }
    if web {
        groups.push(web_rows(conn, symbol, op, limit)?.into_iter());
    }
    let mut lines = Vec::new();
    for _ in 0..=limit {
        for group in &mut groups {
            if let Some(row) = group.next() {
                lines.push(row);
            }
        }
        if lines.len() > limit {
            break;
        }
    }
    Ok(lines)
}

#[test]
fn mixed_queries_keep_evidence_separate() -> Result<()> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE symbols(name,qualified,kind);
        INSERT INTO symbols VALUES('Get','A::T.Get()','method');
        CREATE TABLE semantic_edges(file,line,kind,source_symbol,target_symbol);
        INSERT INTO semantic_edges VALUES('File.cs',3,'calls','A::T.Read()','A::T.Get()'),
        ('File.cs',4,'contains','A::T','A::T.Get()');
        CREATE TABLE web_bindings(path,id,byte,name);
        INSERT INTO web_bindings VALUES('file.ts',0,1,'Get');
        CREATE TABLE web_refs(path,target,owner,role,byte);
        INSERT INTO web_refs VALUES('file.ts',0,NULL,'call',9);",
    )?;
    let all = rows(&conn, "callers", "Get", 2)?;
    assert!(all.contains("File.cs:3") && all.contains("file.ts"));
    assert!(!all.contains("File.cs:4"));
    assert!(rows(&conn, "references", "Get", 1)?.contains("truncados"));
    assert!(!rows(&conn, "callers", "A::T.Get()", 2)?.contains("file.ts"));
    Ok(())
}
