//! Re-link cached syntax facts on every run. No inferred mutation or runtime calls.
use super::returns::Functions;
use super::{Finding, assertions::RULE, react::node_text};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Evidence {
    primitive: String,
    callable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Usage {
    name: String,
    target: Option<String>,
    line: usize,
    call: bool,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
pub(super) struct Facts {
    pub(super) pending: Vec<usize>,
    exported: HashMap<String, Option<Evidence>>,
    forwards: HashMap<String, Option<(String, String)>>,
    imports: HashMap<String, Option<(String, String)>>,
    uses: Vec<Usage>,
}

fn unique<T>(map: &mut HashMap<String, Option<T>>, name: &str, value: T) {
    map.entry(name.into())
        .and_modify(|v| *v = None)
        .or_insert(Some(value));
}

impl Facts {
    pub(super) fn apply_loose(&mut self, path: &str, out: &mut Vec<Finding>) {
        // The syntax pass already recorded each postfix assertion, including
        // imports. Keep only casts for the cross-file pass.
        self.uses.retain(|usage| usage.target.is_some());
        out.extend(self.pending.iter().map(|line| {
            Finding::new(
                path,
                RULE,
                *line,
                "Con strictNullChecks desactivado, esta aserción no elimina la nulabilidad.",
            )
        }));
    }

    pub(super) fn collect(root: Node<'_>, text: &str, functions: &Functions<'_>) -> Self {
        let mut facts = Self::default();
        let mut cursor = root.walk();
        for node in root.named_children(&mut cursor) {
            match node.kind() {
                "export_statement" => facts.export(node, text, functions),
                "import_statement" => facts.import(node, text),
                "lexical_declaration" => facts.declarations(node, text),
                _ => (),
            }
        }
        // Cache only imports consulted by an assertion in this file. Keep
        // all typed exports because another file can start using them later.
        if facts.uses.is_empty() {
            facts.imports.clear();
        } else {
            let needed: HashSet<_> = facts.uses.iter().map(|u| u.name.as_str()).collect();
            facts
                .imports
                .retain(|name, _| needed.contains(name.as_str()));
            facts.uses.retain(|u| facts.imports.contains_key(&u.name));
        }
        facts
    }

    fn export(&mut self, node: Node<'_>, text: &str, functions: &Functions<'_>) {
        if node.child_by_field_name("source").is_some() {
            self.import(node, text);
            return;
        }
        let Some(decl) = node.child_by_field_name("declaration") else {
            return;
        };
        if decl.kind() == "function_declaration" {
            if let Some((name, ty)) = exported_result(node, decl, text, functions) {
                unique(
                    &mut self.exported,
                    name,
                    Evidence {
                        primitive: ty.into(),
                        callable: true,
                    },
                );
            }
            return;
        }
        if decl.kind() != "lexical_declaration" || decl.child(0).is_none_or(|n| n.kind() != "const")
        {
            return;
        }
        let mut cursor = decl.walk();
        for var in decl.named_children(&mut cursor) {
            if let Some((id, ty)) = typed_const(var, text) {
                unique(
                    &mut self.exported,
                    id,
                    Evidence {
                        primitive: ty.to_owned(),
                        callable: false,
                    },
                );
            }
        }
        self.declarations(decl, text);
    }
    fn import(&mut self, node: Node<'_>, text: &str) {
        let Some(module) = node.child_by_field_name("source") else {
            return;
        };
        let raw = node_text(module, text);
        let Some(path) = raw.get(1..raw.len().saturating_sub(1)) else {
            return;
        };
        if !(path.starts_with("./") || path.starts_with("../"))
            || node.child(1).is_some_and(|n| n.kind() == "type")
        {
            return;
        }
        let Some(clause) = node.named_child(0) else {
            return;
        };
        if clause.kind() == "export_clause" {
            Self::specifiers(&mut self.forwards, clause, text, path);
            return;
        }
        let mut cursor = clause.walk();
        for group in clause
            .named_children(&mut cursor)
            .filter(|n| n.kind() == "named_imports")
        {
            Self::specifiers(&mut self.imports, group, text, path);
        }
    }
    fn specifiers(
        bindings: &mut HashMap<String, Option<(String, String)>>,
        group: Node<'_>,
        text: &str,
        path: &str,
    ) {
        let mut cursor = group.walk();
        for spec in group.named_children(&mut cursor) {
            let Some(id) = spec.child_by_field_name("name") else {
                continue;
            };
            if spec.child(0).is_some_and(|n| n.kind() == "type") {
                continue;
            }
            let local = spec.child_by_field_name("alias").unwrap_or(id);
            unique(
                bindings,
                node_text(local, text),
                (path.into(), node_text(id, text).into()),
            );
        }
    }
    fn declarations(&mut self, decl: Node<'_>, text: &str) {
        let mut cursor = decl.walk();
        for var in decl.named_children(&mut cursor) {
            if let Some(value) = var
                .child_by_field_name("value")
                .and_then(|n| usage(n, text))
            {
                self.uses.push(value);
            }
        }
    }
}

fn exported_result<'a>(
    node: Node<'_>,
    decl: Node<'_>,
    text: &'a str,
    functions: &Functions<'a>,
) -> Option<(&'a str, &'a str)> {
    if node.child(1)? != decl {
        return None;
    }
    let name = node_text(decl.child_by_field_name("name")?, text);
    Some((name, functions.lookup(name, node.parent()?)?))
}

fn typed_const<'a>(var: Node<'_>, text: &'a str) -> Option<(&'a str, &'a str)> {
    let name = var.child_by_field_name("name")?;
    let ty = var.child_by_field_name("type")?.named_child(0)?;
    let actual = super::typescript::literal_type(var.child_by_field_name("value")?, text)?;
    (name.kind() == "identifier" && node_text(ty, text) == actual)
        .then(|| (node_text(name, text), actual))
}

