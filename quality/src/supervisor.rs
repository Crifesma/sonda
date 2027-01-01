//! One trusted offline graph request per child. Never run MSBuild or load project code.
use crate::{graph, semantic_report, solution};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, ChildStdout, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

const MAX_REPLY: u64 = 64 * 1024 * 1024;
const MAX_RSS: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Runtime {
    dotnet: PathBuf,
    sdk: PathBuf,
    reference: PathBuf,
    aspnet: PathBuf,
    sha256: String,
    #[serde(default)]
    series: bool,
}

fn runtime(home: &Path) -> Result<Runtime> {
    let pack = home.join("roslyn");
    let bytes = fs::read(pack.join("runtime.json"))
        .context("Falta el paquete local de Roslyn. No se descargará automáticamente")?;
    let runtime: Runtime = serde_json::from_slice(&bytes)?;
    let worker = pack.join("Worker.dll");
    let libraries = runtime.sdk.join("Roslyn/bincore");
    ensure!(
        runtime.dotnet.is_absolute()
            && libraries.is_absolute()
            && runtime.reference.is_absolute()
            && runtime.aspnet.is_absolute()
            && !pack.is_symlink()
            && !worker.is_symlink()
            && graph::hex_digest(&fs::read(&worker)?) == runtime.sha256,
        "Paquete de Roslyn no válido"
    );
    for name in [
        "Microsoft.CodeAnalysis.dll",
        "Microsoft.CodeAnalysis.CSharp.dll",
    ] {
        ensure!(
            pack.join(name).canonicalize()? == libraries.join(name).canonicalize()?,
            "Referencia de Roslyn fuera del SDK configurado"
        );
    }
    Ok(runtime)
}

pub(crate) fn supports_series(home: &Path) -> Result<bool> {
    Ok(runtime(home)?.series)
}

pub(crate) fn snapshot_reference(home: &Path) -> Result<PathBuf> {
    Ok(runtime(home)?.reference.canonicalize()?)
}

pub(crate) fn snapshot_key(home: &Path, digest: &str) -> Result<String> {
    let runtime = runtime(home)?;
    let sdk = runtime.sdk.join("Roslyn/bincore");
    let mut identity = format!("snapshot-v1:{}:{}", runtime.sha256, digest);
    for path in [
        runtime.dotnet,
        sdk.join("Microsoft.CodeAnalysis.dll"),
        sdk.join("Microsoft.CodeAnalysis.CSharp.dll"),
        sdk.join("csc.runtimeconfig.json"),
    ] {
        identity.push_str(&crate::snapshot::hash(&path.canonicalize()?)?);
    }
    Ok(graph::hex_digest(identity.as_bytes()))
}

pub(crate) fn offline_tools(home: &Path) -> Result<[PathBuf; 4]> {
    let r = runtime(home)?;
    Ok([r.dotnet, r.sdk, r.reference, r.aspnet])
}

pub(crate) fn snapshot_command(home: &Path, mode: &str) -> Result<Command> {
    let runtime = runtime(home)?;
    let metadata = mode == "metadata";
    let mut cmd = Command::new(runtime.dotnet);
    cmd.current_dir(home.join("roslyn"))
        .env_clear()
        .env("DOTNET_PROCESSOR_COUNT", "1")
        .env("DOTNET_GCConserveMemory", "9")
        .env("DOTNET_TieredPGO", "0")
        .env("DOTNET_TieredCompilation", "0")
        .env(
            "DOTNET_GCHeapHardLimit",
            if metadata { "6800000" } else { "6000000" },
        )
        .env("DOTNET_EnableDiagnostics", "0")
        .args(["exec", "--runtimeconfig"])
        .arg(runtime.sdk.join("Roslyn/bincore/csc.runtimeconfig.json"))
        .args(["Worker.dll", if metadata { "--snapshot" } else { mode }]);
    if std::env::var_os("QUALITY_TIMINGS").as_deref() == Some(std::ffi::OsStr::new("1")) {
        cmd.env("QUALITY_TIMINGS", "1");
    }
    Ok(cmd)
}

