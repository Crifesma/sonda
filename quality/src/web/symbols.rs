//! Re-link cached syntax facts on every run. No inferred mutation or runtime calls.
use super::{Finding, assertions::RULE, react::node_text};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
pub(super) struct Facts {
    pub(super) pending: Vec<usize>,
    exported: HashMap<String, Option<String>>,
    forwards: HashMap<String, Option<(String, String)>>,
    imports: HashMap<String, Option<(String, String)>>,
    uses: Vec<(String, Option<String>, usize)>,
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
        self.uses.retain(|(_, target, _)| target.is_some());
        out.extend(self.pending.iter().map(|line| {
            Finding::new(
                path,
                RULE,
                *line,
                "Con strictNullChecks desactivado, esta aserción no elimina la nulabilidad.",
            )
        }));
    }

    pub(super) fn collect(root: Node<'_>, text: &str) -> Self {
        let mut facts = Self::default();
        let mut cursor = root.walk();
        for node in root.named_children(&mut cursor) {
            match node.kind() {
                "export_statement" => facts.export(node, text),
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
            let needed: HashSet<_> = facts.uses.iter().map(|u| u.0.as_str()).collect();
            facts
                .imports
                .retain(|name, _| needed.contains(name.as_str()));
            facts.uses.retain(|u| facts.imports.contains_key(&u.0));
        }
        facts
    }

    fn export(&mut self, node: Node<'_>, text: &str) {
        if node.child_by_field_name("source").is_some() {
            self.import(node, text);
            return;
        }
        let Some(decl) = node.child_by_field_name("declaration") else {
            return;
        };
        if decl.kind() != "lexical_declaration" || decl.child(0).is_none_or(|n| n.kind() != "const")
        {
            return;
        }
        let mut cursor = decl.walk();
        for var in decl.named_children(&mut cursor) {
            if let Some((id, ty)) = typed_const(var, text) {
                unique(&mut self.exported, id, ty.to_owned());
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

fn typed_const<'a>(var: Node<'_>, text: &'a str) -> Option<(&'a str, &'a str)> {
    let name = var.child_by_field_name("name")?;
    let ty = var.child_by_field_name("type")?.named_child(0)?;
    let actual = super::typescript::literal_type(var.child_by_field_name("value")?, text)?;
    (name.kind() == "identifier" && node_text(ty, text) == actual)
        .then(|| (node_text(name, text), actual))
}

fn usage(node: Node<'_>, text: &str) -> Option<(String, Option<String>, usize)> {
    let ty = match node.kind() {
        "as_expression" => {
            Some(super::assertions::primitive(node.named_child(1)?, text)?.to_owned())
        }
        "non_null_expression" => None,
        _ => return None,
    };
    let value = node.named_child(0)?;
    (value.kind() == "identifier").then(|| {
        (
            node_text(value, text).into(),
            ty,
            node.end_position().row + 1,
        )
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
) -> Option<&'a str> {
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
        for (name, ty, line) in &facts.uses {
            let Some(Some((module, original))) = facts.imports.get(name) else {
                continue;
            };
            let Some(actual) = follow(files, &inventory, path, module, original) else {
                continue;
            };
            if ty.as_ref().is_none_or(|t| t == actual) {
                out.push(Finding::new(
                    path,
                    RULE,
                    *line,
                    "La constante importada ya tiene el tipo primitivo indicado.",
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
