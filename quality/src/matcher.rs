//! Exact, case-sensitive matches on already parsed JavaScript and TypeScript.
use crate::syntax::{Operator, Pattern};
use tree_sitter::Node;

fn text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    &source[node.byte_range()]
}

fn literal(node: Node<'_>, source: &str, target: &str) -> bool {
    if !matches!(node.kind(), "string" | "template_string") {
        return false;
    }
    let raw = text(node, source);
    if raw.len() != target.len() + 2 || raw.get(1..raw.len() - 1) != Some(target) {
        return false;
    }
    let mut cursor = node.walk();
    !node
        .named_children(&mut cursor)
        .any(|n| n.kind() == "template_substitution")
}

fn callee(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() != "call_expression" {
        return None;
    }
    node.child_by_field_name("function")
}

fn bare_call(node: Node<'_>, source: &str, target: &str) -> bool {
    callee(node).is_some_and(|name| name.kind() == "identifier" && text(name, source) == target)
}

fn method_call(node: Node<'_>, source: &str, target: &str) -> bool {
    callee(node)
        .filter(|name| name.kind() == "member_expression")
        .and_then(|name| name.child_by_field_name("property"))
        .is_some_and(|property| text(property, source) == target)
}

fn attribute(node: Node<'_>, source: &str, target: &str) -> bool {
    if !matches!(node.kind(), "jsx_attribute" | "decorator") {
        return false;
    }
    let mut cursor = node.walk();
    let Some(name) = node
        .named_children(&mut cursor)
        .find(|item| !item.is_extra())
    else {
        return false;
    };
    text(callee(name).unwrap_or(name), source) == target
}

fn configuration(node: Node<'_>, source: &str, key: &str, value: Option<&str>) -> bool {
    node.kind() == "pair"
        && node
            .child_by_field_name("key")
            .is_some_and(|name| text(name, source) == key || literal(name, source, key))
        && node
            .child_by_field_name("value")
            .is_some_and(|v| Some(text(v, source)) == value)
}

fn direct_flow(node: Node<'_>, source: &str, sink: &str, origin: Option<&str>) -> bool {
    if !bare_call(node, source, sink) {
        return false;
    }
    let (Some(args), Some(origin)) = (node.child_by_field_name("arguments"), origin) else {
        return false;
    };
    let mut cursor = args.walk();
    args.named_children(&mut cursor)
        .any(|arg| bare_call(arg, source, origin))
}

pub fn matches(node: Node<'_>, source: &str, rule: &Pattern) -> bool {
    let target = rule.target.as_str();
    let qualifier = rule.qualifier.as_deref();
    match rule.operator {
        Operator::StringLiteral => literal(node, source, target),
        Operator::FunctionCall => bare_call(node, source, target),
        Operator::MethodCall => method_call(node, source, target),
        Operator::Import => {
            node.kind() == "import_statement"
                && node
                    .child_by_field_name("source")
                    .is_some_and(|n| literal(n, source, target))
        }
        Operator::Attribute => attribute(node, source, target),
        Operator::Configuration => configuration(node, source, target, qualifier),
        Operator::AstPattern => {
            !node.is_extra() && Some(node.kind()) == qualifier && text(node, source) == target
        }
        Operator::DataFlow => direct_flow(node, source, target, qualifier),
    }
}
