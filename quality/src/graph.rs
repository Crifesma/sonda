//! Private, snapshot-bound static relationships. Source text is parsed in memory and
//! is never copied to the graph database.
mod api;
pub(crate) mod context;
mod incremental;
mod links;
mod lookup;
#[cfg(feature = "oxc-lab")]
mod semantic;
mod snapshot;
use anyhow::{Context, Result, anyhow, bail};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path};
use tempfile::NamedTempFile;
use tree_sitter::{Language, Node, Parser};

const MAX_SOURCE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_FILES: usize = 50_000;
const MAX_QUERY_DEPTH: usize = 8;
const MAX_QUERY_LIMIT: usize = 200;

#[derive(Clone, Debug)]
struct Source {
    path: String,
    hash: String,
    language: SourceLanguage,
    text: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SourceLanguage {
    CSharp,
    JavaScript,
    TypeScript,
    Tsx,
    Vue,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct TypeDecl {
    name: String,
    qualified: String,
    kind: String,
    path: String,
    line: usize,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
struct Edge {
    src: String,
    dst: String,
    kind: String,
    symbol: String,
    line: usize,
    evidence: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct ImportBinding {
    local_name: String,
    path: String,
    line: usize,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct GraphBuild {
    dependencies: Vec<(String, String, usize)>,
    dto_uses: Vec<(String, String, usize)>,
    types: Vec<TypeDecl>,
    pending_bases: Vec<(String, String, usize, String)>,
    edges: HashSet<Edge>,
    unresolved: usize,
    parse_errors: usize,
    dynamic_imports: usize,
    bindings: Vec<ImportBinding>,
    stale: usize,
    skipped: usize,
}

/// Build an atomic, private SQLite graph using only report-listed files whose content
/// still matches the report. Returns the number of resolved, direct edges.
#[cfg(test)]
fn build(root: &Path, report: &serde_json::Value, db: &Path) -> Result<usize> {
    Ok(build_cached(root, report, db, None)?.0)
}

pub fn build_cached(
    root: &Path,
    report: &serde_json::Value,
    db: &Path,
    home: Option<&Path>,
) -> Result<(usize, bool)> {
    let root = root.canonicalize().context("canonicalize project root")?;
    let entries = report
        .get("files")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| anyhow!("report.files must be an array"))?;
    if entries.len() > MAX_FILES {
        bail!("report contains too many files (maximum {MAX_FILES})");
    }

    let mut data = GraphBuild::default();
    let mut sources = load_sources(&root, entries, &mut data)?;
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    let dir = db.parent().context("report directory")?;
    let batch = report
        .pointer("/quality/snapshot/counts/edges")
        .and_then(serde_json::Value::as_u64)
        .filter(|_| !dir.join("semantic-graph.json").exists());
    let snapshot = home.and_then(|home| {
        let mut cache = snapshot::Snapshot::new(home, &root, &sources, &data);
        if let Some(expected) = batch {
            cache.bind_batch(dir, expected).ok()?;
        }
        Some(cache)
    });
    if let Some(count) = snapshot.as_ref().and_then(|s| s.restore(db).ok()) {
        return Ok((count, batch.is_some()));
    }
    let source_paths = sources
        .iter()
        .map(|f| f.path.clone())
        .collect::<HashSet<_>>();

    let shard = home.map(|h| incremental::Shard::new(h, &root, &sources));
    collect_batch(&sources, &source_paths, &mut data, shard.as_ref())?;
    resolve_base_edges(&mut data);
    api::connect(&sources, &mut data)?;
    links::connect(&mut data);
    let count = publish_graph(db, &sources, &data, home.map(|h| (h, root.as_path())))?;
    let extra = if batch.is_some() {
        let Ok(Some(added)) = crate::relations::bridge::append(dir, report) else {
            return Ok((count, false));
        };
        added
    } else {
        0
    };
    if let Some(cache) = snapshot {
        let _ = cache.save(db);
    }
    Ok((count + extra, batch.is_some()))
}

// Do not parallelize the C# pipeline or large individual parse trees.
fn collect_batch(
    sources: &[Source],
    paths: &HashSet<String>,
    data: &mut GraphBuild,
    shard: Option<&incremental::Shard<'_>>,
) -> Result<()> {
    let collect = |files: &[Source], data: &mut GraphBuild, right: bool| -> Result<()> {
        if let Some(store) = shard {
            store.collect(
                if right {
                    "graph-right.sqlite"
                } else {
                    "graph-left.sqlite"
                },
                files,
                paths,
                data,
            )?;
            Ok(())
        } else {
            collect_part(files, paths, data)
        }
    };
    if sources.len() < 128
        || sources
            .iter()
            .any(|s| s.language == SourceLanguage::CSharp || s.text.len() > 256 * 1024)
        || std::thread::available_parallelism().map_or(true, |n| n.get() < 2)
    {
        return collect(sources, data, false);
    }
    let (left, right) = sources.split_at(sources.len() / 2);
    let other = std::thread::scope(|scope| -> Result<GraphBuild> {
        let worker = std::thread::Builder::new().spawn_scoped(scope, || {
            let mut part = GraphBuild::default();
            collect(right, &mut part, true)?;
            Ok::<_, anyhow::Error>(part)
        });
        let Ok(worker) = worker else {
            collect(sources, data, false)?;
            return Ok(GraphBuild::default());
        };
        collect(left, data, false)?;
        worker
            .join()
            .map_err(|_| anyhow::anyhow!("Error de análisis web"))?
    })?;
    merge(data, other);
    Ok(())
}
fn merge(data: &mut GraphBuild, other: GraphBuild) {
    data.types.extend(other.types);
    data.dependencies.extend(other.dependencies);
    data.dto_uses.extend(other.dto_uses);
    data.pending_bases.extend(other.pending_bases);
    data.edges.extend(other.edges);
    data.unresolved += other.unresolved;
    data.parse_errors += other.parse_errors;
    data.dynamic_imports += other.dynamic_imports;
    data.bindings.extend(other.bindings);
    data.stale += other.stale;
    data.skipped += other.skipped;
}

fn collect_part(sources: &[Source], paths: &HashSet<String>, data: &mut GraphBuild) -> Result<()> {
    for source in sources {
        collect_source(source, paths, data)?;
    }
    Ok(())
}

fn load_sources(
    root: &Path,
    entries: &[serde_json::Value],
    data: &mut GraphBuild,
) -> Result<Vec<Source>> {
    let mut sources = Vec::new();
    let mut remaining = 128 * 1024 * 1024usize;
    for item in entries {
        match load_source(root, item, &mut remaining)? {
            SourceLoad::Loaded(source) => sources.push(source),
            SourceLoad::Stale => data.stale += 1,
            SourceLoad::Skipped => data.skipped += 1,
        }
    }
    Ok(sources)
}

enum SourceLoad {
    Loaded(Source),
    Stale,
    Skipped,
}

fn load_source(root: &Path, item: &serde_json::Value, remaining: &mut usize) -> Result<SourceLoad> {
    let Some(path_text) = item.get("path").and_then(serde_json::Value::as_str) else {
        return Ok(SourceLoad::Skipped);
    };
    let Some(expected_hash) = item.get("sha256").and_then(serde_json::Value::as_str) else {
        return Ok(SourceLoad::Skipped);
    };
    let Some(language) = language_for_path(path_text) else {
        return Ok(SourceLoad::Skipped);
    };
    let Some(bytes) = read_reported_file(root, path_text)? else {
        return Ok(SourceLoad::Skipped);
    };
    if !hex_digest(&bytes).eq_ignore_ascii_case(expected_hash) {
        return Ok(SourceLoad::Stale);
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(SourceLoad::Skipped);
    };
    *remaining = remaining
        .checked_sub(text.len())
        .context("graph source budget exceeded")?;
    Ok(SourceLoad::Loaded(Source {
        path: path_text.to_owned(),
        hash: expected_hash.to_ascii_lowercase(),
        language,
        text,
    }))
}

fn collect_source(
    source: &Source,
    analyzed: &HashSet<String>,
    data: &mut GraphBuild,
) -> Result<()> {
    if source.text.len() as u64 > MAX_SOURCE_BYTES {
        data.skipped += 1;
        return Ok(());
    }
    match source.language {
        SourceLanguage::CSharp => collect_csharp_source(source, data),
        SourceLanguage::Vue => collect_vue_source(source, analyzed, data),
        language => collect_javascript_source(source, language, analyzed, data),
    }
}

fn collect_csharp_source(source: &Source, data: &mut GraphBuild) -> Result<()> {
    let mut parser = parser_for(tree_sitter_c_sharp::LANGUAGE.into())?;
    let Some(tree) = parser.parse(&source.text, None) else {
        data.parse_errors += 1;
        return Ok(());
    };
    if tree.root_node().has_error() {
        data.parse_errors += 1;
        return Ok(());
    }
    collect_csharp(source, tree.root_node(), data);
    Ok(())
}

fn collect_vue_source(
    source: &Source,
    analyzed: &HashSet<String>,
    data: &mut GraphBuild,
) -> Result<()> {
    for ((script, is_typescript), offset, is_tsx) in vue_scripts(&source.text) {
        let first_binding = data.bindings.len();
        let grammar = script_grammar(is_typescript, is_tsx);
        if collect_js_imports_and_components(
            source, script, offset, grammar, false, analyzed, data,
        )? {
            let tags = vue_component_tags(&source.text);
            add_component_edges(
                source,
                &tags,
                &data.bindings[first_binding..],
                &mut data.edges,
            );
        }
    }
    Ok(())
}

fn collect_javascript_source(
    source: &Source,
    language: SourceLanguage,
    analyzed: &HashSet<String>,
    data: &mut GraphBuild,
) -> Result<()> {
    let grammar = source_grammar(language);
    let is_jsx = matches!(language, SourceLanguage::JavaScript | SourceLanguage::Tsx);
    collect_js_imports_and_components(source, &source.text, 0, grammar, is_jsx, analyzed, data)?;
    Ok(())
}

fn script_grammar(typescript: bool, tsx: bool) -> Language {
    if tsx {
        tree_sitter_typescript::LANGUAGE_TSX.into()
    } else if typescript {
        tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
    } else {
        tree_sitter_javascript::LANGUAGE.into()
    }
}

fn source_grammar(language: SourceLanguage) -> Language {
    match language {
        SourceLanguage::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        SourceLanguage::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        SourceLanguage::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        SourceLanguage::CSharp | SourceLanguage::Vue => unreachable!(),
    }
}

fn resolve_base_edges(data: &mut GraphBuild) {
    let mut by_name: HashMap<&str, Vec<&TypeDecl>> = HashMap::new();
    let mut by_qualified: HashMap<&str, Vec<&TypeDecl>> = HashMap::new();
    for declaration in &data.types {
        by_name
            .entry(&declaration.name)
            .or_default()
            .push(declaration);
        by_qualified
            .entry(&declaration.qualified)
            .or_default()
            .push(declaration);
    }
    for (src, base, line, child_name) in std::mem::take(&mut data.pending_bases) {
        if let Some(edge) =
            resolve_base_edge(src, &base, line, &child_name, &by_name, &by_qualified)
        {
            data.edges.insert(edge);
        } else {
            data.unresolved += 1;
        }
    }
}

fn resolve_base_edge(
    src: String,
    base: &str,
    line: usize,
    child_name: &str,
    by_name: &HashMap<&str, Vec<&TypeDecl>>,
    by_qualified: &HashMap<&str, Vec<&TypeDecl>>,
) -> Option<Edge> {
    let targets = if base.contains('.') || base.contains("::") {
        let normalized = base.replace("::", ".");
        by_qualified
            .get(normalized.as_str())
            .cloned()
            .unwrap_or_default()
    } else {
        by_name.get(base).cloned().unwrap_or_default()
    };
    if targets.len() != 1 {
        return None;
    }
    let target = targets[0];
    let kind = if target.kind == "interface" && child_name == "interface" {
        "inherits"
    } else if target.kind == "interface" {
        "implements"
    } else if target.kind == "class" && child_name != "interface" {
        "inherits"
    } else {
        return None;
    };
    Some(Edge {
        src,
        dst: target.path.clone(),
        kind: kind.to_owned(),
        symbol: target.qualified.clone(),
        line,
        evidence: "C# base type".to_owned(),
    })
}

fn publish_graph(
    db: &Path,
    sources: &[Source],
    data: &GraphBuild,
    _store: Option<(&Path, &Path)>,
) -> Result<usize> {
    let temporary = NamedTempFile::new_in(
        db.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new(".")),
    )
    .context("create temporary graph database")?;
    let conn = Connection::open(temporary.path()).context("open temporary graph database")?;
    conn.execute_batch(
        "PRAGMA journal_mode=DELETE;
         PRAGMA synchronous=FULL;
         CREATE TABLE metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE files (path TEXT PRIMARY KEY, sha256 TEXT NOT NULL, language TEXT NOT NULL);
         CREATE TABLE symbols (id TEXT PRIMARY KEY, name TEXT NOT NULL, qualified TEXT NOT NULL,
                               kind TEXT NOT NULL, path TEXT NOT NULL, line INTEGER NOT NULL);
         CREATE TABLE edges (src_path TEXT NOT NULL, dst_path TEXT NOT NULL, kind TEXT NOT NULL,
                             symbol TEXT NOT NULL, line INTEGER NOT NULL, evidence TEXT NOT NULL,
                             PRIMARY KEY (src_path, dst_path, kind, symbol, line));
         CREATE INDEX edges_src_idx ON edges(src_path);
         CREATE INDEX edges_dst_idx ON edges(dst_path);
         CREATE INDEX symbols_name_idx ON symbols(name, qualified);",
    )?;
    conn.execute_batch("BEGIN")?;
    let mut ordered_edges = data.edges.iter().cloned().collect::<Vec<_>>();
    #[cfg(feature = "oxc-lab")]
    semantic::publish(&conn, sources, &mut ordered_edges, _store)?;
    ordered_edges.sort_by(|a, b| {
        (&a.src, &a.dst, &a.kind, &a.symbol, a.line, &a.evidence).cmp(&(
            &b.src,
            &b.dst,
            &b.kind,
            &b.symbol,
            b.line,
            &b.evidence,
        ))
    });
    insert_files(&conn, sources)?;

    insert_type_symbols(&conn, &data.types)?;
    insert_import_symbols(&conn, &data.bindings)?;
    insert_edges(&conn, &ordered_edges)?;
    insert_metadata(&conn, sources.len(), data)?;
    conn.execute_batch("COMMIT")?;
    drop(conn);
    temporary
        .persist(db)
        .map_err(|e| anyhow!("atomically publish graph database: {}", e.error))?;
    Ok(ordered_edges.len())
}

fn insert_files(conn: &Connection, sources: &[Source]) -> Result<()> {
    for source in sources {
        conn.execute(
            "INSERT INTO files(path, sha256, language) VALUES (?1, ?2, ?3)",
            params![source.path, source.hash, language_name(source.language)],
        )?;
    }
    Ok(())
}

fn insert_type_symbols(conn: &Connection, types: &[TypeDecl]) -> Result<()> {
    for declaration in types {
        let id = format!(
            "type:{}@{}:{}",
            declaration.qualified, declaration.path, declaration.line
        );
        conn.execute(
            "INSERT OR IGNORE INTO symbols(id, name, qualified, kind, path, line) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, declaration.name, declaration.qualified, declaration.kind, declaration.path, declaration.line as i64],
        )?;
    }
    Ok(())
}

fn insert_import_symbols(conn: &Connection, bindings: &[ImportBinding]) -> Result<()> {
    for binding in bindings {
        let id = format!(
            "import:{}@{}:{}",
            binding.local_name, binding.path, binding.line
        );
        conn.execute(
            "INSERT OR IGNORE INTO symbols(id, name, qualified, kind, path, line) VALUES (?1, ?2, ?2, 'import', ?3, ?4)",
            params![id, binding.local_name, binding.path, binding.line as i64],
        )?;
    }
    Ok(())
}

fn insert_edges(conn: &Connection, edges: &[Edge]) -> Result<()> {
    for edge in edges {
        conn.execute(
            "INSERT OR IGNORE INTO edges(src_path, dst_path, kind, symbol, line, evidence) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![edge.src, edge.dst, edge.kind, edge.symbol, edge.line as i64, edge.evidence],
        )?;
    }
    Ok(())
}

fn insert_metadata(conn: &Connection, indexed_files: usize, data: &GraphBuild) -> Result<()> {
    for (key, value) in [
        ("version", "1".to_owned()),
        ("unresolved", data.unresolved.to_string()),
        ("stale", data.stale.to_string()),
        ("skipped", data.skipped.to_string()),
        ("parse_errors", data.parse_errors.to_string()),
        ("dynamic_imports", data.dynamic_imports.to_string()),
        ("indexed_files", indexed_files.to_string()),
    ] {
        conn.execute(
            "INSERT INTO metadata(key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
    }
    Ok(())
}

pub fn lookup(db: &Path, op: &str, symbol: &str, limit: usize) -> Result<String> {
    let conn = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    lookup::rows(&conn, op, symbol, limit)
}

pub fn impact(db: &Path, symbol: &str, depth: usize, limit: usize) -> Result<String> {
    let map = query(db, symbol, true, depth, limit)?;
    Ok(format!(
        "# Impacto posible por archivo\n\nIncluye consumidores de archivos con símbolos homónimos. No demuestra llamadas ni ejecución. Para acotar, consulta una ruta exacta.\n\n{map}"
    ))
}

/// Return a bounded Markdown view of direct and transitive relationships.
/// `incoming=true` follows consumers; otherwise it follows dependencies.
pub fn query(
    db: &Path,
    symbol: &str,
    incoming: bool,
    depth: usize,
    limit: usize,
) -> Result<String> {
    let conn = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .context("open graph database read-only")?;
    let depth = depth.clamp(1, MAX_QUERY_DEPTH);
    let limit = limit.clamp(1, MAX_QUERY_LIMIT);
    let roots = query_roots(&conn, symbol)?;
    let coverage = query_coverage(&conn)?;
    let mut out = String::new();
    append_query_header(&mut out, symbol, incoming, depth, limit);
    if roots.is_empty() {
        append_missing_symbol(&mut out, coverage);
        return Ok(out);
    }

    let mut walk = GraphWalk::new(roots);
    for level in 1..=depth {
        if walk.frontier.is_empty() || walk.shown >= limit {
            break;
        }
        let (level_edges, next) = collect_level_edges(
            &conn,
            &walk.frontier,
            incoming,
            &walk.visited_nodes,
            &mut walk.seen_edges,
        )?;
        append_level(&mut out, level, level_edges, limit, &mut walk);
        walk.visited_nodes.extend(next.iter().cloned());
        walk.frontier = next.into_iter().collect();
    }
    append_walk_summary(&mut out, &walk, limit, coverage);
    Ok(out)
}

#[derive(Clone, Copy)]
struct QueryCoverage {
    unresolved: usize,
    stale: usize,
    skipped: usize,
    parse_errors: usize,
    dynamic: usize,
}

struct GraphWalk {
    frontier: Vec<String>,
    visited_nodes: BTreeSet<String>,
    seen_edges: HashSet<Edge>,
    shown: usize,
    truncated: bool,
}

impl GraphWalk {
    fn new(roots: BTreeSet<String>) -> Self {
        Self {
            frontier: roots.iter().cloned().collect(),
            visited_nodes: roots,
            seen_edges: HashSet::new(),
            shown: 0,
            truncated: false,
        }
    }
}

fn query_roots(conn: &Connection, symbol: &str) -> Result<BTreeSet<String>> {
    let mut roots = BTreeSet::new();
    if conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM files WHERE path=?1)",
        [symbol],
        |r| r.get::<_, bool>(0),
    )? {
        roots.insert(symbol.to_owned());
        return Ok(roots);
    }
    let mut stmt = conn.prepare(
        "SELECT path FROM symbols WHERE name = ?1 OR qualified = ?1
         UNION SELECT dst_path FROM edges WHERE kind = 'uses_component' AND symbol = ?1
         UNION SELECT dst_path FROM edges WHERE kind IN ('imports','calls_api','calls_function') AND symbol = ?1",
    )?;
    let rows = stmt.query_map([symbol], |row| row.get::<_, String>(0))?;
    for path in rows {
        roots.insert(path?);
    }
    if lookup::available(conn)? {
        let mut stmt = conn.prepare("SELECT DISTINCT path FROM web_bindings WHERE name=?1")?;
        for path in stmt.query_map([symbol], |r| r.get::<_, String>(0))? {
            roots.insert(path?);
        }
    }
    Ok(roots)
}

fn query_coverage(conn: &Connection) -> Result<QueryCoverage> {
    Ok(QueryCoverage {
        unresolved: metadata_usize(conn, "unresolved")?,
        stale: metadata_usize(conn, "stale")?,
        skipped: metadata_usize(conn, "skipped")?,
        parse_errors: metadata_usize(conn, "parse_errors")?,
        dynamic: metadata_usize(conn, "dynamic_imports")?,
    })
}

fn append_query_header(out: &mut String, symbol: &str, incoming: bool, depth: usize, limit: usize) {
    out.push_str(&format!("## Mapa local: `{}`\n\n", markdown_escape(symbol)));
    let direction = if incoming {
        "consumidores (entrante)"
    } else {
        "dependencias (saliente)"
    };
    out.push_str(&format!(
        "Dirección: **{direction}** · profundidad solicitada: **{depth}** · límite: **{limit}**\n\n"
    ));
}

fn append_missing_symbol(out: &mut String, coverage: QueryCoverage) {
    out.push_str("No se encontró un símbolo o archivo indexado con ese nombre.\n\n");
    append_status(
        out,
        coverage.unresolved,
        coverage.stale,
        coverage.skipped,
        coverage.parse_errors,
        coverage.dynamic,
    );
    out.push_str(
        "> Un índice parcial o una coincidencia ausente no demuestra que no haya relaciones.\n",
    );
}

fn collect_level_edges(
    conn: &Connection,
    frontier: &[String],
    incoming: bool,
    visited_nodes: &BTreeSet<String>,
    seen_edges: &mut HashSet<Edge>,
) -> Result<(Vec<Edge>, BTreeSet<String>)> {
    let mut next = BTreeSet::new();
    let mut level_edges = Vec::new();
    for node in frontier {
        collect_node_edges(
            conn,
            node,
            incoming,
            visited_nodes,
            seen_edges,
            &mut next,
            &mut level_edges,
        )?;
    }
    level_edges.sort_by(|a, b| {
        (&a.src, &a.dst, &a.kind, &a.symbol, a.line, &a.evidence).cmp(&(
            &b.src,
            &b.dst,
            &b.kind,
            &b.symbol,
            b.line,
            &b.evidence,
        ))
    });
    Ok((level_edges, next))
}

fn collect_node_edges(
    conn: &Connection,
    node: &str,
    incoming: bool,
    visited_nodes: &BTreeSet<String>,
    seen_edges: &mut HashSet<Edge>,
    next: &mut BTreeSet<String>,
    level_edges: &mut Vec<Edge>,
) -> Result<()> {
    let sql = if incoming {
        "SELECT src_path, dst_path, kind, symbol, line, evidence FROM edges WHERE dst_path = ?1 ORDER BY src_path, kind, symbol, line"
    } else {
        "SELECT src_path, dst_path, kind, symbol, line, evidence FROM edges WHERE src_path = ?1 ORDER BY dst_path, kind, symbol, line"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([node], |row| {
        Ok(Edge {
            src: row.get(0)?,
            dst: row.get(1)?,
            kind: row.get(2)?,
            symbol: row.get(3)?,
            line: row.get::<_, i64>(4)?.max(0) as usize,
            evidence: row.get(5)?,
        })
    })?;
    for edge in rows {
        let edge = edge?;
        if seen_edges.insert(edge.clone()) {
            let next_node = if incoming { &edge.src } else { &edge.dst };
            if !visited_nodes.contains(next_node) {
                next.insert(next_node.to_owned());
            }
            level_edges.push(edge);
        }
    }
    Ok(())
}

fn append_level(
    out: &mut String,
    level: usize,
    edges: Vec<Edge>,
    limit: usize,
    walk: &mut GraphWalk,
) {
    if !edges.is_empty() {
        out.push_str(&format!("### Salto {level}\n\n"));
    }
    for edge in edges {
        if walk.shown == limit {
            walk.truncated = true;
            break;
        }
        append_edge(out, &edge);
        walk.shown += 1;
    }
}

fn append_edge(out: &mut String, edge: &Edge) {
    out.push_str(&format!(
        "- **{}** `file:{}` → `file:{}` — `{}`; evidencia `{}:{}` ({})\n",
        markdown_escape(&edge.kind),
        markdown_escape(&edge.src),
        markdown_escape(&edge.dst),
        markdown_escape(&edge.symbol),
        markdown_escape(&edge.src),
        edge.line,
        markdown_escape(&edge.evidence),
    ));
}

fn append_walk_summary(out: &mut String, walk: &GraphWalk, limit: usize, coverage: QueryCoverage) {
    if walk.shown == 0 {
        out.push_str("No hay aristas resueltas en la dirección consultada.\n\n");
    }
    if walk.truncated || walk.shown >= limit {
        out.push_str("\nContinuación: repite la consulta con un `--limit` mayor (máximo 100) o acota el símbolo; no se han mostrado más aristas.\n");
    }
    out.push('\n');
    append_status(
        out,
        coverage.unresolved,
        coverage.stale,
        coverage.skipped,
        coverage.parse_errors,
        coverage.dynamic,
    );
    out.push_str("\n> No se infiere invocación, renderizado ni ausencia de consumidores a partir de imports no resueltos o cobertura parcial.\n");
}

fn collect_csharp(source: &Source, root: Node<'_>, data: &mut GraphBuild) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "class_declaration" {
            links::constructor_types(source, node, data);
        }
        if let Some(kind) = csharp_declaration_kind(node) {
            collect_csharp_declaration(
                source,
                node,
                kind,
                &mut data.types,
                &mut data.pending_bases,
            );
        } else if matches!(node.kind(), "method_declaration" | "invocation_expression") {
            links::signature(source, node, data);
        }
        push_named_children(node, &mut stack);
    }
}

fn csharp_declaration_kind(node: Node<'_>) -> Option<&'static str> {
    match node.kind() {
        "class_declaration" => Some("class"),
        "interface_declaration" => Some("interface"),
        "struct_declaration" => Some("struct"),
        "record_declaration" => Some("record"),
        _ => None,
    }
}

fn collect_csharp_declaration(
    source: &Source,
    node: Node<'_>,
    kind: &str,
    types: &mut Vec<TypeDecl>,
    bases: &mut Vec<(String, String, usize, String)>,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let name = node_text(name_node, &source.text);
    let namespace = enclosing_namespace(node, &source.text);
    let qualified = if namespace.is_empty() {
        name.clone()
    } else {
        format!("{namespace}.{name}")
    };
    types.push(TypeDecl {
        name,
        qualified,
        kind: kind.to_owned(),
        path: source.path.clone(),
        line: node.start_position().row + 1,
    });
    collect_csharp_bases(source, node, kind, bases);
}

fn collect_csharp_bases(
    source: &Source,
    node: Node<'_>,
    kind: &str,
    bases: &mut Vec<(String, String, usize, String)>,
) {
    for index in 0..node.child_count() {
        if let Some(child) = node.child(index)
            && child.kind() == "base_list"
        {
            collect_csharp_base_list(source, child, kind, bases);
        }
    }
}

fn collect_csharp_base_list(
    source: &Source,
    list: Node<'_>,
    kind: &str,
    bases: &mut Vec<(String, String, usize, String)>,
) {
    for index in 0..list.child_count() {
        let Some(base) = list.child(index) else {
            continue;
        };
        if !matches!(
            base.kind(),
            "identifier" | "generic_name" | "qualified_name" | "alias_qualified_name"
        ) {
            continue;
        }
        let base_name = simple_type_name(node_text(base, &source.text));
        if !base_name.is_empty() {
            bases.push((
                source.path.clone(),
                base_name,
                base.start_position().row + 1,
                kind.to_owned(),
            ));
        }
    }
}

fn push_named_children<'tree>(node: Node<'tree>, stack: &mut Vec<Node<'tree>>) {
    let mut index = node.child_count();
    while index > 0 {
        index -= 1;
        if let Some(child) = node.child(index)
            && child.is_named()
        {
            stack.push(child);
        }
    }
}

fn enclosing_namespace(node: Node<'_>, source: &str) -> String {
    let mut parts = Vec::new();
    let mut parent = node.parent();
    while let Some(p) = parent {
        if matches!(
            p.kind(),
            "namespace_declaration" | "file_scoped_namespace_declaration"
        ) && let Some(name) = p.child_by_field_name("name")
        {
            parts.push(node_text(name, source));
        }
        parent = p.parent();
    }
    parts.reverse();
    parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(".")
}

fn collect_js_imports_and_components(
    source: &Source,
    text: &str,
    line_offset: usize,
    grammar: Language,
    jsx: bool,
    analyzed: &HashSet<String>,
    data: &mut GraphBuild,
) -> Result<bool> {
    if text.len() as u64 > MAX_SOURCE_BYTES {
        data.parse_errors += 1;
        return Ok(false);
    }
    let mut parser = parser_for(grammar)?;
    let Some(tree) = parser.parse(text, None) else {
        data.parse_errors += 1;
        return Ok(false);
    };
    let root = tree.root_node();
    if root.has_error() {
        data.parse_errors += 1;
        return Ok(false);
    }
    let facts = collect_js_facts(root, text, line_offset, jsx);
    data.dynamic_imports += facts.dynamic_imports;
    let local_bindings = collect_js_imports(source, facts.imports, analyzed, data);
    collect_js_component_edges(source, facts.component_tags, &local_bindings, data);
    Ok(true)
}

struct JsImport {
    module: String,
    names: Vec<String>,
    line: usize,
}

#[derive(Default)]
struct JsFacts {
    imports: Vec<JsImport>,
    component_tags: BTreeSet<(String, usize)>,
    dynamic_imports: usize,
}

fn collect_js_facts(root: Node<'_>, text: &str, line_offset: usize, jsx: bool) -> JsFacts {
    let mut facts = JsFacts::default();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        collect_js_node_facts(node, text, line_offset, jsx, &mut facts);
        push_named_children(node, &mut stack);
    }
    facts
}

