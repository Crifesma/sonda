use super::{Finding, react::node_text};
use tree_sitter::Node;

pub(super) fn check(
    path: &str,
    source: &str,
    nodes: &[Node<'_>],
    out: &mut Vec<Finding>,
    pending: &mut Vec<usize>,
    functions: &super::returns::Functions<'_>,
) {
    let interfaces = super::members::Interfaces::collect(nodes, source);
    let shadowed =
        source.contains("undefined") && nodes.iter().any(|n| binds_undefined(*n, source));
    for &node in nodes {
        match node.kind() {
            "if_statement" => super::overwrites::check(path, source, node, out),
            "intersection_type" => check_intersection(path, source, node, out),
            "variable_declarator" => check_declaration(path, source, node, out),
            "as_expression" | "non_null_expression" => {
                if functions.redundant(node, source) || super::bindings::redundant(node, source) {
                    out.push(Finding::new(
                        path,
                        super::assertions::RULE,
                        node.end_position().row + 1,
                        "El tipo de la expresión local ya está demostrado.",
                    ));
                } else if interfaces.redundant(node, source) {
                    out.push(Finding::new(
                        path,
                        super::assertions::RULE,
                        node.end_position().row + 1,
                        "La propiedad obligatoria ya tiene el tipo indicado por la interfaz.",
                    ));
                } else if super::flow::redundant(node, source, shadowed) {
                    out.push(Finding::new(
                        path,
                        super::assertions::RULE,
                        node.end_position().row + 1,
                        "La condición ya descarta el valor nulo de esta aserción.",
                    ));
                } else {
                    check_remaining(path, source, node, out, pending);
                }
            }
            _ => (),
        }
    }
}

fn check_remaining(
    path: &str,
    source: &str,
    node: Node<'_>,
    out: &mut Vec<Finding>,
    pending: &mut Vec<usize>,
) {
    let before = out.len();
    super::assertions::check(path, source, node, out);
    if before == out.len() && node.kind() == "non_null_expression" && !node.has_error() {
        pending.push(node.end_position().row + 1);
    }
}

fn check_declaration(path: &str, source: &str, declaration: Node<'_>, findings: &mut Vec<Finding>) {
    let Some(name) = declaration.child_by_field_name("name") else {
        return;
    };
    if name.kind() != "identifier" {
        return;
    }
    let Some(annotation) = declaration.child_by_field_name("type") else {
        return;
    };
    let Some(type_node) = annotation.named_child(0) else {
        return;
    };
    let Some(declared) = primitive_type(type_node, source) else {
        return;
    };
    let Some(initializer) = declaration.child_by_field_name("value") else {
        return;
    };
    let Some(actual) = literal_type(initializer, source) else {
        return;
    };
    if declared != actual {
        findings.push(Finding::new(
            path,
            "typescript/primitive-initializer",
            declaration.start_position().row + 1,
            "El inicializador literal no coincide con el tipo primitivo declarado.",
        ));
    }
}

fn primitive_type(node: Node<'_>, source: &str) -> Option<&'static str> {
    let text = node_text(node, source);
    match (node.kind(), text) {
        ("predefined_type", "string") => Some("string"),
        ("predefined_type", "number") => Some("number"),
        ("predefined_type", "boolean") => Some("boolean"),
        // The TypeScript grammar currently exposes `bigint` as a type identifier.
        ("type_identifier", "bigint") => Some("bigint"),
        _ => None,
    }
}

pub(super) fn literal_type(node: Node<'_>, source: &str) -> Option<&'static str> {
    match node.kind() {
        "string" | "template_string" => Some("string"),
        "true" | "false" => Some("boolean"),
        "number" if node_text(node, source).ends_with('n') => Some("bigint"),
        "number" => Some("number"),
        _ => None,
    }
}

fn binds_undefined(node: Node<'_>, source: &str) -> bool {
    if !matches!(
        node.kind(),
        "identifier" | "undefined" | "shorthand_property_identifier_pattern"
    ) || node_text(node, source) != "undefined"
    {
        return false;
    }
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        "variable_declarator" | "function_declaration" | "function_expression" => {
            parent.child_by_field_name("name") == Some(node)
        }
        "required_parameter" | "optional_parameter" => {
            parent.child_by_field_name("pattern") == Some(node)
        }
        "arrow_function" => parent.child_by_field_name("parameter") == Some(node),
        "import_specifier" | "import_clause" | "object_pattern" | "array_pattern"
        | "catch_clause" | "pair_pattern" | "rest_pattern" | "namespace_import"
        | "assignment_pattern" => true,
        _ => false,
    }
}

// In TypeScript T & unknown is T. Look only at immediate type operands:
// a union, a type argument or a value named "unknown" is not evidence.
fn check_intersection(path: &str, source: &str, node: Node<'_>, out: &mut Vec<Finding>) {
    let mut cursor = node.walk();
    let mut types = node
        .named_children(&mut cursor)
        .filter(|n| n.kind() != "comment");
    let (Some(left), Some(right)) = (types.next(), types.next()) else {
        return;
    };
    let neutral = |n: Node<'_>| n.kind() == "predefined_type" && node_text(n, source) == "unknown";
    let operand = match (neutral(left), neutral(right)) {
        (true, false) => left,
        (false, true) => right,
        _ => return,
    };
    out.push(Finding::new(
        path,
        "ts/redundant-union-constituent",
        operand.start_position().row + 1,
        "El tipo unknown no cambia el resultado de esta intersección.",
    ));
}

#[test]
fn neutral_intersection_uses_type_operands_and_their_own_lines() {
    let mut out = Vec::new();
    super::react::types_only(
        "probe.tsx",
        r#"type A<T> = T & unknown;
type B = unknown & { key:string };
type C = InstanceType<typeof Widget> &
  /* marker */ unknown;
type D = string | unknown;
type E = Box<unknown> & { flag: true };
type F = unknown & unknown;
type G = string & number;
const value = x & unknown;
type H = unknown & {x:number} & unknown;
type I = & unknown;
"#,
        &mut out,
    );
    assert_eq!(
        out.iter().map(|f| f.line).collect::<Vec<_>>(),
        [1, 2, 4, 10, 10]
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn findings(source: &str, path: &str) -> Vec<Finding> {
        let mut findings = Vec::new();
        super::super::react::types_only(path, source, &mut findings);
        findings
    }

    #[test]
    fn reports_primitive_literal_mismatches_in_ts_and_tsx() {
        let ts = r#"
const count: number = "many";
let label: string = 42;
const enabled: boolean = 0;
const total: bigint = 1;
const id: number = 2n;
"#;
        let tsx = r#"
const enabled: boolean = "yes";
const label: string = false;
const View = () => <span>{label}</span>;
"#;

        for (source, path, expected_count) in [(ts, "src/example.ts", 5), (tsx, "src/view.tsx", 2)]
        {
            let result = findings(source, path);
            assert_eq!(result.len(), expected_count, "{path}: {result:?}");
            assert!(result.iter().all(|item| {
                item.rule == "typescript/primitive-initializer" && item.path == path
            }));
        }
    }

    #[test]
    fn accepts_matching_literals_and_skips_non_literal_or_non_primitive_declarations() {
        let source = r#"
const count: number = 3;
let label: string = "ready";
const template: string = `ready`;
const enabled: boolean = true;
const total: bigint = 3n;
const union: string | number = "ready";
const inferred = "ready";
const asserted: number = 4 as number;
const pair: [number] = [4];
function render(text: string): string { return text; }
"#;

        assert!(findings(source, "src/example.ts").is_empty());
    }

    #[test]
    fn ignores_unsupported_extensions_and_invalid_syntax() {
        assert!(findings("const count: number = 'x';", "src/example.vue").is_empty());
        assert!(findings("const count: number = 'x';", "src/example.js").is_empty());
        assert!(findings("const count: number = ;", "src/example.ts").is_empty());
    }
}
