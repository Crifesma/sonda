//! Amortize Roslyn startup, never compilation state, across small projects.
use super::{MAX_BYTES, Project, invoke, supervisor};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Stdio},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Series(Option<Worker>);

struct Worker {
    child: Child,
    scratch: tempfile::TempDir,
    requests: usize,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn small(p: &Project) -> bool {
    if p.sources.len() > 48 || p.references.len() > 512 {
        return false;
    }
    let mut bytes = 0;
    for path in &p.sources {
        let Ok(meta) = path.metadata() else {
            return false;
        };
        bytes += meta.len();
        if bytes > 1024 * 1024 {
            return false;
        }
    }
    true
}

impl Series {
    pub(super) fn run(
        &mut self,
        home: &Path,
        dir: &Path,
        p: &Project,
        mode: &str,
        emit_reference: bool,
    ) -> Result<PathBuf> {
        if !small(p) {
            self.0 = None;
            return invoke(home, dir, mode);
        }
        if self.0.is_none() {
            if !supervisor::supports_series(home)? {
                return invoke(home, dir, mode);
            }
            self.0 = Some(Worker::start(home)?);
        }
        let worker = self.0.as_mut().context("Motor no disponible")?;
        let recycle = worker.request(dir, mode, emit_reference)?;
        if recycle {
            self.0 = None;
        }
        Ok(dir.join("reply"))
    }
}

impl Worker {
    fn start(home: &Path) -> Result<Self> {
        let scratch = tempfile::tempdir_in(home)?;
        let child = supervisor::snapshot_command(home, "--series")?
            .arg(scratch.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self {
            child,
            scratch,
            requests: 0,
        })
    }

    fn request(&mut self, dir: &Path, mode: &str, emit_reference: bool) -> Result<bool> {
        let path = self.scratch.path();
        let ready = path.join("reply");
        let output = path.join("pending");
        let reference = path.join(super::dependencies::API);
        ensure!(!reference.try_exists()?, "Referencia residual del motor");
        fs::copy(dir.join("request"), path.join("request"))?;
        let signal = if mode == "--regex" { b'r' } else { b's' };
        self.child
            .stdin
            .as_mut()
            .context("Motor cerrado")?
            .write_all(&[signal])?;
        let start = Instant::now();
        while !ready.try_exists()? {
            ensure!(
                self.child.try_wait()?.is_none(),
                "Falló el motor de proyectos"
            );
            ensure!(
                start.elapsed() < Duration::from_secs(60)
                    && !reference.metadata().is_ok_and(|m| m.len() > MAX_BYTES)
                    && !output.metadata().is_ok_and(|m| m.len() > MAX_BYTES),
                "Lote fuera de límites"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        ensure!(ready.metadata()?.len() <= MAX_BYTES, "Salida excesiva");
        if reference.try_exists()? {
            let len = reference.metadata()?.len();
            ensure!(
                (1..=MAX_BYTES).contains(&len) && emit_reference && mode == "--snapshot",
                "Referencia no válida"
            );
            fs::rename(reference, dir.join(super::dependencies::API))?;
        }
        fs::rename(ready, dir.join("reply"))?;
        self.requests += 1;
        Ok(self.requests >= 16 || path.join("retire").try_exists()?)
    }
}
