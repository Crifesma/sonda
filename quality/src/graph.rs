//! Private, snapshot-bound static relationships. Source text is parsed in memory and
//! is never copied to the graph database.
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

#[derive(Clone, Debug)]
struct TypeDecl {
    name: String,
    qualified: String,
    kind: String,
    path: String,
    line: usize,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Edge {
    src: String,
    dst: String,
    kind: String,
    symbol: String,
    line: usize,
    evidence: String,
}

#[derive(Clone, Debug)]
struct ImportBinding {
    local_name: String,
    path: String,
    line: usize,
}

/// Build an atomic, private SQLite graph using only report-listed files whose content
/// still matches the report. Returns the number of resolved, direct edges.
pub fn build(root: &Path, report: &serde_json::Value, db: &Path) -> Result<usize> {
    let root = root.canonicalize().context("canonicalize project root")?;
    let entries = report
        .get("files")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| anyhow!("report.files must be an array"))?;
    if entries.len() > MAX_FILES {
        bail!("report contains too many files (maximum {MAX_FILES})");
    }

    let mut sources = Vec::new();
    let mut remaining = 128 * 1024 * 1024usize;
    let mut stale = 0usize;
    let mut skipped = 0usize;
    for item in entries {
        let Some(path_text) = item.get("path").and_then(serde_json::Value::as_str) else {
            skipped += 1;
            continue;
        };
        let Some(expected_hash) = item.get("sha256").and_then(serde_json::Value::as_str) else {
            skipped += 1;
            continue;
        };
        let Some(language) = language_for_path(path_text) else {
            skipped += 1;
            continue;
        };
        let Some(bytes) = read_reported_file(&root, path_text)? else {
            skipped += 1;
            continue;
        };
        if !hex_digest(&bytes).eq_ignore_ascii_case(expected_hash) {
            stale += 1;
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            skipped += 1;
            continue;
        };
        remaining = remaining
            .checked_sub(text.len())
            .context("graph source budget exceeded")?;
        sources.push(Source {
            path: path_text.to_owned(),
            hash: expected_hash.to_ascii_lowercase(),
            language,
            text,
        });
    }
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    let source_paths = sources
        .iter()
        .map(|f| f.path.clone())
        .collect::<HashSet<_>>();

    let mut types = Vec::new();
    let mut pending_bases = Vec::<(String, String, usize, String)>::new();
    let mut edges = HashSet::<Edge>::new();
    let mut unresolved = 0usize;
    let mut parse_errors = 0usize;
    let mut dynamic_imports = 0usize;
    let mut bindings = Vec::<ImportBinding>::new();

    for source in &sources {
        if source.text.len() as u64 > MAX_SOURCE_BYTES {
            skipped += 1;
            continue;
        }
        match source.language {
            SourceLanguage::CSharp => {
                let mut parser = parser_for(tree_sitter_c_sharp::LANGUAGE.into())?;
                let Some(tree) = parser.parse(&source.text, None) else {
                    parse_errors += 1;
                    continue;
                };
                if tree.root_node().has_error() {
                    parse_errors += 1;
                    continue;
                }
                collect_csharp(source, tree.root_node(), &mut types, &mut pending_bases);
            }
            SourceLanguage::Vue => {
                for (script, offset, tsx) in vue_scripts(&source.text) {
                    let first = bindings.len();
                    let grammar: Language = if tsx {
                        tree_sitter_typescript::LANGUAGE_TSX.into()
                    } else if script.1 {
                        tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
                    } else {
                        tree_sitter_javascript::LANGUAGE.into()
                    };
                    if collect_js_imports_and_components(
                        source,
                        script.0,
                        offset,
                        grammar,
                        false,
                        &source_paths,
                        &mut edges,
                        &mut bindings,
                        &mut unresolved,
                        &mut dynamic_imports,
                        &mut parse_errors,
                    )? {
                        let tags = vue_component_tags(&source.text);
                        add_component_edges(source, &tags, &bindings[first..], &mut edges);
                    }
                }
            }
            lang => {
                let grammar: Language = match lang {
                    SourceLanguage::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
                    SourceLanguage::TypeScript => {
                        tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
                    }
                    SourceLanguage::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
                    SourceLanguage::CSharp | SourceLanguage::Vue => unreachable!(),
                };
                let is_jsx = matches!(lang, SourceLanguage::JavaScript | SourceLanguage::Tsx);
                collect_js_imports_and_components(
                    source,
                    &source.text,
                    0,
                    grammar,
                    is_jsx,
                    &source_paths,
                    &mut edges,
                    &mut bindings,
                    &mut unresolved,
                    &mut dynamic_imports,
                    &mut parse_errors,
                )?;
            }
        }
    }

