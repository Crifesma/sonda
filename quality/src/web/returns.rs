//! Local proofs for primitive function-call results.
use super::react::node_text;
use tree_sitter::Node;

pub(super) fn result<'a>(decl: Node<'_>, text: &'a str) -> Option<&'a str> {
    if decl.kind() != "function_declaration"
        || decl.has_error()
        || decl.child_by_field_name("type_parameters").is_some()
        || has_async_token(decl)
        || decl.child_by_field_name("parameters")?.named_child_count() != 0
    {
        return None;
    }

    let body = decl.child_by_field_name("body")?;
    if body.kind() != "statement_block" || body.has_error() {
        return None;
    }
    let statement = sole_non_comment_child(body)?;
    if statement.kind() != "return_statement" || statement.has_error() {
        return None;
    }
    let expression = sole_non_comment_child(statement)?;
    let primitive = super::typescript::literal_type(expression, text)?;

    if let Some(annotation) = decl.child_by_field_name("return_type")
        && super::assertions::primitive(annotation.named_child(0)?, text) != Some(primitive)
    {
        return None;
    }
    Some(primitive)
}

pub(super) fn call<'tree>(node: Node<'tree>) -> Option<Node<'tree>> {
    if node.kind() != "call_expression"
        || node.child_count() != 2
        || node.has_error()
        || node.child_by_field_name("optional_chain").is_some()
        || node.child_by_field_name("type_arguments").is_some()
    {
        return None;
    }
    let function = node.child_by_field_name("function")?;
    if function.kind() != "identifier" || function.has_error() {
        return None;
    }
    let arguments = node.child_by_field_name("arguments")?;
    if arguments.kind() != "arguments" || has_non_comment_child(arguments) {
        return None;
    }
    Some(function)
}

fn has_async_token(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .any(|child| child.kind() == "async")
}

fn sole_non_comment_child<'tree>(node: Node<'tree>) -> Option<Node<'tree>> {
    let mut cursor = node.walk();
    let mut children = node
        .named_children(&mut cursor)
        .filter(|child| child.kind() != "comment");
    let child = children.next()?;
    children.next().is_none().then_some(child)
}

fn has_non_comment_child(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .any(|child| child.kind() != "comment")
}

// One index per file. A name used as anything except its declaration
// or direct calls is ambiguous (shadow, overload, assignment or escape).
#[derive(Default)]
pub(super) struct Functions<'a> {
    by_name: std::collections::HashMap<&'a str, Option<(usize, &'a str)>>,
}

fn scope(node: Node<'_>) -> Option<Node<'_>> {
    let parent = node.parent()?;
    if parent.kind() == "export_statement" {
        parent.parent()
    } else {
        Some(parent)
    }
}

impl<'a> Functions<'a> {
    pub(super) fn collect(nodes: &[Node<'_>], text: &'a str) -> Self {
        let mut index = Self::default();
        if !text.contains("function") {
            return index;
        }
        for &decl in nodes {
            if decl.kind() != "function_declaration" {
                continue;
            }
            let Some(name) = decl.child_by_field_name("name") else {
                continue;
            };
            let proof = scope(decl)
                .zip(result(decl, text))
                .map(|(scope, ty)| (scope.id(), ty));
            index
                .by_name
                .entry(node_text(name, text))
                .and_modify(|p| *p = None)
                .or_insert(proof);
        }
        if !index.by_name.is_empty() {
            index.invalidate(nodes, text);
        }
        index
    }

    fn invalidate(&mut self, nodes: &[Node<'_>], text: &str) {
        for &id in nodes {
            if !matches!(
                id.kind(),
                "identifier" | "shorthand_property_identifier_pattern"
            ) {
                continue;
            }
            let Some(value) = self.by_name.get_mut(node_text(id, text)) else {
                continue;
            };
            let Some(parent) = id.parent() else { continue };
            if parent.kind() != "function_declaration" && call(parent) != Some(id) {
                *value = None;
            }
        }
    }

    pub(super) fn lookup(&self, name: &str, block: Node<'_>) -> Option<&'a str> {
        let (scope_id, ty) = (*self.by_name.get(name)?)?;
        (scope_id == block.id()).then_some(ty)
    }

    pub(super) fn redundant(&self, node: Node<'_>, text: &str) -> bool {
        self.local(node, text) == Some(true)
    }

    fn local(&self, node: Node<'_>, text: &str) -> Option<bool> {
        let id = call(node.named_child(0)?)?;
        let stmt = node.parent()?;
        let owner = match stmt.kind() {
            "return_statement" => stmt,
            "variable_declarator" => stmt.parent()?,
            _ => return None,
        };
        let ty = self.lookup(node_text(id, text), scope(owner)?)?;
        Some(
            node.kind() == "non_null_expression"
                || super::assertions::primitive(node.named_child(1)?, text) == Some(ty),
        )
    }
}
#[test]
fn direct_results_require_an_exact_non_optional_call() {
    let mut out = Vec::new();
    super::react::types_only(
        "sample.ts",
        r#"function count(){ return 1; } const a=count() as number;
function label():string {return "a";} const b=label()!;
function mismatch(){return 1;} const c=mismatch() as string;
function opt(){return 1;} const d=opt?.()!;
function changed(){return 1;} changed=other; const e=changed()!;
function nullable():number|null{return 1;} const f=nullable()!;
function f1(){return "s";} const g=other()!;
function overloaded():string;function overloaded():string{return "s";} const h=overloaded()!;
async function remote(){return 1;} const j=remote()!;
function param(x:number){return 1;} const k=param()!;
function wrap(){function local(){return "ok";} return local()!;}
function many(){warn();return true;} const m=many()!;
function shadow(){return 1;} function nested(shadow:()=>number){return shadow()!;}
function bool(){return true;} const n=bool() as boolean;
"#,
        &mut out,
    );
    assert_eq!(
        out.iter().map(|f| f.line).collect::<Vec<_>>(),
        [1, 2, 11, 14]
    );
}
