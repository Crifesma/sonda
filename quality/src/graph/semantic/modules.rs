//! Resolve explicit relative named re-exports from the existing Oxc program.
use super::{Index, Source, SourceLanguage};
use crate::graph::Edge;
use oxc_ast::ast::{Declaration, ImportDeclarationSpecifier, Program, Statement};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Default, Debug, Serialize, Deserialize)]
pub(super) struct Facts {
    imports: Vec<(usize, String, String)>,
    exports: Vec<String>,
    reexports: Vec<Reexport>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Reexport {
    module: String,
    imported: String,
    exported: String,
}

impl Facts {
    /// Collect module facts from the already parsed Oxc program.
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
                Statement::ExportFromDeclaration(d)
                    if !d.export_kind.is_type() && d.source.value.starts_with('.') =>
                {
                    let module = d.source.value.as_str().unwrap_or_default().to_owned();
                    for spec in &d.specifiers {
                        if spec.export_kind.is_type() {
                            continue;
                        }
                        facts.reexports.push(Reexport {
                            module: module.clone(),
                            imported: spec.local.name().to_string(),
                            exported: spec.exported.name().to_string(),
                        });
                    }
                }
                _ => {}
            }
        }
        facts
    }
}

#[derive(Clone, Debug)]
enum ExportTarget {
    Function,
    Reexport { module: String, imported: String },
}

#[derive(Default)]
pub(super) struct Calls {
    // Keep all declarations per exported name. More than one declaration is
    // ambiguous and must not produce a call edge.
    exports: HashMap<(String, String), Vec<ExportTarget>>,
    pending: HashSet<(String, String, String, usize)>,
}

impl Calls {
    pub(super) fn add(&mut self, source: &Source, index: &Index) {
        for name in &index.modules.exports {
            self.exports
                .entry((source.path.clone(), name.clone()))
                .or_default()
                .push(ExportTarget::Function);
        }
        for reexport in &index.modules.reexports {
            self.exports
                .entry((source.path.clone(), reexport.exported.clone()))
                .or_default()
                .push(ExportTarget::Reexport {
                    module: reexport.module.clone(),
                    imported: reexport.imported.clone(),
                });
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

    /// Resolve calls against the complete source path inventory. The caller in
    /// `semantic::publish` must pass the same `sources` slice used by `add`.
    pub(super) fn resolve(self, sources: &[Source], edges: &mut Vec<Edge>) {
        let mut path_counts = HashMap::<String, usize>::new();
        for source in sources {
            *path_counts.entry(source.path.clone()).or_default() += 1;
        }
        let paths = path_counts.keys().cloned().collect::<HashSet<_>>();
        let oxc_paths = sources
            .iter()
            .filter(|source| is_oxc_source(source.language))
            .map(|source| source.path.as_str())
            .collect::<HashSet<_>>();

        for (src, module, name, line) in self.pending {
            if path_counts.get(&src) != Some(&1) || !oxc_paths.contains(src.as_str()) {
                continue;
            }
            let Some(first) = crate::graph::resolve_module(&src, &module, &paths) else {
                continue;
            };
            if first == src
                || path_counts.get(&first) != Some(&1)
                || !oxc_paths.contains(first.as_str())
            {
                continue;
            }
            let Some((dst, symbol, indirect)) =
                resolve_export(first, name, &paths, &oxc_paths, &self.exports)
            else {
                continue;
            };
            if dst == src {
                continue;
            }
            edges.push(Edge {
                src,
                dst,
                symbol,
                line,
                kind: "calls_function".into(),
                evidence: if indirect {
                    "Oxc named import through unique relative re-exports"
                } else {
                    "Oxc named import and direct function export"
                }
                .into(),
            });
        }
    }
}

/// Follow exactly one named export fact at each hop. Cycles, unresolved or
/// ambiguous module paths, unsupported export forms, and non-function leaves
/// all return no target.
fn resolve_export(
    mut path: String,
    mut name: String,
    paths: &HashSet<String>,
    oxc_paths: &HashSet<&str>,
    exports: &HashMap<(String, String), Vec<ExportTarget>>,
) -> Option<(String, String, bool)> {
    let mut visited = HashSet::new();
    loop {
        if visited.len() >= 32 || !visited.insert((path.clone(), name.clone())) {
            return None;
        }
        let entries = exports.get(&(path.clone(), name.clone()))?;
        if entries.len() != 1 {
            return None;
        }
        match &entries[0] {
            ExportTarget::Function => return Some((path, name, visited.len() > 1)),
            ExportTarget::Reexport { module, imported } => {
                let next = crate::graph::resolve_module(&path, module, paths)?;
                if !oxc_paths.contains(next.as_str()) {
                    return None;
                }
                path = next;
                name = imported.clone();
            }
        }
    }
}

fn is_oxc_source(language: SourceLanguage) -> bool {
    matches!(
        language,
        SourceLanguage::JavaScript | SourceLanguage::TypeScript | SourceLanguage::Tsx
    )
}

#[test]
fn aliases_respect_shadowing_and_runtime_roles() {
    let files = [
        (
            "a.ts",
            "import {get as load} from './b';\nload();\nfunction local(load:()=>void){load()}\nconst copy=load;",
        ),
        ("b.ts", "export function get(){}"),
    ];
    let (calls, sources) = analyzed(&files);
    let mut edges = Vec::new();
    calls.resolve(&sources, &mut edges);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].line, 2);
    assert_eq!(edges[0].symbol, "get");
    assert_eq!(edges[0].dst, "b.ts");
}

