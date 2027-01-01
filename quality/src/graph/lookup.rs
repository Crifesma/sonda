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
        "references" | "callers" if web => {
            let mut stmt = conn.prepare(REFERENCES)?;
            let mut rows = stmt.query(params![symbol, (limit + 1) as i64, op == "callers"])?;
            while let Some(r) = rows.next()? {
                lines.push(format!(
                    "- `{}` · {} · byte {} · definición en byte {} · función: `{}`\n",
                    markdown_escape(&r.get::<_, String>(0)?),
                    markdown_escape(&r.get::<_, String>(1)?),
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    markdown_escape(&r.get::<_, String>(4)?)
                ));
            }
        }
        "references" | "callers" => {
            bail!("Esta consulta requiere una instantánea con oxc-lab y --graph")
        }
        _ => bail!("Consulta desconocida: usa definitions, references, callers o dependencies"),
    }
    let mut out = format!("## {} · `{}`\n\n", op, markdown_escape(symbol));
    if web {
        out.push_str("Ámbito web local por archivo; los homónimos se muestran por separado. Bytes desde cero.\n\n");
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
