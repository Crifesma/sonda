//! Only consume compile metadata from the newly restored private graph.
use super::Input;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

type Candidates = BTreeMap<String, Vec<PathBuf>>;

fn add(map: &mut Candidates, base: &Path, file: &Path) -> Result<()> {
    let path = file.canonicalize()?;
    ensure!(
        path.starts_with(base) && path.is_file(),
        "Referencia externa"
    );
    let key = path
        .file_name()
        .context("Sin nombre")?
        .to_string_lossy()
        .to_ascii_lowercase();
    map.entry(key).or_default().push(path);
    Ok(())
}

fn candidates(doc: &Value, tfm: &str, tools: &[PathBuf; 4], cache: &Path) -> Result<Candidates> {
    let entries = doc["targets"][tfm].as_object().context("TFM ausente")?;
    let mut frameworks: BTreeSet<_> = doc["project"]["frameworks"][tfm]["frameworkReferences"]
        .as_object()
        .context("SDK ausente")?
        .keys()
        .map(String::as_str)
        .collect();
    for entry in entries.values() {
        if let Some(names) = entry["frameworkReferences"].as_array() {
            frameworks.extend(names.iter().filter_map(Value::as_str));
        }
    }
    let mut map = Candidates::new();
    for name in frameworks {
        add_framework(&mut map, name, tfm, tools, cache)?;
    }
    for (name, entry) in entries {
        if entry["type"] != "package" {
            continue;
        }
        let path = doc["libraries"][name]["path"]
            .as_str()
            .context("Paquete sin ruta")?;
        if let Some(items) = entry["compile"].as_object() {
            for file in items.keys().filter(|f| f.ends_with(".dll")) {
                add(&mut map, cache, &cache.join(path).join(file))?;
            }
        }
    }
    Ok(map)
}

pub(super) fn resolve(
    home: &Path,
    dir: &Path,
    list: &[Input],
    tools: &[PathBuf; 4],
    cache: &Path,
) -> Result<Vec<Vec<PathBuf>>> {
    let mut groups = BTreeSet::new();
    let mut projects = vec![];
    for (id, item) in list.iter().enumerate() {
        let doc = serde_json::from_slice(&fs::read(
            dir.join(format!("{id}/obj/project.assets.json")),
        )?)?;
        let map = candidates(&doc, &item.description.tfm, tools, cache)?;
        groups.extend(map.values().filter(|g| g.len() > 1).cloned());
        projects.push(map);
    }
    let mut best = BTreeMap::new();
    if !groups.is_empty() {
        fs::write(dir.join("request"), serde_json::to_vec(&groups)?)?;
        let reply = super::super::invoke(home, dir, "--choose")?;
        let choices: Vec<PathBuf> = serde_json::from_slice(&fs::read(reply)?)?;
        ensure!(choices.len() == groups.len(), "Selección incompleta");
        for (group, path) in groups.into_iter().zip(choices) {
            ensure!(group.contains(&path), "Referencia no solicitada");
            best.insert(group, path);
        }
    }
    Ok(projects
        .into_iter()
        .map(|map| {
            map.into_values()
                .map(|group| best.get(&group).unwrap_or(&group[0]).clone())
                .collect()
        })
        .collect())
}

fn add_framework(
    map: &mut Candidates,
    name: &str,
    tfm: &str,
    tools: &[PathBuf; 4],
    cache: &Path,
) -> Result<()> {
    let index = match name {
        "Microsoft.NETCore.App" => 2,
        "Microsoft.AspNetCore.App" => 3,
        _ => anyhow::bail!("SDK no admitido"),
    };
    let folder = if tfm == "net8.0" {
        let path = cache
            .join(format!(
                "{}.ref/8.0.26/ref/net8.0",
                name.to_ascii_lowercase()
            ))
            .canonicalize()?;
        ensure!(path.starts_with(cache), "SDK externo");
        path
    } else {
        tools[index].canonicalize()?
    };
    for entry in fs::read_dir(&folder)? {
        let file = entry?.path();
        if file.extension().is_some_and(|e| e == "dll") {
            add(map, &folder, &file)?;
        }
    }
    Ok(())
}
