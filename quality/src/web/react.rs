use super::{Finding, symbols::Facts};
use std::{collections::HashSet, path::Path};
use tree_sitter::{Language, Node, Parser};

pub(super) fn scan(path: &str, source: &str, findings: &mut Vec<Finding>) -> Facts {
    visit(path, source, findings, true)
}

pub(super) fn types_only(path: &str, source: &str, findings: &mut Vec<Finding>) -> Facts {
    visit(path, source, findings, false)
}

fn visit(path: &str, source: &str, findings: &mut Vec<Finding>, react: bool) -> Facts {
    let Some(language) = language(path) else {
        return Facts::default();
    };
    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return Facts::default();
    }
    let Some(tree) = parser.parse(source, None) else {
        return Facts::default();
    };
    let root = tree.root_node();
    if root.has_error() {
        return Facts::default();
    }
    let nodes = descendants(root);
    let mut facts = Facts::default();
    if matches!(
        super::extension(path).as_str(),
        "ts" | "tsx" | "mts" | "cts"
    ) {
        let functions = super::returns::Functions::collect(&nodes, source);
        facts = Facts::collect(root, source, &functions);
        super::typescript::check(
            path,
            source,
            &nodes,
            findings,
            &mut facts.pending,
            &functions,
        );
    }
    if !react {
        return facts;
    }
    let renderers = render_imports(&nodes, source);
    if !renderers.imported && !is_react_source(&nodes, source) {
        return facts;
    }
    for node in nodes {
        if is_function(&node) {
            check_component(path, source, node, findings);
        }
        if is_hook_call(node, source) {
            check_hook_context(path, source, node, &renderers, findings);
            check_hook_dependencies(path, source, node, findings);
        }
        if is_call(node) && call_name(node, source) == Some("map") {
            check_map_keys(path, source, node, findings);
        }
    }
    facts
}
fn check_component(path: &str, source: &str, node: Node<'_>, findings: &mut Vec<Finding>) {
    let scope = own_scope_nodes(node);
    if !function_has_jsx(&scope, source) {
        return;
    }
    if let Some(name) = function_name(node, source)
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && !is_hook_name(name)
        && scope.iter().any(|n| is_hook_call(*n, source))
    {
        findings.push(Finding::new(
            path,
            "react/component-name",
            line(node),
            "El nombre de un componente React debe iniciar con mayúscula.",
        ));
    }
    check_props_mutation(path, source, node, findings, &scope);
}

fn language(path: &str) -> Option<Language> {
    match Path::new(path)
        .extension()?
        .to_str()?
        .to_ascii_lowercase()
        .as_str()
    {
        "js" | "jsx" | "cjs" | "mjs" => Some(tree_sitter_javascript::LANGUAGE.into()),
        "ts" | "cts" | "mts" => Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
        "tsx" => Some(tree_sitter_typescript::LANGUAGE_TSX.into()),
        _ => None,
    }
}

fn descendants(root: Node<'_>) -> Vec<Node<'_>> {
    preorder(root, false)
}

fn own_scope_nodes(root: Node<'_>) -> Vec<Node<'_>> {
    preorder(root, true)
}

// Keep punctuation and source order. A cursor avoids repeated indexed
// lookups for wide lists, and never walks siblings outside this subtree.
fn preorder(root: Node<'_>, local: bool) -> Vec<Node<'_>> {
    let mut nodes = Vec::new();
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if !local || node.start_byte() == root.start_byte() || !is_function(&node) {
            nodes.push(node);
            if cursor.goto_first_child() {
                continue;
            }
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return nodes;
            }
        }
    }
}

pub(super) fn node_text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    source
        .get(node.start_byte()..node.end_byte())
        .unwrap_or_default()
}

fn line(node: Node<'_>) -> usize {
    node.start_position().row + 1
}

fn is_function(node: &Node<'_>) -> bool {
    matches!(
        node.kind(),
        "function_declaration"
            | "function_expression"
            | "generator_function"
            | "generator_function_declaration"
            | "arrow_function"
            | "method_definition"
    )
}