fn command(home: &Path) -> Result<Command> {
    let runtime = runtime(home)?;
    let pack = home.join("roslyn");
    let worker = pack.join("Worker.dll");
    let libraries = runtime.sdk.join("Roslyn/bincore");
    let mut cmd = Command::new(runtime.dotnet);
    cmd.current_dir(&pack)
        .env_clear()
        .env("HOME", home)
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_TieredPGO", "0")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_GCHeapHardLimit", "6000000")
        .env("DOTNET_GCConserveMemory", "9")
        .env("DOTNET_PROCESSOR_COUNT", "4")
        .args(["exec", "--runtimeconfig"])
        .arg(libraries.join("csc.runtimeconfig.json"))
        .arg(worker)
        .arg(runtime.reference)
        .arg(runtime.aspnet)
        .arg("--graph")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(cmd)
}

fn exchange(input: ChildStdin, output: ChildStdout, request: &Value) -> Result<Value> {
    let mut reader = BufReader::new(output.take(MAX_REPLY + 1));
    let mut greeting = String::new();
    reader.by_ref().take(16).read_line(&mut greeting)?;
    ensure!(greeting.trim_end() == "READY", "Roslyn no se inició");
    let mut stream = BufWriter::new(input);
    serde_json::to_writer(&mut stream, request)?;
    stream.write_all(b"\n")?;
    stream.flush()?;
    drop(stream);
    let mut data = Vec::new();
    reader.read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= MAX_REPLY && !data.is_empty(),
        "Respuesta de Roslyn incompleta o excesiva"
    );
    Ok(serde_json::from_slice(&data)?)
}

#[derive(Debug)]
pub(crate) struct Unsupported;
impl std::fmt::Display for Unsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Solución fuera del subconjunto semántico compatible")
    }
}

