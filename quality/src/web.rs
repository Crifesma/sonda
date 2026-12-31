//! Supplemental checks. Never change native counts or infer a passing gate.
mod assertions;
mod cache;
mod flow;
mod markup;
mod react;
mod symbols;
mod typescript;
mod vue;
use crate::{graph, markdown};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{fmt::Write, path::Path};

#[derive(Clone, Serialize, serde::Deserialize, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Finding {
    path: String,
    line: usize,
    rule: String,
    message: String,
}

impl Finding {
    fn new(path: &str, rule: &str, line: usize, message: &str) -> Self {
        Self {
            path: path.into(),
            line,
            rule: rule.into(),
            message: message.into(),
        }
    }
}

#[derive(Default, Serialize)]
struct Review {
    files: Vec<String>,
    findings: Vec<Finding>,
    skipped: usize,
    reused: usize,
    #[serde(skip)]
    cache: Option<cache::Cache>,
    #[serde(skip)]
    react: bool,
    #[serde(skip)]
    facts: std::collections::HashMap<String, symbols::Facts>,
    #[serde(skip)]
    parsed: std::collections::HashMap<String, (String, std::ops::Range<usize>)>,
}

fn include(entry: &ignore::DirEntry) -> bool {
    !entry.file_type().is_some_and(|t| t.is_dir())
        || entry.depth() == 0
        || !matches!(
            entry.file_name().to_str(),
            Some(
                "node_modules"
                    | "dist"
                    | "build"
                    | "coverage"
                    | "bin"
                    | "obj"
                    | "target"
                    | "vendor"
            )
        )
}

fn extension(path: &str) -> String {
    path.rsplit_once('.')
        .map_or(String::new(), |(_, ext)| ext.to_ascii_lowercase())
}

type Check = fn(&str, &str, &mut Vec<Finding>) -> symbols::Facts;

impl Review {
    fn resolve_types(&mut self, root: &Path, report: &Value) -> Result<()> {
        if !self.facts.is_empty() {
            if loose_root(root) {
                for (path, facts) in &mut self.facts {
                    if !facts.pending.is_empty() && no_nested_config(root, path) {
                        facts.apply_loose(path, &mut self.findings);
                    }
                }
            }
            let inventory: Vec<_> = report["files"]
                .as_array()
                .context("Inventario web ausente")?
                .iter()
                .filter_map(|file| file["path"].as_str().map(String::from))
                .collect();
            symbols::resolve(&self.facts, &inventory, &mut self.findings);
        }
        Ok(())
    }

    fn native(
        &mut self,
        root: &Path,
        report: &Value,
        extensions: &[&str],
        check: Check,
    ) -> Result<()> {
        for file in report["files"]
            .as_array()
            .context("Inventario web ausente")?
        {
            let path = file["path"].as_str().context("Falta ruta web")?;
            if extensions.contains(&extension(path).as_str()) {
                let hash = file["sha256"].as_str().context("Falta huella web")?;
                self.inspect(root, path, Some(hash), check)?;
            }
        }
        Ok(())
    }

    fn inspect(
        &mut self,
        root: &Path,
        path: &str,
        expected: Option<&str>,
        check: Check,
    ) -> Result<()> {
        ensure!(
            self.files.len() + self.skipped < 50_000,
            "Se excedió el inventario web"
        );
        let Some(bytes) = graph::read_reported_file(root, path)? else {
            self.skipped += 1;
            return Ok(());
        };
        let hash = graph::hex_digest(&bytes);
        ensure!(
            expected.is_none_or(|expected| hash == expected),
            "Archivo web modificado"
        );
        let Ok(text) = std::str::from_utf8(&bytes) else {
            self.skipped += 1;
            return Ok(());
        };
        self.analyze(path, text, &hash, check);
        self.files.push(path.into());
        Ok(())
    }

    fn analyze(&mut self, path: &str, text: &str, hash: &str, check: Check) {
        let key = self.cache.as_ref().map(|c| c.key(path, hash, self.react));
        let facts = if let Some((previous, facts)) = self
            .cache
            .as_ref()
            .zip(key.as_ref())
            .and_then(|(c, k)| c.get(k))
        {
            self.reused += 1;
            self.findings.extend(previous);
            facts
        } else {
            let start = self.findings.len();
            let facts = self.parse_once(path, text, hash, check);
            if let Some((c, key)) = self.cache.as_ref().zip(key) {
                let _ = c.put(&key, &self.findings[start..], &facts);
            }
            facts
        };
        if facts != symbols::Facts::default() {
            self.facts.insert(path.into(), facts);
        }
    }