fn usage(node: Node<'_>, text: &str) -> Option<Usage> {
    let ty = match node.kind() {
        "as_expression" => {
            Some(super::assertions::primitive(node.named_child(1)?, text)?.to_owned())
        }
        "non_null_expression" => None,
        _ => return None,
    };
    let value = node.named_child(0)?;
    let (name, call) = match value.kind() {
        "identifier" => (value, false),
        "call_expression" => (super::returns::call(value)?, true),
        _ => return None,
    };
    Some(Usage {
        name: node_text(name, text).into(),
        target: ty,
        line: node.end_position().row + 1,
        call,
    })
}

// Re-link on every publication. A depth budget also terminates cycles;
// no filesystem probing, package resolution or stale transitive cache.
fn follow<'a>(
    files: &'a HashMap<String, Facts>,
    inventory: &HashSet<String>,
    from: &str,
    module: &str,
    original: &str,
) -> Option<&'a Evidence> {
    let mut path = crate::graph::resolve_module(from, module, inventory)?;
    let mut name = original;
    for _ in 0..16 {
        let facts = files.get(&path)?;
        match (facts.exported.get(name), facts.forwards.get(name)) {
            (Some(Some(ty)), None) => return Some(ty),
            (None, Some(Some((next, remote)))) => {
                path = crate::graph::resolve_module(&path, next, inventory)?;
                name = remote;
            }
            _ => return None,
        }
    }
    None
}

pub(super) fn resolve(files: &HashMap<String, Facts>, paths: &[String], out: &mut Vec<Finding>) {
    if !files.values().any(|f| !f.uses.is_empty()) {
        return;
    }
    let inventory = paths.iter().cloned().collect::<HashSet<_>>();
    for (path, facts) in files {
        // Evidence is valid only for this inventory and this importer.
        // Cache misses too, but never persist them across edits.
        let mut linked = HashMap::new();
        for usage in &facts.uses {
            let Some(Some((module, original))) = facts.imports.get(&usage.name) else {
                continue;
            };
            let Some(actual) = linked
                .entry((module, original))
                .or_insert_with(|| follow(files, &inventory, path, module, original))
                .as_ref()
            else {
                continue;
            };
            if usage.call == actual.callable
                && usage.target.as_ref().is_none_or(|t| *t == actual.primitive)
            {
                out.push(Finding::new(
                    path,
                    RULE,
                    usage.line,
                    "La expresión importada ya tiene el tipo primitivo indicado.",
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::react::types_only;
    #[test]
    fn cache_keeps_only_relevant_imports() {
        let mut findings = Vec::new();
        let facts = types_only(
            "a.ts",
            "import { cost, tax } from './prices'; const n=cost as number; const x=local!;",
            &mut findings,
        );
        assert_eq!(facts.imports.len(), 1);
        assert!(facts.imports.contains_key("cost"));
        assert_eq!(facts.uses.len(), 1);
        assert_eq!(facts.pending, [1]);
    }

    #[test]
    fn aliases_require_unique_typed_exports() {
        let parse = |s| types_only("a.ts", s, &mut Vec::new());
        let consumer = parse(
            "import { amount as fee } from './price'; const x = fee as number; const y=fee!; const z=fee as string;",
        );
        let provider = parse("export const amount: number=42;");
        let files = HashMap::from([("price.ts".into(), provider), ("view.ts".into(), consumer)]);
        let mut out = vec![];
        let paths = vec!["price.ts".into(), "view.ts".into()];
        resolve(&files, &paths, &mut out);
        assert_eq!(out.len(), 2);
        out.clear();
        resolve(&files, &["price.ts".into(), "price.tsx".into()], &mut out);
        assert!(out.is_empty());
    }
}

#[test]
fn linked_call_requires_a_matching_named_function() {
    let parse = |s| super::react::types_only("a.ts", s, &mut Vec::new());
    let paths = vec![
        "lib.ts".to_string(),
        "index.ts".to_string(),
        "app.ts".to_string(),
    ];
    let mut files = HashMap::from([
        (
            paths[1].clone(),
            parse("export {price as rate} from './lib';"),
        ),
        (
            paths[2].clone(),
            parse(
                "import {rate as read} from './index';\nconst a=read() as number;\nconst b=read()!;\nconst c=read as number;\nconst d=read() as string;\nconst e=read?.()!;",
            ),
        ),
    ]);
    for (source, expected) in [
        ("export function price(){return 10;}", vec![2, 3]),
        ("export function price(){return 'ten';}", vec![3, 5]),
        ("export const price:number=10;", vec![4]),
        ("export default function price(){return 10;}", vec![]),
        ("export function price():number|null{return 10;}", vec![]),
        ("export function price(){return 10;}price=other;", vec![]),
    ] {
        files.insert(paths[0].clone(), parse(source));
        let mut out = vec![];
        resolve(&files, &paths, &mut out);
        assert_eq!(
            out.iter().map(|f| f.line).collect::<Vec<_>>(),
            expected,
            "{source}"
        );
    }
}