fn collect_js_node_facts(
    node: Node<'_>,
    text: &str,
    line_offset: usize,
    jsx: bool,
    facts: &mut JsFacts,
) {
    match node.kind() {
        "import_statement" => {
            if let Some(import) = parse_js_import(node, text, line_offset) {
                facts.imports.push(import);
            }
        }
        "jsx_opening_element" | "jsx_self_closing_element" if jsx => {
            record_jsx_component(node, text, line_offset, facts);
        }
        "call_expression" if is_dynamic_import(node) => facts.dynamic_imports += 1,
        _ => {}
    }
}

fn parse_js_import(node: Node<'_>, text: &str, line_offset: usize) -> Option<JsImport> {
    let src = node.child_by_field_name("source")?;
    let module = string_contents(node_text(src, text));
    if module.is_empty() {
        return None;
    }
    Some(JsImport {
        module,
        names: import_names(node, text),
        line: line_offset + node.start_position().row + 1,
    })
}

fn import_names(node: Node<'_>, text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut stack = vec![node];
    while let Some(part) = stack.pop() {
        if part.kind() == "import_clause" {
            collect_import_clause_names(part, text, &mut names);
        }
        push_named_children(part, &mut stack);
    }
    names.sort();
    names.dedup();
    names
}

fn collect_import_clause_names(clause: Node<'_>, text: &str, names: &mut Vec<String>) {
    let mut stack = vec![clause];
    while let Some(imported) = stack.pop() {
        match imported.kind() {
            "identifier" => names.push(node_text(imported, text)),
            "import_specifier" => {
                if let Some(alias) = imported.child_by_field_name("alias") {
                    names.push(node_text(alias, text));
                } else if let Some(name) = imported.child_by_field_name("name") {
                    names.push(node_text(name, text));
                }
            }
            _ => {}
        }
        push_named_children(imported, &mut stack);
    }
}

