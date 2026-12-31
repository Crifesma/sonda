//! Keep the verified engine's file cache outside source and immutable reports.
use crate::{catalog, graph, private_dir};
use anyhow::{Result, ensure};
use std::{fs::File, path::Path, process::Command};

pub(crate) fn configure(cmd: &mut Command, home: &Path, root: &Path) -> Result<Option<File>> {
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
    let dir = namespace.join(catalog::fingerprint());
    private_dir(&dir)?;
    cmd.arg(format!(
        "--cache={}",
        dir.to_str()
            .ok_or_else(|| anyhow::anyhow!("Ruta no válida"))?
    ));
    Ok(Some(lock))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolates_projects_and_skips_contended_cache() -> Result<()> {
        let home = tempfile::tempdir()?;
        let mut cmd = Command::new("sonda");
        let first = configure(&mut cmd, home.path(), Path::new("one"))?;
        assert!(first.is_some());
        assert!(configure(&mut cmd, home.path(), Path::new("one"))?.is_none());
        let second = configure(&mut cmd, home.path(), Path::new("two"))?;
        assert!(second.is_some());
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args.len(), 2);
        assert_ne!(args[0], args[1]);
        drop(first);
        assert!(configure(&mut cmd, home.path(), Path::new("one"))?.is_some());
        Ok(())
    }
}
