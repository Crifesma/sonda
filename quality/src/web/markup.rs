use super::{Finding, extension};
use regex::Regex;
use std::sync::LazyLock;

// Skip comments and raw-text regions. Treat quoted values as a unit.
static TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?is)<!--.*?(?:-->|$)|<(script|style|textarea|title)\b[^>]*>.*?(?:</(?:script|style|textarea|title)\s*>|$)|<([a-z][\w:-]*)(\s(?:[^"'>]|"[^"]*"|'[^']*')*)?>"#
).unwrap()
});
static ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\s+([^\s=/>]+)(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+))?"#).unwrap()
});
static STYLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?is)/\*.*?(?:\*/|$)|//[^\n]*|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|(?:^|[;{])\s*(?:color|background-color|border-color)\s*:\s*#([a-f0-9]+)"#
).unwrap()
});

pub(super) fn scan(path: &str, source: &str, out: &mut Vec<Finding>) {
    let html = matches!(extension(path).as_str(), "html" | "htm");
    let pattern = if html { &*TAG } else { &*STYLE };
    let mut offset = 0;
    let mut line = 1;
    for m in pattern.captures_iter(source) {
        let Some(location) = m.get(if html { 2 } else { 1 }) else {
            continue;
        };
        let pos = location.start();
        line += memchr::memchr_iter(b'\n', &source.as_bytes()[offset..pos]).count();
        offset = pos;
        if html {
            image(
                path,
                line,
                location.as_str(),
                m.get(3).map_or("", |v| v.as_str()),
                out,
            );
        } else if !matches!(location.len(), 3 | 4 | 6 | 8)
            && source[location.end()..]
                .trim_start()
                .starts_with([';', '}'])
        {
            out.push(Finding::new(
                path,
                "web/invalid-hex-color",
                line,
                "Usa un color hexadecimal de 3, 4, 6 u 8 dígitos.",
            ));
        }
    }
}

fn image(path: &str, line: usize, tag: &str, attributes: &str, out: &mut Vec<Finding>) {
    if tag.eq_ignore_ascii_case("img")
        && !ATTRIBUTE
            .captures_iter(attributes)
            .any(|c| c[1].eq_ignore_ascii_case("alt"))
    {
        out.push(Finding::new(
            path,
            "web/img-alt",
            line,
            "Añade texto alternativo o alt vacío si la imagen es decorativa.",
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn markup_and_style_controls() {
        let mut hits = Vec::new();
        scan(
            "x.html",
            "<!-- <img> --><script>let x='<img>';</script>\n<img title=' alt=x >' data-alt='x'><IMG ALT=''>",
            &mut hits,
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 2);
        for ext in ["css", "scss"] {
            scan(
                ext,
                "/* a{color:#ab;} */\na{color:#fff;background-color:#12345;} b{color:#fff} c{content:'{color:#1;}'}",
                &mut hits,
            );
        }
        assert_eq!(hits.len(), 3);
    }
}
