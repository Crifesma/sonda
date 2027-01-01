//! Lab-only review signals, not confirmed defects or vulnerability evidence.
use super::index::Candidate;
use oxc_ast::{
    AstKind,
    ast::{Argument, Expression},
};
use oxc_semantic::Semantic;

pub(super) fn inspect(model: &Semantic<'_>, out: &mut Vec<Candidate>) {
    for node in model.nodes().iter() {
        let (offset, rule) = match node.kind() {
            AstKind::NewExpression(expr)
                if global(model, &expr.callee, "Promise")
                    && asynchronous(expr.arguments.first()) =>
            {
                (expr.span.start, "lab/async-promise-executor")
            }
            AstKind::CallExpression(expr)
                if wildcard(model, &expr.callee, expr.arguments.get(1)) =>
            {
                (expr.span.start, "lab/review-message-origin")
            }
            _ => continue,
        };
        out.push(Candidate {
            offset,
            rule: rule.into(),
        });
    }
}

fn global(model: &Semantic<'_>, expr: &Expression<'_>, name: &str) -> bool {
    matches!(expr,Expression::Identifier(id) if id.name==name && model.is_unresolved_reference(id.node_id.get()))
}

fn asynchronous(arg: Option<&Argument<'_>>) -> bool {
    match arg {
        Some(Argument::ArrowFunctionExpression(f)) => f.r#async,
        Some(Argument::FunctionExpression(f)) => f.r#async,
        _ => false,
    }
}

fn wildcard(model: &Semantic<'_>, callee: &Expression<'_>, target: Option<&Argument<'_>>) -> bool {
    let Expression::StaticMemberExpression(member) = callee else {
        return false;
    };
    member.property.name == "postMessage"
        && global(model, &member.object, "window")
        && matches!(target,Some(Argument::StringLiteral(s)) if s.value=="*")
}

#[test]
fn respect_local_shadowing_and_specific_target_origins() {
    let source = r#"new Promise(async resolve=>resolve(1));
    new Promise(async function(resolve){resolve(1)});
    new Promise(resolve=>resolve(1));
    window.postMessage(data,"*");
    window.postMessage(data,"https://example.invalid");
    other.postMessage(data,"*");
    function local(window,Promise){
        new Promise(async resolve=>resolve(2));
        window.postMessage(data,"*");
    }"#;
    let index = super::analyze("example.js", source).unwrap();
    let signals: Vec<_> = index.candidates.iter().map(|c| c.rule.as_str()).collect();
    assert_eq!(
        signals,
        [
            "lab/async-promise-executor",
            "lab/async-promise-executor",
            "lab/review-message-origin"
        ]
    );
}
