//! Project Roslyn evidence onto the private, already verified native graph.
use super::{BTreeMap, Result, Snapshot, check_freshness, ensure, load_snapshot, short_name};
use anyhow::Context;
use rusqlite::{Connection, OpenFlags, params};
use serde::Deserialize;
use serde_json::Value;
use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
};

pub(crate) fn append(dir: &Path, report: &Value) -> Result<Option<usize>> {
    let path = dir.join("semantic-graph.json");
    let snapshot = if path.try_exists()? {
        ensure!(
            path.is_file() && !path.is_symlink(),
            "Informe semántico inválido"
        );
        let snapshot = load_snapshot(&path)?;
        ensure!(
            dir.file_name().and_then(|s| s.to_str()) == Some(snapshot.run.as_str()),
            "Otra ejecución"
        );
        snapshot
    } else if let Some(count) = report
        .pointer("/quality/snapshot/counts/edges")
        .and_then(Value::as_u64)
    {
        batched(dir, report, count)?
    } else {
        return Ok(None);
    };
    let db = dir.join("graph.sqlite");
    ensure!(db.is_file() && !db.is_symlink(), "Índice inválido");
    let mut conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.pragma_update(None, "trusted_schema", "OFF")?;
    merge(&mut conn, &snapshot).map(Some)
}

fn intern<'a>(
    names: &mut std::collections::HashMap<&'a str, i64>,
    insert: &mut rusqlite::Statement<'_>,
    value: &'a str,
) -> Result<i64> {
    if let Some(id) = names.get(value) {
        return Ok(*id);
    }
    let id = insert.insert([value])?;
    names.insert(value, id);
    Ok(id)
}

fn merge(conn: &mut Connection, snapshot: &Snapshot) -> Result<usize> {
    let tx = conn.transaction()?;
    let native = tx
        .prepare("SELECT path,sha256 FROM files WHERE language='csharp'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<BTreeMap<String, String>>>()?;
    let expected = snapshot
        .inputs
        .iter()
        .filter(|(p, _)| p.to_ascii_lowercase().ends_with(".cs"))
        .map(|(p, h)| (p.clone(), h.clone()))
        .collect();
    check_freshness(&expected, &native)?;
    tx.execute_batch(
        "CREATE TABLE semantic_names(id INTEGER PRIMARY KEY, name TEXT NOT NULL);
        CREATE TABLE semantic_links(src INTEGER,dst INTEGER,kind TEXT,path_id INTEGER,line INTEGER);
        CREATE VIEW semantic_edges AS
        SELECT s.name AS source_symbol,t.name AS target_symbol,l.kind,f.name AS file,l.line
        FROM semantic_links l JOIN semantic_names s ON s.id=l.src
        JOIN semantic_names t ON t.id=l.dst JOIN semantic_names f ON f.id=l.path_id;",
    )?;
    tx.execute(
        "INSERT INTO metadata VALUES ('semantic_partial',?1)",
        [snapshot.partial.to_string()],
    )?;
    {
        let mut names = std::collections::HashMap::new();
        let mut save = tx.prepare("INSERT INTO semantic_names(name) VALUES(?)")?;
        let mut add = tx.prepare("INSERT INTO semantic_links VALUES(?,?,?,?,?)")?;
        let mut symbol =
            tx.prepare("INSERT OR IGNORE INTO symbols VALUES(?1,?2,?3,'method',?4,?5)")?;
        for edge in &snapshot.edges {
            let line = i64::try_from(edge.line)?;
            let src = intern(&mut names, &mut save, &edge.source)?;
            let dst = intern(&mut names, &mut save, &edge.target)?;
            let path = intern(&mut names, &mut save, &edge.file)?;
            add.execute(params![src, dst, edge.kind, path, line])?;
            if edge.kind == "contains" && native.contains_key(&edge.file) {
                symbol.execute(params![
                    format!("roslyn:{path}:{dst}"),
                    short_name(&edge.target),
                    edge.target,
                    edge.file,
                    line
                ])?;
            }
        }
    }
    tx.execute_batch(
        "CREATE INDEX semantic_source ON semantic_links(src);
        CREATE INDEX semantic_target ON semantic_links(dst);",
    )?;
    let count = tx.execute(
        "WITH declarations AS (
        SELECT dst,min(path_id) AS path FROM semantic_links
        WHERE kind='contains' GROUP BY dst HAVING count(distinct path_id)=1
    ) INSERT OR IGNORE INTO edges
    SELECT a.name,b.name,'roslyn_calls',t.name,e.line,'Roslyn call to uniquely located method'
    FROM semantic_links e JOIN declarations d ON e.dst=d.dst
    JOIN semantic_names a ON a.id=e.path_id JOIN semantic_names b ON b.id=d.path
    JOIN semantic_names t ON t.id=e.dst
    JOIN files src ON src.path=a.name JOIN files dest ON dest.path=b.name
    WHERE e.kind='calls' AND e.path_id<>d.path",
        [],
    )?;
    tx.commit()?;
    Ok(count)
}