    // Resolve only declarations present in this exact snapshot. A simple base name is
    // accepted only if unique; external or ambiguous references remain unresolved.
    let mut by_name: HashMap<&str, Vec<&TypeDecl>> = HashMap::new();
    let mut by_qualified: HashMap<&str, Vec<&TypeDecl>> = HashMap::new();
    for declaration in &types {
        by_name
            .entry(&declaration.name)
            .or_default()
            .push(declaration);
        by_qualified
            .entry(&declaration.qualified)
            .or_default()
            .push(declaration);
    }
    for (src, base, line, child_name) in pending_bases {
        let targets = if base.contains('.') || base.contains("::") {
            let normalized = base.replace("::", ".");
            by_qualified
                .get(normalized.as_str())
                .cloned()
                .unwrap_or_default()
        } else {
            by_name.get(base.as_str()).cloned().unwrap_or_default()
        };
        if targets.len() != 1 {
            unresolved += 1;
            continue;
        }
        let target = targets[0];
        let kind = if target.kind == "interface" && child_name == "interface" {
            "inherits"
        } else if target.kind == "interface" {
            "implements"
        } else if target.kind == "class" && child_name != "interface" {
            "inherits"
        } else {
            unresolved += 1;
            continue;
        };
        edges.insert(Edge {
            src,
            dst: target.path.clone(),
            kind: kind.to_owned(),
            symbol: target.qualified.clone(),
            line,
            evidence: "C# base type".to_owned(),
        });
    }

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
    for source in &sources {
        conn.execute(
            "INSERT INTO files(path, sha256, language) VALUES (?1, ?2, ?3)",
            params![source.path, source.hash, language_name(source.language)],
        )?;
    }
    for declaration in &types {
        let id = format!(
            "type:{}@{}:{}",
            declaration.qualified, declaration.path, declaration.line
        );
        conn.execute(
            "INSERT OR IGNORE INTO symbols(id, name, qualified, kind, path, line) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, declaration.name, declaration.qualified, declaration.kind, declaration.path, declaration.line as i64],
        )?;
    }
    // Imported names identify the destination module for queries (and do not assert
    // that a framework renders anything unless a component-use edge also exists).
    for binding in &bindings {
        let id = format!(
            "import:{}@{}:{}",
            binding.local_name, binding.path, binding.line
        );
        conn.execute(
            "INSERT OR IGNORE INTO symbols(id, name, qualified, kind, path, line) VALUES (?1, ?2, ?2, 'import', ?3, ?4)",
            params![id, binding.local_name, binding.path, binding.line as i64],
        )?;
    }
    let mut ordered_edges = edges.into_iter().collect::<Vec<_>>();
    ordered_edges.sort_by(|a, b| {
        (&a.src, &a.dst, &a.kind, &a.symbol, a.line)
            .cmp(&(&b.src, &b.dst, &b.kind, &b.symbol, b.line))
    });
    for edge in &ordered_edges {
        conn.execute(
            "INSERT OR IGNORE INTO edges(src_path, dst_path, kind, symbol, line, evidence) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![edge.src, edge.dst, edge.kind, edge.symbol, edge.line as i64, edge.evidence],
        )?;
    }
    for (key, value) in [
        ("version", "1".to_owned()),
        ("unresolved", unresolved.to_string()),
        ("stale", stale.to_string()),
        ("skipped", skipped.to_string()),
        ("parse_errors", parse_errors.to_string()),
        ("dynamic_imports", dynamic_imports.to_string()),
        ("indexed_files", sources.len().to_string()),
    ] {
        conn.execute(
            "INSERT INTO metadata(key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
    }
    conn.execute_batch("COMMIT")?;
    drop(conn);
    temporary
        .persist(db)
        .map_err(|e| anyhow!("atomically publish graph database: {}", e.error))?;
    Ok(ordered_edges.len())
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
    let mut roots = BTreeSet::<String>::new();
    {
        let mut stmt = conn.prepare(
            "SELECT path FROM files WHERE path = ?1
             UNION SELECT path FROM symbols WHERE name = ?1 OR qualified = ?1
             UNION SELECT dst_path FROM edges WHERE kind = 'uses_component' AND symbol = ?1
             UNION SELECT dst_path FROM edges WHERE kind = 'imports' AND symbol = ?1",
        )?;
        let rows = stmt.query_map([symbol], |row| row.get::<_, String>(0))?;
        for path in rows {
            roots.insert(path?);
        }
    }
    let unresolved = metadata_usize(&conn, "unresolved")?;
    let stale = metadata_usize(&conn, "stale")?;
    let skipped = metadata_usize(&conn, "skipped")?;
    let parse_errors = metadata_usize(&conn, "parse_errors")?;
    let dynamic = metadata_usize(&conn, "dynamic_imports")?;
    let mut out = String::new();
    out.push_str(&format!("## Mapa local: `{}`\n\n", markdown_escape(symbol)));
    out.push_str(&format!(
        "Dirección: **{}** · profundidad solicitada: **{}** · límite: **{}**\n\n",
        if incoming {
            "consumidores (entrante)"
        } else {
            "dependencias (saliente)"
        },
        depth,
        limit
    ));
    if roots.is_empty() {
        out.push_str("No se encontró un símbolo o archivo indexado con ese nombre.\n\n");
        append_status(&mut out, unresolved, stale, skipped, parse_errors, dynamic);
        out.push_str(
            "> Un índice parcial o una coincidencia ausente no demuestra que no haya relaciones.\n",
        );
        return Ok(out);
    }

    let mut frontier = roots.iter().cloned().collect::<Vec<_>>();
    let mut visited_nodes = roots;
    let mut seen_edges = HashSet::<Edge>::new();
    let mut shown = 0usize;
    let mut truncated = false;
    for level in 1..=depth {
        if frontier.is_empty() || shown >= limit {
            break;
        }
        let mut next = BTreeSet::new();
        let mut level_edges = Vec::new();
        for node in &frontier {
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
        }
        level_edges.sort_by(|a, b| {
            (&a.src, &a.dst, &a.kind, &a.symbol, a.line)
                .cmp(&(&b.src, &b.dst, &b.kind, &b.symbol, b.line))
        });
        if !level_edges.is_empty() {
            out.push_str(&format!("### Salto {level}\n\n"));
        }
        for edge in level_edges {
            if shown == limit {
                truncated = true;
                break;
            }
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
            shown += 1;
        }
        visited_nodes.extend(next.iter().cloned());
        frontier = next.into_iter().collect();
    }
    if shown == 0 {
        out.push_str("No hay aristas resueltas en la dirección consultada.\n\n");
    }
    if truncated || shown >= limit {
        out.push_str("\nContinuación: repite la consulta con un `--limit` mayor (máximo 100) o acota el símbolo; no se han mostrado más aristas.\n");
    }
    out.push('\n');
    append_status(&mut out, unresolved, stale, skipped, parse_errors, dynamic);
    out.push_str("\n> No se infiere invocación, renderizado ni ausencia de consumidores a partir de imports no resueltos o cobertura parcial.\n");
    Ok(out)
}

fn collect_csharp(
    source: &Source,
    root: Node<'_>,
    types: &mut Vec<TypeDecl>,
    bases: &mut Vec<(String, String, usize, String)>,
) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let kind = match node.kind() {
            "class_declaration" => Some("class"),
            "interface_declaration" => Some("interface"),
            "struct_declaration" => Some("struct"),
            "record_declaration" => Some("record"),
            _ => None,
        };
        if let Some(kind) = kind
            && let Some(name_node) = node.child_by_field_name("name")
        {
            let name = node_text(name_node, &source.text);
            let namespace = enclosing_namespace(node, &source.text);
            let qualified = if namespace.is_empty() {
                name.clone()
            } else {
                format!("{namespace}.{name}")
            };
            types.push(TypeDecl {
                name: name.clone(),
                qualified,
                kind: kind.to_owned(),
                path: source.path.clone(),
                line: node.start_position().row + 1,
            });
            let mut i = 0;
            while i < node.child_count() {
                if let Some(child) = node.child(i)
                    && child.kind() == "base_list"
                {
                    let mut j = 0;
                    while j < child.child_count() {
                        if let Some(base) = child.child(j)
                            && matches!(
                                base.kind(),
                                "identifier"
                                    | "generic_name"
                                    | "qualified_name"
                                    | "alias_qualified_name"
                            )
                        {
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
                        j += 1;
                    }
                }
                i += 1;
            }
        }
        let mut i = node.child_count();
        while i > 0 {
            i -= 1;
            if let Some(child) = node.child(i)
                && child.is_named()
            {
                stack.push(child);
            }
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
        if p.kind() == "compilation_unit" {
            let mut cursor = p.walk();
            for item in p.named_children(&mut cursor) {
                if item.kind() == "file_scoped_namespace_declaration"
                    && let Some(name) = item.child_by_field_name("name")
                {
                    parts.push(node_text(name, source));
                }
            }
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

#[allow(clippy::too_many_arguments)]
fn collect_js_imports_and_components(
    source: &Source,
    text: &str,
    line_offset: usize,
    grammar: Language,
    jsx: bool,
    analyzed: &HashSet<String>,
    edges: &mut HashSet<Edge>,
    bindings: &mut Vec<ImportBinding>,
    unresolved: &mut usize,
    dynamic_imports: &mut usize,
    parse_errors: &mut usize,
) -> Result<bool> {
    if text.len() as u64 > MAX_SOURCE_BYTES {
        *parse_errors += 1;
        return Ok(false);
    }
    let mut parser = parser_for(grammar)?;
    let Some(tree) = parser.parse(text, None) else {
        *parse_errors += 1;
        return Ok(false);
    };
    let root = tree.root_node();
    if root.has_error() {
        *parse_errors += 1;
        return Ok(false);
    }
    let mut imports = Vec::<(String, Vec<String>, usize)>::new();
    let mut component_tags = BTreeSet::<(String, usize)>::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "import_statement" => {
                if let Some(src) = node.child_by_field_name("source") {
                    let module = string_contents(node_text(src, text));
                    if !module.is_empty() {
                        let mut names = Vec::new();
                        let mut children = vec![node];
                        while let Some(part) = children.pop() {
                            if part.kind() == "import_clause" {
                                let mut nested = vec![part];
                                while let Some(imported) = nested.pop() {
                                    if imported.kind() == "identifier" {
                                        // The only bare identifier in a clause is the default binding.
                                        names.push(node_text(imported, text));
                                    } else if imported.kind() == "import_specifier" {
                                        if let Some(alias) = imported.child_by_field_name("alias") {
                                            names.push(node_text(alias, text));
                                        } else if let Some(name) =
                                            imported.child_by_field_name("name")
                                        {
                                            names.push(node_text(name, text));
                                        }
                                    }
                                    let mut i = imported.child_count();
                                    while i > 0 {
                                        i -= 1;
                                        if let Some(child) = imported.child(i)
                                            && child.is_named()
                                        {
                                            nested.push(child);
                                        }
                                    }
                                }
                            }
                            let mut i = part.child_count();
                            while i > 0 {
                                i -= 1;
                                if let Some(child) = part.child(i)
                                    && child.is_named()
                                {
                                    children.push(child);
                                }
                            }
                        }
                        names.sort();
                        names.dedup();
                        imports.push((module, names, line_offset + node.start_position().row + 1));
                    }
                }
            }
            "jsx_opening_element" | "jsx_self_closing_element" if jsx => {
                if let Some(name) = node.child_by_field_name("name")
                    && name.kind() == "identifier"
                {
                    component_tags.insert((
                        node_text(name, text),
                        line_offset + node.start_position().row + 1,
                    ));
                }
            }
            "call_expression"
                if node
                    .child_by_field_name("function")
                    .is_some_and(|fun| fun.kind() == "import") =>
            {
                *dynamic_imports += 1;
            }
            _ => {}
        }
        let mut i = node.child_count();
        while i > 0 {
            i -= 1;
            if let Some(child) = node.child(i)
                && child.is_named()
            {
                stack.push(child);
            }
        }
    }

    let mut local_bindings = Vec::new();
    for (module, names, line) in imports {
        if !module.starts_with('.') {
            continue; // package / platform import; no local edge is claimed
        }
        let Some(target) = resolve_module(&source.path, &module, analyzed) else {
            *unresolved += 1;
            continue;
        };
        edges.insert(Edge {
            src: source.path.clone(),
            dst: target.clone(),
            kind: "imports".to_owned(),
            symbol: module.clone(),
            line,
            evidence: "static relative import".to_owned(),
        });
        for name in names {
            if name != "type" && !name.is_empty() {
                let binding = ImportBinding {
                    local_name: name,
                    path: target.clone(),
                    line,
                };
                bindings.push(binding.clone());
                local_bindings.push(binding);
            }
        }
    }
    for (tag, line) in component_tags {
        let matches = local_bindings
            .iter()
            .filter(|binding| binding.local_name == tag)
            .collect::<Vec<_>>();
        if matches.len() == 1 {
            let binding = matches[0];
            edges.insert(Edge {
                src: source.path.clone(),
                dst: binding.path.clone(),
                kind: "uses_component".to_owned(),
                symbol: tag.clone(),
                line,
                evidence: if source.language == SourceLanguage::Vue {
                    "Vue template tag"
                } else {
                    "JSX element"
                }
                .to_owned(),
            });
        } else if matches.len() > 1 {
            *unresolved += 1;
        }
    }
    Ok(true)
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

fn resolve_module(source: &str, module: &str, analyzed: &HashSet<String>) -> Option<String> {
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

fn read_reported_file(root: &Path, path_text: &str) -> Result<Option<Vec<u8>>> {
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
    let mut cursor = 0usize;
    while let Some(relative) = lower[cursor..].find("<template") {
        let start = cursor + relative;
        let Some(open_end_rel) = lower[start..].find('>') else {
            break;
        };
        let body = start + open_end_rel + 1;
        let Some(close_rel) = lower[body..].find("</template") else {
            break;
        };
        let end = body + close_rel;
        let mut i = body;
        while i < end {
            let Some(relative_tag) = source[i..end].find('<') else {
                break;
            };
            i += relative_tag + 1;
            if i >= end || matches!(source.as_bytes()[i], b'/' | b'!' | b'?') {
                i += 1;
                continue;
            }
            let begin = i;
            while i < end
                && (source.as_bytes()[i].is_ascii_alphanumeric()
                    || source.as_bytes()[i] == b'_'
                    || source.as_bytes()[i] == b'-')
            {
                i += 1;
            }
            if i == begin {
                continue;
            }
            let name = &source[begin..i];
            if name.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
                && (i == end
                    || source.as_bytes()[i].is_ascii_whitespace()
                    || matches!(source.as_bytes()[i], b'/' | b'>'))
            {
                let line = source[..begin].bytes().filter(|b| *b == b'\n').count() + 1;
                tags.push((name.to_owned(), line));
            }
        }
        cursor = end + "</template".len();
    }
    tags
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
            c if c.is_control() => "�".to_owned(),
            c => c.to_string(),
        })
        .collect()
}

fn hex_digest(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut result = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(result, "{byte:02x}");
    }
    result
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