fn record_jsx_component(node: Node<'_>, text: &str, line_offset: usize, facts: &mut JsFacts) {
    if let Some(name) = node.child_by_field_name("name")
        && name.kind() == "identifier"
    {
        facts.component_tags.insert((
            node_text(name, text),
            line_offset + node.start_position().row + 1,
        ));
    }
}

fn is_dynamic_import(node: Node<'_>) -> bool {
    node.child_by_field_name("function")
        .is_some_and(|function| function.kind() == "import")
}

fn collect_js_imports(
    source: &Source,
    imports: Vec<JsImport>,
    analyzed: &HashSet<String>,
    data: &mut GraphBuild,
) -> Vec<ImportBinding> {
    let mut local_bindings = Vec::new();
    for import in imports {
        collect_one_js_import(source, import, analyzed, data, &mut local_bindings);
    }
    local_bindings
}

fn collect_one_js_import(
    source: &Source,
    import: JsImport,
    analyzed: &HashSet<String>,
    data: &mut GraphBuild,
    local_bindings: &mut Vec<ImportBinding>,
) {
    if !import.module.starts_with('.') {
        return; // package / platform import; no local edge is claimed
    }
    let Some(target) = resolve_module(&source.path, &import.module, analyzed) else {
        data.unresolved += 1;
        return;
    };
    data.edges.insert(Edge {
        src: source.path.clone(),
        dst: target.clone(),
        kind: "imports".to_owned(),
        symbol: import.module,
        line: import.line,
        evidence: "static relative import".to_owned(),
    });
    for name in import.names {
        if name != "type" && !name.is_empty() {
            let binding = ImportBinding {
                local_name: name,
                path: target.clone(),
                line: import.line,
            };
            data.bindings.push(binding.clone());
            local_bindings.push(binding);
        }
    }
}

