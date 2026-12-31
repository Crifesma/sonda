//! Compare the current tree with a trusted manifest, never with an inferred build.
//! The prior inventory is used for human-readable changes only, not cache validity.
use super::{Manifest, Project, hash, private_dir};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

pub(super) type Files = BTreeMap<PathBuf, String>;

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

fn tracked(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "cs" | "csproj" | "props" | "targets" | "sln" | "slnx"
    )
}

pub(super) fn scan(root: &Path) -> Result<Files> {
    let mut files = Files::new();
    let mut walk = ignore::WalkBuilder::new(root);
    walk.standard_filters(false)
        .follow_links(false)
        .filter_entry(|item| {
            item.depth() == 0
                || !item.file_type().is_some_and(|ty| ty.is_dir())
                || !matches!(item.file_name().to_str(), Some("bin" | "obj" | ".git"))
        });
    for e in walk.build() {
        let entry = e?;
        let path = entry.path();
        let ty = entry.file_type().context("Entrada sin tipo")?;
        ensure!(!ty.is_symlink(), "Enlace no admitido");
        if ty.is_file() && tracked(path) {
            files.insert(path.to_owned(), hash(path)?);
        }
    }
    Ok(files)
}

pub(super) fn output_digest(root: &Path, path: &Path) -> Result<String> {
    ensure!(
        path.iter().any(|part| part == "bin" || part == "obj"),
        "Origen sin huella"
    );
    let file = root.join(path);
    ensure!(
        file.canonicalize()? == file && file.starts_with(root),
        "Ruta de salida no válida"
    );
    hash(&file)
}

fn default_items(project: &Project) -> Result<bool> {
    let path = project.folder.join(format!("{}.csproj", project.name));
    let xml = fs::read_to_string(path)?;
    let doc = roxmltree::Document::parse(&xml)?;
    if !matches!(
        doc.root_element().attribute("Sdk"),
        Some("Microsoft.NET.Sdk" | "Microsoft.NET.Sdk.Web")
    ) {
        return Ok(false);
    }
    Ok(!doc.descendants().any(|n| match n.tag_name().name() {
        "Compile" => {
            n.attribute("Update").is_none()
                || n.attribute("Include").is_some()
                || n.attribute("Remove").is_some()
        }
        "Import"
        | "EnableDefaultCompileItems"
        | "EnableDefaultItems"
        | "DefaultItemExcludes"
        | "DefaultExcludesInProjectFolder"
        | "DefaultItemExcludesInProjectFolder"
        | "Target"
        | "UsingTask" => true,
        _ => false,
    }))
}

fn owner(m: &Manifest, file: &Path) -> Result<Option<usize>> {
    let mut matches = m
        .projects
        .iter()
        .enumerate()
        .filter(|(_, p)| file.starts_with(&p.folder));
    let Some((id, p)) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() || !default_items(p)? {
        return Ok(None);
    }
    Ok(Some(id))
}

pub(super) fn baseline(m: &Manifest) -> Files {
    m.files
        .iter()
        .filter(|(f, _)| f.starts_with(&m.root) && tracked(f))
        .map(|(p, h)| (p.clone(), h.clone()))
        .collect()
}

fn structural(p: &Path) -> bool {
    p.extension().is_none_or(|e| e != "cs")
}

pub(super) fn reconcile(m: &mut Manifest, before: &Files, now: &Files) -> Result<bool> {
    if before
        .iter()
        .any(|(p, h)| structural(p) && now.get(p) != Some(h))
        || now
            .keys()
            .any(|p| structural(p) && !m.files.contains_key(p))
    {
        return Ok(false);
    }
    let added: Vec<_> = now.keys().filter(|p| !m.files.contains_key(*p)).collect();
    let removed: Vec<_> = before.keys().filter(|p| !now.contains_key(*p)).collect();
    if added.is_empty() && removed.is_empty() {
        return Ok(m.projects.iter().all(|p| !p.sources.is_empty()));
    }
    if before
        .keys()
        .any(|p| matches!(extension(p).as_str(), "props" | "targets"))
    {
        return Ok(false);
    }
    for file in removed {
        let Some(id) = owner(m, file)? else {
            return Ok(false);
        };
        if !m.projects[id].sources.contains(file)
            || m.projects
                .iter()
                .enumerate()
                .any(|(j, p)| j != id && p.sources.contains(file))
        {
            return Ok(false);
        }
        m.projects[id].sources.retain(|p| p != file);
        m.projects[id].membership = true;
        m.files.remove(file);
    }
    for file in added {
        let Some(id) = owner(m, file)? else {
            return Ok(false);
        };
        m.projects[id].sources.push(file.clone());
        m.projects[id].membership = true;
        m.files.insert(file.clone(), String::new());
    }
    Ok(m.projects.iter().all(|p| !p.sources.is_empty()))
}

