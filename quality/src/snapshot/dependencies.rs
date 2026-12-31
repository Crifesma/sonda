//! Project boundaries, not observed calls, are the safe unit for Roslyn reuse.
//! Incomplete call graphs cannot rule out overload or partial-type changes.
use super::{DIAGNOSTICS, GRAPH, Manifest, Summary, batch, cached, evaluate, hash, results};
use crate::graph::hex_digest;
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

const API: &str = "reference.dll";

struct Entry {
    folder: PathBuf,
    pending: Option<tempfile::TempDir>,
    summary: Summary,
    hashes: [String; 2],
}

impl Entry {
    fn path(&self) -> &Path {
        self.pending.as_ref().map_or(&self.folder, |dir| dir.path())
    }

    fn verify(&self) -> Result<()> {
        ensure!(
            results(self.path())? == self.hashes,
            "Resultados modificados"
        );
        if let Some(digest) = &self.summary.metadata {
            ensure!(
                hash(&self.path().join(API))? == *digest,
                "Referencia modificada"
            );
        }
        Ok(())
    }
}

pub(super) struct Plan {
    entries: BTreeMap<usize, Entry>,
    order: Vec<usize>,
    outputs: BTreeMap<PathBuf, usize>,
    keys: Vec<String>,
    changed: BTreeSet<usize>,
}

pub(super) fn order(edges: &[BTreeSet<usize>]) -> Result<Vec<usize>> {
    let mut pending = edges.to_vec();
    let mut result = Vec::new();
    let mut ready = Vec::new();
    for (id, refs) in pending.iter().enumerate() {
        if refs.is_empty() {
            ready.push(id);
        }
    }
    while let Some(id) = ready.pop() {
        result.push(id);
        for (consumer, refs) in pending.iter_mut().enumerate() {
            if refs.remove(&id) && refs.is_empty() {
                ready.push(consumer);
            }
        }
    }
    ensure!(
        result.len() == edges.len(),
        "Ciclo en las referencias entre proyectos"
    );
    Ok(result)
}

pub(super) fn project_path(p: &super::Project) -> PathBuf {
    p.folder.join(format!("{}.csproj", p.name))
}

fn check_declared(m: &Manifest, edges: &[BTreeSet<usize>]) -> Result<()> {
    let mut paths = BTreeMap::new();
    for (id, p) in m.projects.iter().enumerate() {
        let path = project_path(p);
        ensure!(
            m.files.contains_key(&path) && paths.insert(path, id).is_none(),
            "Proyecto no registrado"
        );
    }
    for (id, p) in m.projects.iter().enumerate() {
        let xml = fs::read_to_string(project_path(p))?;
        let doc = roxmltree::Document::parse(&xml)?;
        for node in doc
            .descendants()
            .filter(|n| n.has_tag_name("ProjectReference"))
        {
            let name = node
                .attribute("Include")
                .context("Referencia sin destino")?;
            let target = p.folder.join(name.replace('\\', "/")).canonicalize()?;
            let parent = paths.get(&target).context("Proyecto no exportado")?;
            ensure!(
                edges[id].contains(parent),
                "Falta referencia de compilación"
            );
        }
    }
    Ok(())
}

fn producers(m: &Manifest) -> Result<BTreeMap<PathBuf, usize>> {
    let mut map = BTreeMap::new();
    if let Some(outputs) = &m.outputs {
        ensure!(outputs.len() == m.projects.len(), "Grafo incompleto");
        for (id, path) in outputs.iter().enumerate() {
            if let Some(path) = path {
                ensure!(
                    m.files.contains_key(path) && map.insert(path.clone(), id).is_none(),
                    "Referencia de proyecto no válida"
                );
            }
        }
    }
    Ok(map)
}

impl Plan {
    pub(super) fn new(
        m: &Manifest,
        changes: &BTreeMap<PathBuf, String>,
        base: &str,
    ) -> Result<Self> {
        let outputs = producers(m)?;
        let edges: Vec<BTreeSet<usize>> = m
            .projects
            .iter()
            .map(|p| {
                p.references
                    .iter()
                    .filter_map(|f| outputs.get(f).copied())
                    .collect()
            })
            .collect();
        if m.outputs.is_some() {
            check_declared(m, &edges)?;
        }
        let order = order(&edges)?;
        let mut keys = vec![String::new(); edges.len()];
        let mut changed = BTreeSet::new();
        for &id in &order {
            let edits: Vec<_> = m.projects[id]
                .sources
                .iter()
                .enumerate()
                .filter_map(|(i, f)| changes.get(f).map(|hash| (i, hash)))
                .collect();
            let membership = m.projects[id].membership.then_some(&m.projects[id].sources);
            if membership.is_some()
                || !edits.is_empty()
                || edges[id].iter().any(|n| changed.contains(n))
            {
                changed.insert(id);
            }
            let upstream: Vec<_> = edges[id].iter().map(|&n| &keys[n]).collect();
            let discovered = m.projects[id]
                .discovered
                .then_some((&m.projects[id], outputs.values().any(|&n| n == id)));
            keys[id] = hex_digest(&serde_json::to_vec(&(
                "project-v3",
                discovered,
                membership,
                base,
                id,
                edits,
                upstream,
            ))?);
        }
        Ok(Self {
            entries: BTreeMap::new(),
            order,
            outputs,
            keys,
            changed,
        })
    }

