//! Short, local proofs only. Do not cross function boundaries or calls.
use super::react::node_text;
use tree_sitter::Node;

pub(super) fn redundant(node: Node<'_>, text: &str, shadowed: bool) -> bool {
    let Some(subject) = node.named_child(0).filter(|v| v.kind() == "identifier") else {
        return false;
    };
    let name = node_text(subject, text);
    let Some(branch) = branch_for(node) else {
        return false;
    };
    let Some(guard) = guarded_by(branch, name, text) else {
        return false;
    };
    if shadowed && guard == "undefined" {
        return false;
    }
    if node.kind() == "non_null_expression" {
        return guard == "both";
    }
    let Some(target) = node.named_child(1) else {
        return false;
    };
    let Some(ty) = declared_type(branch, name, text) else {
        return false;
    };
    if ty.kind() != "union_type" || ty.named_child_count() != 2 {
        return false;
    }
    let Some(member) = ty.named_child(0) else {
        return false;
    };
    let Some(nullable) = ty.named_child(1) else {
        return false;
    };
    let nullish = node_text(nullable, text);
    let target_name = node_text(target, text);
    matches!(nullish, "null" | "undefined")
        && (guard == "both" || nullish == guard)
        && node_text(member, text) == target_name
        && (super::assertions::primitive(member, text).is_some()
            || type_parameter(branch, target_name, text))
}

// A direct return or sole argument to an identifier call. No other
// expressions between condition and assertion can mutate the binding.
fn branch_for(node: Node<'_>) -> Option<Node<'_>> {
    let parent = node.parent()?;
    let statement = match parent.kind() {
        "return_statement" => parent,
        "arguments" if parent.named_child_count() == 1 => {
            let call = parent.parent()?;
            if call.child_by_field_name("function")?.kind() != "identifier" {
                return None;
            }
            let stmt = call.parent()?;
            if stmt.kind() != "expression_statement" {
                return None;
            }
            stmt
        }
        _ => return None,
    };
    let mut body = statement;
    if let Some(block) = body
        .parent()
        .filter(|p| p.kind() == "statement_block" && p.named_child(0) == Some(statement))
    {
        body = block;
    }
    let branch = body.parent()?;
    (branch.kind() == "if_statement" && branch.child_by_field_name("consequence") == Some(body))
        .then_some(branch)
}

fn guarded_by(branch: Node<'_>, name: &str, text: &str) -> Option<&'static str> {
    let expr = branch.child_by_field_name("condition")?.named_child(0)?;
    if expr.kind() != "binary_expression"
        || node_text(expr.child_by_field_name("left")?, text) != name
    {
        return None;
    }
    let operator = node_text(expr.child_by_field_name("operator")?, text);
    let right = node_text(expr.child_by_field_name("right")?, text);
    match (operator, right) {
        ("!=", "null") => Some("both"),
        ("!==", "null") => Some("null"),
        ("!==", "undefined") => Some("undefined"),
        _ => None,
    }
}

fn declared_type<'t>(branch: Node<'t>, name: &str, text: &str) -> Option<Node<'t>> {
    let body = branch.parent()?;
    if body.kind() != "statement_block" {
        return None;
    }
    let mut cursor = body.walk();
    for item in body
        .named_children(&mut cursor)
        .take_while(|n| *n != branch)
    {
        if item.kind() == "lexical_declaration" && item.named_child_count() == 1 {
            let decl = item.named_child(0)?;
            if node_text(decl.child_by_field_name("name")?, text) == name {
                return annotation(decl);
            }
        }
    }
    let params = body.parent()?.child_by_field_name("parameters")?;
    let mut cursor = params.walk();
    params
        .named_children(&mut cursor)
        .find(|p| {
            p.kind() == "required_parameter"
                && p.child_by_field_name("pattern")
                    .is_some_and(|pat| node_text(pat, text) == name)
        })
        .and_then(annotation)
}

fn annotation(decl: Node<'_>) -> Option<Node<'_>> {
    decl.child_by_field_name("type")?.named_child(0)
}

fn type_parameter(branch: Node<'_>, target: &str, text: &str) -> bool {
    let Some(params) = branch
        .parent()
        .and_then(|b| b.parent())
        .and_then(|f| f.child_by_field_name("type_parameters"))
    else {
        return false;
    };
    let mut cursor = params.walk();
    params.named_children(&mut cursor).any(|p| {
        p.child_by_field_name("name")
            .is_some_and(|n| node_text(n, text) == target)
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn guarded_generic_and_nullability() {
        let mut out = Vec::new();
        super::super::react::types_only(
            "probe.ts",
            r#"function a<T>(x:T|undefined){ if(x !== undefined) return x as T; }
function b(x:string|null){ if(x != null) { return x!; } }
function c(x:string|null){ if(x !== undefined) return x as string; }
function d(x:string|null){ if(x != null) { x=null; return x!; } }
function e(x:string|null){ if(x === null) return x!; }
function f<T>(consume:(v:T)=>void){let value:T|undefined; if(value!==undefined)consume(value as T);}
function g<T>(x:T|undefined){ if(x!==undefined) return x!; }
function h<T>(x:T|null){ if(x!==null) return x as T; }
"#,
            &mut out,
        );
        assert_eq!(out.iter().map(|f| f.line).collect::<Vec<_>>(), [1, 2, 6, 8]);
    }
}

#[test]
fn shadowed_undefined_is_not_a_guard() {
    let mut out = Vec::new();
    super::react::types_only(
        "probe.ts",
        "function probe(x:number|undefined,undefined:number){if(x!==undefined)return x as number;}",
        &mut out,
    );
    assert!(out.is_empty());
}
