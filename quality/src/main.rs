mod markdown;
mod packs;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

#[derive(Parser)]
#[command(version, about = "Análisis local de código con informes Markdown")]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Consulta o instala el motor compartido
    Packs {
        #[command(subcommand)]
        action: packs::Action,
    },
    /// Analiza un directorio sin descargar ni publicar
    Scan {
        #[arg(default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        coverage: Vec<PathBuf>,
    },
}

fn home() -> Result<PathBuf> {
    let base = if let Some(p) = env::var_os("QUALITY_HOME") {
        PathBuf::from(p)
    } else if cfg!(windows) {
        PathBuf::from(env::var_os("LOCALAPPDATA").context("Falta LOCALAPPDATA")?)
            .join("QualityScanner")
    } else {
        let user = PathBuf::from(env::var_os("HOME").context("Falta HOME")?);
        if cfg!(target_os = "macos") {
            user.join("Library/Application Support/QualityScanner")
        } else {
            env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| user.join(".local/share"))
                .join("quality-scanner")
        }
    };
    ensure!(
        base.is_absolute(),
        "El directorio de datos debe ser absoluto"
    );
    Ok(base)
}
fn private_dir(path: &Path) -> Result<()> {
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.recursive(true).create(path)?;
    ensure!(!path.is_symlink(), "Directorio de datos no válido");
    Ok(())
}

fn limitations(root: &Path) -> Vec<String> {
    let mut missing = std::collections::BTreeSet::new();
    for entry in ignore::WalkBuilder::new(root).follow_links(false).build() {
        let Ok(entry) = entry else {
            missing.insert("lectura");
            continue;
        };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        match entry
            .path()
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "html" | "htm" | "css" | "scss" | "less" => {
                missing.insert("HTML/CSS");
            }
            "vue" => {
                missing.insert("plantillas y estilos Vue");
            }
            "razor" | "cshtml" => {
                missing.insert("Razor");
            }
            _ => {}
        }
    }
    missing
        .into_iter()
        .map(|m| format!("Cobertura parcial: {m}"))
        .collect()
}

fn scan(home: &Path, root: &Path, coverage: &[PathBuf]) -> Result<u8> {
    let root = root.canonicalize()?;
    ensure!(
        root.is_dir() && !home.starts_with(&root),
        "Selecciona un proyecto, no el directorio de datos"
    );
    let Ok(engine) = packs::engine(home) else {
        println!(
            "# Análisis incompleto\n\nNo hay un motor verificado. Informa al usuario y solicita autorización antes de instalar.\n\n`quality packs plan core`"
        );
        return Ok(3);
    };
    private_dir(&home.join("reports"))?;
    ensure!(
        !home.canonicalize()?.starts_with(&root),
        "Los informes deben quedar fuera del proyecto"
    );
    let run = tempfile::Builder::new()
        .prefix("run-")
        .tempdir_in(home.join("reports"))?;
    let json = run.path().join("analysis.json");
    let config = run.path().join("policy.toml");
    fs::write(&config, "# Use engine defaults, not project overrides.\n")?;
    let mut cmd = Command::new(engine);
    cmd.env_clear()
        .args([
            "scan",
            "--sandbox",
            "require",
            "--jobs",
            "4",
            "--no-baseline",
            "--new-code",
            "none",
            "--format",
            "json",
        ])
        .arg("--config")
        .arg(config)
        .arg("--output")
        .arg(&json)
        .arg(&root);
    for file in coverage {
        cmd.arg("--coverage").arg(file.canonicalize()?);
    }
    let output = cmd.output()?;
    ensure!(
        matches!(output.status.code(), Some(0 | 1)) && json.is_file(),
        "No se pudo completar la ejecución aislada del motor ({})",
        output.status
    );
    let mut report: Value = serde_json::from_reader(fs::File::open(&json)?)?;
    ensure!(
        report["tool"] == "sonda" && report["version"] == "0.4.1" && report["report_version"] == 1,
        "Versión de informe incompatible"
    );
    let empty = report["files"]
        .as_array()
        .context("Falta inventario")?
        .is_empty();
    let warnings = report["warnings"]
        .as_array_mut()
        .context("Faltan advertencias")?;
    warnings.extend(limitations(&root).into_iter().map(Value::String));
    if empty {
        warnings.push(Value::String("Ningún archivo analizable".into()));
    }
    let incomplete = !warnings.is_empty()
        || report["gate"]["conditions"]
            .as_array()
            .context("Faltan condiciones")?
            .iter()
            .any(|c| c["status"] == "no_data");
    let mut md = markdown::render(&report)?;
    let id = run
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    md.push_str(&format!("\n## Registro local\n\n- ID: `{id}`\n- Motor: Sonda 0.4.1. Alcance: proyecto completo, sin línea base ni publicación.\n"));
    fs::write(run.path().join("SUMMARY.md"), &md)?;
    fs::write(run.path().join("result.json"), serde_json::to_vec(&report)?)?;
    fs::remove_file(json)?;
    eprintln!("Informe: {}", run.keep().join("SUMMARY.md").display());
    print!("{md}");
    Ok(if incomplete {
        3
    } else if report["gate"]["passed"] == true {
        0
    } else {
        1
    })
}

fn execute() -> Result<u8> {
    let cli = Cli::parse();
    let home = home()?;
    match cli.command {
        Action::Packs { action } => {
            private_dir(&home)?;
            packs::run(&home, action)?;
            Ok(0)
        }
        Action::Scan { root, coverage } => scan(&home, &root, &coverage),
    }
}
fn main() -> ExitCode {
    match execute() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("Error: {error:#}");
            ExitCode::from(2)
        }
    }
}
