use super::index::Usage;
use oxc_ast::AstKind;
use oxc_semantic::{Reference, Semantic};
use oxc_span::GetSpan;

pub(super) fn usage(model: &Semantic<'_>, r: &Reference) -> Usage {
    let span = model.reference_span(r);
    let role = match model.nodes().parent_kind(r.node_id()) {
        AstKind::CallExpression(c) if c.callee.span() == span => "call",
        AstKind::JSXOpeningElement(_) => "component",
        _ if r.is_type() => "type",
        _ if r.is_read() && r.is_write() => "update",
        _ if r.is_write() => "write",
        _ => "read",
    };
    Usage {
        scope: r.scope_id().index() as u32,
        offset: span.start,
        read: r.is_read(),
        write: r.is_write(),
        type_only: r.is_type(),
        role: role.into(),
        owner: owner(model, r),
    }
}

// Never follow an anonymous callback through to an outer function.
fn owner(model: &Semantic<'_>, r: &Reference) -> Option<u32> {
    for n in model.nodes().ancestors(r.node_id()).take(32) {
        match n.kind() {
            AstKind::Function(f) => return Some(f.id.as_ref()?.symbol_id.get()?.index() as u32),
            AstKind::ArrowFunctionExpression(_) => {
                let AstKind::VariableDeclarator(v) = model.nodes().parent_kind(n.id()) else {
                    return None;
                };
                return Some(v.id.get_binding_identifier()?.symbol_id.get()?.index() as u32);
            }
            _ => (),
        }
    }
    None
}

#[test]
fn links_calls_components_and_lexical_reads() {
    let index = super::analyze(
        "card.tsx",
        r#"import {Card} from './c';
const value=1;
function get(){return value}
const View=()=> <Card price={get()}/>;"#,
    )
    .unwrap();
    for (name, kind, owner) in [
        ("Card", "component", "View"),
        ("get", "call", "View"),
        ("value", "read", "get"),
    ] {
        let b = index.bindings.iter().find(|b| b.name == name).unwrap();
        let r = &b.uses[0];
        assert_eq!(r.role, kind);
        assert_eq!(index.bindings[r.owner.unwrap() as usize].name, owner);
    }
}
