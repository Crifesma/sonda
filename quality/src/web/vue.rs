use super::Finding;
use regex::Regex;
use std::sync::LazyLock;
use tree_sitter::{Node, Parser};

static TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)<!--.*?(?:-->|$)|<([a-zA-Z][\w.:-]*)(\s(?:[^"'>]|"[^"]*"|'[^']*')*)?/?>"#)
        .unwrap()
});
static ATTR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\s+([^\s=/>]+)(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+))?"#).unwrap()
});
static DEEP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)/\*.*?(?:\*/|$)|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|(>>>|/deep/|::v-deep\b)"#)
        .unwrap()
});

pub(super) fn scan(path: &str, source: &str, out: &mut Vec<Finding>) {
    let mut cursor = 0;
    let mut line = 1;
    while let Some(tag) = TAG.captures_at(source, cursor) {
        let span = tag.get(0).unwrap();
        line += lines(&source[cursor..span.start()]);
        let start = line;
        cursor = span.end();
        line += lines(span.as_str());
        let Some(name) = tag.get(1) else { continue };
        let attrs = tag.get(2).map_or("", |m| m.as_str());
        let names = ATTR
            .captures_iter(attrs)
            .map(|m| m.get(1).unwrap().as_str())
            .collect::<Vec<_>>();
        let kind = name.as_str();
        if !matches!(kind, "script" | "style") {
            template(path, start, &names, out);
            continue;
        }
        if span.as_str().ends_with("/>") {
            continue;
        }
        let end_tag = format!("</{kind}>");
        let Some(len) = source[cursor..].find(&end_tag) else {
            break;
        };
        let body = &source[cursor..cursor + len];
        match kind {
            "script" => script(path, line, body, names.contains(&"setup"), out),
            "style" if names.contains(&"scoped") => style(path, line, body, out),
            _ => (),
        }
        line += lines(body);
        cursor += len + end_tag.len();
    }
}

fn lines(s: &str) -> usize {
    memchr::memchr_iter(b'\n', s.as_bytes()).count()
}

fn template(path: &str, line: usize, attrs: &[&str], out: &mut Vec<Finding>) {
    if attrs.contains(&"v-html") {
        out.push(Finding::new(
            path,
            "vue/template-v-html",
            line,
            "Verifica que el contenido insertado con v-html esté sanitizado.",
        ));
    }
    if attrs.contains(&"v-for")
        && !attrs
            .iter()
            .any(|a| matches!(*a, "key" | ":key" | "v-bind:key"))
    {
        out.push(Finding::new(
            path,
            "vue/template-v-for-key",
            line,
            "Declara una clave estable en el elemento con v-for.",
        ));
    }
}

fn style(path: &str, mut line: usize, body: &str, out: &mut Vec<Finding>) {
    let mut offset = 0;
    for hit in DEEP.captures_iter(body).filter_map(|m| m.get(1)) {
        line += lines(&body[offset..hit.start()]);
        offset = hit.start();
        out.push(Finding::new(
            path,
            "vue/style-legacy-deep-selector",
            line,
            "Sustituye el combinador profundo heredado por :deep().",
        ));
    }
}

fn script(path: &str, line: usize, body: &str, setup: bool, out: &mut Vec<Finding>) {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
        .is_err()
    {
        return;
    }
    let Some(tree) = parser.parse(body, None) else {
        return;
    };
    if tree.root_node().has_error() {
        return;
    }
    let mut seen = std::collections::HashSet::new();
    let mut nodes = vec![tree.root_node()];
    while let Some(node) = nodes.pop() {
        let at = line + node.start_position().row;
        if setup && macro_name(node, body).is_some_and(|name| !seen.insert(name)) {
            out.push(Finding::new(
                path,
                "vue/composition-duplicate-macro",
                at,
                "Declara cada macro defineProps o defineEmits una sola vez.",
            ));
        } else if !setup && data_object(node, body) {
            out.push(Finding::new(
                path,
                "vue/options-data-function",
                at,
                "En Options API usa una función data para aislar el estado de cada instancia.",
            ));
        }
        if !matches!(
            node.kind(),
            "function_declaration" | "arrow_function" | "function_expression" | "method_definition"
        ) {
            nodes.extend(
                (0..node.named_child_count())
                    .rev()
                    .filter_map(|i| node.named_child(i)),
            );
        }
    }
}

