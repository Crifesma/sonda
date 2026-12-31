//! Require local evidence; never infer nullability from absent tsconfig settings.
use super::{Finding, react::node_text};
use tree_sitter::Node;

pub(super) const RULE: &str = "typescript/redundant-assertion";

pub(super) fn check(path: &str, source: &str, node: Node<'_>, out: &mut Vec<Finding>) {
    let Some(value) = node.named_child(0) else {
        return;
    };
    if node.kind() == "as_expression"
        && value.kind() == "identifier"
        && node
            .named_child(1)
            .is_some_and(|ty| ty.kind() == "type_identifier")
    {
        if generic_identity(value, source) == Some(true) {
            out.push(Finding::new(
                path,
                RULE,
                node.end_position().row + 1,
                "El parámetro y el retorno ya tienen el mismo tipo genérico.",
            ));
        }
        return;
    }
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
    let (_, ty) = direct_parameter(value, source)?;
    primitive(ty, source)
}

fn generic_identity(value: Node<'_>, source: &str) -> Option<bool> {
    let (function, ty) = direct_parameter(value, source)?;
    let name = node_text(ty, source);
    let target = value.parent()?.named_child(1)?;
    let returned = function
        .child_by_field_name("return_type")?
        .named_child(0)?;
    Some(
        ty.kind() == "type_identifier"
            && returned.kind() == "type_identifier"
            && node_text(target, source) == name
            && node_text(returned, source) == name
            && has_type_parameter(function, name, source),
    )
}

pub(super) fn direct_parameter<'t>(value: Node<'t>, source: &str) -> Option<(Node<'t>, Node<'t>)> {
    let expression = value.parent()?;
    let parent = expression.parent()?;
    let function = match parent.kind() {
        "arrow_function" if parent.child_by_field_name("body") == Some(expression) => parent,
        "return_statement" => {
            let body = parent.parent()?;
            if body.kind() != "statement_block" || body.named_child_count() != 1 {
                return None;
            }
            body.parent()?
        }
        _ => return None,
    };
    let value = value.child_by_field_name("object").unwrap_or(value);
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
    Some((function, ty))
}

fn has_type_parameter(function: Node<'_>, name: &str, source: &str) -> bool {
    let Some(parameters) = function.child_by_field_name("type_parameters") else {
        return false;
    };
    let mut cursor = parameters.walk();
    parameters.named_children(&mut cursor).any(|parameter| {
        parameter
            .child_by_field_name("name")
            .is_some_and(|identifier| {
                identifier.kind() == "type_identifier" && node_text(identifier, source) == name
            })
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn reports_only_exact_generic_identity_returns() {
        let source = r#"
function preserve<T>(value: T): T { return value as T; }
const preserveArrow = <T>(value: T): T => value as T;
function changed<T, U>(value: T): U { return value as U; }
function narrowed<T extends string>(value: T): T { if (typeof value === "string") return value as T; return value; }
function mutated<T>(value: T): T { value = value; return value as T; }
function anyValue(value: any): any { return value as any; }
function literal(): "fixed" { return "fixed" as const; }
"#;
        let mut findings = Vec::new();
        super::super::react::types_only("identity.ts", source, &mut findings);
        assert_eq!(
            findings
                .iter()
                .filter(|finding| finding.rule == "typescript/redundant-assertion")
                .map(|finding| finding.line)
                .collect::<Vec<_>>(),
            [2, 3]
        );
    }

    #[test]
    fn rejects_reassignment_and_non_identity_return_types() {
        let source = r#"
function reassigned<T>(value: T): T { value = value; return value as T; }
function different<T, U>(value: T): U { return value as U; }
function omitted<T>(value: T) { return value as T; }
function assertedAny<T>(value: T): T { return value as any; }
"#;
        let mut findings = Vec::new();
        super::super::react::types_only("identity.ts", source, &mut findings);
        assert!(
            findings
                .iter()
                .all(|finding| finding.rule != "typescript/redundant-assertion")
        );
    }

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