    pub(super) fn has_misses(&self) -> bool {
        self.entries.values().any(|e| e.pending.is_some())
    }

    pub(super) fn execute(&mut self, home: &Path, cache: &Path, m: &Manifest) -> Result<()> {
        for &id in &self.order {
            let mut project = m.projects[id].clone();
            let key = self.resolve(&mut project.references, id)?;
            let folder = cache.join(key);
            let refresh = self.changed.contains(&id) && self.outputs.values().any(|&n| n == id);
            let entry = if folder.try_exists()? {
                let (summary, hashes) = cached(&folder)?;
                Entry {
                    folder,
                    pending: None,
                    summary,
                    hashes,
                }
            } else {
                let temp = tempfile::tempdir_in(cache)?;
                let dir = temp.path();
                let mut summary = evaluate(home, dir, &m.root, id, &project)?;
                if refresh {
                    let reply = batch(home, dir, &project, 0, 0)?;
                    fs::rename(reply, dir.join(API))?;
                    fs::remove_file(dir.join("request"))?;
                    summary.metadata = Some(hash(&dir.join(API))?);
                }
                let hashes = results(dir)?;
                fs::write(
                    dir.join("complete"),
                    serde_json::to_vec(&(&summary, &hashes))?,
                )?;
                Entry {
                    folder,
                    pending: Some(temp),
                    summary,
                    hashes,
                }
            };
            ensure!(
                entry.summary.metadata.is_some() == refresh
                    && entry.summary.trees == project.sources.len(),
                "Caché incompatible"
            );
            self.entries.insert(id, entry);
        }
        Ok(())
    }

    fn resolve(&self, refs: &mut [PathBuf], id: usize) -> Result<String> {
        let mut key = self.keys[id].clone();
        for file in refs {
            if let Some(parent) = self.outputs.get(file).filter(|n| self.changed.contains(n)) {
                let entry = &self.entries[parent];
                let digest = entry
                    .summary
                    .metadata
                    .as_ref()
                    .context("Falta referencia actualizada")?;
                *file = entry.path().join(API);
                ensure!(hash(file)? == *digest, "Referencia obsoleta");
                key.push_str(digest);
            }
        }
        Ok(hex_digest(key.as_bytes()))
    }

    pub(super) fn publish(self, run: &Path) -> Result<Summary> {
        let mut total = Summary::default();
        let mut diagnostics = File::create(run.join(DIAGNOSTICS))?;
        let mut graph = File::create(run.join(GRAPH))?;
        for (id, entry) in self.entries {
            entry.verify()?;
            io::copy(
                &mut File::open(entry.path().join(DIAGNOSTICS))?,
                &mut diagnostics,
            )?;
            io::copy(&mut File::open(entry.path().join(GRAPH))?, &mut graph)?;
            total.projects += 1;
            total.trees += entry.summary.trees;
            total.errors += entry.summary.errors;
            total.warnings += entry.summary.warnings;
            total.edges += entry.summary.edges;
            if let Some(temp) = entry.pending {
                fs::rename(temp.path(), entry.folder)?;
                total.rebuilt.push(id);
            }
        }
        total.cached = total.rebuilt.is_empty();
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use super::order;
    use std::collections::BTreeSet;

    #[test]
    fn rejects_cycles_and_orders_diamond_dependencies() {
        assert!(order(&[BTreeSet::from([1]), BTreeSet::from([0])]).is_err());
        let graph = [
            BTreeSet::from([1, 2]),
            BTreeSet::from([3]),
            BTreeSet::from([3]),
            BTreeSet::new(),
        ];
        let ids = order(&graph).unwrap();
        assert_eq!(ids.len(), 4);
        assert_eq!(ids[0], 3);
        assert_eq!(ids[3], 0);
    }
}
