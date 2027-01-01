//! Trusted, local compiler inputs. Never discover commands in the repository.
//! This is additional evidence, not an evaluated build or a passing semantic gate.
mod automatic;
mod bootstrap;
mod dependencies;
mod descriptor;
mod discovery;
mod links;
mod nuget;
mod restore;
mod sdk;
mod series;
mod targets;
use crate::{graph::hex_digest, private_dir, supervisor};
use anyhow::{Context, Result, ensure};
pub(crate) use discovery::{commit_inventory, describe};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

const DIAGNOSTICS: &str = "snapshot-diagnostics.ndjson";
const GRAPH: &str = "snapshot-graph.ndjson";
const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    root: PathBuf,
    files: BTreeMap<PathBuf, String>,
    projects: Vec<Project>,
    outputs: Option<Vec<Option<PathBuf>>>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Project {
    name: String,
    folder: PathBuf,
    language: String,
    exe: bool,
    nullable: bool,
    defines: Vec<String>,
    no_warn: Vec<String>,
    references: Vec<PathBuf>,
    sources: Vec<PathBuf>,
    #[serde(skip)]
    membership: bool,
    #[serde(skip)]
    discovered: bool,
}

pub(crate) fn hash(path: &Path) -> Result<String> {
    ensure!(path.symlink_metadata()?.is_file(), "Entrada no regular");
    crate::packs::file_digest(path)
}

fn inventory(files: &discovery::Files, now: &discovery::Files) -> Result<()> {
    ensure!(
        now.keys().all(|p| files.contains_key(p)),
        "Inventario modificado"
    );
    Ok(())
}

// Hash fixed SDK, package and generated inputs on bounded workers. No
// timestamp shortcut: every file is still read before and after a miss.
fn verify_fixed(files: &[(&PathBuf, &String)]) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    use std::sync::atomic::{AtomicUsize, Ordering};
    let cursor = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let mut checks = Vec::new();
        for _ in 0..files.len().div_ceil(32).min(3) {
            checks.push(scope.spawn(|| -> Result<()> {
                while let Some(&(file, expected)) =
                    files.get(cursor.fetch_add(1, Ordering::Relaxed))
                {
                    ensure!(hash(file)? == *expected, "Entrada fija modificada");
                }
                Ok(())
            }));
        }
        for check in checks {
            check
                .join()
                .map_err(|_| anyhow::anyhow!("Error verificando entradas"))??;
        }
        Ok(())
    })
}

