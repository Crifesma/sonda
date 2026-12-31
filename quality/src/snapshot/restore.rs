//! Locally restored SDK libraries: the lock file can select files inside
//! the configured package cache, but cannot choose a new cache root.
use super::{Manifest, Project, hash, hex_digest, nuget};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn cache(root: &Path) -> Option<PathBuf> {
    let dir = env::var_os("NUGET_PACKAGES")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".nuget/packages")))?;
    if !dir.is_absolute() {
        return None;
    }
    let dir = dir.canonicalize().ok()?;
    (!dir.starts_with(root)).then_some(dir)
}

fn checked_file(path: &Path, limit: u64) -> Option<()> {
    if path
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        return None;
    }
    let meta = path.symlink_metadata().ok()?;
    (meta.is_file() && meta.len() <= limit && path.canonicalize().ok()? == path).then_some(())
}

pub(super) fn local(
    m: &mut Manifest,
    id: usize,
    packages: &[String],
    tfm: &str,
) -> Option<Vec<PathBuf>> {
    if packages.is_empty() {
        return Some(Vec::new());
    }
    let project = &m.projects[id];
    let cache = cache(&m.root)?;
    let file = project.folder.join("obj/project.assets.json");
    checked_file(&file, 16 * 1024 * 1024)?;
    let bytes = fs::read(&file).ok()?;
    let doc: Value = serde_json::from_slice(&bytes).ok()?;
    let refs = assets(&doc, project, &cache, packages, tfm)?;
    for path in &refs {
        checked_file(path, super::MAX_BYTES)?;
        m.files.insert(path.clone(), hash(path).ok()?);
    }
    m.files.insert(file, hex_digest(&bytes));
    Some(refs)
}

fn assets(
    doc: &Value,
    p: &Project,
    cache: &Path,
    packages: &[String],
    tfm: &str,
) -> Option<Vec<PathBuf>> {
    let owner = Path::new(doc["project"]["restore"]["projectPath"].as_str()?);
    if owner != super::dependencies::project_path(p) {
        return None;
    }
    let requested = packages.iter().map(|s| s.to_ascii_lowercase()).collect();
    let mut found = std::collections::BTreeMap::new();
    nuget::collect(doc, tfm, &requested, &mut found)?;
    if found.len() != packages.len() {
        return None;
    }
    let refs: Vec<_> = found.into_values().flatten().collect();
    if refs.is_empty()
        || !refs.iter().all(|path| {
            path.starts_with(cache)
                && !path
                    .components()
                    .any(|c| c == std::path::Component::ParentDir)
        })
    {
        return None;
    }
    Some(refs)
}

pub(super) fn net8(root: &Path) -> Option<PathBuf> {
    let folder = cache(root)?.join("microsoft.netcore.app.ref");
    if folder.canonicalize().ok()? != folder {
        return None;
    }
    let mut packs = fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .filter(|v| v.file_name().to_string_lossy().starts_with("8.0."))
        .map(|v| v.path().join("ref/net8.0"))
        .filter(|p| p.is_dir() && p.canonicalize().is_ok_and(|canonical| canonical == *p));
    let dir = packs.next()?;
    packs.next().is_none().then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_exact_compile_assets_from_the_expected_cache_and_owner() {
        let project = Project {
            name: "Lib".into(),
            folder: "/src/Lib".into(),
            language: "14".into(),
            exe: false,
            nullable: true,
            defines: vec![],
            no_warn: vec![],
            references: vec![],
            sources: vec![],
            membership: true,
            discovered: true,
        };
        let packages = ["Demo/1.0.0".to_owned()];
        let mut doc = json!({"project":{"restore":{"projectPath":"/src/Lib/Lib.csproj"}},
            "targets":{"net10.0":{"Demo/1.0.0":{"type":"package","compile":{"lib/net10.0/Demo.dll":{}}}}},
            "packageFolders":{"/cache/":{}},"libraries":{"Demo/1.0.0":{"path":"demo/1.0.0","files":["lib/net10.0/Demo.dll"]}}});
        let check = |doc: &Value, cache: &str| {
            assets(doc, &project, Path::new(cache), &packages, "net10.0")
        };
        assert!(check(&doc, "/cache").is_some());
        assert!(check(&doc, "/other").is_none());
        doc["project"]["restore"]["projectPath"] = json!("/src/Other.csproj");
        assert!(check(&doc, "/cache").is_none());
    }
}