fn is_jsx(node: &Node<'_>) -> bool {
    matches!(
        node.kind(),
        "jsx_element" | "jsx_self_closing_element" | "jsx_fragment"
    )
}

fn function_name<'a>(function: Node<'_>, source: &'a str) -> Option<&'a str> {
    if let Some(name) = function.child_by_field_name("name") {
        return Some(node_text(name, source));
    }
    let parent = function.parent()?;
    let name = match parent.kind() {
        "variable_declarator" => parent.child_by_field_name("name"),
        "assignment_expression" => parent.child_by_field_name("left"),
        _ => None,
    }?;
    Some(node_text(name, source))
}

fn function_has_jsx(scope: &[Node<'_>], source: &str) -> bool {
    scope.iter().any(|node| {
        is_jsx(node)
            || (is_call(*node)
                && call_name(*node, source) == Some("map")
                && map_callback(*node).is_some_and(|callback| !jsx_roots(callback).is_empty()))
    })
}

fn is_react_source(nodes: &[Node<'_>], source: &str) -> bool {
    nodes.iter().any(|node| {
        is_jsx(node)
            || (matches!(node.kind(), "string" | "string_fragment")
                && node_text(*node, source)
                    .trim_matches(['\'', '"', '`'])
                    .eq("react"))
    })
}

fn is_call(node: Node<'_>) -> bool {
    matches!(node.kind(), "call_expression" | "optional_call_expression")
}

fn call_name<'a>(call: Node<'_>, source: &'a str) -> Option<&'a str> {
    let callee = call
        .child_by_field_name("function")
        .or_else(|| call.named_child(0))?;
    if callee.kind() == "identifier" {
        return Some(node_text(callee, source));
    }
    let property = callee
        .child_by_field_name("property")
        .or_else(|| callee.named_child(callee.named_child_count().saturating_sub(1)))?;
    Some(node_text(property, source))
}

fn is_hook_name(name: &str) -> bool {
    name.strip_prefix("use")
        .and_then(|suffix| suffix.chars().next())
        .is_some_and(|first| first.is_ascii_uppercase() || first.is_ascii_digit())
}

fn is_hook_call(node: Node<'_>, source: &str) -> bool {
    if !is_call(node) {
        return false;
    }
    let Some(name) = call_name(node, source).filter(|name| is_hook_name(name)) else {
        return false;
    };
    // Do not disable unrelated namespaced hooks.
    !(matches!(name, "useFakeTimers" | "useRealTimers")
        && node
            .child_by_field_name("function")
            .and_then(|callee| callee.child_by_field_name("object"))
            .is_some_and(|object| matches!(node_text(object, source), "jest" | "vi")))
}

#[derive(Default)]
struct Renderers<'s> {
    imported: bool,
    direct: HashSet<&'s str>,
    namespaces: HashSet<&'s str>,
}

fn render_imports<'s>(nodes: &[Node<'_>], source: &'s str) -> Renderers<'s> {
    let mut names = Renderers::default();
    if !["renderHook", "memo", "forwardRef"]
        .iter()
        .any(|name| source.contains(name))
    {
        return names;
    }
    for &node in nodes {
        if node.kind() == "import_specifier"
            && let Some(name) = renderer_name(node, source)
        {
            names.direct.insert(name);
        }
        if node.kind() == "import_statement"
            && let Some(name) = react_namespace(node, source)
        {
            names.namespaces.insert(name);
        }
    }
    names.imported = !names.direct.is_empty() || !names.namespaces.is_empty();
    if !names.imported {
        return names;
    }
    for name in nodes.iter().filter_map(|n| binding_name(*n, source)) {
        names.direct.remove(name);
        names.namespaces.remove(name);
    }
    names
}

fn react_namespace<'s>(statement: Node<'_>, source: &'s str) -> Option<&'s str> {
    let module = node_text(statement.child_by_field_name("source")?, source);
    if !matches!(module, "'react'" | "\"react\"") || statement.child(1)?.kind() == "type" {
        return None;
    }
    let first = statement.named_child(0)?.named_child(0)?;
    match first.kind() {
        "identifier" => Some(node_text(first, source)),
        "namespace_import" => Some(node_text(first.named_child(0)?, source)),
        _ => None,
    }
}

