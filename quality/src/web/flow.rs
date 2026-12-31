//! Short local proofs. Only immutable bindings survive intervening calls.
use super::react::node_text;
use tree_sitter::Node;

pub(super) fn redundant(node: Node<'_>, text: &str, shadowed: bool) -> bool {
    let Some(subject) = node.named_child(0).filter(|v| v.kind() == "identifier") else {
        return false;
    };
    let name = node_text(subject, text);
    if node.kind() == "non_null_expression" && immutable_guard(node, name, text) == Some(true) {
        return true;
    }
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

// Bound work per assertion. Stay within a single statement list, even
// when the assertion is buried inside several call arguments.
fn immutable_guard(mut node: Node<'_>, name: &str, text: &str) -> Option<bool> {
    for _ in 0..16 {
        let parent = node.parent()?;
        match parent.kind() {
            "statement_block" => return prior_guard(node, name, text),
            "arguments"
            | "call_expression"
            | "member_expression"
            | "return_statement"
            | "expression_statement"
            | "parenthesized_expression"
            | "await_expression"
            | "variable_declarator"
            | "lexical_declaration" => node = parent,
            _ => return None,
        }
    }
    None
}

fn prior_guard(mut stmt: Node<'_>, name: &str, text: &str) -> Option<bool> {
    let mut narrowed = false;
    for _ in 0..24 {
        stmt = stmt.prev_named_sibling()?;
        if stmt.has_error() {
            return None;
        }
        if narrowed && const_binding(stmt, name, text) == Some(true) {
            return Some(true);
        }
        narrowed |= exits_when_falsy(stmt, name, text) == Some(true);
    }
    None
}

fn const_binding(stmt: Node<'_>, name: &str, text: &str) -> Option<bool> {
    if stmt.kind() != "lexical_declaration" || stmt.child(0)?.kind() != "const" {
        return None;
    }
    let decl = stmt.named_child(0)?;
    decl.child_by_field_name("value")?;
    let binding = decl.child_by_field_name("name")?;
    let matches = |n: Node<'_>| n.kind() == "identifier" && node_text(n, text) == name;
    let mut cursor = binding.walk();
    Some(
        matches(binding)
            || (binding.kind() == "array_pattern"
                && binding.named_children(&mut cursor).take(32).any(matches)),
    )
}

fn exits_when_falsy(stmt: Node<'_>, name: &str, text: &str) -> Option<bool> {
    let condition = stmt.child_by_field_name("condition")?.named_child(0)?;
    if stmt.kind() != "if_statement"
        || condition.kind() != "unary_expression"
        || condition.child_by_field_name("operator")?.kind() != "!"
    {
        return None;
    }
    let arg = condition.child_by_field_name("argument")?;
    if arg.kind() != "identifier" || node_text(arg, text) != name {
        return None;
    }
    let mut body = stmt.child_by_field_name("consequence")?;
    if body.kind() == "statement_block" {
        body = body.named_child(body.named_child_count().checked_sub(1)?)?;
    }
    Some(matches!(
        body.kind(),
        "return_statement" | "throw_statement"
    ))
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

#[test]
fn immutable_flow_requires_a_dominating_exit() {
    let mut out = Vec::new();
    super::react::types_only(
        "probe.ts",
        r#"function a(){const [x,y]=pair();if(!x){warn();return null;}if(y) log();return wrap(use(x!));}
function b(){const x=get();if(!x) throw Error();use(x!);}
function c(){let x=get();if(!x)return; x=null;use(x!);}
function d(){const x=get();if(!x){if(flag)return;}use(x!);}
function e(){const x=get();if(!x)return; run((x)=>use(x!));}
function f(){const x=get();if(!x)return; {const x=get(); use(x!);}}
function g(){const x=get();if(!other)return;use(x!);}
function h(){const x=get();if(+x)return;use(x!);}
function i(){const x=get();if(!x.value)return;use(x!);}
"#,
        &mut out,
    );
    assert_eq!(out.iter().map(|f| f.line).collect::<Vec<_>>(), [1, 2]);
}