fn collect_js_component_edges(
    source: &Source,
    tags: BTreeSet<(String, usize)>,
    local_bindings: &[ImportBinding],
    data: &mut GraphBuild,
) {
    for (tag, line) in tags {
        let matches = local_bindings
            .iter()
            .filter(|binding| binding.local_name == tag)
            .collect::<Vec<_>>();
        match matches.as_slice() {
            [binding] => {
                data.edges.insert(Edge {
                    src: source.path.clone(),
                    dst: binding.path.clone(),
                    kind: "uses_component".to_owned(),
                    symbol: tag,
                    line,
                    evidence: if source.language == SourceLanguage::Vue {
                        "Vue template tag"
                    } else {
                        "JSX element"
                    }
                    .to_owned(),
                });
            }
            [] => {}
            _ => data.unresolved += 1,
        }
    }
}

fn add_component_edges(
    source: &Source,
    tags: &[(String, usize)],
    bindings: &[ImportBinding],
    edges: &mut HashSet<Edge>,
) {
    for (tag, line) in tags {
        let matches = bindings
            .iter()
            .filter(|binding| binding.path != source.path && binding.local_name == *tag)
            .collect::<Vec<_>>();
        if matches.len() == 1 {
            let binding = matches[0];
            edges.insert(Edge {
                src: source.path.clone(),
                dst: binding.path.clone(),
                kind: "uses_component".to_owned(),
                symbol: tag.clone(),
                line: *line,
                evidence: "Vue template tag".to_owned(),
            });
        }
    }
}

