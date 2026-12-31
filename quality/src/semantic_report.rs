//! Validated serialization for the optional Roslyn semantic report.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};

use anyhow::{Context, Result, anyhow, ensure};
use serde_json::{Map, Value, json};

const GRAPH: &str = "semantic-graph.json";
const DIAGNOSTICS: &str = "diagnostics.json";
const SUMMARY: &str = "SEMANTIC.md";

type FindingKey = (String, u64, u64, String);
type EdgeKey = (String, String, String, String, u64);

#[derive(Clone)]
struct Evidence {
    engine: &'static str,
    row: Value,
}

/// Validate and publish the immutable graph, reconciled diagnostics and summary.
///
/// `inputs` is the exact pre-analysis inventory. The native report must contain
/// the same C# paths and hashes, and every worker edge must refer to an inventoried
/// source file. Files are created exclusively so an existing report is never
/// silently replaced.
pub(crate) fn publish(
    directory: &Path,
    inputs: &BTreeMap<String, String>,
    native: &Value,
    reply: &Value,
    code: u8,
) -> Result<String> {
    validate_directory(directory)?;
    validate_inputs(inputs)?;
    validate_native_inventory(native, inputs)?;

    let run = directory
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| anyhow!("Nombre de ejecución no válido"))?;

    let native_issues = array_field(native, "issues", "informe nativo")?;
    let native_warnings = array_field(native, "warnings", "informe nativo")?;
    let compiler_errors = string_array_field(reply, "errors", "respuesta del compilador")?;
    let compiler_diagnostics = array_field(reply, "diagnostics", "respuesta del compilador")?;

    let (edges, edge_keys) = validate_edges(reply, inputs)?;
    let partial = !compiler_errors.is_empty() || !native_warnings.is_empty();
    let graph = json!({
        "schema": 1,
        "run": run,
        "inputs": inputs,
        "edges": edges,
        "partial": partial,
    });

    let findings = consolidate(native_issues, compiler_diagnostics, inputs)?;
    let diagnostics = json!({
        "schema": 1,
        "run": run,
        "column_unit": "unicode_scalar",
        "native_count": native_issues.len(),
        "compiler_count": compiler_diagnostics.len(),
        "findings": findings,
    });

    let status = if partial { "parcial" } else { "creado" };
    let mut summary = format!(
        "# Análisis semántico .NET 10\n\n\
         - Informe nativo: [SUMMARY.md](SUMMARY.md) · salida {code}\n\
         - Errores del compilador: {}\n\
         - Grafo {status}: [{GRAPH}]({GRAPH}) · {} relaciones\n",
        compiler_errors.len(),
        edge_keys.len()
    );
    summary.push_str(&render_diagnostics(&findings)?);

    let graph_bytes = serde_json::to_vec(&graph).context("No se pudo serializar el grafo")?;
    let diagnostic_bytes =
        serde_json::to_vec(&diagnostics).context("No se pudieron serializar los diagnósticos")?;
    let outputs = [
        (GRAPH, graph_bytes.as_slice()),
        (DIAGNOSTICS, diagnostic_bytes.as_slice()),
        (SUMMARY, summary.as_bytes()),
    ];
    let mut created = Vec::with_capacity(outputs.len());
    for (name, contents) in outputs {
        if let Err(error) = write_new(directory, name, contents) {
            for path in created {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }
        created.push(directory.join(name));
    }

    Ok(summary)
}

fn validate_directory(directory: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(directory).with_context(|| {
        format!(
            "No se pudo abrir el directorio de informe: {}",
            directory.display()
        )
    })?;
    ensure!(
        metadata.file_type().is_dir(),
        "El directorio de informe no es válido"
    );
    Ok(())
}

fn validate_inputs(inputs: &BTreeMap<String, String>) -> Result<()> {
    for (path, hash) in inputs {
        validate_relative_path(path)
            .with_context(|| format!("Ruta de entrada no válida: {path}"))?;
        validate_hash(hash).with_context(|| format!("Hash de entrada no válido: {path}"))?;
    }
    Ok(())
}

