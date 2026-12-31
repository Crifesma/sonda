//! Supplemental checks. Never change native counts or infer a passing gate.
mod markup;
use crate::{graph, markdown};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{fmt::Write, path::Path};

#[derive(Serialize, Debug, Eq, PartialEq, Ord, PartialOrd)]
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

impl Review {
    fn inspect(&mut self, root: &Path, path: &str, expected: Option<&str>) -> Result<()> {
        ensure!(
            self.files.len() + self.skipped < 50_000,
            "Se excedió el inventario web"
        );
        let Some(bytes) = graph::read_reported_file(root, path)? else {
            self.skipped += 1;
            return Ok(());
        };
        ensure!(
            expected.is_none_or(|hash| graph::hex_digest(&bytes) == hash),
            "Archivo web modificado"
        );
        let Ok(text) = std::str::from_utf8(&bytes) else {
            self.skipped += 1;
            return Ok(());
        };
        markup::scan(path, text, &mut self.findings);
        self.files.push(path.into());
        Ok(())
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
                self.inspect(root, &path, None)?;
            }
        }
        Ok(())
    }
}

pub(super) fn publish(
    root: &Path,
    packs: &[String],
    report: &mut Value,
    md: &mut String,
) -> Result<()> {
    if !packs.iter().any(|p| p == "web") {
        return Ok(());
    }
    let mut review = Review::default();
    review.markup(root)?;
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
