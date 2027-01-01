//! Source-bound queries over the optional .NET semantic snapshot.

pub(crate) mod bridge;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;

const MAX_SNAPSHOT_BYTES: u64 = 128 * 1024 * 1024;

#[derive(clap::Args, Debug)]
pub(crate) struct Query {
    /// Relación que se quiere consultar
    #[arg(value_parser = ["consumers", "dependencies", "implementations", "impact"])]
    pub(crate) query: String,
    /// Identificador completo o nombre corto único
    pub(crate) symbol: String,
    /// Instantánea semántica de un análisis previo
    #[arg(long)]
    pub(crate) snapshot: PathBuf,
    /// Raíz para comprobar la vigencia de la instantánea
    #[arg(long)]
    pub(crate) root: Option<PathBuf>,
    /// Profundidad máxima para impact
    #[arg(long, default_value_t = 3)]
    pub(crate) depth: usize,
    /// Número máximo de relaciones distintas
    #[arg(long, default_value_t = 50)]
    pub(crate) limit: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Consumers,
    Dependencies,
    Implementations,
    Impact,
}

impl Mode {
    fn parse(value: &str) -> Result<Self> {
        match value {
            "consumers" => Ok(Self::Consumers),
            "dependencies" => Ok(Self::Dependencies),
            "implementations" => Ok(Self::Implementations),
            "impact" => Ok(Self::Impact),
            _ => bail!("Consulta no reconocida: {value}"),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    schema: u32,
    run: String,
    inputs: BTreeMap<String, String>,
    edges: Vec<Edge>,
    partial: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    source: String,
    target: String,
    kind: String,
    file: String,
    line: usize,
}

impl Snapshot {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == 1,
            "Versión de instantánea semántica incompatible"
        );
        ensure!(
            !self.run.is_empty(),
            "La instantánea no contiene un identificador de ejecución"
        );
        for (path, digest) in &self.inputs {
            ensure!(!path.is_empty(), "La instantánea contiene una ruta vacía");
            ensure!(
                digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()),
                "La instantánea contiene un hash SHA-256 inválido para `{path}`"
            );
        }
        for edge in &self.edges {
            ensure!(
                !edge.source.is_empty() && !edge.target.is_empty() && !edge.kind.is_empty(),
                "La instantánea contiene una relación incompleta"
            );
            ensure!(
                edge.line >= 1 && self.inputs.contains_key(&edge.file),
                "Relación sin ubicación válida"
            );
        }
        Ok(())
    }
}

