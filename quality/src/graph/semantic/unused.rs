//! Local review candidates, never suppress a native finding.
use oxc_ast::{
    AstKind,
    ast::{Expression, Statement},
};
use oxc_semantic::{Semantic, SymbolId};
use oxc_span::GetSpan;

pub(super) fn candidate(model: &Semantic<'_>, id: SymbolId) -> Option<&'static str> {
    let scopes = model.scoping();
    let flags = scopes.symbol_flags(id);
    let unused = scopes.get_resolved_reference_ids(id).is_empty();
    if flags.is_import() || flags.is_type_import() {
        // Classic JSX can consume a factory without a lexical reference.
        let implicit =
            model.source_type().is_jsx() && matches!(scopes.symbol_name(id), "React" | "h");
        return (unused && !implicit).then_some("js/unused-import");
    }
    let node = scopes.symbol_declaration(id);
    let AstKind::VariableDeclarator(var) = model.nodes().kind(node) else {
        return None;
    };
    if !var.id.is_binding_identifier() || scopes.symbol_name(id).starts_with('_') {
        return None;
    }
    let decl = model.nodes().parent_id(node);
    let AstKind::VariableDeclaration(group) = model.nodes().kind(decl) else {
        return None;
    };
    if group.declarations.len() != 1 || !group.kind.is_lexical() || group.kind.is_using() {
        return None;
    }
    let body = match model.nodes().parent_kind(decl) {
        AstKind::FunctionBody(body) => &body.statements,
        AstKind::BlockStatement(body) => &body.body,
        _ => return None,
    };
    if unused {
        return Some("js/unused-variable");
    }
    var.init.as_ref()?;
    let next = body.get(body.partition_point(|s| s.span().start <= group.span.start))?;
    overwritten(model, id, next).then_some("js/unused-assignment")
}

fn overwritten(model: &Semantic<'_>, id: SymbolId, next: &Statement<'_>) -> bool {
    let end = next.span().end;
    let name = model.scoping().symbol_name(id);
    if model
        .symbol_references(id)
        .any(|r| r.is_read() && model.reference_span(r).start < end)
    {
        return false;
    }
    match next {
        Statement::IfStatement(branch) => {
            writes(&branch.consequent, name)
                && branch
                    .alternate
                    .as_ref()
                    .is_some_and(|other| writes(other, name))
        }
        _ => writes(next, name),
    }
}

fn writes(stmt: &Statement<'_>, name: &str) -> bool {
    let stmt = match stmt {
        Statement::BlockStatement(block) if block.body.len() == 1 => &block.body[0],
        _ => stmt,
    };
    let Statement::ExpressionStatement(expr) = stmt else {
        return false;
    };
    let Expression::AssignmentExpression(assign) = &expr.expression else {
        return false;
    };
    assign.operator.is_assign()
        && matches!(&assign.left,oxc_ast::ast::AssignmentTarget::AssignmentTargetIdentifier(target) if target.name==name)
}

#[test]
fn distinguish_lexical_usage_and_unconditional_replacement() {
    let source = r#"import {Miss, Used} from './types';
    function run(arg:Used){let x=1; if(arg){x=2}else{x=3} const orphan=1;return x;}
    function keep(){let x=1; x=x+1;return x;}
    function partial(flag:boolean){let x=0;if(flag){x=1} return x;}
    function shadow(){const x=0;function nested(x:number){return x;} return nested(2);}
    "#;
    let data = super::analyze("sample.ts", source).unwrap();
    let mut found = data
        .candidates
        .iter()
        .map(|c| c.rule.as_str())
        .collect::<Vec<_>>();
    found.sort();
    assert_eq!(
        found,
        [
            "js/unused-assignment",
            "js/unused-import",
            "js/unused-variable",
            "js/unused-variable"
        ]
    );
}

#[test]
fn keep_possible_jsx_factories_and_type_references() {
    let data=super::analyze("sample.tsx","import React from 'react'; import {Label,Miss} from './defs'; const view=(x:Label)=><div/>;").unwrap();
    assert_eq!(data.candidates.len(), 1);
    assert_eq!(data.candidates[0].rule, "js/unused-import");
}
