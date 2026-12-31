//! Review candidates, not evidence that a network request occurred.
use anyhow::{Context, Result};
use regex::Regex;
use std::{net::IpAddr, path::Path, sync::LazyLock};
use tree_sitter::{Language, Parser};

static PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i-u)['"`](?:http|ftp)://"#).expect("valid literal prefix"));

pub(crate) fn grammar(path: &str) -> Option<Language> {
    match Path::new(path)
        .extension()?
        .to_str()?
        .to_ascii_lowercase()
        .as_str()
    {
        "js" | "jsx" | "cjs" | "mjs" => Some(tree_sitter_javascript::LANGUAGE.into()),
        "ts" | "cts" | "mts" => Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
        "tsx" => Some(tree_sitter_typescript::LANGUAGE_TSX.into()),
        _ => None,
    }
}

pub(crate) fn loopback(authority: &str) -> bool {
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let host = if let Some(ip) = host_port.strip_prefix('[') {
        ip.split(']').next().unwrap_or_default()
    } else {
        host_port.split(':').next().unwrap_or_default()
    };
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Return the first byte of each protocol (one-based row and byte column).
/// Only parse files with a candidate; never include URL contents in findings.
pub fn detect(path: &str, source: &str) -> Result<Vec<(usize, usize, &'static str)>> {
    let Some(language) = grammar(path) else {
        return Ok(Vec::new());
    };
    let mut candidates = PREFIX.find_iter(source).peekable();
    if candidates.peek().is_none() {
        return Ok(Vec::new());
    }
    let mut parser = Parser::new();
    parser.set_language(&language)?;
    let tree = parser
        .parse(source, None)
        .context("No se pudo analizar el código web")?;
    let mut hits = Vec::new();
    for prefix in candidates {
        let Some(node) = tree
            .root_node()
            .named_descendant_for_byte_range(prefix.start(), prefix.end())
        else {
            continue;
        };
        if node.start_byte() != prefix.start()
            || !matches!(node.kind(), "string" | "template_string")
        {
            continue;
        }
        let authority = source[prefix.end()..node.end_byte()]
            .split(['/', '?', '#', '"', '\'', '`'])
            .next()
            .unwrap_or_default();
        if authority.is_empty() || loopback(authority) {
            continue;
        }
        let point = node.start_position();
        let protocol = if prefix.as_str()[1..].eq_ignore_ascii_case("http://") {
            "http"
        } else {
            "ftp"
        };
        hits.push((point.row + 1, point.column + 2, protocol));
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::detect;

    #[test]
    fn preserves_distinct_locations_and_normalizes_scheme() {
        let source = "// 'http://ignored'\n['HtTp://x', 'FTP://y']";
        for path in ["src/a.ts", "a.js", "a.tsx", "a.jsx"] {
            assert_eq!(
                detect(path, source).unwrap(),
                [(2, 3, "http"), (2, 15, "ftp")]
            );
        }
    }

    #[test]
    fn ignores_loopback_comments_and_secure_transport() {
        let source = r#"/* 'ftp://outside' */
            const urls = ["http://LOCALHOST:9000", 'http://127.0.0.2', 'http://[::1]:80',
                `http://localhost:${port}`, 'https://outside', "message 'http://outside'"];"#;
        assert!(detect("a.ts", source).unwrap().is_empty());
    }

    #[test]
    fn distinguishes_remote_hosts_and_embedded_credentials() {
        let source = "const a = ['http://localhost.example', 'http://localhost@outside', `ftp://host/${path}`];";
        assert_eq!(detect("a.mjs", source).unwrap().len(), 3);
        assert!(detect("a.css", source).unwrap().is_empty());
    }
}
