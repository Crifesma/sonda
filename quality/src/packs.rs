use crate::catalog::{self, Asset, Catalog};
use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand};
use ring::digest;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Args)]
pub struct Selection {
    #[arg(required = true)]
    names: Vec<String>,
    /// Copia local verificada del motor en lugar de descarga
    #[arg(long)]
    from: Option<PathBuf>,
}

#[derive(Subcommand)]
pub enum Action {
    /// Muestra el estado local sin instalar
    List,
    /// Revisa origen, tamaños, licencia y reutilización
    Plan(Selection),
    /// Activa únicamente el plan revisado
    #[command(alias = "update")]
    Install {
        #[command(flatten)]
        selection: Selection,
        #[arg(long)]
        plan: String,
        #[arg(long)]
        confirm: bool,
    },
    /// Desactiva una política sin borrar el motor compartido
    Remove {
        name: String,
        #[arg(long)]
        confirm: bool,
    },
}

fn verify(path: &Path, a: &Asset) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() == a.bytes,
        "Tamaño o tipo inválido"
    );
    ensure!(file_digest(path)? == a.digest, "SHA-256 inválido");
    Ok(())
}

pub(crate) fn file_digest(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(crate::graph::hex_bytes(hash.finish().as_ref()))
}

fn directory(home: &Path) -> Result<PathBuf> {
    let packs = home.join("packs");
    let dir = packs.join(format!("sonda-{}", catalog::ENGINE));
    for p in [home, &packs, &dir] {
        ensure!(!p.is_symlink(), "Ruta de paquetes no válida");
    }
    Ok(dir)
}

fn path(home: &Path) -> Result<PathBuf> {
    Ok(directory(home)?.join(if cfg!(windows) { "sonda.exe" } else { "sonda" }))
}

pub fn engine(home: &Path) -> Result<PathBuf> {
    let p = path(home)?;
    verify(&p, catalog::load()?.asset(&catalog::platform())?)?;
    Ok(p)
}

fn matches_descriptor(p: &Path, bytes: &[u8]) -> bool {
    p.symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
        && fs::read(p).is_ok_and(|data| data == bytes)
}

fn descriptor_path(home: &Path, name: &str) -> Result<PathBuf> {
    Ok(directory(home)?.join(format!("policy-{name}.json")))
}

pub fn policy(home: &Path, names: &[String], base: &str) -> Result<(String, Vec<String>)> {
    if names.is_empty() {
        return Ok((base.into(), vec![]));
    }
    let c = catalog::load()?;
    let selected = c.resolve(names)?;
    let mut rules = Vec::new();
    for name in &selected {
        ensure!(
            matches_descriptor(&descriptor_path(home, name)?, &c.descriptor(name)?),
            "Falta una política verificada"
        );
        rules.extend_from_slice(&c.policies[name]);
    }
    let text = if rules.is_empty() {
        base.into()
    } else {
        format!("[rules]\nenabled = {}\n", serde_json::to_string(&rules)?)
    };
    Ok((text, selected))
}

struct Plan {
    id: String,
    url: String,
    ready: bool,
    pending: Vec<(PathBuf, Vec<u8>)>,
}

fn display(text: &str) -> String {
    crate::markdown::escape_markdown(&crate::markdown::redact(text))
}

fn prepare(home: &Path, c: &Catalog, selection: &Selection) -> Result<Plan> {
    c.fresh()?;
    let a = c.asset(&catalog::platform())?;
    let p = path(home)?;
    ensure!(!p.is_symlink(), "Destino del motor no válido");
    let ready = verify(&p, a).is_ok();
    let url = if cfg!(feature = "local-m3") {
        "Motor local M3 (requiere --from al instalar)".to_owned()
    } else {
        format!(
            "https://github.com/lvaoliveira/sonda/releases/download/v{}/sonda-0.4.1-{}",
            c.engine, a.suffix
        )
    };
    let source = match &selection.from {
        Some(file) => {
            verify(file, a)?;
            file.canonicalize()?
                .to_str()
                .context("Ruta inválida")?
                .to_owned()
        }
        None => url.clone(),
    };
    let names = c.resolve(&selection.names)?;
    let mut pending = Vec::new();
    let mut sizes = Vec::new();
    for name in &names {
        let data = c.descriptor(name)?;
        let dst = descriptor_path(home, name)?;
        ensure!(!dst.is_symlink(), "Destino de política no válido");
        let needed = !matches_descriptor(&dst, &data);
        sizes.push((name, data.len(), needed));
        if needed {
            pending.push((dst, data));
        }
    }
    let facts = serde_json::json!([
        catalog::fingerprint(),
        catalog::platform(),
        source,
        p,
        ready,
        sizes
    ]);
    let id = crate::graph::hex_digest(&serde_json::to_vec(&facts)?);
    let disk = if ready { 0 } else { a.bytes };
    let download = if selection.from.is_none() && !cfg!(feature = "local-m3") {
        disk
    } else {
        0
    };
    println!(
        "# Plan de paquetes\n\n- Motor compartido Sonda {} · {} · {} bytes · {}\n- Origen: {}\n- Destino: {}\n- Descarga: {download} bytes · escritura del motor: {disk} bytes · reutilización: {ready}\n- Políticas locales del catálogo firmado v{}; no son analizadores independientes.",
        c.engine,
        c.license,
        a.bytes,
        catalog::platform(),
        display(&source),
        display(&p.to_string_lossy()),
        c.revision
    );
    for (name, size, needed) in sizes {
        println!(
            "- {name}: {size} bytes · instalar: {needed} · {}",
            display(&descriptor_path(home, name)?.to_string_lossy())
        );
    }
    println!(
        "\nInforma al usuario y pide autorización antes de instalar. Repite la selección y el origen con `packs install`, `--plan` y `--confirm`.\n\nPlan: {id}"
    );
    Ok(Plan {
        id,
        url,
        ready,
        pending,
    })
}