#[test]
fn joins_unique_methods_only_and_rejects_drift() -> Result<()> {
    let mut conn = Connection::open_in_memory()?;
    conn.execute_batch("CREATE TABLE files(path,sha256,language); CREATE TABLE metadata(key,value);
    CREATE TABLE symbols(id,name,qualified,kind,path,line); CREATE TABLE edges(src_path,dst_path,kind,symbol,line,evidence);
    INSERT INTO files VALUES ('a.cs','a','csharp'),('b.cs','b','csharp');")?;
    let mut snap = Snapshot {
        schema: 1,
        run: "run-1".into(),
        partial: false,
        inputs: BTreeMap::new(),
        edges: vec![],
    };
    assert!(merge(&mut conn, &snap).is_err());
    snap.inputs = BTreeMap::from([("a.cs".into(), "a".into()), ("b.cs".into(), "b".into())]);
    for (kind, file, target) in [
        ("contains", "b.cs", "B.Get()"),
        ("calls", "a.cs", "B.Get()"),
        ("calls", "a.cs", "External.Get()"),
        ("contains", "a.cs", "Either()"),
        ("contains", "b.cs", "Either()"),
        ("calls", "a.cs", "Either()"),
    ] {
        snap.edges.push(super::Edge {
            source: "X".into(),
            target: target.into(),
            kind: kind.into(),
            file: file.into(),
            line: 1,
        });
    }
    assert_eq!(merge(&mut conn, &snap)?, 1);
    let rows=conn.prepare("SELECT source_symbol,target_symbol,kind,file,line FROM semantic_edges ORDER BY target_symbol,kind,file")?.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,i64>(4)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut expected = snap
        .edges
        .iter()
        .map(|e| {
            (
                e.source.clone(),
                e.target.clone(),
                e.kind.clone(),
                e.file.clone(),
                e.line as i64,
            )
        })
        .collect::<Vec<_>>();
    expected.sort();
    assert_eq!(rows, expected);
    Ok(())
}

#[derive(Deserialize)]
struct BatchRow {
    source: String,
    target: String,
    kind: String,
    file: String,
    line: usize,
    project: usize,
}

// Summary::publish already compared compiler and native input hashes for this run.
fn batched(dir: &Path, report: &Value, count: u64) -> Result<Snapshot> {
    let path = dir.join("snapshot-graph.ndjson");
    ensure!(
        path.is_file() && !path.is_symlink() && path.metadata()?.len() <= super::MAX_SNAPSHOT_BYTES,
        "Grafo por lotes inválido"
    );
    let mut inputs = BTreeMap::new();
    for file in report["files"].as_array().context("Falta inventario")? {
        let name = file["path"].as_str().context("Falta ruta")?;
        if name.to_ascii_lowercase().ends_with(".cs") {
            inputs.insert(
                name.to_owned(),
                file["sha256"].as_str().context("Falta hash")?.to_owned(),
            );
        }
    }
    let mut edges = Vec::new();
    let mut read = 0;
    for line in BufReader::new(File::open(path)?).lines() {
        let row: BatchRow = serde_json::from_str(&line?)?;
        read += 1;
        if inputs.contains_key(&row.file) {
            let qualify = |name: String| format!("{}::{name}", row.project);
            edges.push(super::Edge {
                source: qualify(row.source),
                target: qualify(row.target),
                kind: row.kind,
                file: row.file,
                line: row.line,
            });
        }
    }
    ensure!(read == count, "Grafo por lotes incompleto");
    let snapshot = Snapshot {
        schema: 1,
        run: dir
            .file_name()
            .context("Falta ejecución")?
            .to_string_lossy()
            .into_owned(),
        inputs,
        edges,
        partial: true,
    };
    snapshot.validate()?;
    Ok(snapshot)
}

#[test]
fn batch_excludes_unindexed_sources_and_checks_count() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let report = serde_json::json!({"files":[{"path":"a.cs","sha256":"a".repeat(64)}]});
    let row = serde_json::json!({"project":1,"source":"A","target":"B","kind":"calls","file":"a.cs","line":2});
    std::fs::write(
        temp.path().join("snapshot-graph.ndjson"),
        format!(
            "{row}\n{}\n",
            row.to_string().replace("a.cs", "generated.cs")
        ),
    )?;
    assert!(batched(temp.path(), &report, 1).is_err());
    assert_eq!(batched(temp.path(), &report, 2)?.edges.len(), 1);
    Ok(())
}