// The worker reports project-relative evidence. Rebase only the paths,
// not symbol or assembly identities, to the native scan root.
fn rebase(reply: &mut Value, root: &Path, request: &Value) -> Result<()> {
    let mut prefixes = BTreeMap::new();
    for item in request.as_array().context("Faltan proyectos")? {
        let folder = Path::new(item["Folder"].as_str().context("Falta carpeta")?);
        let parent = folder.parent().context("Carpeta sin padre")?;
        if parent != root {
            prefixes.insert(
                item["Name"].as_str().context("Falta proyecto")?,
                parent
                    .strip_prefix(root)?
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
    if prefixes.is_empty() {
        return Ok(());
    }
    for edge in reply["edges"].as_array_mut().context("Faltan relaciones")? {
        let file = edge["file"].as_str().context("Falta origen")?;
        let (name, _) = file.split_once('/').context("Origen no válido")?;
        if let Some(prefix) = prefixes.get(name) {
            edge["file"] = json!(format!("{prefix}/{file}"));
        }
    }
    for row in reply["diagnostics"]
        .as_array_mut()
        .context("Faltan diagnósticos")?
    {
        if let Some(prefix) = prefixes.get(row["Project"].as_str().context("Falta proyecto")?) {
            row["prefix"] = json!(prefix);
        }
    }
    Ok(())
}

type Request = (Value, BTreeMap<String, String>);
fn invoke(mut cmd: Command, root: &Path, prepared: Option<Request>) -> Result<Analysis> {
    let mut child = cmd.spawn().context("No se pudo iniciar Roslyn")?;
    let input = child.stdin.take().context("Falta entrada")?;
    let output = child.stdout.take().context("Falta salida")?;
    std::thread::scope(|scope| {
        let (tx, rx) = mpsc::sync_channel(1);
        scope.spawn(move || {
            // Prepare verified inputs while the isolated worker warms up.
            let result = prepared
                .map_or_else(|| solution::load(root), Ok)
                .context(Unsupported)
                .and_then(|(request, inputs)| {
                    let mut reply = exchange(input, output, &request)?;
                    validate(&request, &reply)?;
                    rebase(&mut reply, root, &request)?;
                    Ok(Analysis { inputs, reply })
                });
            let _ = tx.send(result);
        });
        let result = rx
            .recv_timeout(Duration::from_secs(30))
            .context("Roslyn no respondió en 30 segundos")
            .and_then(|response| response);
        if result.is_err() {
            let _ = child.kill();
        }
        let status = child.wait()?;
        let reply = result?;
        ensure!(status.success(), "Roslyn terminó de forma inesperada");
        Ok(reply)
    })
}

fn validate(request: &Value, reply: &Value) -> Result<()> {
    let projects = request.as_array().context("Solicitud sin proyectos")?;
    ensure!(
        !projects.iter().any(|p| p.get("Folder").is_some()) || reply["relativePaths"] == true,
        "Actualiza el paquete local de Roslyn para conservar las rutas de origen"
    );
    let names: Vec<_> = projects.iter().map(|p| &p["Name"]).collect();
    let count: usize = projects
        .iter()
        .filter_map(|p| p["Files"].as_array())
        .map(Vec::len)
        .sum();
    ensure!(
        reply["files"] == count
            && reply["projects"] == json!(names)
            && reply["rebuilt"] == json!(names)
            && reply["parsed"] == count
            && count > 0,
        "Cobertura de Roslyn incompleta"
    );
    ensure!(
        reply["rss_bytes"]
            .as_u64()
            .is_some_and(|n| (1..=MAX_RSS).contains(&n)),
        "Roslyn excedió el presupuesto de memoria o no informó su consumo"
    );
    let mut errors = Vec::new();
    for row in reply["diagnostics"]
        .as_array()
        .context("Faltan diagnósticos")?
    {
        match row["Severity"].as_str() {
            Some("Error") => errors.push(row["Id"].as_str().context("Falta identificador")?),
            Some("Warning") => (),
            _ => anyhow::bail!("Severidad de Roslyn no válida"),
        }
    }
    errors.sort_unstable();
    ensure!(
        reply["errors"] == json!(errors) && reply["edges"].is_array(),
        "Resultado semántico inconsistente"
    );
    Ok(())
}

pub(crate) struct Analysis {
    inputs: BTreeMap<String, String>,
    reply: Value,
}

impl Analysis {
    pub(crate) fn run(home: &Path, root: &Path) -> Result<Self> {
        // Classic solutions commonly mix SDKs. Reject unsupported layouts
        // before starting .NET, and reuse the exact request if compatible.
        let prepared = if crate::solution::has_classic(root)? {
            Some(solution::load(root).context(Unsupported)?)
        } else {
            None
        };
        invoke(command(home)?, root, prepared)
    }

    pub(crate) fn publish(
        &self,
        root: &Path,
        directory: &Path,
        native: &mut Value,
        code: u8,
    ) -> Result<(u8, String)> {
        ensure!(
            self.inputs == solution::inventory(root)?,
            "El proyecto cambió durante el análisis"
        );
        let summary = semantic_report::publish(directory, &self.inputs, native, &self.reply, code)?;
        let errors = self.reply["errors"]
            .as_array()
            .context("Faltan errores")?
            .len();
        let quality = &mut native["quality"];
        quality["semantic"] = json!({"compiler_errors":errors, "report":"SEMANTIC.md",
            "graph":"semantic-graph.json", "diagnostics":"diagnostics.json"});
        let mut status = code;
        if errors > 0 && code == 0 {
            status = 1;
            quality["exit_code"] = json!(status);
            quality["status"] = json!("failed");
        }
        Ok((status, summary))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_partial_and_over_budget_responses() {
        let request = json!([{"Name":"A","Files":["a.cs"]}]);
        let mut reply = json!({"projects":["A"],"files":1,"rebuilt":["A"],"parsed":1,
            "rss_bytes":MAX_RSS,"errors":[],"diagnostics":[],"edges":[]});
        assert!(validate(&request, &reply).is_ok());
        let nested = json!([{"Name":"A","Files":["A/Sub/a.cs"],"Folder":"A"}]);
        assert!(validate(&nested, &reply).is_err());
        reply["relativePaths"] = json!(true);
        assert!(validate(&nested, &reply).is_ok());
        for (key, bad) in [
            ("rss_bytes", json!(MAX_RSS + 1)),
            ("parsed", json!(0)),
            ("errors", json!(["CS1001"])),
            ("edges", Value::Null),
            ("rebuilt", json!([])),
        ] {
            let good = reply[key].take();
            reply[key] = bad;
            assert!(validate(&request, &reply).is_err());
            reply[key] = good;
        }
    }
}
