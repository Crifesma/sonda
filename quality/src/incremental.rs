//! Keep the verified engine's file cache outside source and immutable reports.
use crate::{catalog, graph, private_dir};
use anyhow::{Result, ensure};
use std::{fs::File, path::Path, process::Command};

pub(crate) fn configure(
    cmd: &mut Command,
    home: &Path,
    root: &Path,
    packed: bool,
) -> Result<Option<File>> {
    let base = home.join("incremental-v1");
    private_dir(&base)?;
    let namespace = base.join(graph::hex_digest(root.as_os_str().as_encoded_bytes()));
    private_dir(&namespace)?;
    let lock_path = namespace.join("writer.lock");
    ensure!(!lock_path.is_symlink(), "Bloqueo de caché no válido");
    let lock = File::options()
        .create(true)
        .append(true)
        .read(true)
        .open(lock_path)?;
    // A competing writer may prune unused entries. Fall back to a full scan.
    if lock.try_lock().is_err() {
        eprintln!("Caché ocupada; se ejecutará un análisis completo.");
        return Ok(None);
    }
    let mut dir = namespace.join(catalog::fingerprint());
    if packed {
        dir.set_extension("packed");
    }
    private_dir(&dir)?;
    if packed {
        cmd.env("SONDA_PRIVATE_SESSION", &dir);
    }
    cmd.arg(format!(
        "--cache={}",
        dir.to_str()
            .ok_or_else(|| anyhow::anyhow!("Ruta no válida"))?
    ));
    Ok(Some(lock))
}

/// Only the coordinator stays resident. The engine remains isolated per request.
pub(crate) fn session(home: &Path, root: &Path, bounded: bool) -> Result<u8> {
    use std::io::Write;
    let root = root.canonicalize()?;
    ensure!(
        root.is_dir() && !home.starts_with(&root),
        "Directorio de proyecto no válido"
    );
    private_dir(home)?;
    ensure!(
        !home.canonicalize()?.starts_with(&root),
        "Directorio de datos no válido"
    );
    let scope = tempfile::Builder::new()
        .prefix("session-")
        .tempdir_in(home)?;
    let mut status = 0;
    for line in std::io::stdin().lines() {
        ensure!(line?.trim() == "scan", "Se esperaba scan");
        status = crate::scan(
            home,
            &root,
            &[],
            crate::ScanOptions {
                graph: false,
                semantic: false,
                bounded,
                cache: Some(scope.path()),
            },
            crate::Profile::Default,
            crate::dispatch::Mode::Native,
            &[],
        )?;
        println!("\n- Salida: {status}");
        std::io::stdout().flush()?;
    }
    scope.close()?;
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolates_projects_and_skips_contended_cache() -> Result<()> {
        let home = tempfile::tempdir()?;
        let mut cmd = Command::new("sonda");
        let first = configure(&mut cmd, home.path(), Path::new("one"), false)?;
        assert!(first.is_some());
        assert!(configure(&mut cmd, home.path(), Path::new("one"), false)?.is_none());
        let second = configure(&mut cmd, home.path(), Path::new("two"), true)?;
        assert!(second.is_some());
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args.len(), 2);
        assert_ne!(args[0], args[1]);
        drop(first);
        assert!(configure(&mut cmd, home.path(), Path::new("one"), false)?.is_some());
        Ok(())
    }
}