#[derive(Serialize, Deserialize, Default)]
struct Delta {
    added: BTreeSet<PathBuf>,
    removed: BTreeSet<PathBuf>,
    modified: BTreeSet<PathBuf>,
    renamed: BTreeMap<PathBuf, PathBuf>,
    projects: BTreeSet<PathBuf>,
    refresh_required: bool,
}

fn relative(root: &Path, files: &Files) -> Result<Files> {
    files
        .iter()
        .map(|(p, h)| Ok((p.strip_prefix(root)?.to_owned(), h.clone())))
        .collect()
}

fn unique(files: &Files, paths: &BTreeSet<PathBuf>) -> BTreeMap<(String, String), Option<PathBuf>> {
    let mut map = BTreeMap::new();
    for path in paths {
        map.entry((extension(path), files[path].clone()))
            .and_modify(|old| *old = None)
            .or_insert_with(|| Some(path.clone()));
    }
    map
}

impl Delta {
    fn between(old: &Files, now: &Files, refresh_required: bool) -> Self {
        let mut delta = Self {
            refresh_required,
            ..Self::default()
        };
        for (file, hash) in now {
            if extension(file) == "csproj" {
                delta.projects.insert(file.clone());
            }
            match old.get(file) {
                Some(h) if h != hash => {
                    delta.modified.insert(file.clone());
                }
                None => {
                    delta.added.insert(file.clone());
                }
                _ => {}
            }
        }
        delta
            .removed
            .extend(old.keys().filter(|p| !now.contains_key(*p)).cloned());
        let added = unique(now, &delta.added);
        for (key, from) in unique(old, &delta.removed) {
            if let (Some(from), Some(Some(to))) = (from, added.get(&key)) {
                delta.removed.remove(&from);
                delta.added.remove(to);
                delta.renamed.insert(from, to.clone());
            }
        }
        delta
    }
}

pub(super) fn record(
    home: &Path,
    dir: &Path,
    root: &Path,
    before: &Files,
    now: &Files,
    refresh: bool,
) -> Result<()> {
    let history = home.join("snapshot-history");
    private_dir(&history)?;
    let key = super::hex_digest(root.to_str().context("Raíz no válida")?.as_bytes());
    let path = history.join(key);
    ensure!(!path.is_symlink(), "Historial no válido");
    let old = if path.try_exists()? {
        serde_json::from_slice(&fs::read(&path)?)?
    } else {
        relative(root, before)?
    };
    let current = relative(root, now)?;
    fs::write(
        dir.join("changes.json"),
        serde_json::to_vec(&Delta::between(&old, &current, refresh))?,
    )?;
    if old != current || !path.exists() {
        fs::write(dir.join("next-inventory"), serde_json::to_vec(&current)?)?;
    }
    Ok(())
}

pub(crate) fn commit_inventory(home: &Path, root: &Path, dir: &Path) -> Result<()> {
    let pending = dir.join("next-inventory");
    if pending.try_exists()? {
        let key = super::hex_digest(root.to_str().context("Raíz no válida")?.as_bytes());
        fs::rename(pending, home.join("snapshot-history").join(key))?;
    }
    Ok(())
}

pub(crate) fn describe(dir: &Path, md: &mut String, report: &mut serde_json::Value) -> Result<()> {
    let path = dir.join("changes.json");
    if path.try_exists()? {
        let d: Delta = serde_json::from_slice(&fs::read(path)?)?;
        report["quality"]["discovery"] =
            serde_json::json!({"path":"changes.json","refresh_required":d.refresh_required});
        md.push_str(&format!("\n## Cambios .NET\n\n{} proyectos · {} altas · {} bajas · {} modificaciones · {} renombres. [Ver rutas](changes.json).\n",d.projects.len(),d.added.len(),d.removed.len(),d.modified.len(),d.renamed.len()));
        if d.refresh_required {
            md.push_str("\nCambió la configuración o no se pudo determinar la pertenencia de los archivos. Actualiza la exportación antes de usar Roslyn.\n");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Delta, Files};
    use std::path::Path;

    #[test]
    fn only_unique_exact_content_is_paired_within_a_file_type() {
        let previous = Files::from([
            ("A.cs".into(), "1".into()),
            ("B.cs".into(), "2".into()),
            ("C.cs".into(), "2".into()),
            ("D.cs".into(), "3".into()),
            ("E.cs".into(), "4".into()),
        ]);
        let current = Files::from([
            ("A.cs".into(), "5".into()),
            ("F.cs".into(), "2".into()),
            ("G.csproj".into(), "3".into()),
            ("H.cs".into(), "4".into()),
        ]);
        let delta = Delta::between(&previous, &current, true);
        assert_eq!(delta.renamed.len(), 1);
        assert_eq!(delta.renamed[Path::new("E.cs")], Path::new("H.cs"));
        assert_eq!(delta.added.len(), 2);
        assert_eq!(delta.removed.len(), 3);
        assert!(delta.modified.contains(Path::new("A.cs")));
        assert!(delta.projects.contains(Path::new("G.csproj")));
    }
}