#[test]
fn follows_renamed_exports_across_relative_modules_to_direct_function() {
    let files = [
        (
            "app/main.ts",
            "import {start as run} from './barrel';\nrun();",
        ),
        ("app/barrel.ts", "export {lookup as start} from './middle';"),
        ("app/middle.ts", "export {get as lookup} from './library';"),
        ("app/library.ts", "export function get(){}"),
    ];
    let (calls, sources) = analyzed(&files);
    let mut edges = Vec::new();
    calls.resolve(&sources, &mut edges);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].src, "app/main.ts");
    assert_eq!(edges[0].dst, "app/library.ts");
    assert_eq!(edges[0].symbol, "get");
    assert_eq!(edges[0].line, 2);
}

#[test]
fn cycles_do_not_resolve_to_a_function() {
    let files = [
        ("app/main.ts", "import {run} from './first';\nrun();"),
        ("app/first.ts", "export {run} from './second';"),
        ("app/second.ts", "export {run} from './first';"),
    ];
    let (calls, sources) = analyzed(&files);
    let mut edges = Vec::new();
    calls.resolve(&sources, &mut edges);
    assert!(edges.is_empty());
}

#[test]
fn duplicate_named_reexports_are_ambiguous() {
    let files = [
        ("app/main.ts", "import {run} from './barrel';\nrun();"),
        (
            "app/barrel.ts",
            "export {run} from './first';\nexport {run} from './second';",
        ),
        ("app/first.ts", "export function run(){}"),
        ("app/second.ts", "export function run(){}"),
    ];
    let (calls, sources) = analyzed(&files);
    let mut edges = Vec::new();
    calls.resolve(&sources, &mut edges);
    assert!(edges.is_empty());
}

#[test]
fn ambiguous_module_resolution_is_rejected() {
    let files = [
        ("app/main.ts", "import {run} from './barrel';\nrun();"),
        ("app/barrel.ts", "export {run} from './library';"),
        ("app/barrel/index.ts", "export {run} from '../library';"),
        ("app/library.ts", "export function run(){}"),
    ];
    let (calls, sources) = analyzed(&files);
    let mut edges = Vec::new();
    calls.resolve(&sources, &mut edges);
    assert!(edges.is_empty());
}

#[test]
fn type_only_imports_and_reexports_do_not_create_call_edges() {
    let files = [
        (
            "app/main.ts",
            "import {run} from './typed';\nrun();\nimport type {run as typeRun} from './library';\ntypeRun();",
        ),
        (
            "app/typed.ts",
            "export type {run} from './library';\nexport {type run as typedRun} from './library';",
        ),
        ("app/library.ts", "export function run(){}"),
    ];
    let (calls, sources) = analyzed(&files);
    let mut edges = Vec::new();
    calls.resolve(&sources, &mut edges);
    assert!(edges.is_empty());
}

#[cfg(test)]
fn analyzed(files: &[(&str, &str)]) -> (Calls, Vec<Source>) {
    let mut calls = Calls::default();
    let mut sources = Vec::new();
    for (path, text) in files {
        let source = Source {
            path: (*path).to_owned(),
            hash: String::new(),
            text: (*text).to_owned(),
            language: SourceLanguage::TypeScript,
        };
        if let Some(index) = super::analyze(path, text) {
            calls.add(&source, &index);
        }
        sources.push(source);
    }
    (calls, sources)
}
