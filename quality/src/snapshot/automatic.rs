//! Reuse a reviewed local graph only after exact checkout identification.
//! Repository files never choose compiler binaries, assets or commands.
use super::{
    MAX_BYTES, Manifest, catalog_path,
    discovery::{self, Files},
    hash, hex_digest, private_dir, supervisor,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) struct Selection {
    pub manifest: Manifest,
    digest: String,
    pub origin: &'static str,
    source: Option<PathBuf>,
}

fn read(path: &Path) -> Result<(Manifest, String)> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= MAX_BYTES,
        "Manifiesto no válido"
    );
    let bytes = fs::read(path)?;
    Ok((serde_json::from_slice(&bytes)?, hex_digest(&bytes)))
}

fn moved(path: &Path, old: &Path, root: &Path) -> PathBuf {
    path.strip_prefix(old)
        .map_or_else(|_| path.to_owned(), |relative| root.join(relative))
}

fn relocate(m: &mut Manifest, root: &Path) -> Result<()> {
    let old = &m.root;
    ensure!(
        !root.starts_with(old) && !old.starts_with(root),
        "Raíces superpuestas"
    );
    ensure!(
        !m.files.keys().any(|p| p.starts_with(root)),
        "Entrada externa dentro del proyecto"
    );
    let local: Vec<_> = m.files.extract_if(.., |p, _| p.starts_with(old)).collect();
    m.files
        .extend(local.into_iter().map(|(p, h)| (moved(&p, old, root), h)));
    for project in &mut m.projects {
        project.folder = root.join(project.folder.strip_prefix(old)?);
        for file in &mut project.sources {
            *file = moved(file, old, root);
        }
    }
    m.root = root.to_owned();
    Ok(())
}

fn binding(home: &Path, root: &Path) -> Result<PathBuf> {
    let folder = home.join("snapshot-bindings");
    private_dir(&folder)?;
    Ok(folder.join(
        catalog_path(home, root)?
            .file_name()
            .context("Raíz inválida")?,
    ))
}

fn candidates(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_file() && entry.path().extension().is_some_and(|e| e == "json") {
            paths.push(entry.path());
        }
    }
    Ok(paths)
}

fn matches(m: &Manifest, root: &Path, now: &Files) -> bool {
    let expected = discovery::baseline(m);
    !expected.is_empty()
        && expected.len() == now.len()
        && expected
            .iter()
            .all(|(p, h)| now.get(&moved(p, &m.root, root)) == Some(h))
}

fn recognize(home: &Path, root: &Path, now: &Files) -> Result<Option<Selection>> {
    let record = binding(home, root)?;
    ensure!(!record.is_symlink(), "Vínculo no válido");
    if record.try_exists()? {
        let (id, expected): (String, String) = serde_json::from_slice(&fs::read(record)?)?;
        ensure!(
            id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "Identificador no válido"
        );
        let path = home.join("snapshots").join(format!("{id}.json"));
        let (mut m, digest) = read(&path)?;
        ensure!(
            digest == expected && catalog_path(home, &m.root)? == path && m.outputs.is_some(),
            "La exportación local cambió"
        );
        relocate(&mut m, root)?;
        return Ok(Some(Selection {
            manifest: m,
            digest,
            origin: "local-profile",
            source: Some(path),
        }));
    }
    let mut found = None;
    for path in candidates(&home.join("snapshots"))? {
        let (mut m, digest) = read(&path)?;
        if m.outputs.is_none() || catalog_path(home, &m.root)? != path {
            continue;
        }
        if matches(&m, root, now) {
            ensure!(
                found.is_none(),
                "Hay varias exportaciones compatibles; registra una explícita"
            );
            relocate(&mut m, root)?;
            found = Some(Selection {
                manifest: m,
                digest,
                origin: "local-profile",
                source: Some(path),
            });
        }
    }
    Ok(found)
}

fn add_pack(files: &mut Files, dir: &Path) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "dll") {
            files.insert(path.clone(), hash(&path)?);
        }
    }
    Ok(())
}