fn validate_native_inventory(native: &Value, inputs: &BTreeMap<String, String>) -> Result<()> {
    let files = array_field(native, "files", "informe nativo")?;
    let mut actual = BTreeMap::new();
    for (index, file) in files.iter().enumerate() {
        let path = string_field(file, "path", &format!("informe nativo.files[{index}]"))?;
        let hash = string_field(file, "sha256", &format!("informe nativo.files[{index}]"))?;
        validate_relative_path(path).with_context(|| format!("Ruta nativa no válida: {path}"))?;
        validate_hash(hash).with_context(|| format!("Hash nativo no válido: {path}"))?;
        ensure!(
            actual.insert(path.to_owned(), hash.to_owned()).is_none(),
            "El informe nativo contiene rutas duplicadas"
        );
    }

    let expected_csharp = inputs
        .iter()
        .filter(|(path, _)| path.ends_with(".cs"))
        .map(|(path, hash)| (path.clone(), hash.clone()))
        .collect::<BTreeMap<_, _>>();
    let actual_csharp = actual
        .into_iter()
        .filter(|(path, _)| path.ends_with(".cs"))
        .collect::<BTreeMap<_, _>>();
    ensure!(
        actual_csharp == expected_csharp,
        "El inventario C# nativo no coincide con las entradas verificadas"
    );
    Ok(())
}

fn validate_edges(
    reply: &Value,
    inputs: &BTreeMap<String, String>,
) -> Result<(Vec<Value>, Vec<EdgeKey>)> {
    let rows = array_field(reply, "edges", "respuesta del compilador")?;
    let mut checked = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let context = format!("respuesta del compilador.edges[{index}]");
        let source = nonempty_string_field(row, "source", &context)?;
        let target = nonempty_string_field(row, "target", &context)?;
        let kind = nonempty_string_field(row, "kind", &context)?;
        let file = nonempty_string_field(row, "file", &context)?;
        validate_relative_path(file)
            .with_context(|| format!("Ubicación semántica no válida: {file}"))?;
        let line = positive_integer_field(row, "line", &context)?;
        ensure!(
            inputs.contains_key(file),
            "Relación sin ubicación válida: {file}"
        );
        let key = (
            source.to_owned(),
            target.to_owned(),
            kind.to_owned(),
            file.to_owned(),
            line,
        );
        checked.push((key, row.clone()));
    }
    checked.sort_by(|left, right| left.0.cmp(&right.0));
    let (keys, edges): (Vec<_>, Vec<_>) = checked.into_iter().unzip();
    Ok((edges, keys))
}

fn mapped_rule(severity: &str, id: &str) -> String {
    match (severity, id) {
        ("Warning", "CS0219") => "cs/unused-local-variable".to_owned(),
        ("Warning", "CS1717") => "cs/self-assignment".to_owned(),
        ("Warning", "CS1718") => "cs/identical-operands".to_owned(),
        _ => format!("roslyn:{id}"),
    }
}

fn consolidate(
    native: &[Value],
    compiler: &[Value],
    inputs: &BTreeMap<String, String>,
) -> Result<Vec<Value>> {
    let native = distinct(native)?;
    let compiler = distinct(compiler)?;
    let mut groups: BTreeMap<FindingKey, Vec<Evidence>> = BTreeMap::new();

    for (index, row) in native.into_iter().enumerate() {
        let context = format!("informe nativo.issues[{index}]");
        let path = string_field(&row, "path", &context)?;
        let line = integer_field(&row, "line", &context)?;
        let column = integer_field(&row, "column", &context)?;
        let rule = string_field(&row, "rule", &context)?;
        string_field(&row, "severity", &context)?;
        string_field(&row, "message", &context)?;
        groups
            .entry((path.to_owned(), line, column, rule.to_owned()))
            .or_default()
            .push(Evidence {
                engine: "sonda",
                row,
            });
    }

    for (index, row) in compiler.into_iter().enumerate() {
        let context = format!("respuesta del compilador.diagnostics[{index}]");
        let project = nonempty_string_field(&row, "Project", &context)?;
        let file = string_field(&row, "File", &context)?;
        let path = format!("{project}/{file}");
        let line = integer_field(&row, "Line", &context)?;
        let column = integer_field(&row, "CharacterColumn", &context)?;
        ensure!(
            (file.is_empty() && line == 0 && column == 0)
                || (line > 0 && column > 0 && path.ends_with(".cs") && inputs.contains_key(&path)),
            "Diagnóstico fuera del inventario: {path}"
        );
        let id = nonempty_string_field(&row, "Id", &context)?;
        let severity = string_field(&row, "Severity", &context)?;
        string_field(&row, "Message", &context)?;
        let rule = mapped_rule(severity, id);
        groups
            .entry((path, line, column, rule))
            .or_default()
            .push(Evidence {
                engine: "roslyn",
                row,
            });
    }

    let mut findings = Vec::new();
    for ((path, line, column, rule), evidence) in groups {
        let unique_pair = evidence.len() == 2
            && evidence
                .iter()
                .map(|item| item.engine)
                .collect::<BTreeSet<_>>()
                .len()
                == 2
            && line > 0
            && column > 0;
        if unique_pair {
            findings.push(finding(&path, line, column, &evidence, Some(&rule)));
        } else {
            for item in evidence {
                findings.push(finding(&path, line, column, &[item], None));
            }
        }
    }
    Ok(findings)
}

