//! Small local proof: a required primitive property of a declared interface.
//! No inference through optional access, packages, inherited or merged shapes.
use super::{
    assertions::{direct_parameter, primitive},
    react::node_text,
};
use std::collections::HashMap;
use tree_sitter::Node;

#[derive(Default)]
pub(super) struct Interfaces<'t>(HashMap<String, Option<Node<'t>>>);

impl<'t> Interfaces<'t> {
    pub(super) fn collect(nodes: &[Node<'t>], source: &str) -> Self {
        let mut shapes = Self::default();
        if !source.contains("interface") {
            return shapes;
        }
        for &node in nodes {
            if node.kind() != "interface_declaration" {
                continue;
            }
            if let Some(id) = node.child_by_field_name("name") {
                let name = node_text(id, source).to_owned();
                shapes
                    .0
                    .entry(name)
                    .and_modify(|entry| *entry = None)
                    .or_insert(Some(node));
            }
        }
        shapes
    }

    pub(super) fn redundant(&self, node: Node<'_>, source: &str) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let Some(member) = node
            .named_child(0)
            .filter(|v| v.kind() == "member_expression")
        else {
            return false;
        };
        let Some(actual) = self.member_type(member, source) else {
            return false;
        };
        node.kind() == "non_null_expression"
            || node.named_child(1).and_then(|n| primitive(n, source)) == Some(actual)
    }

    fn member_type<'a>(&self, member: Node<'_>, source: &'a str) -> Option<&'a str> {
        let object = member.child_by_field_name("object")?;
        if object.kind() != "identifier" || member.child_by_field_name("optional_chain").is_some() {
            return None;
        }
        let (function, ty) = direct_parameter(member, source)?;
        if !top_level(function) || function.child_by_field_name("type_parameters").is_some() {
            return None;
        }
        let (name, argument) = instance(ty, source)?;
        let interface = self.0.get(name)?.as_ref()?;
        if !top_level(*interface)
            || interface.named_child_count()
                != 2 + usize::from(interface.child_by_field_name("type_parameters").is_some())
        {
            return None;
        }
        let key = node_text(member.child_by_field_name("property")?, source);
        let field = required_property(interface.child_by_field_name("body")?, key, source)?;
        match (interface.child_by_field_name("type_parameters"), argument) {
            (None, None) => primitive(field, source),
            (Some(params), Some(actual)) if params.named_child_count() == 1 => {
                let parameter = params.named_child(0)?;
                let formal = parameter.child_by_field_name("name")?;
                (parameter.named_child_count() == 1
                    && node_text(formal, source) == node_text(field, source))
                .then_some(actual)
            }
            _ => None,
        }
    }
}

fn top_level(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    parent.kind() == "program"
        || (parent.kind() == "export_statement"
            && parent.parent().is_some_and(|p| p.kind() == "program"))
}

fn instance<'a>(ty: Node<'_>, source: &'a str) -> Option<(&'a str, Option<&'a str>)> {
    match ty.kind() {
        "type_identifier" => Some((node_text(ty, source), None)),
        "generic_type" => {
            let args = ty.child_by_field_name("type_arguments")?;
            if args.named_child_count() != 1 {
                return None;
            }
            Some((
                node_text(ty.child_by_field_name("name")?, source),
                Some(primitive(args.named_child(0)?, source)?),
            ))
        }
        _ => None,
    }
}

fn required_property<'t>(body: Node<'t>, key: &str, source: &str) -> Option<Node<'t>> {
    let mut cursor = body.walk();
    let mut matches = body.named_children(&mut cursor).filter(|n| {
        n.child_by_field_name("name")
            .is_some_and(|id| node_text(id, source) == key)
    });
    let field = matches.next()?;
    if field.kind() != "property_signature" || matches.next().is_some() {
        return None;
    }
    let mut c = field.walk();
    if field.children(&mut c).any(|n| n.kind() == "?") {
        return None;
    }
    field.child_by_field_name("type")?.named_child(0)
}

#[test]
fn member_proofs_require_concrete_non_nullable_properties() {
    let source = r#"interface Row { title:string; alias?:string; maybe:string|null }
interface Box<T>{readonly data:T}
function a(row:Row){return row.title as string}
function b(box:Box<number>){return box.data!}
function c(row:Row){return row.alias!}
function d(row:Row){return row.maybe!}
function e(row:Row){return row.title as number}
function f(box:Box<string|null>){return box.data!}
function g<Row>(row:Row){return row.title!}
function h(row:Row){return row?.title!}
function i(box:Box<boolean>){return box.data as boolean}
"#;
    let mut out = Vec::new();
    super::react::types_only("fixture.ts", source, &mut out);
    assert_eq!(out.iter().map(|v| v.line).collect::<Vec<_>>(), [3, 4, 11]);
}