pub(crate) fn resolve_module(
    source: &str,
    module: &str,
    analyzed: &HashSet<String>,
) -> Option<String> {
    if module.contains('\\')
        || module.contains('\0')
        || module.contains('?')
        || module.contains('#')
    {
        return None;
    }
    let parent = Path::new(source).parent().unwrap_or_else(|| Path::new(""));
    let mut joined = parent.to_owned();
    for part in Path::new(module).components() {
        match part {
            Component::Normal(name) => joined.push(name),
            Component::CurDir => {}
            Component::ParentDir if joined.pop() => {}
            _ => return None,
        }
    }
    let base = joined.to_string_lossy().replace(char::from(92), "/");
    let mut candidates = vec![base.clone()];
    for extension in ["js", "jsx", "ts", "tsx", "vue", "mjs", "cjs"] {
        candidates.push(format!("{base}.{extension}"));
    }
    for extension in ["js", "jsx", "ts", "tsx", "vue"] {
        candidates.push(format!("{base}/index.{extension}"));
    }
    let found = candidates
        .into_iter()
        .filter(|candidate| analyzed.contains(candidate))
        .collect::<BTreeSet<_>>();
    if found.len() == 1 {
        found.into_iter().next()
    } else {
        None
    }
}

pub(crate) fn read_reported_file(root: &Path, path_text: &str) -> Result<Option<Vec<u8>>> {
    if path_text.is_empty() || path_text.contains('\\') || path_text.contains('\0') {
        return Ok(None);
    }
    let relative = Path::new(path_text);
    if relative.is_absolute()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Ok(None);
    }
    let mut candidate = root.to_path_buf();
    for component in relative.components() {
        candidate.push(component.as_os_str());
        let metadata = match fs::symlink_metadata(&candidate) {
            Ok(value) => value,
            Err(_) => return Ok(None),
        };
        if metadata.file_type().is_symlink() {
            return Ok(None);
        }
    }
    let resolved = match candidate.canonicalize() {
        Ok(value) => value,
        Err(_) => return Ok(None),
    };
    if !resolved.starts_with(root) || !resolved.is_file() {
        return Ok(None);
    }
    let metadata = fs::metadata(&resolved)?;
    if metadata.len() > MAX_SOURCE_BYTES {
        return Ok(None);
    }
    Ok(Some(fs::read(resolved)?))
}