fn renderer_name<'s>(spec: Node<'_>, source: &'s str) -> Option<&'s str> {
    let statement = spec.parent()?.parent()?.parent()?;
    let module = node_text(statement.child_by_field_name("source")?, source);
    if statement.child(1)?.kind() == "type" || spec.child(0)?.kind() == "type" {
        return None;
    }
    let name = spec.child_by_field_name("name")?;
    let known = match module.trim_matches(['\'', '"']) {
        "@testing-library/react"
        | "@testing-library/react-hooks"
        | "react-hooks-testing-library" => node_text(name, source) == "renderHook",
        "react" => matches!(node_text(name, source), "memo" | "forwardRef"),
        _ => false,
    };
    known.then(|| node_text(spec.child_by_field_name("alias").unwrap_or(name), source))
}

fn binding_name<'s>(node: Node<'_>, source: &'s str) -> Option<&'s str> {
    let field = match node.kind() {
        "variable_declarator"
        | "function_declaration"
        | "function_expression"
        | "class_declaration" => "name",
        "arrow_function" | "catch_clause" => "parameter",
        "required_parameter" | "optional_parameter" => "pattern",
        "pair_pattern" => "value",
        "assignment_pattern" => "left",
        "shorthand_property_identifier_pattern" => return Some(node_text(node, source)),
        "identifier"
            if node.parent().is_some_and(|p| {
                matches!(
                    p.kind(),
                    "formal_parameters" | "array_pattern" | "rest_pattern"
                )
            }) =>
        {
            return Some(node_text(node, source));
        }
        _ => return None,
    };
    Some(node_text(node.child_by_field_name(field)?, source))
}

fn rendered(function: Node<'_>, source: &str, names: &Renderers<'_>) -> bool {
    let Some(args) = function.parent().filter(|n| n.kind() == "arguments") else {
        return false;
    };
    args.named_child(0) == Some(function)
        && args
            .parent()
            .filter(|n| is_call(*n))
            .and_then(|n| n.child_by_field_name("function"))
            .is_some_and(|f| match f.kind() {
                "identifier" => names.direct.contains(node_text(f, source)),
                "member_expression" => {
                    f.child_by_field_name("object")
                        .is_some_and(|n| names.namespaces.contains(node_text(n, source)))
                        && f.child_by_field_name("property")
                            .is_some_and(|n| matches!(node_text(n, source), "memo" | "forwardRef"))
                }
                _ => false,
            })
}