fn macro_name<'a>(node: Node<'_>, body: &'a str) -> Option<&'a str> {
    if node.kind() != "call_expression" {
        return None;
    }
    let name = &body[node.child_by_field_name("function")?.byte_range()];
    matches!(name, "defineProps" | "defineEmits").then_some(name)
}

fn data_object(node: Node<'_>, body: &str) -> bool {
    if node.kind() != "pair"
        || !node
            .child_by_field_name("key")
            .is_some_and(|n| &body[n.byte_range()] == "data")
        || !node
            .child_by_field_name("value")
            .is_some_and(|n| n.kind() == "object")
    {
        return false;
    }
    let Some(parent) = node.parent().and_then(|n| n.parent()) else {
        return false;
    };
    if parent.kind() == "export_statement" {
        return true;
    }
    parent.kind() == "arguments"
        && parent
            .parent()
            .and_then(|n| n.child_by_field_name("function"))
            .is_some_and(|n| &body[n.byte_range()] == "defineComponent")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(source: &str) -> Vec<Finding> {
        let mut findings = Vec::new();
        scan("Panel.vue", source, &mut findings);
        findings
    }

    #[test]
    fn detects_composition_and_options_errors_but_accepts_valid_forms() {
        let bad = rules(
            "<script setup lang=\"ts\">\nconst a=defineProps<A>();\nconst b=defineProps<B>();\n</script><script>export default { data: { count: 0 } }</script>",
        );
        assert!(
            bad.iter()
                .any(|f| f.rule == "vue/composition-duplicate-macro" && f.line == 3)
        );
        assert!(bad.iter().any(|f| f.rule == "vue/options-data-function"));
        assert!(rules("<script setup>const p=defineProps(); const e=defineEmits()</script><script>export default { data() { return {} } }</script>").is_empty());
    }

    #[test]
    fn distinguish_deep_identifier() {
        assert!(rules("<style scoped>.a::v-deeper {}</style>").is_empty());
        assert_eq!(rules("<style scoped>.a::v-deep .b {}</style>").len(), 1);
    }

    #[test]
    fn template_checks_ignore_comments_and_attribute_values() {
        let found = rules(
            "<template>\n<!-- <p v-html=\"x\" v-for=\"x in xs\"> -->\n<div title=\"v-html\" v-for=\"item in items\" />\n<p v-html=\"safe\"/>\n<li v-for=\"item in items\" :key=\"item.id\"/>\n</template>",
        );
        assert_eq!(
            found
                .iter()
                .filter(|f| f.rule == "vue/template-v-html")
                .count(),
            1
        );
        assert_eq!(
            found
                .iter()
                .filter(|f| f.rule == "vue/template-v-for-key")
                .count(),
            1
        );
        assert_eq!(
            found
                .iter()
                .find(|f| f.rule == "vue/template-v-html")
                .unwrap()
                .line,
            4
        );
    }

    #[test]
    fn style_check_is_scoped_and_ignores_comments_and_strings() {
        let found = rules(
            "<style scoped>\n/* .x >>> .y { } */\n.x :deep(.y) { content: \"/deep/\"; }\n.a /deep/ .b { color: red; }\n</style><style>.x >>> .z {}</style>",
        );
        assert_eq!(
            found
                .iter()
                .filter(|f| f.rule == "vue/style-legacy-deep-selector")
                .count(),
            1
        );
        assert_eq!(found[0].line, 4);
    }
}