fn language_for_path(path: &str) -> Option<SourceLanguage> {
    match Path::new(path)
        .extension()?
        .to_str()?
        .to_ascii_lowercase()
        .as_str()
    {
        "cs" => Some(SourceLanguage::CSharp),
        "js" | "mjs" | "cjs" | "jsx" => Some(SourceLanguage::JavaScript),
        "ts" => Some(SourceLanguage::TypeScript),
        "tsx" => Some(SourceLanguage::Tsx),
        "vue" => Some(SourceLanguage::Vue),
        _ => None,
    }
}

fn language_name(language: SourceLanguage) -> &'static str {
    match language {
        SourceLanguage::CSharp => "csharp",
        SourceLanguage::JavaScript => "javascript",
        SourceLanguage::TypeScript => "typescript",
        SourceLanguage::Tsx => "tsx",
        SourceLanguage::Vue => "vue",
    }
}

fn parser_for(language: Language) -> Result<Parser> {
    let mut parser = Parser::new();
    parser
        .set_language(&language)
        .map_err(|e| anyhow!("configure parser: {e}"))?;
    Ok(parser)
}

fn node_text(node: Node<'_>, source: &str) -> String {
    source
        .get(node.byte_range())
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn simple_type_name(raw: String) -> String {
    let raw = raw
        .split('<')
        .next()
        .unwrap_or(&raw)
        .trim()
        .trim_end_matches('?');
    let tail = raw;
    tail.trim_matches(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .to_owned()
}

fn string_contents(raw: String) -> String {
    let raw = raw.trim();
    if raw.len() >= 2 {
        let first = raw.as_bytes()[0];
        let last = raw.as_bytes()[raw.len() - 1];
        if (first == b'\'' && last == b'\'') || (first == b'"' && last == b'"') {
            let body = &raw[1..raw.len() - 1];
            if body.contains('\\') {
                return String::new();
            }
            return body.to_owned();
        }
    }
    String::new()
}

fn vue_scripts(source: &str) -> Vec<((&str, bool), usize, bool)> {
    let mut result = Vec::new();
    let mut cursor = 0usize;
    let lower = source.to_ascii_lowercase();
    while let Some(relative) = lower[cursor..].find("<script") {
        let start = cursor + relative;
        let Some(close_open) = lower[start..].find('>') else {
            break;
        };
        let content_start = start + close_open + 1;
        let Some(close_rel) = lower[content_start..].find("</script") else {
            break;
        };
        let content_end = content_start + close_rel;
        let attrs = &lower[start..content_start];
        let tsx = attrs.contains("lang=\"tsx\"") || attrs.contains("lang='tsx'");
        let ts = tsx || attrs.contains("lang=\"ts\"") || attrs.contains("lang='ts'");
        let offset = source[..content_start]
            .bytes()
            .filter(|b| *b == b'\n')
            .count();
        result.push(((&source[content_start..content_end], ts), offset, tsx));
        cursor = content_end + "</script".len();
    }
    result
}

fn vue_component_tags(source: &str) -> Vec<(String, usize)> {
    let lower = source.to_ascii_lowercase();
    let mut tags = Vec::new();
    let mut cursor = 0;
    while let Some((body, end, next_cursor)) = next_template_body(&lower, cursor) {
        collect_template_tags(source, body, end, &mut tags);
        cursor = next_cursor;
    }
    tags
}

fn next_template_body(lower: &str, cursor: usize) -> Option<(usize, usize, usize)> {
    let start = cursor + lower[cursor..].find("<template")?;
    let open_end = start + lower[start..].find('>')?;
    let body = open_end + 1;
    let end = body + lower[body..].find("</template")?;
    Some((body, end, end + "</template".len()))
}

fn collect_template_tags(source: &str, body: usize, end: usize, tags: &mut Vec<(String, usize)>) {
    let mut cursor = body;
    while cursor < end {
        let Some(relative_tag) = source[cursor..end].find('<') else {
            break;
        };
        cursor += relative_tag + 1;
        if skip_tag_prefix(source, cursor, end) {
            cursor += 1;
            continue;
        }
        let begin = cursor;
        while cursor < end && is_tag_name_byte(source.as_bytes()[cursor]) {
            cursor += 1;
        }
        if cursor == begin {
            continue;
        }
        if is_component_tag(source, begin, cursor, end) {
            let line = source[..begin]
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count()
                + 1;
            tags.push((source[begin..cursor].to_owned(), line));
        }
    }
}

fn skip_tag_prefix(source: &str, cursor: usize, end: usize) -> bool {
    cursor >= end || matches!(source.as_bytes()[cursor], b'/' | b'!' | b'?')
}

fn is_tag_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
}

fn is_component_tag(source: &str, begin: usize, cursor: usize, end: usize) -> bool {
    source.as_bytes()[begin].is_ascii_uppercase()
        && (cursor == end
            || source.as_bytes()[cursor].is_ascii_whitespace()
            || matches!(source.as_bytes()[cursor], b'/' | b'>'))
}

fn metadata_usize(conn: &Connection, key: &str) -> Result<usize> {
    let value: Option<String> = conn
        .query_row("SELECT value FROM metadata WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .ok();
    Ok(value.and_then(|v| v.parse().ok()).unwrap_or(0))
}

fn append_status(
    out: &mut String,
    unresolved: usize,
    stale: usize,
    skipped: usize,
    parse_errors: usize,
    dynamic: usize,
) {
    out.push_str(&format!(
        "Cobertura del índice: referencias locales no resueltas **{unresolved}**, archivos obsoletos **{stale}**, omitidos **{skipped}**, errores de parseo **{parse_errors}**, imports dinámicos sin resolver **{dynamic}**.\n"
    ));
}

fn markdown_escape(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            '\\' => "\\\\".to_owned(),
            '|' => "\\|".to_owned(),
            '`' => "\\`".to_owned(),
            '[' => "\\[".to_owned(),
            ']' => "\\]".to_owned(),
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '\n' | '\r' => " ".to_owned(),
            c if c.is_control() => "\u{fffd}".to_owned(),
            c => c.to_string(),
        })
        .collect()
}