    // Within a review the pack selection is fixed. TS/JS checks depend on
    // language and bytes only. Rebind findings now and resolve imports later
    // against each path's own directory. Disk cache hits remain path-specific.
    fn parse_once(&mut self, path: &str, text: &str, hash: &str, check: Check) -> symbols::Facts {
        let ext = extension(path);
        if !matches!(
            ext.as_str(),
            "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs"
        ) || Path::new(path).extension().is_none()
        {
            return check(path, text, &mut self.findings);
        }
        let key = format!("{ext}:{hash}");
        if let Some((original, range)) = self.parsed.get(&key) {
            let start = self.findings.len();
            self.findings.extend_from_within(range.clone());
            for item in &mut self.findings[start..] {
                item.path = path.into();
            }
            return self.facts.get(original).cloned().unwrap_or_default();
        }
        let start = self.findings.len();
        let facts = check(path, text, &mut self.findings);
        if self.parsed.len() < 4096 {
            self.parsed
                .insert(key, (path.into(), start..self.findings.len()));
        }
        facts
    }

    fn markup(&mut self, root: &Path) -> Result<()> {
        let walk = ignore::WalkBuilder::new(root)
            .require_git(false)
            .follow_links(false)
            .filter_entry(include)
            .build();
        for entry in walk {
            let Ok(entry) = entry else {
                self.skipped += 1;
                continue;
            };
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            let path = entry
                .path()
                .strip_prefix(root)?
                .to_str()
                .context("Ruta web no válida")?
                .replace('\\', "/");
            if matches!(extension(&path).as_str(), "html" | "htm" | "css" | "scss") {
                self.inspect(root, &path, None, |p, s, o| {
                    markup::scan(p, s, o);
                    Default::default()
                })?;
            }
        }
        Ok(())
    }
}

// Only a simple root configuration can establish this assumption. Never
// infer compiler defaults from a source export or follow inherited configs.
fn loose_root(root: &Path) -> bool {
    let Some(config) = graph::read_reported_file(root, "tsconfig.json")
        .ok()
        .flatten()
    else {
        return false;
    };
    let Ok(Value::Object(object)) = serde_json::from_slice(&config) else {
        return false;
    };
    object.len() == 1
        && object
            .get("compilerOptions")
            .is_some_and(|options| options["strictNullChecks"] == false)
}

fn no_nested_config(root: &Path, path: &str) -> bool {
    Path::new(path).ancestors().skip(1).take_while(|a|!a.as_os_str().is_empty())
        .all(|dir|matches!(root.join(dir).join("tsconfig.json").symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound))
}

pub(super) fn publish(
    home: &Path,
    root: &Path,
    packs: &[String],
    report: &mut Value,
    md: &mut String,
) -> Result<()> {
    if !packs.iter().any(|p| p == "web") {
        return Ok(());
    }
    let mut review = Review {
        react: packs.iter().any(|p| p == "react"),
        cache: cache::Cache::open(home, root).ok(),
        ..Review::default()
    };
    review.markup(root)?;
    if review.react {
        review.native(
            root,
            report,
            &["js", "jsx", "tsx", "ts", "mjs", "cjs", "mts", "cts"],
            react::scan,
        )?;
    } else {
        review.native(
            root,
            report,
            &["ts", "tsx", "mts", "cts"],
            react::types_only,
        )?;
    }
    if packs.iter().any(|p| p == "vue") {
        review.native(root, report, &["vue"], |p, s, o| {
            vue::scan(p, s, o);
            Default::default()
        })?;
    }
    if let Some(cache) = review.cache.take() {
        let _ = cache.finish();
    }
    review.resolve_types(root, report)?;
    review.files.sort();
    review.findings.sort();
    writeln!(
        md,
        "\n## Revisión web complementaria (parcial)\n\nArchivos: {} · observaciones: {} · omitidos: {}. No modifica el gate nativo.",
        review.files.len(),
        review.findings.len(),
        review.skipped
    )?;
    for f in &review.findings {
        let path = markdown::escape_markdown(&markdown::redact(&f.path));
        writeln!(md, "- {}:{} · {} · {}", path, f.line, f.rule, f.message)?;
    }
    report["quality"]["web"] = json!(review);
    Ok(())
}

#[test]
fn repeated_source_rebinds_paths_and_relative_imports() {
    let mut review = Review::default();
    let source = "import { fee } from './price'; const n=fee as number; const v:string=1;";
    for path in ["a/view.ts", "b/view.ts"] {
        review.analyze(path, source, "same", react::types_only);
    }
    assert_eq!(review.parsed.len(), 1);
    assert_eq!(
        review
            .findings
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        ["a/view.ts", "b/view.ts"]
    );
    review.analyze(
        "b/price.ts",
        "export const fee:number=2;",
        "other",
        react::types_only,
    );
    let mut out = vec![];
    symbols::resolve(&review.facts, &["b/price.ts".to_string()], &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].path, "b/view.ts");
}