fn distinct(rows: &[Value]) -> Result<Vec<Value>> {
    let mut seen = BTreeSet::new();
    let mut unique = Vec::new();
    for row in rows {
        let identity =
            serde_json::to_string(row).context("No se pudo reconciliar un diagnóstico")?;
        if seen.insert(identity) {
            unique.push(row.clone());
        }
    }
    Ok(unique)
}

fn finding(
    path: &str,
    line: u64,
    column: u64,
    evidence: &[Evidence],
    matched_rule: Option<&str>,
) -> Value {
    let mut rows = Map::new();
    for item in evidence {
        rows.insert(item.engine.to_owned(), item.row.clone());
    }
    json!({
        "path": path,
        "line": line,
        "column": column,
        "evidence": rows,
        "matched_rule": matched_rule,
    })
}

fn render_diagnostics(findings: &[Value]) -> Result<String> {
    let mut lines = vec![
        format!("\n## Diagnósticos consolidados: {}", findings.len()),
        format!("\n[Evidencia por motor]({DIAGNOSTICS}) · columnas de caracteres desde 1.\n"),
    ];
    for (index, item) in findings.iter().enumerate() {
        let context = format!("hallazgos[{index}]");
        let path = string_field(item, "path", &context)?;
        let line = integer_field(item, "line", &context)?;
        let column = integer_field(item, "column", &context)?;
        let evidence = item
            .get("evidence")
            .and_then(Value::as_object)
            .ok_or_else(|| anyhow!("{context}.evidence debe ser un objeto"))?;
        let mut labels = Vec::new();
        let mut message = None;
        if let Some(native) = evidence.get("sonda") {
            let rule = string_field(native, "rule", "evidencia Sonda")?;
            let severity = string_field(native, "severity", "evidencia Sonda")?;
            message = Some(string_field(native, "message", "evidencia Sonda")?);
            labels.push(format!("Sonda {rule} ({severity})"));
        }
        if let Some(compiler) = evidence.get("roslyn") {
            let id = string_field(compiler, "Id", "evidencia Roslyn")?;
            let severity = string_field(compiler, "Severity", "evidencia Roslyn")?;
            message = Some(string_field(compiler, "Message", "evidencia Roslyn")?);
            labels.push(format!("Roslyn {id} ({severity})"));
        }
        let message = message.ok_or_else(|| anyhow!("{context}.evidence está vacío"))?;
        let location = if line > 0 {
            format!("{path}:{line}:{column}")
        } else {
            path.to_owned()
        };
        lines.push(format!(
            "- {} · {} · {}",
            inline(&location),
            inline(&labels.join(" + ")),
            inline(message)
        ));
    }
    Ok(lines.join("\n") + "\n")
}

fn inline(value: &str) -> String {
    let safe = crate::markdown::redact(value);
    format!(
        "`{}`",
        safe.replace('`', "'")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    )
}

fn write_new(directory: &Path, name: &str, contents: &[u8]) -> Result<()> {
    let path = directory.join(name);
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .with_context(|| format!("No se pudo crear {name}"))?;
    if let Err(error) = output.write_all(contents) {
        drop(output);
        let _ = fs::remove_file(&path);
        return Err(error).with_context(|| format!("No se pudo escribir {name}"));
    }
    output
        .flush()
        .with_context(|| format!("No se pudo guardar {name}"))?;
    Ok(())
}

fn array_field<'a>(value: &'a Value, field: &str, context: &str) -> Result<&'a [Value]> {
    value
        .get(field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| anyhow!("{context}.{field} debe ser una lista"))
}

fn string_array_field<'a>(value: &'a Value, field: &str, context: &str) -> Result<&'a [Value]> {
    let values = array_field(value, field, context)?;
    ensure!(
        values.iter().all(Value::is_string),
        "{context}.{field} debe contener texto"
    );
    Ok(values)
}

fn string_field<'a>(value: &'a Value, field: &str, context: &str) -> Result<&'a str> {
    value
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("{context}.{field} debe ser texto"))
}

fn nonempty_string_field<'a>(value: &'a Value, field: &str, context: &str) -> Result<&'a str> {
    let text = string_field(value, field, context)?;
    ensure!(!text.is_empty(), "{context}.{field} no puede estar vacío");
    Ok(text)
}

fn integer_field(value: &Value, field: &str, context: &str) -> Result<u64> {
    value
        .get(field)
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("{context}.{field} debe ser un entero no negativo"))
}

fn positive_integer_field(value: &Value, field: &str, context: &str) -> Result<u64> {
    let number = integer_field(value, field, context)?;
    ensure!(number > 0, "{context}.{field} debe ser positivo");
    Ok(number)
}

