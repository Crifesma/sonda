use anyhow::{Result, bail, ensure};
use clap::Subcommand;
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Subcommand)]
pub enum Action {
    /// Estado local del motor compartido
    List,
    /// Muestra origen, tamaño y destino sin conectarse
    Plan {
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Instala el motor compartido verificado tras aprobación explícita
    Install {
        #[arg(required = true)]
        names: Vec<String>,
        #[arg(long)]
        confirm: bool,
        /// Usa una copia local en lugar de descargar
        #[arg(long)]
        from: Option<PathBuf>,
    },
}

struct Asset {
    suffix: &'static str,
    bytes: u64,
    digest: &'static str,
}
fn asset() -> Result<Asset> {
    let (suffix, bytes, digest) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => (
            "aarch64-macos",
            38154400,
            "d3cab45e8aaf0e5a93326b67fe6b94e34d8d475f23b3383d36e46fe831874fd4",
        ),
        ("linux", "aarch64") => (
            "aarch64-linux",
            40886976,
            "92b83eb665b29ca49cef5def2943cd148164de993c99ed99461bf762729c14ad",
        ),
        ("linux", "x86_64") => (
            "x86_64-linux",
            42782848,
            "d5d0978f22c14492a5d180fa1c10c623c9af44fece80d33782fb587a6a27c2bd",
        ),
        ("windows", "x86_64") => (
            "x86_64-windows.exe",
            38100480,
            "b4fa8c073b29f66c1ca361de28bc616bf38e478daff24d644518d629aedcef56",
        ),
        _ => bail!("Plataforma sin motor publicado"),
    };
    Ok(Asset {
        suffix,
        bytes,
        digest,
    })
}
fn verify(path: &Path, a: &Asset) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() == a.bytes,
        "Tamaño o tipo inválido"
    );
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut hash)?;
    ensure!(
        format!("{:x}", hash.finalize()) == a.digest,
        "SHA-256 inválido"
    );
    Ok(())
}
fn path(home: &Path) -> PathBuf {
    home.join("packs")
        .join("sonda-0.4.1")
        .join(if cfg!(windows) { "sonda.exe" } else { "sonda" })
}
pub fn engine(home: &Path) -> Result<PathBuf> {
    let p = path(home);
    verify(&p, &asset()?)?;
    Ok(p)
}
pub fn run(home: &Path, action: Action) -> Result<()> {
    let p = path(home);
    let a = asset()?;
    let url = format!(
        "https://github.com/lvaoliveira/sonda/releases/download/v0.4.1/sonda-0.4.1-{}",
        a.suffix
    );
    let (names, install, from) = match action {
        Action::List => (vec!["core".into()], false, None),
        Action::Plan { names } => (names, false, None),
        Action::Install {
            names,
            confirm,
            from,
        } => {
            ensure!(
                confirm,
                "Informa al usuario, revisa el plan y añade --confirm solo con autorización"
            );
            (names, true, from)
        }
    };
    ensure!(
        names
            .iter()
            .all(|n| matches!(n.as_str(), "core" | "csharp" | "react" | "vue" | "web")),
        "Selección válida: core, csharp, react, vue, web"
    );
    let ready = verify(&p, &a).is_ok();
    println!(
        "# Motor local\n\n- Selección: {}\n- Sonda 0.4.1 compartido (MIT o Apache-2.0): {} bytes\n- Origen oficial: {url}\n- Destino: {}\n- Verificado: {}\n- Alcance: C#, JS/TS, JSX/TSX y scripts Vue. Sin reglas adicionales de React/Vue, HTML ni estilos.\n",
        names.join(", "),
        a.bytes,
        p.display(),
        if ready { "sí" } else { "no" }
    );
    if ready {
        return Ok(());
    }
    if !install {
        println!(
            "Informa al usuario antes de instalar. Una sola copia para todos sus proyectos.\n\n`quality packs install {} --confirm`",
            names.join(" ")
        );
        return Ok(());
    }
    let dir = p.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    if let Some(source) = from {
        verify(&source, &a)?;
        io::copy(&mut fs::File::open(source)?, &mut tmp)?;
    } else {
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
            .arg(tmp.path())
            .arg(url)
            .status()?;
        ensure!(status.success(), "No se pudo descargar el motor");
    }
    verify(tmp.path(), &a)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o700))?;
    }
    tmp.persist(&p)?;
    println!("Motor instalado y verificado.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_tampered_file() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let fake = Asset {
            suffix: "test",
            bytes: 0,
            digest: "invalid",
        };
        assert!(verify(tmp.path(), &fake).is_err());
    }
    #[test]
    fn no_install_without_consent() {
        let home = tempfile::tempdir().unwrap();
        assert!(
            run(
                home.path(),
                Action::Install {
                    names: vec!["web".into()],
                    confirm: false,
                    from: None
                }
            )
            .is_err()
        );
        assert!(!path(home.path()).exists());
    }
}