fn function_owner(node: Node<'_>) -> Option<Node<'_>> {
    let mut current = Some(node);
    while let Some(candidate) = current {
        if is_function(&candidate) {
            return Some(candidate);
        }
        current = candidate.parent();
    }
    None
}

fn is_component_or_hook(function: Node<'_>, source: &str) -> bool {
    let Some(name) = function_name(function, source) else {
        return false;
    };
    name.chars()
        .next()
        .is_some_and(|first| first.is_ascii_uppercase())
        || is_hook_name(name)
}

fn check_hook_context(
    path: &str,
    source: &str,
    call: Node<'_>,
    renderers: &Renderers<'_>,
    findings: &mut Vec<Finding>,
) {
    let owner = function_owner(call);
    let valid_owner =
        owner.is_some_and(|o| is_component_or_hook(o, source) || rendered(o, source, renderers));
    if !valid_owner {
        findings.push(Finding::new(
            path,
            "react/hook-context",
            line(call),
            "Los hooks de React deben invocarse directamente desde un componente o hook personalizado.",
        ));
    }
    if has_conditional_ancestor(call, owner) {
        findings.push(Finding::new(
            path,
            "react/hook-order",
            line(call),
            "Los hooks de React no deben invocarse dentro de condiciones, bucles o bloques try.",
        ));
    }
}

fn has_conditional_ancestor(call: Node<'_>, owner: Option<Node<'_>>) -> bool {
    let Some(owner) = owner else {
        return false;
    };
    let mut current = call.parent();
    while let Some(node) = current {
        if node.start_byte() == owner.start_byte() {
            return false;
        }
        if matches!(
            node.kind(),
            "if_statement"
                | "for_statement"
                | "for_in_statement"
                | "while_statement"
                | "do_statement"
                | "switch_statement"
                | "conditional_expression"
                | "ternary_expression"
                | "try_statement"
                | "catch_clause"
        ) || (node.kind() == "binary_expression"
            && (0..node.child_count()).any(|index| {
                node.child(index)
                    .is_some_and(|child| matches!(child.kind(), "&&" | "||"))
            }))
        {
            return true;
        }
        current = node.parent();
    }
    false
}

fn first_parameter(function: Node<'_>) -> Option<Node<'_>> {
    if let Some(parameter) = function.child_by_field_name("parameter") {
        return Some(parameter);
    }
    function
        .child_by_field_name("parameters")
        .and_then(|parameters| parameters.named_child(0))
}

fn simple_parameter_name(function: Node<'_>, source: &str) -> Option<String> {
    let parameter = first_parameter(function)?;
    let parameter = if parameter.kind() == "required_parameter" {
        parameter.child_by_field_name("pattern")?
    } else {
        parameter
    };
    (parameter.kind() == "identifier").then(|| node_text(parameter, source).to_owned())
}

fn base_identifier<'a>(mut node: Node<'_>, source: &'a str) -> Option<&'a str> {
    while matches!(
        node.kind(),
        "member_expression" | "subscript_expression" | "optional_member_expression"
    ) {
        node = node.child_by_field_name("object")?;
    }
    (node.kind() == "identifier").then(|| node_text(node, source))
}

fn assignment_target(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        "assignment_expression" | "augmented_assignment_expression" => node
            .child_by_field_name("left")
            .or_else(|| node.named_child(0)),
        "update_expression" => node.named_child(0),
        _ => None,
    }
}

fn check_props_mutation(
    path: &str,
    source: &str,
    function: Node<'_>,
    findings: &mut Vec<Finding>,
    scope: &[Node<'_>],
) {
    let Some(parameter) = simple_parameter_name(function, source) else {
        return;
    };
    let mutated = scope.iter().any(|node| {
        assignment_target(*node).is_some_and(|target| {
            matches!(
                target.kind(),
                "member_expression" | "subscript_expression" | "optional_member_expression"
            ) && base_identifier(target, source) == Some(parameter.as_str())
        })
    });
    if mutated {
        findings.push(Finding::new(
            path,
            "react/props-mutation",
            line(function),
            "No se deben mutar las props recibidas por un componente React.",
        ));
    }
}

fn state_bindings(function: Node<'_>, source: &str) -> Vec<String> {
    let mut bindings = Vec::new();
    for node in own_scope_nodes(function) {
        if node.kind() != "variable_declarator" {
            continue;
        }
        let Some(value) = node.child_by_field_name("value") else {
            continue;
        };
        if !is_call(value)
            || !call_name(value, source)
                .is_some_and(|name| matches!(name, "useState" | "useReducer"))
        {
            continue;
        }
        let Some(pattern) = node.child_by_field_name("name") else {
            continue;
        };
        if pattern.kind() == "array_pattern"
            && let Some(state) = pattern.named_child(0)
            && state.kind() == "identifier"
        {
            bindings.push(node_text(state, source).to_owned());
        }
    }
    bindings
}

fn dependency_array(call: Node<'_>) -> Option<Node<'_>> {
    let arguments = call.child_by_field_name("arguments")?;
    let dependencies = arguments.named_child(1)?;
    (dependencies.kind() == "array").then_some(dependencies)
}

fn local_names(function: Node<'_>, source: &str) -> HashSet<String> {
    own_scope_nodes(function)
        .into_iter()
        .filter_map(|node| match node.kind() {
            "variable_declarator" => node.child_by_field_name("name"),
            "required_parameter" | "optional_parameter" => node
                .child_by_field_name("pattern")
                .or_else(|| node.named_child(0)),
            "formal_parameters" => Some(node),
            _ => None,
        })
        .flat_map(descendants)
        .filter(|node| node.kind() == "identifier")
        .map(|node| node_text(node, source).to_owned())
        .collect()
}

fn check_hook_dependencies(path: &str, source: &str, call: Node<'_>, findings: &mut Vec<Finding>) {
    if !matches!(
        call_name(call, source),
        Some("useEffect" | "useLayoutEffect" | "useInsertionEffect" | "useMemo" | "useCallback")
    ) {
        return;
    }
    let Some(owner) = function_owner(call) else {
        return;
    };
    let states = state_bindings(owner, source);
    if states.is_empty() {
        return;
    }
    let Some(arguments) = call.child_by_field_name("arguments") else {
        return;
    };
    let Some(callback) = arguments.named_child(0) else {
        return;
    };
    let Some(dependencies) = dependency_array(call) else {
        return;
    };
    let dependency_nodes = descendants(dependencies);
    if dependency_nodes
        .iter()
        .any(|node| node.kind() == "spread_element")
    {
        return;
    }
    let dependency_names = dependency_nodes
        .iter()
        .filter(|node| node.kind() == "identifier")
        .map(|node| node_text(*node, source))
        .collect::<HashSet<_>>();
    let locals = if is_function(&callback) {
        local_names(callback, source)
    } else {
        HashSet::new()
    };
    let referenced = descendants(callback).iter().any(|node| {
        node.kind() == "identifier"
            && states.iter().any(|state| {
                node_text(*node, source) == state
                    && !locals.contains(state)
                    && !dependency_names.contains(state.as_str())
            })
    });
    if referenced {
        findings.push(Finding::new(
            path,
            "react/missing-state-dependency",
            line(call),
            "El array de dependencias omite estado de React utilizado en el callback.",
        ));
    }
}

fn map_callback(call: Node<'_>) -> Option<Node<'_>> {
    call.child_by_field_name("arguments")?.named_child(0)
}

fn jsx_roots(callback: Node<'_>) -> Vec<Node<'_>> {
    let mut roots = Vec::new();
    let mut pending = vec![callback];
    while let Some(node) = pending.pop() {
        if node.start_byte() != callback.start_byte() && is_function(&node) {
            continue;
        }
        if is_jsx(&node) {
            roots.push(node);
            continue;
        }
        for index in (0..node.child_count()).rev() {
            if let Some(child) = node.child(index) {
                pending.push(child);
            }
        }
    }
    roots
}

fn has_key_attribute(jsx: Node<'_>, source: &str) -> bool {
    if jsx.kind() == "jsx_fragment" {
        return false;
    }
    let opening_kind = if jsx.kind() == "jsx_self_closing_element" {
        "jsx_self_closing_element"
    } else {
        "jsx_opening_element"
    };
    let opening = if jsx.kind() == opening_kind {
        Some(jsx)
    } else {
        descendants(jsx)
            .into_iter()
            .find(|node| node.kind() == opening_kind)
    };
    opening.is_some_and(|opening| {
        descendants(opening).iter().any(|node| {
            node.kind() == "jsx_attribute"
                && node
                    .child_by_field_name("name")
                    .or_else(|| node.named_child(0))
                    .is_some_and(|name| node_text(name, source) == "key")
        })
    })
}

fn check_map_keys(path: &str, source: &str, call: Node<'_>, findings: &mut Vec<Finding>) {
    let Some(callback) = map_callback(call) else {
        return;
    };
    for jsx in jsx_roots(callback) {
        if !has_key_attribute(jsx, source) {
            findings.push(Finding::new(
                path,
                "react/missing-key",
                line(jsx),
                "Cada elemento JSX devuelto desde map debe incluir una prop key estable.",
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(source: &str, path: &str) -> Vec<String> {
        let mut findings = Vec::new();
        scan(path, source, &mut findings);
        findings.into_iter().map(|finding| finding.rule).collect()
    }

    #[test]
    fn reports_component_hook_props_key_and_dependency_issues() {
        let source = r#"
import { useEffect, useState } from "react";
function button(props) {
  const [count, setCount] = useState(0);
  if (props.enabled) useEffect(() => console.log(count), []);
  props.label = "changed";
  return props.items.map(item => <li>{item.label}</li>);
}
function helper() { useState(0); }
"#;
        let found = rules(source, "src/button.tsx");
        for expected in [
            "react/component-name",
            "react/hook-order",
            "react/props-mutation",
            "react/missing-key",
            "react/missing-state-dependency",
            "react/hook-context",
        ] {
            assert!(
                found.iter().any(|rule| rule == expected),
                "{expected}: {found:?}"
            );
        }
    }

    #[test]
    fn accepts_top_level_hooks_stable_keys_and_listed_state() {
        let source = r#"
import { useEffect, useState } from "react";
function Counter({ items }) {
  const [count, setCount] = useState(0);
  useEffect(() => { console.log(count); }, [count]);
  return items.map(item => <li key={item.id}>{item.label}</li>);
}
"#;
        assert!(rules(source, "src/counter.tsx").is_empty());
    }

    #[test]
    fn imported_render_hook_callback_is_context_but_keeps_order_check() {
        let source = r#"
import { renderHook as mountHook } from "@testing-library/react";
import { useState } from "react";
mountHook(() => {
  if (enabled) useState(0);
});
"#;
        let found = rules(source, "src/form.test.tsx");
        assert!(
            !found.iter().any(|rule| rule == "react/hook-context"),
            "{found:?}"
        );
        assert_eq!(
            found
                .iter()
                .filter(|rule| rule.as_str() == "react/hook-order")
                .count(),
            1,
            "{found:?}"
        );
    }

    #[test]
    fn render_hook_name_without_trusted_import_is_not_exempt() {
        let source = r#"
import React from "react";
function renderHook(callback) { return callback(); }
renderHook(() => useForm());
"#;
        let found = rules(source, "src/form.test.tsx");
        assert!(
            found.iter().any(|rule| rule == "react/hook-context"),
            "{found:?}"
        );
    }

    #[test]
    fn shadowed_render_hook_alias_is_not_exempt() {
        let source = r#"
import { renderHook as mountHook } from "@testing-library/react";
import React from "react";
function test(mountHook) { mountHook(() => useForm()); }
"#;
        let found = rules(source, "src/form.test.tsx");
        assert!(
            found.iter().any(|rule| rule == "react/hook-context"),
            "{found:?}"
        );
    }

    #[test]
    fn timer_methods_are_not_react_hooks_and_other_hook_violations_remain() {
        let source = r#"
import React from "react";
function helper() {
  jest.useFakeTimers();
  React.useState(0);
}
"#;
        let found = rules(source, "src/form.test.tsx");
        assert_eq!(
            found
                .iter()
                .filter(|rule| rule.as_str() == "react/hook-context")
                .count(),
            1,
            "{found:?}"
        );
    }

    #[test]
    fn only_direct_render_callback_is_a_hook_context() {
        let source = r#"import {renderHook} from '@testing-library/react';
renderHook(()=>{useState(); queue(()=>useForm());},()=>useWatch());"#;
        assert_eq!(
            rules(source, "suite.tsx"),
            ["react/hook-context", "react/hook-context"]
        );
    }

    #[test]
    fn react_wrappers_require_verified_binding() {
        let source = r#"import R, {memo as wrap} from 'react';
R.forwardRef(()=>useForm());
wrap(()=>useForm());
other.memo(()=>useForm());"#;
        assert_eq!(rules(source, "fixture.tsx"), ["react/hook-context"]);
    }

    #[test]
    fn destructured_render_hook_shadow_is_not_exempt() {
        let source = r#"
import { renderHook as mountHook } from "@testing-library/react";
function test({ mountHook }) { mountHook(() => useForm()); }
"#;
        let found = rules(source, "src/form.test.tsx");
        assert!(
            found.iter().any(|rule| rule == "react/hook-context"),
            "{found:?}"
        );
    }

    #[test]
    fn ignores_non_react_paths_and_unsupported_syntax() {
        assert!(rules("useThing();", "src/file.css").is_empty());
        assert!(rules("const value = 1;", "src/file.vue").is_empty());
    }
}