fn standalone(home: &Path, root: &Path, now: &Files) -> Result<Option<Selection>> {
    if !home.join("roslyn/runtime.json").is_file()
        || !now
            .keys()
            .any(|p| p.extension().is_some_and(|e| e == "csproj"))
    {
        return Ok(None);
    }
    let dir = supervisor::snapshot_reference(home)?;
    ensure!(!dir.starts_with(root), "SDK dentro del proyecto");
    let mut files = Files::new();
    add_pack(&mut files, &dir)?;
    if let Some(net8) = super::restore::net8(root) {
        add_pack(&mut files, &net8)?;
    }
    for (path, h) in now {
        if path.extension().is_some_and(|e| e == "sln" || e == "slnx") {
            files.insert(path.clone(), h.clone());
        }
    }
    let digest = String::new();
    let manifest = Manifest {
        root: root.to_owned(),
        files,
        projects: Vec::new(),
        outputs: Some(Vec::new()),
    };
    Ok(Some(Selection {
        manifest,
        digest,
        origin: "installed-sdk",
        source: None,
    }))
}

pub(super) fn select(home: &Path, root: &Path, now: &Files) -> Result<Option<Selection>> {
    let folder = home.join("snapshots");
    ensure!(!folder.is_symlink(), "Catálogo no válido");
    let path = catalog_path(home, root)?;
    if path.try_exists()? {
        let (manifest, digest) = read(&path)?;
        ensure!(manifest.root == root, "Raíz no válida");
        return Ok(Some(Selection {
            manifest,
            digest,
            origin: "registered",
            source: Some(path),
        }));
    }
    if folder.try_exists()?
        && let Some(selected) = recognize(home, root, now)?
    {
        return Ok(Some(selected));
    }
    ensure!(
        !binding(home, root)?.try_exists()?,
        "Falta el catálogo de entradas vinculadas"
    );
    if let Some(path) = super::bootstrap::prepare(home, root, now)? {
        let (mut manifest, digest) = read(&path)?;
        ensure!(
            manifest.root == root && fs::read_to_string(path.with_extension("sha256"))? == digest,
            "Entradas locales modificadas"
        );
        for project in &mut manifest.projects {
            project.membership = true;
            project.discovered = true;
        }
        return Ok(Some(Selection {
            manifest,
            digest,
            origin: "offline-restore",
            source: Some(path),
        }));
    }
    standalone(home, root, now)
}

impl Selection {
    pub fn key(&self, home: &Path, verify: bool) -> Result<String> {
        if verify && let Some(path) = &self.source {
            ensure!(hash(path)? == self.digest, "Cambió la exportación");
        }
        let identity = if self.source.is_none() {
            let fixed: Files = self
                .manifest
                .files
                .iter()
                .filter(|(p, _)| {
                    !p.starts_with(&self.manifest.root) || !p.extension().is_some_and(|e| e == "cs")
                })
                .map(|(p, h)| (p.clone(), h.clone()))
                .collect();
            hex_digest(&serde_json::to_vec(&(
                self.origin,
                &self.manifest.root,
                fixed,
            ))?)
        } else if self.origin == "registered" {
            self.digest.clone()
        } else {
            hex_digest(&serde_json::to_vec(&(
                self.origin,
                &self.manifest.root,
                &self.digest,
            ))?)
        };
        supervisor::snapshot_key(home, &identity)
    }
    pub fn remember(&self, home: &Path) -> Result<()> {
        if self.origin == "local-profile" {
            let path = binding(home, &self.manifest.root)?;
            if !path.try_exists()? {
                let temp =
                    tempfile::NamedTempFile::new_in(path.parent().context("Vínculo inválido")?)?;
                let id = self
                    .source
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .and_then(|s| s.to_str())
                    .context("Perfil sin identificador")?;
                fs::write(temp.path(), serde_json::to_vec(&(id, &self.digest))?)?;
                temp.persist_noclobber(path)?;
            }
        }
        Ok(())
    }
}
