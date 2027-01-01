mod catalog;
mod classic;
mod compatibility;
mod contract;
mod dispatch;
#[cfg(test)]
mod dispatch_bench;
mod graph;
mod hotspots;
mod incremental;
mod markdown;
mod matcher;
mod packs;
mod protocol;
mod relations;
mod review;
mod rules;
mod semantic_report;
mod snapshot;
mod solution;
mod supervisor;
mod syntax;
mod timing;
mod web;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

#[derive(Parser)]
#[command(version, about = "Análisis local de código con informes Markdown")]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Profile {
    Default,
    Focused,
    Extended,
}

impl Profile {
    fn settings(self) -> (&'static str, &'static str) {
        match self {
            Self::Default => ("default", include_str!("../profiles/default.toml")),
            Self::Focused => ("focused", include_str!("../profiles/focused.toml")),
            Self::Extended => ("extended", include_str!("../profiles/extended.toml")),
        }
    }
}

#[derive(Subcommand)]
enum Action {
    /// Administra el catálogo declarativo local
    Rules {
        #[command(subcommand)]
        action: rules::Action,
    },
    /// Revisa hotspots locales y consulta decisiones
    Hotspots {
        #[command(subcommand)]
        action: review::Action,
    },
    /// Consulta o instala el motor compartido
    Packs {
        #[command(subcommand)]
        action: packs::Action,
    },
    /// Analiza un directorio sin descargar ni publicar
    Scan {
        #[arg(default_value = ".")]
        root: PathBuf,
        /// Perfil local; extended incluye comprobaciones experimentales
        #[arg(long, value_enum, default_value = "default")]
        profile: Profile,
        /// Solicita una política instalada; repite para combinar varias
        #[arg(long, conflicts_with = "profile")]
        pack: Vec<String>,
        /// Detector web nativo o catálogo compilado local
        #[arg(long, value_enum, default_value = "native")]
        rules: dispatch::Mode,
        #[arg(long)]
        coverage: Vec<PathBuf>,
        /// Crea un índice SQLite aparte para esta revisión
        #[arg(long)]
        graph: bool,
        /// Reutiliza resultados por archivo en una caché privada local
        #[arg(long, hide = true)]
        incremental: bool,
        /// Exige el análisis semántico local para soluciones .NET 10 compatibles
        #[arg(long)]
        semantic: bool,
        /// Limita a dos procesos de análisis aislados
        #[arg(long, hide = true)]
        bounded: bool,
    },
    /// Consulta un grafo semántico inmutable
    Relations(relations::Query),
    /// Repite análisis con caché temporal hasta recibir EOF
    Session {
        root: PathBuf,
        #[arg(long, hide = true)]
        bounded: bool,
    },
    /// Estima el impacto por consumidores directos e indirectos
    Impact(Selection),
    /// Prepara contexto Markdown local para un asistente externo
    Context {
        #[command(flatten)]
        selection: Selection,
        /// Prioriza los consumidores y dependencias de una ruta exacta del índice
        #[arg(long)]
        changed: Option<String>,
        /// Tamaño máximo de la salida UTF-8 en bytes
        #[arg(long, default_value_t = 4096)]
        max_bytes: usize,
    },
    /// Consulta el índice histórico sin cargar el proyecto
    Graph {
        #[arg(long)]
        analysis: String,
        symbol: String,
        /// Tras definitions, references, callers o dependencies, indica el símbolo
        #[arg(conflicts_with = "incoming")]
        target: Option<String>,
        /// Consultar consumidores en vez de dependencias
        #[arg(long)]
        incoming: bool,
        #[arg(long, default_value_t = 1)]
        depth: usize,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
}

#[derive(clap::Args)]
struct Selection {
    #[arg(long)]
    analysis: String,
    symbol: String,
    #[arg(long, default_value_t = 2)]
    depth: usize,
    #[arg(long, default_value_t = 20)]
    limit: usize,
}

fn graph_path(home: &Path, analysis: &str, depth: usize, limit: usize) -> Result<PathBuf> {
    ensure!(
        analysis.starts_with("run-")
            && analysis.len() <= 64
            && analysis
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "ID de análisis inválido"
    );
    ensure!(
        (1..=5).contains(&depth) && (1..=100).contains(&limit),
        "Profundidad 1–5, límite 1–100"
    );
    let db = home.join("reports").join(analysis).join("graph.sqlite");
    ensure!(
        db.is_file() && !db.is_symlink(),
        "No hay grafo para ese análisis"
    );
    Ok(db)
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

fn limitations(root: &Path, semantic: bool) -> Vec<String> {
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
            "cs" | "csproj" | "sln" | "slnx" if !semantic => {
                missing.insert(
                    "C# sin análisis semántico; se requiere una solución .sln o .slnx compatible",
                );
            }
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

type Provision = (PathBuf, String, Vec<String>);
fn provision(home: &Path, names: &[String], base: &str) -> Result<Option<Provision>> {
    catalog::load()?.resolve(names)?;
    let Ok(engine) = packs::engine(home) else {
        return Ok(None);
    };
    let Ok((policy, selected)) = packs::policy(home, names, base) else {
        return Ok(None);
    };
    Ok(Some((engine, policy, selected)))
}

type Prepared = (Option<Provision>, Result<Option<supervisor::Analysis>>);
fn prepare(
    home: &Path,
    root: &Path,
    pack: &[String],
    base: &str,
    needs_worker: bool,
) -> Result<Prepared> {
    if needs_worker {
        // Hash the signed native pack while the separately verified, offline
        // .NET worker starts. No native engine is executed before verification.
        std::thread::scope(|scope| -> Result<_> {
            let checking = scope.spawn(|| provision(home, pack, base));
            let semantic = supervisor::Analysis::run(home, root);
            let verified = checking
                .join()
                .map_err(|_| anyhow::anyhow!("Error verificando el motor"))??;
            Ok((verified, semantic.map(Some)))
        })
    } else {
        Ok((provision(home, pack, base)?, Ok(None)))
    }
}

fn scope_report(
    root: &Path,
    semantic: bool,
    partial_solution: bool,
) -> (Vec<String>, Option<compatibility::Inventory>) {
    let gaps = limitations(root, semantic || partial_solution);
    let compatibility = partial_solution.then(|| compatibility::inspect(root));
    (gaps, compatibility)
}

fn supplemental_analysis(
    home: &Path,
    root: &Path,
    dir: &Path,
    partial_solution: bool,
    gaps: &mut Vec<String>,
) -> Result<Option<snapshot::Summary>> {
    if !partial_solution {
        return Ok(None);
    }
    let snapshot = snapshot::run(home, root, dir)
        .context("No se pudo validar la instantánea semántica local")?;
    let reason = if snapshot.is_some() {
        "Roslyn parcial: entradas reconstruidas sin equivalencia de compilación verificada."
    } else {
        "Solución no compatible con Roslyn: solo análisis nativo. Consulta DOTNET.md."
    };
    gaps.push(reason.to_owned());
    Ok(snapshot)
}

struct ScanOptions<'a> {
    graph: bool,
    cache: &'a Path,
    semantic: bool,
}

fn scan(
    home: &Path,
    root: &Path,
    coverage: &[PathBuf],
    options: ScanOptions<'_>,
    profile: Profile,
    rules: dispatch::Mode,
    pack: &[String],
) -> Result<u8> {
    let mut clock = timing::Timer::start();
    let detector = dispatch::Engine::load(rules, home)?;
    let requested = std::path::absolute(root)?;
    let root = root.canonicalize()?;
    ensure!(
        root.is_dir() && !home.starts_with(&root) && !home.starts_with(requested),
        "Selecciona un proyecto, no el directorio de datos"
    );
    let (label, base) = profile.settings();
    let installed = home.try_exists()?;
    ensure!(
        !installed || !home.canonicalize()?.starts_with(&root),
        "Los informes deben quedar fuera del proyecto"
    );
    let needs_worker = installed && (options.semantic || solution::has_solution(&root)?);
    let (verified, semantic) = prepare(home, &root, pack, base, needs_worker)?;
    let Some((engine, policy, selected)) = verified else {
        println!(
            "# Análisis incompleto\n\nFalta el motor o una política verificada. Informa al usuario y solicita autorización antes de instalar.\n\n`quality packs plan {}`",
            if pack.is_empty() {
                "core".to_string()
            } else {
                pack.join(" ")
            }
        );
        return Ok(3);
    };

    let semantic = match semantic {
        Err(e) if !options.semantic && e.is::<supervisor::Unsupported>() => None,
        result => result?,
    };
    private_dir(&home.join("reports"))?;
    let run = tempfile::Builder::new()
        .prefix("run-")
        .tempdir_in(home.join("reports"))?;
    let json = run.path().join("analysis.json");
    let config = run.path().join("policy.toml");
    fs::write(&config, &policy)?;
    // Bound concurrency, never the set of rules or files.
    let jobs = "2";
    let mut cmd = Command::new(engine);
    cmd.env_clear()
        .args([
            "scan",
            "--sandbox",
            "require",
            "--jobs",
            jobs,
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
    // Walk metadata while the isolated engine scans; keep file contents
    // restricted to the hash-verified inventory returned by that engine.
    // Mixed solutions can exceed a packed generation. Stream file entries
    // instead of retaining the old and replacement snapshots together.
    let partial_solution = semantic.is_none()
        && (needs_worker || snapshot::catalog_path(home, &root)?.try_exists()?);
    let cache_lock = incremental::configure(&mut cmd, options.cache, &root, !partial_solution)?;
    clock.mark("prepare");
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let (mut gaps, compatibility) = scope_report(&root, semantic.is_some(), partial_solution);
    let status = child.wait()?;
    drop(cache_lock);
    ensure!(
        matches!(status.code(), Some(0 | 1)) && json.is_file(),
        "No se pudo completar la ejecución aislada del motor ({})",
        status
    );
    clock.mark("native");
    let snapshot = supplemental_analysis(home, &root, run.path(), partial_solution, &mut gaps)?;
    clock.mark("supplemental");
    let mut report: Value = serde_json::from_slice(&fs::read(&json)?)?;
    ensure!(
        report["tool"] == "sonda" && report["version"] == "0.4.1" && report["report_version"] == 1,
        "Versión de informe incompatible"
    );
    report["quality_profile"] = Value::String(label.to_owned());
    hotspots::scan(&root, &mut report, &detector)?;
    let id = run
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    review::register(home, &id, &mut report)?;
    let exit = contract::finish(&mut report, &id, &policy, gaps)?;
    report["quality"]["packs"] = serde_json::json!({"engine":catalog::ENGINE,"catalog":catalog::fingerprint(),"revision":1,"policies":selected});
    let (exit, detail) = match semantic {
        Some(analysis) => analysis.publish(&root, run.path(), &mut report, exit)?,
        None => (exit, String::new()),
    };
    let mut md = markdown::render(&report)?;
    if let Some(info) = compatibility {
        info.publish(run.path(), &mut report, &mut md, snapshot.is_some())?;
        if let Some(summary) = snapshot {
            summary.publish(&root, &mut report, &mut md)?;
        }
    }
    snapshot::describe(run.path(), &mut md, &mut report)?;
    web::publish(options.cache, &root, &selected, &mut report, &mut md)?;
    md.push_str(&hotspots::render(&report)?);
    md.push_str(&format!(
        "\nContrato local v1 · salida: {exit} · vulnerabilidades confirmadas: {}\n",
        report["confirmed_vulnerabilities"]
    ));
    md.push_str(&format!("\n## Registro local\n\n- ID: `{id}`\n- Perfil local: `{label}`\n- Motor: Sonda {}. Alcance: proyecto completo, sin línea base ni publicación.\n",catalog::ENGINE));
    if !selected.is_empty() {
        md.push_str(&format!(
            "\n- Políticas del catálogo v1: {}. No limitan el inventario por lenguaje.\n",
            selected.join(", ")
        ));
    }
    clock.mark("reports");
    append_graph(&mut md, &options, run.path(), &root, &report, &id);
    clock.mark("graph");
    if !detail.is_empty() {
        md.push_str("\n[Informe semántico](SEMANTIC.md)\n");
    }
    fs::write(run.path().join("SUMMARY.md"), &md)?;
    let mut output = std::io::BufWriter::new(fs::File::create(run.path().join("result.json"))?);
    serde_json::to_writer(&mut output, &report)?;
    output.into_inner()?;
    fs::remove_file(json)?;
    snapshot::commit_inventory(home, &root, run.path())?;
    eprintln!("Informe: {}", run.keep().join("SUMMARY.md").display());
    print!("{md}{detail}");
    Ok(exit)
}

fn append_graph(
    md: &mut String,
    options: &ScanOptions<'_>,
    dir: &Path,
    root: &Path,
    report: &Value,
    id: &str,
) {
    if options.graph {
        let db = dir.join("graph.sqlite");
        match graph::build_cached(root,report,&db,Some(options.cache)) {
            Ok((count,batched))=>{md.push_str(&format!("\n## Grafo local (parcial)\n\nÍndice creado: {count} relaciones. Consulta esta instantánea con `quality graph --analysis {id} SIMBOLO`. No representa el comportamiento en ejecución.\n"));
                if batched{
                    md.push_str("Roslyn por lotes integrado (parcial). Consulta semantic_edges para el detalle.\n");
                }else{match relations::bridge::append(dir,report){
                    Ok(Some(n))=>md.push_str(&format!("Roslyn: {n} llamadas entre archivos añadidas. Consulta semantic_edges para el detalle por símbolo.\n")),
                    Ok(None)=>{},
                    Err(_)=>md.push_str("No se pudo unir Roslyn de forma verificable. Solo se muestra el grafo base.\n"),
                }}
                #[cfg(feature="oxc-lab")]
                md.push_str("Grafo web experimental: consulta web_bindings, web_scopes y web_refs en graph.sqlite para resolver usos locales por ámbito.\n");
            },
            Err(_)=>md.push_str("\nGrafo no disponible: no se pudo indexar esta instantánea. El resultado del análisis no cambia.\n"),
        }
    } else {
        md.push_str(
            "\nÍndice SQLite no solicitado. Usa `quality scan . --graph` para generarlo.\n",
        );
    }
}

fn execute() -> Result<u8> {
    let cli = Cli::parse();
    let home = home()?;
    match cli.command {
        Action::Rules { action } => {
            rules::run(&home, action)?;
            Ok(0)
        }
        Action::Hotspots { action } => {
            review::run(&home, action)?;
            Ok(0)
        }
        Action::Packs { action } => {
            if !matches!(action, packs::Action::Plan(_)) {
                private_dir(&home)?;
            }
            packs::run(&home, action)?;
            Ok(0)
        }
        Action::Session { root, .. } => incremental::session(&home, &root),
        Action::Relations(query) => {
            relations::run(query)?;
            Ok(0)
        }
        Action::Scan {
            root,
            coverage,
            graph,
            incremental: _,
            semantic,
            bounded: _,
            profile,
            rules,
            pack,
        } => scan(
            &home,
            &root,
            &coverage,
            ScanOptions {
                graph,
                semantic,
                cache: &home,
            },
            profile,
            rules,
            &pack,
        ),
        Action::Context {
            selection: q,
            changed,
            max_bytes,
        } => {
            ensure!(
                (512..=65536).contains(&max_bytes),
                "Tamaño permitido: 512–65536 bytes"
            );
            let db = graph_path(&home, &q.analysis, q.depth, q.limit)?;
            print!(
                "{}",
                graph::context::render(&db, &q, max_bytes, changed.as_deref())?
            );
            Ok(0)
        }
        Action::Impact(q) => {
            let db = graph_path(&home, &q.analysis, q.depth, q.limit)?;
            let impact = graph::impact(&db, &q.symbol, q.depth, q.limit)?;
            println!("Instantánea histórica: `{}`.\n\n{impact}", q.analysis);
            Ok(0)
        }
        Action::Graph {
            analysis,
            symbol,
            target,
            incoming,
            depth,
            limit,
        } => {
            let db = graph_path(&home, &analysis, depth, limit)?;
            let result = match target {
                None => graph::query(&db, &symbol, incoming, depth, limit)?,
                Some(name) if symbol == "dependencies" => {
                    graph::query(&db, &name, false, depth, limit)?
                }
                Some(name) => graph::lookup(&db, &symbol, &name, limit)?,
            };
            println!(
                "Instantánea histórica: `{analysis}`. Puede no coincidir con el código actual.\n\n{result}"
            );
            Ok(0)
        }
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

#[cfg(test)]
mod standard_scan_tests {
    use super::*;

    #[test]
    fn csharp_without_semantic_coverage_is_not_clean() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let root = folder.path();
        fs::write(root.join("App.cs"), "class App {}")?;
        assert!(!solution::has_solution(root)?);
        assert!(
            limitations(root, false)
                .iter()
                .any(|gap| gap.contains("C#"))
        );
        assert!(limitations(root, true).is_empty());
        fs::write(root.join("App.slnx"), "<Solution/>")?;
        assert!(solution::has_solution(root)?);
        assert!(supervisor::Analysis::run(root, root).is_err());
        Ok(())
    }
}
