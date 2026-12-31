//! Bounded straight-line symbol table. A barrier ends the proof.
use super::{assertions, react::node_text, typescript};
use std::collections::HashMap;
use tree_sitter::Node;

struct Binding {
    primitive: &'static str,
    mutable: bool,
    exact: bool,
}

pub(super) fn redundant(node: Node<'_>, text: &str) -> bool {
    proof(node, text) == Some(true)
}

fn proof(node: Node<'_>, text: &str) -> Option<bool> {
    let id = node.named_child(0).filter(|v| v.kind() == "identifier")?;
    let stmt = node.parent()?;
    if stmt.kind() != "return_statement" || stmt.parent()?.kind() != "statement_block" {
        return None;
    }
    let mut table = HashMap::new();
    let mut cursor = stmt.parent()?.walk();
    for line in stmt.parent()?.named_children(&mut cursor).take(32) {
        if line == stmt {
            let binding: &Binding = table.get(node_text(id, text))?;
            return Some(
                node.kind() == "non_null_expression"
                    || (binding.exact
                        && assertions::primitive(node.named_child(1)?, text)
                            == Some(binding.primitive)),
            );
        }
        match line.kind() {
            "comment" => (),
            "lexical_declaration" => {
                let (name, value) = declaration(line, text)?;
                if table.insert(name, value).is_some() {
                    return None;
                }
            }
            "expression_statement" => assignment(line, text, &table)?,
            _ => return None,
        }
    }
    None
}

fn literal(node: Node<'_>, text: &str) -> Option<&'static str> {
    // Template substitutions may contain arbitrary writes.
    if node.kind() == "template_string" {
        return None;
    }
    typescript::literal_type(node, text)
}

fn declaration<'a>(line: Node<'_>, text: &'a str) -> Option<(&'a str, Binding)> {
    if line.named_child_count() != 1 {
        return None;
    }
    let mutable = match line.child(0)?.kind() {
        "let" => true,
        "const" => false,
        _ => return None,
    };
    let var = line.named_child(0)?;
    let id = var
        .child_by_field_name("name")
        .filter(|n| n.kind() == "identifier")?;
    let primitive = literal(var.child_by_field_name("value")?, text)?;
    let annotation = var.child_by_field_name("type");
    if let Some(ty) = annotation
        && assertions::primitive(ty.named_child(0)?, text) != Some(primitive)
    {
        return None;
    }
    // Unannotated constants keep their literal type. Boolean flow also narrows.
    let exact = (mutable || annotation.is_some()) && primitive != "boolean";
    Some((
        node_text(id, text),
        Binding {
            primitive,
            mutable,
            exact,
        },
    ))
}

fn assignment(line: Node<'_>, text: &str, table: &HashMap<&str, Binding>) -> Option<()> {
    let expr = line
        .named_child(0)
        .filter(|n| n.kind() == "assignment_expression")?;
    let left = expr
        .child_by_field_name("left")
        .filter(|n| n.kind() == "identifier")?;
    let prior = table.get(node_text(left, text))?;
    let actual = literal(expr.child_by_field_name("right")?, text)?;
    (prior.mutable && prior.primitive == actual).then_some(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn recognizes_initialized_primitives_and_simple_literal_reassignment() {
        let source = r#"
function annotatedConst() {
  const count: number = 1;
  return count as number;
}
function annotatedLet() {
  let label: string = "ready";
  label = "updated";
  return label as string;
}
function inferredLet() {
  let count = 1;
  count = 2;
  return count as number;
}
function primitiveNonNull() {
  const enabled = true;
  return enabled!;
}
function inferredConstDoesNotWiden() {
  const label = "ready";
  return label as string;
}
"#;
        let mut findings = Vec::new();
        super::super::react::types_only("bindings.ts", source, &mut findings);
        assert_eq!(
            findings
                .iter()
                .filter(|finding| finding.rule == "typescript/redundant-assertion")
                .map(|finding| finding.line)
                .collect::<Vec<_>>(),
            [4, 9, 14, 18]
        );
    }

    #[test]
    fn rejects_uncertain_initialization_mutation_calls_closures_and_shadowing() {
        let source = r#"
function dynamicInitializer() {
  const count: number = calculate();
  return count as number;
}
function changedByCall() {
  let count: number = 1;
  update();
  return count as number;
}
function changedByBranch() {
  let count: number = 1;
  if (ready) { count = 2; }
  return count as number;
}
function changedToOtherPrimitive() {
  let count: number = 1;
  count = "one";
  return count as number;
}
function capturedByClosure() {
  let count: number = 1;
  const update = () => { count = 2; };
  return count as number;
}
function shadowedInNestedBlock() {
  let count: number = 1;
  { let count: number = 2; count; }
  return count as number;
}
function unionBinding() {
  const value: string | undefined = "ready";
  return value!;
}
"#;
        let mut findings = Vec::new();
        super::super::react::types_only("bindings.ts", source, &mut findings);
        assert!(
            findings
                .iter()
                .all(|finding| finding.rule != "typescript/redundant-assertion")
        );
    }
}