pub(crate) fn hex_digest(bytes: &[u8]) -> String {
    hex_bytes(&Sha256::digest(bytes))
}

pub(crate) fn hex_bytes(digest: &[u8]) -> String {
    let mut result = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(result, "{byte:02x}");
    }
    result
}

#[test]
fn large_web_batch_preserves_serial_edges_and_errors() -> Result<()> {
    let sources: Vec<_> = (0..160)
        .map(|i| Source {
            path: format!("site/{i}.ts"),
            hash: String::new(),
            language: SourceLanguage::TypeScript,
            text: format!("import {{ x }} from './{}'; import('./lazy');", i + 1),
        })
        .collect();
    let paths = sources.iter().map(|s| s.path.clone()).collect();
    let mut expected = GraphBuild::default();
    let mut observed = GraphBuild::default();
    collect_part(&sources, &paths, &mut expected)?;
    collect_batch(&sources, &paths, &mut observed, None)?;
    assert_eq!(observed.edges.len(), 159);
    assert_eq!(observed.edges, expected.edges);
    assert_eq!(observed.bindings.len(), expected.bindings.len());
    assert_eq!(observed.dynamic_imports, expected.dynamic_imports);
    assert_eq!(observed.unresolved, expected.unresolved);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    fn report_for(root: &Path, files: &[&str]) -> serde_json::Value {
        let entries = files
            .iter()
            .map(|path| {
                let bytes = fs::read(root.join(path)).expect("fixture source");
                serde_json::json!({ "path": path, "sha256": hex_digest(&bytes) })
            })
            .collect::<Vec<_>>();
        serde_json::json!({ "files": entries })
    }

    #[test]
    fn csharp_inheritance_and_ambiguity_are_conservative() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("Base.cs"),
            "namespace N; public class Base {}\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("Derived.cs"),
            "namespace N; public class Derived : Base {}\n",
        )
        .unwrap();
        let report = report_for(dir.path(), &["Base.cs", "Derived.cs"]);
        let db = dir.path().join("graph.sqlite");
        assert_eq!(build(dir.path(), &report, &db).unwrap(), 1);
        let rendered = query(&db, "N.Base", true, 4, 20).unwrap();
        assert!(rendered.contains("Derived.cs"));
        assert!(rendered.contains("inherits"));
    }

    #[test]
    fn vue_uses_only_its_own_bindings() {
        let dir = tempfile::tempdir().unwrap();
        let files = ["A.vue", "B.vue", "Panel.vue"];
        for (file, body) in files.iter().zip([
            "<script setup>import Panel from './Panel.vue';</script><template><Panel /></template>",
            "<script setup>const value = 1;</script><template><Panel /></template>",
            "<template><div /></template>",
        ]) {
            fs::write(dir.path().join(file), body).unwrap();
        }
        let db = dir.path().join("graph.sqlite");
        assert_eq!(
            build(dir.path(), &report_for(dir.path(), &files), &db).unwrap(),
            2
        );
        let text = query(&db, "Panel.vue", true, 1, 10).unwrap();
        assert!(text.contains("A.vue") && !text.contains("B.vue"));
    }

    #[test]
    fn changed_source_cannot_supply_edges() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("Foo.cs");
        fs::write(&f, "class Foo {}").unwrap();
        let report = report_for(dir.path(), &["Foo.cs"]);
        fs::write(f, "class Foo : Bar {}").unwrap();
        let db = dir.path().join("graph.sqlite");
        assert_eq!(build(dir.path(), &report, &db).unwrap(), 0);
        assert!(
            query(&db, "Foo", true, 1, 10)
                .unwrap()
                .contains("obsoletos **1**")
        );
    }

    #[test]
    fn jsx_component_use_is_distinct_from_import() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("Button.tsx"),
            "export default function Button() { return null; }\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("Page.tsx"),
            "import Button from './Button'; export const Page = () => <Button />;\n",
        )
        .unwrap();
        let report = report_for(dir.path(), &["Button.tsx", "Page.tsx"]);
        let db = dir.path().join("graph.sqlite");
        assert_eq!(build(dir.path(), &report, &db).unwrap(), 2);
        let rendered = query(&db, "Button", true, 2, 20).unwrap();
        assert!(rendered.contains("uses_component"));
        assert!(rendered.contains("Page.tsx"));
    }

    #[test]
    fn cycles_terminate_and_dynamic_import_does_not_create_an_edge() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("A.js"),
            "import B from './B'; export default function A(){ return <B /> }\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("B.js"),
            "import A from './A'; export default function B(){ return import('./A') }\n",
        )
        .unwrap();
        let report = report_for(dir.path(), &["A.js", "B.js"]);
        let db = dir.path().join("graph.sqlite");
        let edges = build(dir.path(), &report, &db).unwrap();
        let affected = impact(&db, "A.js", 2, 1).unwrap();
        assert!(affected.contains("file:B.js"));
        assert!(!affected.contains("Salto 2"));
        assert_eq!(edges, 3); // two imports and one statically used component
        let rendered = query(&db, "A.js", false, 99, 20).unwrap();
        assert!(rendered.contains("Salto 1"));
        assert!(rendered.contains("Salto 2"));
        assert!(rendered.contains("imports dinámicos sin resolver **1**"));
    }

    #[test]
    #[cfg(unix)]
    fn symlinked_source_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("Secret.cs"), "public class Secret {}\n").unwrap();
        symlink(
            outside.path().join("Secret.cs"),
            dir.path().join("Secret.cs"),
        )
        .unwrap();
        let report = serde_json::json!({ "files": [{ "path": "Secret.cs", "sha256": "00" }] });
        let db = dir.path().join("graph.sqlite");
        assert_eq!(build(dir.path(), &report, &db).unwrap(), 0);
        assert!(
            query(&db, "Secret", true, 1, 20)
                .unwrap()
                .contains("No se encontró")
        );
    }
}