fn download(url: &str, tmp: &Path, a: &Asset) -> Result<()> {
    let status = Command::new("curl")
        .args([
            "-q",
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "180",
            "--max-filesize",
            &a.bytes.to_string(),
            "--output",
        ])
        .arg(tmp)
        .arg(url)
        .status()?;
    ensure!(status.success(), "No se pudo descargar el motor");
    Ok(())
}

fn install_engine(p: &Path, source: Option<&Path>, url: &str, a: &Asset) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(p.parent().context("Falta destino")?)?;
    if let Some(file) = source {
        io::copy(&mut fs::File::open(file)?, &mut tmp)?;
    } else {
        ensure!(
            !cfg!(feature = "local-m3"),
            "Usa --from con el motor verificado M3"
        );
        download(url, tmp.path(), a)?;
    }
    verify(tmp.path(), a)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o700))?;
    }
    tmp.as_file().sync_all()?;
    tmp.persist(p)?;
    Ok(())
}

fn activate(
    home: &Path,
    c: &Catalog,
    selection: &Selection,
    id: &str,
    confirm: bool,
) -> Result<()> {
    ensure!(
        confirm,
        "Revisa el plan y añade --confirm solo con autorización"
    );
    let plan = prepare(home, c, selection)?;
    ensure!(
        plan.id == id,
        "El plan cambió: vuelve a revisarlo antes de autorizar"
    );
    let dir = directory(home)?;
    crate::private_dir(&dir)?;
    if !plan.ready {
        install_engine(
            &path(home)?,
            selection.from.as_deref(),
            &plan.url,
            c.asset(&catalog::platform())?,
        )?;
    }
    for (dst, data) in plan.pending {
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        tmp.write_all(&data)?;
        tmp.as_file().sync_all()?;
        tmp.persist(dst)?;
    }
    println!("Plan verificado y aplicado.");
    Ok(())
}

pub fn run(home: &Path, action: Action) -> Result<()> {
    let c = catalog::load()?;
    match action {
        Action::Plan(s) => {
            prepare(home, &c, &s)?;
        }
        Action::Install {
            selection,
            plan,
            confirm,
        } => activate(home, &c, &selection, &plan, confirm)?,
        Action::List => {
            println!(
                "# Paquetes locales\n\n- core {}: {}",
                c.engine,
                engine(home).is_ok()
            );
            for name in c.policies.keys() {
                println!(
                    "- {name}: {}",
                    policy(home, std::slice::from_ref(name), "").is_ok()
                );
            }
        }
        Action::Remove { name, confirm } => {
            ensure!(
                confirm && c.policies.contains_key(&name),
                "Solo políticas conocidas con --confirm"
            );
            if name == "web" {
                for dep in ["react", "vue"] {
                    ensure!(
                        !descriptor_path(home, dep)?.exists(),
                        "Desactiva primero las políticas dependientes React y Vue"
                    );
                }
            }
            let p = descriptor_path(home, &name)?;
            ensure!(
                matches_descriptor(&p, &c.descriptor(&name)?),
                "Política no instalada o no válida"
            );
            fs::remove_file(p)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn selection(name: &str) -> Selection {
        Selection {
            names: vec![name.into()],
            from: None,
        }
    }
    #[test]
    fn plan_binds_destination_dependencies_and_state() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let other = tempfile::tempdir()?;
        let c = catalog::load()?;
        let home = dir.path();
        let a = selection("react");
        let initial = prepare(home, &c, &a)?;
        assert_eq!(initial.pending.len(), 2);
        assert_ne!(initial.id, prepare(other.path(), &c, &a)?.id);
        assert!(activate(home, &c, &a, &initial.id, false).is_err());
        assert!(activate(home, &c, &selection("vue"), &initial.id, true).is_err());
        assert!(!directory(home)?.exists());
        crate::private_dir(&directory(home)?)?;
        for (p, bytes) in &initial.pending {
            fs::write(p, bytes)?;
        }
        let updated = prepare(home, &c, &a)?;
        assert_ne!(initial.id, updated.id);
        assert!(updated.pending.is_empty());
        assert!(activate(home, &c, &a, &initial.id, true).is_err());
        let (settings, names) = policy(home, &a.names, "")?;
        assert_eq!(names, ["react", "web"]);
        assert!(settings.contains("js/bind-or-arrow-in-jsx-prop"));
        run(
            home,
            Action::Remove {
                name: "react".into(),
                confirm: true,
            },
        )?;
        assert!(policy(home, &a.names, "").is_err());
        assert!(policy(home, &selection("web").names, "").is_ok());
        Ok(())
    }
    #[test]
    fn bad_copy_preserves_previous_engine() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let previous = dir.path().join("last-good");
        let other = dir.path().join("invalid");
        fs::write(&other, b"wrong")?;
        fs::write(&previous, b"ready")?;
        let asset = Asset {
            suffix: "fixture".into(),
            bytes: 5,
            digest: crate::graph::hex_digest(b"ready"),
        };
        assert!(install_engine(&previous, Some(&other), "", &asset).is_err());
        assert_eq!(fs::read(previous)?, b"ready");
        Ok(())
    }
    #[test]
    #[cfg(unix)]
    fn symlinks_cannot_redirect_packs() -> Result<()> {
        let home = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        std::os::unix::fs::symlink(outside.path(), home.path().join("packs"))?;
        assert!(directory(home.path()).is_err());
        assert!(engine(home.path()).is_err());
        assert_eq!(outside.path().read_dir()?.count(), 0);
        Ok(())
    }
}
