//! Require local evidence; never infer nullability from absent tsconfig settings.
use super::{Finding, react::node_text};
use tree_sitter::Node;

pub(super) const RULE: &str = "typescript/redundant-assertion";

pub(super) fn check(path: &str, source: &str, node: Node<'_>, out: &mut Vec<Finding>) {
    let Some(value) = node.named_child(0) else {
        return;
    };
    let Some(actual) = proven_type(value, source) else {
        return;
    };
    if node.kind() == "as_expression" && asserted(node, source) != Some(actual) {
        return;
    }
    out.push(Finding::new(
        path,
        RULE,
        node.end_position().row + 1,
        "La aserción no cambia el tipo primitivo demostrado localmente.",
    ));
}

fn asserted<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str> {
    let ty = node.named_child(1)?;
    primitive(ty, source)
}

pub(super) fn primitive<'a>(ty: Node<'_>, source: &'a str) -> Option<&'a str> {
    let text = node_text(ty, source);
    matches!(text, "number" | "string" | "boolean" | "bigint").then_some(text)
}

fn proven_type<'a>(value: Node<'_>, source: &'a str) -> Option<&'a str> {
    match value.kind() {
        "parenthesized_expression" => {
            let inner = value.named_child(0)?;
            (inner.kind() == "as_expression").then(|| asserted(inner, source))?
        }
        "as_expression" => asserted(value, source),
        "identifier" => parameter_type(value, source),
        _ => None,
    }
}

// Direct return expressions only: do not walk through nested scopes,
// assignments or branches where a flow type could differ.
fn parameter_type<'a>(value: Node<'_>, source: &'a str) -> Option<&'a str> {
    let expression = value.parent()?;
    let parent = expression.parent()?;
    let function = match parent.kind() {
        "arrow_function" => parent,
        "return_statement" => {
            let body = parent.parent()?;
            if body.kind() != "statement_block" || body.named_child_count() != 1 {
                return None;
            }
            body.parent()?
        }
        _ => return None,
    };
    let parameters = function.child_by_field_name("parameters")?;
    let mut cursor = parameters.walk();
    let matches = parameters
        .named_children(&mut cursor)
        .filter(|param| {
            param
                .child_by_field_name("pattern")
                .is_some_and(|id| node_text(id, source) == node_text(value, source))
        })
        .collect::<Vec<_>>();
    let [parameter] = matches.as_slice() else {
        return None;
    };
    if parameter.kind() != "required_parameter" {
        return None;
    }
    let ty = parameter.child_by_field_name("type")?.named_child(0)?;
    primitive(ty, source)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_proven_redundancies() {
        let mut out = Vec::new();
        super::super::react::types_only(
            "a.ts",
            r#"function a(x:number){ return x as number; }
const b=(x:string)=>x!;
const c=(x:string|null)=>x!;
const d=(x?:string)=>x!;
const e=(x:unknown)=>x as number;
const f=(x:string)=>x as unknown;
const g=(x:unknown)=>(x as boolean) as boolean;
function h(x:string){if(x) return x as string; return x;}
const i=(x:boolean)=>x as const;
"#,
            &mut out,
        );
        assert_eq!(out.iter().map(|f| f.line).collect::<Vec<_>>(), [1, 2, 7]);
    }
}