fn validate_relative_path(path: &str) -> Result<()> {
    ensure!(!path.is_empty(), "La ruta está vacía");
    ensure!(
        !path.starts_with('/') && !path.contains('\\'),
        "La ruta debe ser relativa y normalizada"
    );
    ensure!(
        path.split('/')
            .all(|part| !part.is_empty() && part != "." && part != ".."),
        "La ruta contiene componentes no válidos"
    );
    ensure!(
        !path.chars().any(char::is_control),
        "La ruta contiene caracteres de control"
    );
    Ok(())
}

fn validate_hash(hash: &str) -> Result<()> {
    ensure!(
        hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "El hash SHA-256 debe contener 64 dígitos hexadecimales"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn inputs() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("App/App.csproj".to_owned(), "b".repeat(64)),
            ("App/Probe.cs".to_owned(), "a".repeat(64)),
        ])
    }

    fn reports() -> (Value, Value) {
        let native = json!({
            "files": [
                {"path": "App/Probe.cs", "sha256": "a".repeat(64)},
                {"path": "App/App.csproj", "sha256": "b".repeat(64)}
            ],
            "issues": [{
                "path": "App/Probe.cs", "line": 2, "column": 5,
                "rule": "cs/self-assignment", "severity": "Major",
                "message": "valor `uno`\n😀"
            }],
            "warnings": []
        });
        let reply = json!({
            "errors": [],
            "diagnostics": [{
                "Project": "App", "Id": "CS1717", "File": "Probe.cs",
                "Line": 2, "CharacterColumn": 5, "Severity": "Warning",
                "Message": "mensaje de Roslyn"
            }],
            "edges": [{
                "source": "App::A", "target": "App::B", "kind": "calls",
                "file": "App/Probe.cs", "line": 2
            }]
        });
        (native, reply)
    }

    #[test]
    fn publishes_sorted_graph_and_unicode_reconciled_diagnostics() {
        let temp = tempdir().unwrap();
        let directory = temp.path().join("run-1");
        fs::create_dir(&directory).unwrap();
        let (native, reply) = reports();
        let summary = publish(&directory, &inputs(), &native, &reply, 0).unwrap();

        let graph: Value =
            serde_json::from_slice(&fs::read(directory.join(GRAPH)).unwrap()).unwrap();
        let diagnostics: Value =
            serde_json::from_slice(&fs::read(directory.join(DIAGNOSTICS)).unwrap()).unwrap();
        assert_eq!(graph["inputs"]["App/Probe.cs"], "a".repeat(64));
        assert_eq!(graph["run"], "run-1");
        assert_eq!(graph["partial"], false);
        assert_eq!(diagnostics["column_unit"], "unicode_scalar");
        assert_eq!(diagnostics["findings"].as_array().unwrap().len(), 1);
        assert_eq!(
            diagnostics["findings"][0]["matched_rule"],
            "cs/self-assignment"
        );
        assert!(summary.contains("Sonda cs/self-assignment (Major) + Roslyn CS1717 (Warning)"));
        assert!(summary.contains("mensaje de Roslyn"));
        assert!(summary.ends_with("\n"));
        assert!(directory.join(SUMMARY).is_file());
    }

    #[test]
    fn rejects_native_hash_drift_and_invalid_edge_locations_before_writing() {
        let temp = tempdir().unwrap();
        let directory = temp.path().join("run-2");
        fs::create_dir(&directory).unwrap();
        let (mut native, mut reply) = reports();
        native["files"][0]["sha256"] = json!("c".repeat(64));
        assert!(publish(&directory, &inputs(), &native, &reply, 0).is_err());
        assert!(!directory.join(GRAPH).exists());

        (native, reply) = reports();
        reply["diagnostics"][0]["File"] = json!("Other/Probe.cs");
        assert!(publish(&directory, &inputs(), &native, &reply, 0).is_err());
        assert!(!directory.join(GRAPH).exists());
        (native, reply) = reports();
        reply["edges"][0]["line"] = json!(0);
        assert!(publish(&directory, &inputs(), &native, &reply, 0).is_err());
        assert!(!directory.join(GRAPH).exists());
    }

    #[test]
    fn leaves_existing_outputs_untouched() {
        let temp = tempdir().unwrap();
        let directory = temp.path().join("run-3");
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join(GRAPH), "preserve").unwrap();
        let (native, reply) = reports();
        assert!(publish(&directory, &inputs(), &native, &reply, 0).is_err());
        assert_eq!(
            fs::read_to_string(directory.join(GRAPH)).unwrap(),
            "preserve"
        );
        assert!(!directory.join(DIAGNOSTICS).exists());
    }
}
