//! Declarative dispatch uses scheme lookups, never dynamic regexes or scripts.
use crate::{
    protocol,
    rules::{self, Entry, Table},
    syntax::{self, Pattern},
};
use anyhow::{Context, Result};
use memchr::memmem;
use std::{path::Path, sync::LazyLock};
use tree_sitter::Parser;

static SEPARATOR: LazyLock<memmem::Finder<'static>> = LazyLock::new(|| memmem::Finder::new(b"://"));

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Mode {
    Native,
    Declarative,
}

pub enum Engine {
    Native,
    Declarative(Table),
}

#[derive(Debug, PartialEq)]
pub struct Hit<'a> {
    pub line: usize,
    pub column: usize,
    pub scheme: &'a str,
    pub rule: &'a str,
    pub pattern: Option<&'a Pattern>,
}

impl Engine {
    pub fn load(mode: Mode, home: &Path) -> Result<Self> {
        Ok(match mode {
            Mode::Native => Self::Native,
            Mode::Declarative => Self::Declarative(rules::load(home)?),
        })
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Declarative(_) => "declarative",
        }
    }

    pub fn policies(&self) -> Vec<String> {
        let Self::Declarative(entries) = self else {
            return vec![];
        };
        entries
            .protocols
            .iter()
            .filter(|e| e.id != rules::BASE)
            .map(|e| format!("{}:{}:{}", e.id, e.scheme, e.exclude_loopback))
            .chain(entries.patterns.iter().map(Pattern::fingerprint))
            .collect()
    }

    pub fn detect<'a>(&'a self, path: &str, source: &str) -> Result<Vec<Hit<'a>>> {
        match self {
            Self::Native => Ok(protocol::detect(path, source)?
                .into_iter()
                .map(|(line, column, scheme)| Hit {
                    line,
                    column,
                    scheme,
                    rule: rules::BASE,
                    pattern: None,
                })
                .collect()),
            Self::Declarative(entries) => detect(entries, path, source),
        }
    }
}

fn candidate<'a>(entries: &'a [Entry], bytes: &[u8], end: usize) -> Option<(usize, &'a Entry)> {
    let prefix = &bytes[end.saturating_sub(33)..end];
    let offset = prefix
        .iter()
        .rposition(|b| matches!(b, b'\'' | b'"' | b'`'))?;
    let raw = &prefix[offset + 1..];
    let mut key = [0u8; 32];
    let scheme = &mut key[..raw.len()];
    scheme.copy_from_slice(raw);
    scheme.make_ascii_lowercase();
    let index = entries
        .binary_search_by(|e| e.scheme.as_bytes().cmp(scheme))
        .ok()?;
    Some((end - raw.len() - 1, &entries[index]))
}

fn detect<'a>(table: &'a Table, path: &str, source: &str) -> Result<Vec<Hit<'a>>> {
    let bytes = source.as_bytes();
    let mut candidates = SEPARATOR
        .find_iter(bytes)
        .filter_map(|end| candidate(&table.protocols, bytes, end))
        .peekable();
    let active = syntax::select(&table.patterns, source);
    if active.is_empty() && candidates.peek().is_none() {
        return Ok(Vec::new());
    }
    let language = protocol::grammar(path).context("Lenguaje web desconocido")?;
    let mut parser = Parser::new();
    parser.set_language(&language)?;
    let tree = parser
        .parse(source, None)
        .context("No se pudo analizar el código web")?;
    let mut hits = Vec::new();
    for (start, entry) in candidates {
        let end = start + 1 + entry.scheme.len() + 3;
        let Some(node) = tree.root_node().named_descendant_for_byte_range(start, end) else {
            continue;
        };
        if node.start_byte() != start || !matches!(node.kind(), "string" | "template_string") {
            continue;
        }
        let authority = source[end..node.end_byte()]
            .split(['/', '?', '#', '"', '\'', '`'])
            .next()
            .unwrap_or_default();
        if authority.is_empty() || (entry.exclude_loopback && protocol::loopback(authority)) {
            continue;
        }
        let point = node.start_position();
        hits.push(Hit {
            line: point.row + 1,
            column: point.column + 2,
            scheme: &entry.scheme,
            rule: &entry.id,
            pattern: None,
        });
    }
    if !active.is_empty() {
        syntax::collect(tree.root_node(), source, &active, &mut hits);
        hits.sort_by_key(|h| (h.line, h.column, h.rule));
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rules::Action;

    fn engine(extra: &str) -> Result<Engine> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("sample.yaml");
        std::fs::write(
            &file,
            format!("{}{extra}", include_str!("../rules/web.yaml")),
        )?;
        rules::run(dir.path(), Action::Install { file: file.clone() })?;
        std::fs::remove_file(file)?;
        Engine::load(Mode::Declarative, dir.path())
    }

    #[test]
    fn differential_web_cases() -> Result<()> {
        let compiled = engine("")?;
        let native = Engine::load(Mode::Native, Path::new("."))?;
        let source = r#"// 'http://skip'
          const text = ["https://x","http://localhost:9000","http://[::1]","http://127.0.0.4",
          "FTP://a", 'hTtP://b:80', "http://localhost@remote", "http://", 'ftp://host', `http://${host}/`];
          const note = "before 'ftp://not-an-endpoint'";
          /* "http://comment" */"#;
        for path in ["a.ts", "a.TSX", "a.js", "a.jsx", "a.mjs", "a.cts"] {
            let expected = native.detect(path, source)?;
            assert_eq!(expected.len(), 5);
            assert_eq!(compiled.detect(path, source)?, expected);
        }
        assert!(compiled.detect("b.ts", "let a=1;")?.is_empty());
        assert_eq!(compiled.label(), "declarative");
        assert_eq!(native.label(), "native");
        assert!(native.policies().is_empty());
        Ok(())
    }

    #[test]
    fn adding_a_scheme_requires_no_rebuild() -> Result<()> {
        let compiled = engine(
            "  - id: custom/test\n    operator: web_url_literal\n    schemes: [telnet]\n    exclude_loopback: false\n",
        )?;
        let s = "const url='telnet://localhost';";
        assert!(Engine::Native.detect("a.js", s)?.is_empty());
        assert_eq!(compiled.detect("a.js", s)?[0].rule, "custom/test");
        assert_eq!(compiled.policies(), ["custom/test:telnet:false"]);
        Ok(())
    }
}
