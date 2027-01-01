//! Keep only explicit named runtime imports and direct function exports.
use super::{Index, Source};
use crate::graph::Edge;
use oxc_ast::ast::{Declaration, ImportDeclarationSpecifier, Program, Statement};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Default, Debug, Serialize, Deserialize)]
pub(super) struct Facts {
    imports: Vec<(usize, String, String)>,
    exports: Vec<String>,
}

impl Facts {
    pub(super) fn collect(program: &Program<'_>) -> Self {
        let mut facts = Self::default();
        for statement in &program.body {
            match statement {
                Statement::ImportDeclaration(d)
                    if !d.import_kind.is_type() && d.source.value.starts_with('.') =>
                {
                    for spec in d.specifiers.iter().flatten() {
                        let ImportDeclarationSpecifier::ImportSpecifier(s) = spec else {
                            continue;
                        };
                        if !s.import_kind.is_type()
                            && let Some(id) = s.local.symbol_id.get()
                        {
                            facts.imports.push((
                                id.index(),
                                d.source.value.as_str().unwrap_or_default().to_owned(),
                                s.imported.name().to_string(),
                            ));
                        }
                    }
                }
                Statement::ExportDeclaration(d) => {
                    if let Declaration::FunctionDeclaration(f) = &d.declaration
                        && f.body.is_some()
                        && let Some(id) = &f.id
                    {
                        facts.exports.push(id.name.to_string());
                    }
                }
                _ => {}
            }
        }
        facts
    }
}

#[derive(Default)]
pub(super) struct Calls {
    exports: HashSet<(String, String)>,
    pending: HashSet<(String, String, String, usize)>,
}

impl Calls {
    pub(super) fn add(&mut self, source: &Source, index: &Index) {
        for name in &index.modules.exports {
            self.exports.insert((source.path.clone(), name.clone()));
        }
        let breaks = std::cell::OnceCell::new();
        for (id, module, name) in &index.modules.imports {
            let Some(binding) = index.bindings.get(*id).filter(|b| b.kind == "import") else {
                continue;
            };
            for usage in binding.uses.iter().filter(|u| u.role == "call") {
                if source.text.is_char_boundary(usage.offset as usize) {
                    let lines = breaks.get_or_init(|| {
                        source
                            .text
                            .match_indices('\n')
                            .map(|(i, _)| i)
                            .collect::<Vec<_>>()
                    });
                    let line = 1 + lines.partition_point(|n| *n < usage.offset as usize);
                    self.pending
                        .insert((source.path.clone(), module.clone(), name.clone(), line));
                }
            }
        }
    }

    pub(super) fn resolve(self, edges: &mut Vec<Edge>) {
        let targets: HashMap<_, _> = edges
            .iter()
            .filter(|e| e.kind == "imports")
            .map(|e| ((e.src.clone(), e.symbol.clone()), e.dst.clone()))
            .collect();
        for (src, module, symbol, line) in self.pending {
            let Some(dst) = targets.get(&(src.clone(), module)) else {
                continue;
            };
            if dst != &src && self.exports.contains(&(dst.clone(), symbol.clone())) {
                edges.push(Edge {
                    src,
                    dst: dst.clone(),
                    symbol,
                    line,
                    kind: "calls_function".into(),
                    evidence: "Oxc named import and direct function export".into(),
                });
            }
        }
    }
}

#[test]
fn aliases_respect_shadowing_and_runtime_roles() {
    let mut calls = Calls::default();
    for (path, text) in [
        (
            "a.ts",
            "import {get as load} from './b';\nload();\nfunction local(load:()=>void){load()}\nconst copy=load;",
        ),
        ("b.ts", "export function get(){}"),
    ] {
        let index = super::analyze(path, text).unwrap();
        calls.add(
            &Source {
                path: path.into(),
                hash: String::new(),
                text: text.into(),
                language: super::SourceLanguage::TypeScript,
            },
            &index,
        );
    }
    let mut edges = vec![Edge {
        src: "a.ts".into(),
        dst: "b.ts".into(),
        kind: "imports".into(),
        line: 1,
        symbol: "./b".into(),
        evidence: String::new(),
    }];
    calls.resolve(&mut edges);
    assert_eq!(edges.len(), 2);
    assert_eq!(edges[1].line, 2);
    assert_eq!(edges[1].symbol, "get");
}