fn load_snapshot(path: &std::path::Path) -> Result<Snapshot> {
    let file = File::open(path)
        .with_context(|| format!("No se pudo abrir la instantánea {}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_SNAPSHOT_BYTES + 1)
        .read_to_end(&mut bytes)
        .context("No se pudo leer la instantánea semántica")?;
    ensure!(
        bytes.len() as u64 <= MAX_SNAPSHOT_BYTES,
        "La instantánea excede el tamaño máximo permitido"
    );
    let snapshot: Snapshot = serde_json::from_slice(&bytes)
        .context("La instantánea semántica no contiene JSON válido")?;
    snapshot.validate()?;
    Ok(snapshot)
}

fn check_freshness(
    expected: &BTreeMap<String, String>,
    actual: &BTreeMap<String, String>,
) -> Result<()> {
    ensure!(
        expected == actual,
        "Instantánea incompatible o desactualizada"
    );
    Ok(())
}

fn short_name(symbol: &str) -> &str {
    symbol
        .split('(')
        .next()
        .unwrap_or_default()
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .rsplit(':')
        .next()
        .unwrap_or_default()
}

fn resolve<'a>(symbols: &'a BTreeSet<&'a str>, name: &str) -> Result<&'a str> {
    if let Some(symbol) = symbols.iter().find(|symbol| **symbol == name) {
        return Ok(*symbol);
    }
    let matches = symbols
        .iter()
        .copied()
        .filter(|symbol| short_name(symbol) == name)
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        bail!(
            "Símbolo desconocido o ambiguo: {}",
            matches
                .iter()
                .take(10)
                .copied()
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    Ok(matches[0])
}

fn index_edges(edges: &[Edge], mode: Mode) -> HashMap<&str, Vec<(&str, usize)>> {
    let mut links: HashMap<&str, Vec<(&str, usize)>> = HashMap::new();
    for (index, edge) in edges.iter().enumerate() {
        match mode {
            Mode::Dependencies => links
                .entry(&edge.source)
                .or_default()
                .push((&edge.target, index)),
            Mode::Impact => {
                links
                    .entry(&edge.target)
                    .or_default()
                    .push((&edge.source, index));
                if edge.kind == "registers" {
                    links
                        .entry(&edge.source)
                        .or_default()
                        .push((&edge.target, index));
                }
            }
            Mode::Implementations if edge.kind == "implements" => links
                .entry(&edge.target)
                .or_default()
                .push((&edge.source, index)),
            Mode::Consumers
                if !matches!(edge.kind.as_str(), "contains" | "implements" | "registers") =>
            {
                links
                    .entry(&edge.target)
                    .or_default()
                    .push((&edge.source, index));
            }
            Mode::Consumers | Mode::Implementations => {}
        }
    }
    links
}

type EdgeKey<'a> = (&'a str, &'a str, &'a str, &'a str, usize);

fn edge_key(edge: &Edge) -> EdgeKey<'_> {
    (
        &edge.source,
        &edge.target,
        &edge.kind,
        &edge.file,
        edge.line,
    )
}

fn query_edges<'a>(
    edges: &'a [Edge],
    mode: Mode,
    name: &str,
    depth: usize,
    limit: usize,
) -> Result<Vec<(usize, &'a Edge)>> {
    ensure!(
        (1..=8).contains(&depth) && (1..=200).contains(&limit),
        "Consulta fuera de límites"
    );
    let symbols = edges
        .iter()
        .flat_map(|edge| [edge.source.as_str(), edge.target.as_str()])
        .collect::<BTreeSet<_>>();
    let start = resolve(&symbols, name)?;
    let links = index_edges(edges, mode);
    let maximum_depth = if mode == Mode::Impact { depth } else { 1 };
    let mut queue = VecDeque::from([(start, 0usize)]);
    let mut visited = HashSet::from([start]);
    let mut distinct = HashSet::new();
    let mut result = Vec::new();
    while let Some((symbol, level)) = queue.pop_front() {
        for (other, index) in links.get(symbol).into_iter().flatten() {
            let edge = &edges[*index];
            if level + 1 < maximum_depth && visited.insert(other) {
                queue.push_back((other, level + 1));
            }
            if !distinct.insert(edge_key(edge)) {
                continue;
            }
            result.push((level + 1, edge));
            if result.len() >= limit {
                return Ok(result);
            }
        }
    }
    Ok(result)
}

fn render(
    snapshot: &Snapshot,
    mode: Mode,
    name: &str,
    depth: usize,
    limit: usize,
) -> Result<String> {
    let results = query_edges(&snapshot.edges, mode, name, depth, limit)?;
    let mut output = format!("# Relaciones · {}\n\n", snapshot.run);
    if snapshot.partial {
        output.push_str("Cobertura semántica parcial.\n");
    }
    if mode == Mode::Impact {
        output.push_str("Impacto potencial, no ejecución confirmada.\n");
    }
    for (level, edge) in results {
        output.push_str(&format!(
            "- {level} · {} · `{}` → `{}` · `{}:{}`\n",
            edge.kind, edge.source, edge.target, edge.file, edge.line
        ));
    }
    Ok(output)
}

pub(crate) fn run(query: Query) -> Result<()> {
    let snapshot = load_snapshot(&query.snapshot)?;
    if let Some(root) = query.root.as_deref() {
        let current = crate::solution::inventory(root)?;
        check_freshness(&snapshot.inputs, &current)?;
    }
    let mode = Mode::parse(&query.query)?;
    let output = render(&snapshot, mode, &query.symbol, query.depth, query.limit)?;
    std::io::stdout()
        .lock()
        .write_all(output.as_bytes())
        .context("No se pudo escribir el resultado de relaciones")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Edge, Mode, Snapshot, check_freshness, query_edges, render};
    use std::collections::BTreeMap;

    fn snapshot(edges: Vec<Edge>) -> Snapshot {
        Snapshot {
            schema: 1,
            run: "scan-1".to_owned(),
            inputs: BTreeMap::from([("src/a.cs".to_owned(), "a".repeat(64))]),
            edges,
            partial: false,
        }
    }

    fn edge(source: &str, target: &str, kind: &str) -> Edge {
        Edge {
            source: source.to_owned(),
            target: target.to_owned(),
            kind: kind.to_owned(),
            file: "src/a.cs".to_owned(),
            line: 4,
        }
    }

    #[test]
    fn query_modes_keep_python_direction_and_filtering_semantics() {
        let graph = snapshot(vec![
            edge("App.PriceCatalog", "Data.Store", "calls"),
            edge("Service.CustomCatalog", "Data.Store", "implements"),
            edge("Container", "App.PriceCatalog", "contains"),
            edge("Container", "Service.CustomCatalog", "registers"),
            edge("Job", "Data.Store", "reads"),
        ]);

        let consumers = query_edges(&graph.edges, Mode::Consumers, "Store", 8, 20).unwrap();
        assert_eq!(consumers.len(), 2);
        assert_eq!(consumers[0].1.source, "App.PriceCatalog");
        assert_eq!(consumers[1].1.source, "Job");

        let dependencies =
            query_edges(&graph.edges, Mode::Dependencies, "App.PriceCatalog", 1, 20).unwrap();
        assert_eq!(dependencies.len(), 1);
        assert_eq!(dependencies[0].1.target, "Data.Store");

        let implementations =
            query_edges(&graph.edges, Mode::Implementations, "Data.Store", 1, 20).unwrap();
        assert_eq!(implementations.len(), 1);
        assert_eq!(implementations[0].1.source, "Service.CustomCatalog");
    }

    #[test]
    fn impact_traverses_registers_in_both_directions_and_deduplicates() {
        let graph = snapshot(vec![
            edge("Service.PriceCatalog", "Api.PriceCatalog", "registers"),
            edge("Client", "Service.PriceCatalog", "calls"),
        ]);
        let result = query_edges(&graph.edges, Mode::Impact, "Api.PriceCatalog", 2, 20).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].0, 1);
        assert_eq!(result[0].1.kind, "registers");
        assert_eq!(result[1].0, 2);
        assert_eq!(result[1].1.source, "Client");
    }

    #[test]
    fn exact_names_win_and_ambiguous_short_names_are_rejected() {
        let graph = snapshot(vec![
            edge("One.PriceCatalog", "Shared", "calls"),
            edge("Two.PriceCatalog", "Other", "calls"),
        ]);
        assert!(query_edges(&graph.edges, Mode::Dependencies, "PriceCatalog", 3, 50).is_err());
        assert_eq!(
            query_edges(&graph.edges, Mode::Dependencies, "One.PriceCatalog", 3, 50).unwrap()[0]
                .1
                .target,
            "Shared"
        );

        let exact = snapshot(vec![
            edge("PriceCatalog", "Exact", "calls"),
            edge("Other.PriceCatalog", "Qualified", "calls"),
        ]);
        assert_eq!(
            query_edges(&exact.edges, Mode::Dependencies, "PriceCatalog", 3, 50).unwrap()[0]
                .1
                .target,
            "Exact"
        );
        assert!(query_edges(&graph.edges, Mode::Impact, "One.PriceCatalog", 0, 50).is_err());
        assert!(query_edges(&graph.edges, Mode::Impact, "One.PriceCatalog", 1, 201).is_err());
    }

    #[test]
    fn freshness_is_an_exact_inventory_match_and_render_is_stable() {
        let expected = BTreeMap::from([("src/a.cs".to_owned(), "a".repeat(64))]);
        assert!(check_freshness(&expected, &expected).is_ok());
        assert!(check_freshness(&expected, &BTreeMap::new()).is_err());

        let mut graph = snapshot(vec![edge("App.PriceCatalog", "Data.Store", "calls")]);
        graph.partial = true;
        assert_eq!(
            render(&graph, Mode::Impact, "Data.Store", 3, 50).unwrap(),
            "# Relaciones · scan-1\n\nCobertura semántica parcial.\nImpacto potencial, no ejecución confirmada.\n- 1 · calls · `App.PriceCatalog` → `Data.Store` · `src/a.cs:4`\n"
        );
    }
}
