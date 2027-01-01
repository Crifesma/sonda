//! Narrow, straight-line lowering of the both-branches Oxc experiment.
use super::{Finding, react::node_text};
use tree_sitter::Node;

const RULE: &str = "js/unused-assignment";

pub(super) fn check(path: &str, text: &str, branch: Node<'_>, out: &mut Vec<Finding>) {
    if let Some(decl) = redundant(branch, text) {
        out.push(Finding::new(path,RULE,decl.start_position().row+1,
        "Ambas ramas reemplazan el valor inicial antes de leerlo. Revisa los efectos del inicializador."));
    }
}

fn redundant<'a>(branch: Node<'a>, text: &str) -> Option<Node<'a>> {
    let other = branch.child_by_field_name("alternative")?.named_child(0)?;
    let decl = branch.prev_named_sibling()?;
    if decl.kind() != "lexical_declaration"
        || decl.child(0)?.kind() != "let"
        || decl.named_child_count() != 1
    {
        return None;
    }
    let block = decl.parent()?;
    if block.kind() != "statement_block"
        || block.parent()?.child_by_field_name("body") != Some(block)
    {
        return None;
    }
    let var = decl.named_child(0)?;
    let id = var
        .child_by_field_name("name")
        .filter(|n| n.kind() == "identifier")?;
    let init = var.child_by_field_name("value")?;
    if !matches!(
        init.kind(),
        "number" | "string" | "true" | "false" | "member_expression"
    ) {
        return None;
    }
    let name = node_text(id, text);
    let left = rhs(branch.child_by_field_name("consequence")?, name, text)?;
    let right = rhs(other, name, text)?;
    // A hoisted closure can consume the binding indirectly from a call.
    let scope = node_text(block, text);
    if ["function", "=>", "eval", "\\u"]
        .iter()
        .any(|marker| scope.contains(marker))
    {
        return None;
    }
    let mut budget = 256;
    [branch.child_by_field_name("condition")?, left, right]
        .into_iter()
        .all(|expr| independent(expr, name, text, &mut budget, 0))
        .then_some(decl)
}

fn rhs<'a>(block: Node<'a>, name: &str, text: &str) -> Option<Node<'a>> {
    if block.kind() != "statement_block" || block.named_child_count() != 1 {
        return None;
    }
    let stmt = block
        .named_child(0)
        .filter(|s| s.kind() == "expression_statement")?;
    let assign = stmt
        .named_child(0)
        .filter(|a| a.kind() == "assignment_expression")?;
    let id = assign.child_by_field_name("left")?;
    if id.kind() != "identifier" || node_text(id, text) != name {
        return None;
    }
    assign.child_by_field_name("right")
}

fn independent(expr: Node<'_>, name: &str, text: &str, budget: &mut usize, depth: usize) -> bool {
    if *budget == 0 || depth > 24 {
        return false;
    }
    *budget -= 1;
    match expr.kind() {
        "identifier" | "shorthand_property_identifier" => {
            ![name, "eval"].contains(&node_text(expr, text))
        }
        "await_expression" | "yield_expression" | "function_expression" | "arrow_function" => false,
        _ => {
            let mut cursor = expr.walk();
            expr.named_children(&mut cursor)
                .all(|n| independent(n, name, text, budget, depth + 1))
        }
    }
}

#[test]
fn only_two_plain_overwrites_without_reads() {
    let mut out = Vec::new();
    super::react::types_only(
        "a.ts",
        r#"function a(flag:boolean){let x=Sort.asc;if(flag){x=a1}else{x=b1}return x;}
function b(){let x=1;if(x){x=3}else{x=2}return x;}
function c(){let x=1;if(flag){x=x+1}else{x=2}return x;}
function d(){let x=1;if(flag){x=2}return x;}
function e(){let x=1;if(flag){x=3}else{x+=2}return x;}
function f(){let x=1;if(flag){x=3}else{x=use({x})}return x;}
function g(){let x=1;if(flag){x=3}else{let x=2}return x;}
function indirect(){let x=1;if(read()){x=3}else{x=2} function read(){return x;} return x;}
function h(){let x=1;if(flag){x=3}else{x=()=>x}return x;}
"#,
        &mut out,
    );
    assert_eq!(out.iter().map(|f| f.line).collect::<Vec<_>>(), [1]);
}

// The native engine can already report a never-read local on this line.
// Deduplicate after cache lookup: native findings are snapshot-specific.
pub(super) fn reconcile(report: &serde_json::Value, items: &mut Vec<Finding>) {
    if !items.iter().any(|item| item.rule == RULE) {
        return;
    }
    let native: std::collections::HashSet<_> = report["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|issue| issue["rule"] == RULE)
        .filter_map(|issue| Some((issue["path"].as_str()?, issue["line"].as_u64()?)))
        .collect();
    items.retain(|item| {
        item.rule != RULE || !native.contains(&(item.path.as_str(), item.line as u64))
    });
}

#[test]
fn keep_only_unmatched_supplemental_coordinates() {
    let report = serde_json::json!({"issues":[{"rule":RULE,"path":"a.ts","line":1}]});
    let mut findings = vec![
        Finding::new("a.ts", RULE, 1, ""),
        Finding::new("b.ts", RULE, 1, ""),
    ];
    reconcile(&report, &mut findings);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "b.ts");
}