impl Manifest {
    fn verify(&self, root: &Path, now: &discovery::Files) -> Result<BTreeMap<PathBuf, String>> {
        ensure!(
            self.root == root && !self.projects.is_empty(),
            "Raíz no válida"
        );
        inventory(&self.files, now)?;
        for p in &self.projects {
            ensure!(
                p.folder.starts_with(root)
                    && !p.sources.is_empty()
                    && !p.references.is_empty()
                    && matches!(p.language.as_str(), "12" | "14"),
                "Proyecto incompleto"
            );
            for f in p.references.iter().chain(&p.sources) {
                ensure!(self.files.contains_key(f), "Falta huella de entrada");
            }
        }
        let editable = self
            .projects
            .iter()
            .flat_map(|p| &p.sources)
            .collect::<std::collections::BTreeSet<_>>();
        let mut changed = BTreeMap::new();
        let mut fixed = Vec::new();
        for (file, expected) in &self.files {
            ensure!(file.is_absolute(), "Ruta relativa no admitida");
            let actual = match now.get(file) {
                Some(digest) => digest.clone(),
                None => {
                    fixed.push((file, expected));
                    continue;
                }
            };
            if actual != *expected {
                ensure!(
                    self.outputs.is_some()
                        && file.starts_with(root)
                        && editable.contains(file)
                        && file.extension().is_some_and(|e| e == "cs"),
                    "Entrada fija modificada"
                );
                changed.insert(file.clone(), actual);
            }
        }
        verify_fixed(&fixed)?;
        Ok(changed)
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Summary {
    #[serde(default)]
    inferred_references: usize,
    #[serde(default)]
    origin: String,
    projects: usize,
    trees: usize,
    #[serde(default)]
    generated: usize,
    errors: usize,
    warnings: usize,
    edges: usize,
    cached: bool,
    rebuilt: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    metadata: Option<String>,
    #[serde(skip)]
    inputs: BTreeMap<PathBuf, String>,
}

struct Streams {
    diagnostics: BufWriter<File>,
    graph: BufWriter<File>,
    summary: Summary,
}

impl Streams {
    fn row(&mut self, row: &Value, project: usize, name: &str) -> Result<()> {
        for item in row["diagnostics"]
            .as_array()
            .context("Faltan diagnósticos")?
        {
            match item["Severity"].as_str() {
                Some("Error") => self.summary.errors += 1,
                Some("Warning") => self.summary.warnings += 1,
                _ => anyhow::bail!("Severidad no válida"),
            }
            write_item(&mut self.diagnostics, item, project, name)?;
        }
        for item in row["edges"].as_array().context("Falta grafo")? {
            write_item(&mut self.graph, item, project, name)?;
            self.summary.edges += 1;
        }
        self.summary.trees += 1;
        Ok(())
    }

    fn collect(
        &mut self,
        path: &Path,
        root: &Path,
        id: usize,
        sources: &[PathBuf],
        start: usize,
    ) -> Result<()> {
        ensure!(path.metadata()?.len() <= MAX_BYTES, "Salida excesiva");
        let mut lines = BufReader::new(File::open(path)?).lines();
        for (offset, source) in sources.iter().enumerate() {
            let row: Value = serde_json::from_str(&lines.next().context("Lote incompleto")??)?;
            ensure!(
                row["i"].as_u64() == Some((start + offset) as u64),
                "Orden incorrecto"
            );
            let name = source.strip_prefix(root).map_or_else(
                |_| {
                    format!(
                        "generated/{}",
                        source.file_name().unwrap_or_default().to_string_lossy()
                    )
                },
                |p| p.to_string_lossy().replace('\\', "/"),
            );
            self.row(&row, id, &name)?;
        }
        ensure!(lines.next().is_none(), "Lote duplicado");
        Ok(())
    }
}

fn write_item(out: &mut impl Write, item: &Value, id: usize, file: &str) -> Result<()> {
    let mut value = item.as_object().context("Fila no válida")?.clone();
    value.insert("project".into(), json!(id));
    value.insert("file".into(), json!(file));
    serde_json::to_writer(&mut *out, &value)?;
    writeln!(out)?;
    Ok(())
}

fn batch(
    series: &mut series::Series,
    home: &Path,
    dir: &Path,
    p: &Project,
    start: usize,
    end: usize,
) -> Result<PathBuf> {
    let input = dir.join("request");

    #[derive(Serialize)]
    #[serde(rename_all = "PascalCase")]
    struct Request<'a> {
        #[serde(flatten)]
        project: &'a Project,
        start: usize,
        end: usize,
        metadata: bool,
    }
    let mut file = BufWriter::new(File::create(&input)?);
    serde_json::to_writer(
        &mut file,
        &Request {
            project: p,
            start,
            end,
            metadata: end == 0,
        },
    )?;
    file.flush()?;
    drop(file);
    series.run(
        home,
        dir,
        p,
        if end == 0 { "metadata" } else { "--snapshot" },
    )
}

fn invoke(home: &Path, dir: &Path, mode: &str) -> Result<PathBuf> {
    let input = dir.join("request");
    let output = dir.join("reply");
    let mut child = supervisor::snapshot_command(home, mode)?
        .stdin(File::open(&input)?)
        .stdout(File::create(&output)?)
        .stderr(Stdio::null())
        .spawn()?;
    wait(&mut child, output)
}

fn wait(child: &mut std::process::Child, output: PathBuf) -> Result<PathBuf> {
    let clock = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "Error del motor de lotes");
            return Ok(output);
        }
        if clock.elapsed() > Duration::from_secs(60)
            || output.metadata().map_or(true, |m| m.len() > MAX_BYTES)
        {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Lote fuera de límites");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

// Reparse the project fewer times, keeping a fixed upper bound on a request.
fn batch_width(files: usize) -> usize {
    const BASE: usize = 152;
    const MAX: usize = 208;
    if files <= 200 {
        return 200;
    }
    let parts = files.div_ceil(MAX);
    if parts < files.div_ceil(BASE) {
        MAX
    } else {
        BASE
    }
}

fn evaluate(
    series: &mut series::Series,
    home: &Path,
    dir: &Path,
    root: &Path,
    id: usize,
    p: &Project,
) -> Result<Summary> {
    let mut out = Streams {
        diagnostics: BufWriter::new(File::create(dir.join(DIAGNOSTICS))?),
        graph: BufWriter::new(File::create(dir.join(GRAPH))?),
        summary: Summary::default(),
    };
    {
        let width = batch_width(p.sources.len());
        for (part, chunk) in p.sources.chunks(width).enumerate() {
            let start = part * width;
            let reply = batch(series, home, dir, p, start, start + chunk.len())?;
            out.collect(&reply, root, id, chunk, start)?;
        }
        out.summary.projects += 1;
    }
    out.diagnostics.flush()?;
    out.graph.flush()?;
    fs::remove_file(dir.join("request"))?;
    fs::remove_file(dir.join("reply"))?;
    Ok(out.summary)
}

fn results(dir: &Path) -> Result<[String; 2]> {
    Ok([hash(&dir.join(DIAGNOSTICS))?, hash(&dir.join(GRAPH))?])
}

fn cached(dir: &Path) -> Result<(Summary, [String; 2])> {
    ensure!(!dir.is_symlink(), "Caché no válida");
    let (mut summary, expected): (Summary, [String; 2]) =
        serde_json::from_slice(&fs::read(dir.join("complete"))?)?;
    ensure!(results(dir)? == expected, "Caché modificada");
    summary.cached = true;
    Ok((summary, expected))
}

fn load(
    home: &Path,
    root: &Path,
    run: &Path,
    now: discovery::Files,
    mut selected: automatic::Selection,
) -> Result<Option<Summary>> {
    let mut timer = crate::timing::Timer::start();
    let manifest = &mut selected.manifest;
    let before = discovery::baseline(manifest);
    if manifest.outputs.is_some()
        && (!sdk::discover(home, manifest, &before, &now)?
            || !discovery::reconcile(manifest, &before, &now)?)
    {
        discovery::record(home, run, root, &before, &now, true)?;
        return Ok(None);
    }
    // Overlap engine and input integrity checks, not Roslyn workers.
    let (key, changes) = std::thread::scope(|scope| -> Result<_> {
        let engine = scope.spawn(|| selected.key(home, false));
        let changes = selected.manifest.verify(root, &now)?;
        let key = engine
            .join()
            .map_err(|_| anyhow::anyhow!("Error verificando Roslyn"))??;
        Ok((key, changes))
    })?;
    let manifest = &mut selected.manifest;
    let cache = home.join("snapshot-cache");
    private_dir(&cache)?;
    let mut plan = dependencies::Plan::new(manifest, &changes, &key)?;
    timer.mark("snapshot.verify");
    plan.execute(home, &cache, manifest)?;
    timer.mark("snapshot.execute");
    if plan.has_misses() {
        ensure!(
            manifest.verify(root, &discovery::scan(root)?)? == changes,
            "Cambio durante el análisis"
        );
    }
    ensure!(
        selected.key(home, true)? == key,
        "Manifiesto o motor modificado"
    );
    let mut summary = plan.publish(run)?;
    selected.remember(home)?;
    summary.origin = selected.origin.into();
    summary.inputs = selected.manifest.files;
    summary.inputs.extend(changes);
    discovery::record(home, run, root, &before, &now, false)?;
    timer.mark("snapshot.publish");
    Ok(Some(summary))
}

pub(crate) fn catalog_path(home: &Path, root: &Path) -> Result<PathBuf> {
    let key = hex_digest(root.to_str().context("Raíz no válida")?.as_bytes());
    Ok(home.join("snapshots").join(format!("{key}.json")))
}

pub(crate) fn run(home: &Path, root: &Path, dir: &Path) -> Result<Option<Summary>> {
    let mut timer = crate::timing::Timer::start();
    let now = discovery::scan(root)?;
    let Some(selected) = automatic::select(home, root, &now)? else {
        return Ok(None);
    };
    timer.mark("snapshot.select");
    load(home, root, dir, now, selected)
}

impl Summary {
    pub(crate) fn publish(&self, root: &Path, report: &mut Value, md: &mut String) -> Result<()> {
        let mut native_only = 0;
        for file in report["files"]
            .as_array()
            .context("Inventario nativo ausente")?
        {
            let path = file["path"].as_str().context("Ruta de origen ausente")?;
            if !path.ends_with(".cs") {
                continue;
            }
            let expected = match self.inputs.get(&root.join(path)) {
                Some(known) => known.clone(),
                None => {
                    native_only += 1;
                    discovery::output_digest(root, Path::new(path))?
                }
            };
            ensure!(
                file["sha256"].as_str() == Some(expected.as_str()),
                "Cambió el origen entre motores"
            );
        }
        match self.origin.as_str() {
            "offline-restore" => md.push_str("\nEntradas de compilación: reconstrucción local sin perfil, desde SDK y caché NuGet.\n"),
            "local-profile" => md.push_str(
                "\nEntradas de compilación: perfil local reconocido por contenido y verificado.\n",
            ),
            "installed-sdk" => {
                md.push_str("\nEntradas de compilación: SDK instalado, sin exportación previa.\n")
            }
            _ => (),
        }
        if self.inferred_references > 0 {
            md.push_str(&format!(
                "\nReferencias de proyecto reconstruidas: {}.\n",
                self.inferred_references
            ));
        }
        if native_only > 0 {
            md.push_str(&format!(
                "\nArchivos C# de bin/obj solo en el motor nativo: {native_only}.\n"
            ));
        }
        report["quality"]["snapshot"] = json!({"complete":false,"native_only_build_files":native_only,"counts":self,"diagnostics":DIAGNOSTICS,"graph":GRAPH});
        md.push_str(&format!("\n## Roslyn · entradas reconstruidas (parcial)\n\n{} proyectos · {} árboles · {} errores · {} advertencias · {} relaciones. {}\n\n[Diagnósticos]({DIAGNOSTICS}) · [Grafo]({GRAPH}). No sustituye la compilación real ni valida todas las relaciones entre proyectos.\n",self.projects,self.trees,self.errors,self.warnings,self.edges,if self.cached{"Caché verificada."}else{"Análisis por lotes."}));
        md.push_str(&format!(
            "\nProyectos recalculados: {} · reutilizados: {}.\n",
            self.rebuilt.len(),
            self.projects - self.rebuilt.len()
        ));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{DIAGNOSTICS, GRAPH, Streams, Summary, cached, hash, inventory, results};
    use anyhow::Result;
    use serde_json::json;
    use std::{
        collections::BTreeMap,
        fs::{self, File},
        io::{BufWriter, Write},
    };

    #[test]
    fn rejects_added_inputs_and_detects_changed_content() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let file = root.join("Input.cs");
        fs::write(&file, "class A {}")?;
        let files = BTreeMap::from([(file.clone(), hash(&file)?)]);
        inventory(&files, &super::discovery::scan(root)?)?;
        fs::write(&file, "class B {}")?;
        assert_ne!(hash(&file)?, files[&file]);
        fs::write(root.join("Other.CS"), "")?;
        assert!(inventory(&files, &super::discovery::scan(root)?).is_err());
        Ok(())
    }

    #[test]
    fn incomplete_duplicate_or_reordered_batches_are_invalid() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let reply = dir.join("rows");
        let files = [dir.join("one.cs")];
        let mut out = Streams {
            diagnostics: BufWriter::new(File::create(dir.join(DIAGNOSTICS))?),
            graph: BufWriter::new(File::create(dir.join(GRAPH))?),
            summary: Summary::default(),
        };
        fs::write(&reply, "")?;
        assert!(out.collect(&reply, dir, 1, &files, 0).is_err());
        let first = json!({"i":1,"edges":[],"diagnostics":[]});
        fs::write(&reply, first.to_string())?;
        assert!(out.collect(&reply, dir, 1, &files, 0).is_err());
        fs::write(&reply, format!("{first}\n{first}"))?;
        assert!(out.collect(&reply, dir, 1, &files, 1).is_err());
        Ok(())
    }

    #[test]
    fn counts_errors_and_warnings_and_rejects_damaged_cache() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let mut out = Streams {
            diagnostics: BufWriter::new(File::create(dir.join(DIAGNOSTICS))?),
            graph: BufWriter::new(File::create(dir.join(GRAPH))?),
            summary: Summary::default(),
        };
        let row = json!({"edges":[{"source":"A","target":"B"}],"diagnostics":[{"Severity":"Warning"},{"Severity":"Error"}]});
        out.row(&row, 0, "input.cs")?;
        out.graph.flush()?;
        out.diagnostics.flush()?;
        fs::write(
            dir.join("complete"),
            serde_json::to_vec(&(&out.summary, results(dir)?))?,
        )?;
        let (summary, _) = cached(dir)?;
        assert!(summary.cached);
        assert_eq!((summary.errors, summary.warnings, summary.edges), (1, 1, 1));
        fs::write(dir.join(GRAPH), "")?;
        assert!(cached(dir).is_err());
        Ok(())
    }
}

#[test]
fn batch_width_reduces_launches_without_oversized_ranges() {
    assert_eq!(batch_width(601), 208);
    for count in 1usize..=10000 {
        let width = batch_width(count);
        assert!((1..=208).contains(&width));
        let baseline = if count <= 200 { 200 } else { 152 };
        assert!(count.div_ceil(width) <= count.div_ceil(baseline));
    }
}
