use crate::{
    dispatch::{Engine, Hit},
    graph, markdown,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fmt::Write, path::Path};

fn inspect(
    root: &Path,
    project: &str,
    file: &Value,
    found: &mut Vec<Value>,
    detector: &Engine,
) -> Result<()> {
    let path = file["path"].as_str().context("Falta ruta")?;
    let extension = path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(
        extension.as_str(),
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts"
    ) {
        return Ok(());
    }
    let bytes = graph::read_reported_file(root, path)?.context("Archivo no disponible")?;
    let hash = graph::hex_digest(&bytes);
    ensure!(file["sha256"] == hash, "Archivo modificado");
    for Hit {
        line,
        column,
        scheme,
        rule,
        pattern,
    } in detector.detect(path, std::str::from_utf8(&bytes)?)?
    {
        let tag = pattern.map_or_else(|| scheme.to_owned(), |p| p.fingerprint());
        let identity = json!([project, rule, path, hash, line, column, tag]);
        let id = graph::hex_digest(&serde_json::to_vec(&identity)?);
        let mut hit =
            json!({"id":id,"rule":rule,"path":path,"line":line,"column":column,"status":"pending"});
        if let Some(p) = pattern {
            hit["operator"] = json!(p.operator.label());
        } else {
            hit["protocol"] = json!(scheme);
        }
        found.push(hit);
    }
    Ok(())
}

pub fn scan(root: &Path, report: &mut Value, detector: &Engine) -> Result<()> {
    report["hotspot_mode"] = json!(detector.label());
    report["hotspot_extensions"] = json!(detector.policies());
    let project = graph::hex_digest(root.as_os_str().as_encoded_bytes());
    let mut found = Vec::new();
    let mut skipped = 0;
    for file in report["files"].as_array().context("Falta inventario")? {
        if inspect(root, &project, file, &mut found, detector).is_err() {
            skipped += 1;
        }
    }
    report["hotspot_complete"] = json!(skipped == 0);
    if skipped > 0 {
        report["warnings"]
            .as_array_mut()
            .context("Faltan advertencias")?
            .push(json!(format!(
                "Revisión web incompleta: {skipped} archivos no verificables"
            )));
    }
    report["hotspot_project"] = json!(project);
    report["hotspots"] = Value::Array(found);
    Ok(())
}

pub fn render(report: &Value) -> Result<String> {
    let items = report["hotspots"].as_array().context("Faltan hotspots")?;
    let mut text = format!(
        "\n## Hotspots de seguridad ({})\n\nReglas web JS/TS ({}). Revisión separada del gate del motor.\n\n",
        items.len(),
        report["hotspot_mode"].as_str().context("Falta modo")?
    );
    for h in items {
        let path =
            markdown::escape_markdown(&markdown::redact(h["path"].as_str().context("Falta ruta")?));
        writeln!(
            text,
            "- {}:{}:{} · {} · {} · {} · `{}`",
            path,
            h["line"],
            h["column"],
            markdown::escape_markdown(
                h["protocol"]
                    .as_str()
                    .or_else(|| h["operator"].as_str())
                    .context("Falta operador")?
            ),
            markdown::escape_markdown(h["rule"].as_str().context("Falta regla")?),
            match h["status"].as_str() {
                Some("confirmed") => "vulnerabilidad confirmada (bloquea la CLI)",
                Some("safe") => "seguro",
                _ => "pendiente",
            },
            h["id"].as_str().context("Falta ID")?
        )?;
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_evidence_is_stable_private_and_fails_closed() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = "const x=['ftp://example/secret','http://example/secret'];";
        let path = root.path().join("a.ts");
        std::fs::write(&path, source)?;
        let mut report = json!({"files":[{"path":"a.ts","sha256":graph::hex_digest(source.as_bytes())},{"path":"other.rs"}],"warnings":[]});
        scan(&root.path().canonicalize()?, &mut report, &Engine::Native)?;
        let hits = report["hotspots"].clone();
        assert_eq!(hits.as_array().unwrap().len(), 2);
        assert_ne!(hits[0]["id"], hits[1]["id"]);
        assert!(!render(&report)?.contains("secret"));
        assert!(!hits.to_string().contains("secret"));
        scan(&root.path().canonicalize()?, &mut report, &Engine::Native)?;
        assert_eq!(report["hotspots"], hits);
        std::fs::write(path, "changed")?;
        scan(&root.path().canonicalize()?, &mut report, &Engine::Native)?;
        assert_eq!(report["hotspots"], json!([]));
        assert_eq!(report["warnings"].as_array().unwrap().len(), 1);
        Ok(())
    }
}
