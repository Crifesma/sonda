//! Read only hash-pinned restore evidence. Never restore or walk user caches.
use super::{Manifest, hex_digest};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

fn plain_library(library: &Value) -> bool {
    let Some(files) = library["files"].as_array() else {
        return false;
    };
    files.iter().all(|f| {
        f.as_str().is_some_and(|name| {
            let head = name
                .split('/')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            !head.starts_with("build")
                && !matches!(head.as_str(), "analyzers" | "contentfiles" | "tools")
        })
    })
}

fn compile_assets(doc: &Value, id: &str, target: &Value) -> Option<Vec<PathBuf>> {
    let library = &doc["libraries"][id];
    if target["type"] != "package"
        || !plain_library(library)
        || target.as_object()?.keys().any(|key| {
            !matches!(
                key.as_str(),
                "type" | "compile" | "runtime" | "resource" | "dependencies"
            )
        })
    {
        return None;
    }
    let folders = doc["packageFolders"].as_object()?;
    let relative = library["path"].as_str()?;
    if folders.len() != 1 || !relative.eq_ignore_ascii_case(id) {
        return None;
    }
    let base = Path::new(folders.keys().next()?).join(relative);
    let mut paths = Vec::new();
    for name in target["compile"].as_object()?.keys() {
        if !name.ends_with(".dll") || !name.starts_with("lib/") && !name.starts_with("ref/") {
            return None;
        }
        paths.push(base.join(name));
    }
    (!paths.is_empty()).then_some(paths)
}

#[derive(Default)]
struct Closure {
    pending: BTreeSet<String>,
    resolved: BTreeSet<String>,
    paths: BTreeSet<PathBuf>,
}

impl Closure {
    fn visit(&mut self, doc: &Value, tfm: &str, key: &str) -> Option<()> {
        if self.resolved.contains(key) {
            return Some(());
        }
        if self.pending.len() >= 32 || !self.pending.insert(key.into()) {
            return None;
        }
        let target = &doc["targets"][tfm][key];
        self.paths.extend(compile_assets(doc, key, target)?);
        if let Some(dependencies) = target.get("dependencies") {
            for (name, version) in dependencies.as_object()? {
                self.visit(doc, tfm, &format!("{name}/{}", version.as_str()?))?;
            }
        }
        self.pending.remove(key);
        self.resolved.insert(key.into());
        Some(())
    }
}

type Resolved = BTreeMap<String, BTreeSet<PathBuf>>;

pub(super) fn collect(
    doc: &Value,
    tfm: &str,
    requested: &BTreeSet<String>,
    found: &mut Resolved,
) -> Option<()> {
    let Some(targets) = doc["targets"][tfm].as_object() else {
        return Some(());
    };
    for name in targets.keys() {
        let key = name.to_ascii_lowercase();
        if requested.contains(&key) {
            let mut closure = Closure::default();
            closure.visit(doc, tfm, name)?;
            if found.get(&key).is_some_and(|prior| prior != &closure.paths) {
                return None;
            }
            found.insert(key, closure.paths);
        }
    }
    Some(())
}

pub(super) fn resolve(m: &Manifest, packages: &[String], tfm: &str) -> Option<Vec<PathBuf>> {
    if packages.is_empty() {
        return Some(Vec::new());
    }
    let requested: BTreeSet<_> = packages.iter().map(|s| s.to_ascii_lowercase()).collect();
    let mut found = Resolved::new();
    for (path, expected) in m
        .files
        .iter()
        .filter(|(p, _)| p.ends_with("project.assets.json") && !p.starts_with(&m.root))
    {
        let bytes = fs::read(path).ok()?;
        if hex_digest(&bytes) != *expected {
            return None;
        }
        let doc: Value = serde_json::from_slice(&bytes).ok()?;
        collect(&doc, tfm, &requested, &mut found)?;
    }
    if found.len() != packages.len() {
        return None;
    }
    let paths: Vec<_> = found.into_values().flatten().collect();
    paths
        .iter()
        .all(|p| !p.starts_with(&m.root) && m.files.contains_key(p))
        .then_some(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn requires_simple_compile_assets() {
        let id = "Example/1.0.0";
        let mut doc = json!({"packageFolders":{"/cache":{}},"libraries":{(id):{"path":"example/1.0.0","files":["lib/net10.0/Example.dll"]}}});
        let mut target = json!({"type":"package","compile":{"lib/net10.0/Example.dll":{}}});
        assert!(compile_assets(&doc, id, &target).is_some());
        target["dependencies"] = json!({"Other":"2.0"});
        doc["targets"]["net10.0"][id] = target.clone();
        assert!(Closure::default().visit(&doc, "net10.0", id).is_none());
        doc["targets"]["net10.0"][id]["dependencies"] = json!({"Example":"1.0.0"});
        assert!(Closure::default().visit(&doc, "net10.0", id).is_none());
        target.as_object_mut().unwrap().remove("dependencies");
        doc["libraries"][id]["files"] = json!(["analyzers/dotnet/Example.dll"]);
        assert!(compile_assets(&doc, id, &target).is_none());
    }

    #[test]
    fn binds_only_pinned_transitive_assets() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let mut doc = json!({"packageFolders":{},"targets":{"net10.0":{}},"libraries":{}});
        doc["packageFolders"][dir.to_str().unwrap()] = json!({});
        let mut m = Manifest {
            root: dir.join("source"),
            files: Default::default(),
            projects: vec![],
            outputs: None,
        };
        for name in ["Consumer", "Base"] {
            let id = format!("{name}/1.0.0");
            let file = format!("lib/net10.0/{name}.dll");
            let path = dir.join(&id).join(&file);
            doc["libraries"][&id] = json!({"path":id,"files":[file]});
            doc["targets"]["net10.0"][&id] = json!({"type":"package","compile":{(file):{}}});
            m.files.insert(path, String::new());
        }
        doc["targets"]["net10.0"]["Consumer/1.0.0"]["dependencies"] = json!({"Base":"1.0.0"});
        let path = dir.join("project.assets.json");
        let bytes = serde_json::to_vec(&doc)?;
        fs::write(&path, &bytes)?;
        m.files.insert(path.clone(), hex_digest(&bytes));
        let keys = ["consumer/1.0.0".to_owned()];
        assert_eq!(resolve(&m, &keys, "net10.0").unwrap().len(), 2);
        assert!(resolve(&m, &["consumer/2.0.0".into()], "net10.0").is_none());
        m.files.remove(&dir.join("Base/1.0.0/lib/net10.0/Base.dll"));
        assert!(resolve(&m, &keys, "net10.0").is_none());
        fs::write(path, "{}")?;
        assert!(resolve(&m, &keys, "net10.0").is_none());
        Ok(())
    }
}
