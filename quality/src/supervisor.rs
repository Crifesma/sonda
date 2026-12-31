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
}

fn command(home: &Path) -> Result<Command> {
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

fn invoke(mut cmd: Command, root: &Path) -> Result<Analysis> {
    let mut child = cmd.spawn().context("No se pudo iniciar Roslyn")?;
    let input = child.stdin.take().context("Falta entrada")?;
    let output = child.stdout.take().context("Falta salida")?;
    std::thread::scope(|scope| {
        let (tx, rx) = mpsc::sync_channel(1);
        scope.spawn(move || {
            // Prepare verified inputs while the isolated worker warms up.
            let result = solution::load(root).and_then(|(request, inputs)| {
                let reply = exchange(input, output, &request)?;
                validate(&request, &reply)?;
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
        invoke(command(home)?, root)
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
