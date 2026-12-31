//! Compact, safe Markdown rendering for a local Sonda JSON report.
//!
//! The renderer deliberately consumes only the report summary and findings; it
//! never reads or emits source text, file hashes, dependency inventories, or
//! the active-rule catalog.

use anyhow::{Result, anyhow, bail};
use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

/// Render a Sonda report (report format version 1) as Spanish Markdown.
///
/// Reports are treated as untrusted input. Any malformed field needed by the
/// rendering contract causes an error instead of a partial or falsely clean
/// report. User-controlled strings are Markdown-escaped and receive basic
/// credential redaction before being included in the output.
pub fn render(report: &Value) -> Result<String> {
    let root = report
        .as_object()
        .ok_or_else(|| anyhow!("el informe debe ser un objeto JSON"))?;

    let tool = required_string(root.get("tool"), "tool")?;
    let version = required_string(root.get("version"), "version")?;
    let report_version = root
        .get("report_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("report_version debe ser un entero sin signo"))?;
    if report_version != 1 {
        bail!("versión de informe no compatible: {report_version}");
    }

    let measures = root
        .get("measures")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("measures debe ser un objeto"))?;
    for (name, value) in measures {
        if !value.is_null() && value.as_f64().is_none() {
            bail!("la medida `{name}` debe ser numérica o null");
        }
    }

    let gate = root
        .get("gate")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("gate debe ser un objeto"))?;
    let gate_passed = gate
        .get("passed")
        .and_then(Value::as_bool)
        .ok_or_else(|| anyhow!("gate.passed debe ser booleano"))?;
    let conditions = gate
        .get("conditions")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("gate.conditions debe ser una lista"))?;
    let parsed_conditions = conditions
        .iter()
        .enumerate()
        .map(|(index, value)| parse_condition(index, value))
        .collect::<Result<Vec<_>>>()?;
    let has_error_condition = parsed_conditions.iter().any(|c| c.status == "error");
    let has_missing_data = parsed_conditions.iter().any(|c| c.status == "no_data");
    if gate_passed == has_error_condition {
        bail!("gate.passed no concuerda con los estados de sus condiciones");
    }

    let warnings = root
        .get("warnings")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("warnings debe ser una lista"))?;
    let warnings = warnings
        .iter()
        .enumerate()
        .map(|(index, warning)| {
            warning
                .as_str()
                .ok_or_else(|| anyhow!("warnings[{index}] debe ser texto"))
        })
        .collect::<Result<Vec<_>>>()?;

    let issues = root
        .get("issues")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("issues debe ser una lista"))?;
    let mut output = String::with_capacity(1024 + issues.len() * 160);
    output.push_str("# Informe de calidad local\n\n");
    output.push_str("- Herramienta: **");
    output.push_str(&escape_markdown(&redact(tool)));
    output.push_str("** v");
    output.push_str(&escape_markdown(&redact(version)));
    output.push_str("\n- Hallazgos: **");
    output.push_str(&issues.len().to_string());
    output.push_str("**\n\n");

    let confirmed = confirmed_count(root.get("confirmed_vulnerabilities"))?;
    write_gate(
        &mut output,
        gate_passed && report["quality"]["status"] != "failed",
        !warnings.is_empty() || has_missing_data,
        confirmed,
        &parsed_conditions,
    );
    write_metrics(&mut output, measures)?;
    write_warnings(&mut output, &warnings, has_missing_data, &parsed_conditions);
    write_issues(&mut output, issues)?;
    Ok(output)
}

fn confirmed_count(value: Option<&Value>) -> Result<u64> {
    match value {
        None => Ok(0),
        Some(count) => count
            .as_u64()
            .ok_or_else(|| anyhow!("confirmed_vulnerabilities debe ser un entero sin signo")),
    }
}

struct Condition<'a> {
    metric: &'a str,
    op: &'a str,
    threshold: f64,
    actual: Option<f64>,
    status: &'a str,
    reason: Option<&'a str>,
}

fn parse_condition(index: usize, condition: &Value) -> Result<Condition<'_>> {
    let condition = condition
        .as_object()
        .ok_or_else(|| anyhow!("gate.conditions[{index}] debe ser un objeto"))?;
    let metric = required_string(condition.get("metric"), "gate condition metric")?;
    let op = required_string(condition.get("op"), "gate condition op")?;
    if op != "gt" && op != "lt" {
        bail!("operador de condición no compatible: {op}");
    }
    let threshold = condition
        .get("threshold")
        .and_then(Value::as_f64)
        .ok_or_else(|| anyhow!("gate condition threshold debe ser numérico"))?;
    let actual = match condition.get("actual") {
        Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_f64()
                .ok_or_else(|| anyhow!("gate condition actual debe ser numérico o null"))?,
        ),
        None => bail!("gate condition sin campo actual"),
    };
    let status = required_string(condition.get("status"), "gate condition status")?;
    match status {
        "ok" | "error" | "no_data" | "ignored" => {}
        _ => bail!("estado de condición no compatible: {status}"),
    }
    let reason = match condition.get("reason") {
        None | Some(Value::Null) => None,
        Some(Value::String(reason)) => Some(reason.as_str()),
        Some(_) => bail!("gate condition reason debe ser texto o null"),
    };

    Ok(Condition {
        metric,
        op,
        threshold,
        actual,
        status,
        reason,
    })
}

fn write_gate(
    output: &mut String,
    gate_passed: bool,
    incomplete: bool,
    confirmed: u64,
    parsed_conditions: &[Condition<'_>],
) {
    output.push_str("## Quality gate\n\n");
    output.push_str(match (confirmed, incomplete, gate_passed) {
        (0, true, _) => "**RESULTADO: INCOMPLETO**\n\n",
        (0, false, true) => "**RESULTADO: APROBADO**\n\n",
        _ => "**RESULTADO: NO APROBADO**\n\n",
    });
    if confirmed > 0 {
        output.push_str(&format!(
            "Bloqueo local: {confirmed} (vulnerabilidades confirmadas).\n\n"
        ));
    }
    output.push_str(
        "| Medida | Condición | Actual | Estado | Nota |\n| --- | --- | ---: | --- | --- |\n",
    );
    if parsed_conditions.is_empty() {
        output.push_str("| Sin condiciones configuradas | — | — | No evaluado | — |\n");
    }
    for Condition {
        metric,
        op,
        threshold,
        actual,
        status,
        reason,
    } in parsed_conditions
    {
        let threshold = format_number(*threshold);
        let actual = actual
            .map(format_number)
            .unwrap_or_else(|| "sin datos".to_owned());
        let status_label = match *status {
            "ok" => "Cumple",
            "error" => "Incumple",
            "no_data" => "Sin datos",
            "ignored" => "Omitida",
            _ => unreachable!("status was validated"),
        };
        let condition = format!("{op} {threshold}");
        output.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            escape_markdown(&redact(metric)),
            escape_markdown(&condition),
            escape_markdown(&actual),
            status_label,
            reason
                .map(|value| escape_markdown(&redact(value)))
                .unwrap_or_else(|| "—".to_owned()),
        ));
    }
}

fn write_metrics(output: &mut String, measures: &serde_json::Map<String, Value>) -> Result<()> {
    output.push_str("\n## Métricas\n\n");
    output.push_str("| Métrica | Valor |\n| --- | ---: |\n");
    const METRICS: [(&str, &str, &str); 14] = [
        ("files", "Archivos", ""),
        ("lines", "Líneas", ""),
        ("ncloc", "Líneas de código", ""),
        ("issues", "Hallazgos", ""),
        ("bugs", "Errores", ""),
        ("vulnerabilities", "Vulnerabilidades", ""),
        ("code_smells", "Problemas de mantenibilidad", ""),
        ("coverage", "Cobertura", "%"),
        ("duplicated_lines_density", "Densidad duplicada", "%"),
        ("new_lines", "Líneas de código nuevo", ""),
        ("new_issues", "Hallazgos en código nuevo", ""),
        ("new_bugs", "Errores en código nuevo", ""),
        (
            "new_vulnerabilities",
            "Vulnerabilidades en código nuevo",
            "",
        ),
        (
            "new_code_smells",
            "Problemas de mantenibilidad en código nuevo",
            "",
        ),
    ];
    for (key, label, suffix) in METRICS {
        if let Some(value) = measures.get(key) {
            let value = match value {
                Value::Null => "sin datos".to_owned(),
                _ => {
                    let number = value
                        .as_f64()
                        .ok_or_else(|| anyhow!("la medida `{key}` debe ser numérica o null"))?;
                    format!("{}{suffix}", format_number(number))
                }
            };
            output.push_str(&format!("| {label} | {value} |\n"));
        }
    }
    Ok(())
}

fn write_warnings(
    output: &mut String,
    warnings: &[&str],
    has_missing_data: bool,
    parsed_conditions: &[Condition<'_>],
) {
    output.push_str("\n## Advertencias e información incompleta\n\n");
    if warnings.is_empty() && !has_missing_data {
        output
            .push_str("Sin advertencias adicionales. Consulte las condiciones omitidas arriba.\n");
        return;
    }
    if warnings.is_empty() {
        output.push_str("- El informe no incluye advertencias, pero al menos una condición del gate no tuvo datos. No interpretar esa condición como una comprobación superada.\n");
    } else {
        for warning in warnings {
            output.push_str("- ");
            output.push_str(&escape_markdown(&redact(warning)));
            output.push('\n');
        }
    }
    for Condition {
        metric,
        status,
        reason,
        ..
    } in parsed_conditions
    {
        if *status == "no_data" {
            output.push_str("- Sin datos para ");
            output.push_str(&escape_markdown(&redact(metric)));
            if let Some(reason) = reason {
                output.push_str(": ");
                output.push_str(&escape_markdown(&redact(reason)));
            }
            output.push('\n');
        }
    }
}

fn fingerprint(value: Option<&Value>) -> Result<String> {
    match value {
        None => Ok("—".to_owned()),
        Some(_) => Ok(escape_markdown(&redact(required_string(
            value,
            "issue fingerprint",
        )?))),
    }
}

const HANDLER: &str = "js/bind-or-arrow-in-jsx-prop";

fn write_issues(output: &mut String, issues: &[Value]) -> Result<()> {
    output.push_str("\n## Hallazgos\n\n");
    if issues.is_empty() {
        output.push_str("No se encontraron hallazgos.\n");
    } else {
        output.push_str("| Ubicación | Severidad | Categoría | Regla | Mensaje | ID |\n| --- | --- | --- | --- | --- | --- |\n");
        let mut handlers = Vec::new();
        for (index, issue) in issues.iter().enumerate() {
            let issue = issue
                .as_object()
                .ok_or_else(|| anyhow!("issues[{index}] debe ser un objeto"))?;
            let path = required_string(issue.get("path"), "issue path")?;
            let rule = required_string(issue.get("rule"), "issue rule")?;
            let message = required_string(issue.get("message"), "issue message")?;
            let severity = required_string(issue.get("severity"), "issue severity")?;
            if !matches!(
                severity,
                "info" | "minor" | "major" | "critical" | "blocker"
            ) {
                bail!("severidad no compatible en issues[{index}]");
            }
            let category = required_string(issue.get("category"), "issue category")?;
            if !matches!(category, "bug" | "vulnerability" | "code_smell") {
                bail!("categoría no compatible en issues[{index}]");
            }
            let line = positive_location(issue.get("line"), "issue line", index)?;
            let column = positive_location(issue.get("column"), "issue column", index)?;
            if (rule, category, severity) == (HANDLER, "code_smell", "major") {
                handlers.push(format!(
                    "{}:{line}:{column} · {}",
                    escape_markdown(&redact(path)),
                    fingerprint(issue.get("fingerprint"))?
                ));
                continue;
            }
            let category_label = match category {
                "bug" => "Error",
                "vulnerability" => "Vulnerabilidad",
                "code_smell" => "Mantenibilidad",
                _ => unreachable!("category was validated"),
            };
            output.push_str(&format!(
                "| {}:{}:{} | {} | {} | {} | {} | {} |\n",
                escape_markdown(&redact(path)),
                line,
                column,
                severity_label(severity),
                category_label,
                escape_markdown(&redact(rule)),
                escape_markdown(&redact(message)),
                fingerprint(issue.get("fingerprint"))?,
            ));
        }
        if !handlers.is_empty() {
            output.push_str(&format!("\n### React · {HANDLER} · {} avisos de mantenibilidad (major)\n\nReferencias nuevas en JSX. Comprueba el coste de renderizado antes de cambiar código. No son errores confirmados. Detalles en result.json.\n\n- {}\n", handlers.len(), handlers.join("\n- ")));
        }
    }
    Ok(())
}

#[test]
fn group_only_advisories() {
    let mut item = serde_json::json!({"path":"A.tsx","line":1,"column":2,"rule":HANDLER,"message":"details","category":"code_smell","severity":"major"});
    let first = item.clone();
    item["category"] = "bug".into();
    let mut md = String::new();
    write_issues(&mut md, &[first.clone(), first, item]).unwrap();
    assert!(md.contains("2 avisos"));
    assert_eq!(md.matches("tsx:1:2").count(), 3);
    assert_eq!(md.matches("details").count(), 1);
}

fn required_string<'a>(value: Option<&'a Value>, field: &str) -> Result<&'a str> {
    value
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("{field} debe ser texto no vacío"))
}

fn positive_location(value: Option<&Value>, field: &str, index: usize) -> Result<u64> {
    value
        .and_then(Value::as_u64)
        .filter(|value| *value > 0)
        .ok_or_else(|| anyhow!("issues[{index}].{field} debe ser un entero positivo"))
}

fn format_number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    }
}

fn severity_label(severity: &str) -> &'static str {
    match severity {
        "info" => "Información",
        "minor" => "Menor",
        "major" => "Mayor",
        "critical" => "Crítica",
        "blocker" => "Bloqueante",
        _ => unreachable!("severity was validated"),
    }
}

/// Escape all Markdown-significant ASCII punctuation and flatten controls so
/// untrusted values cannot add table rows, links, HTML, or headings.
pub(crate) fn escape_markdown(value: &str) -> String {
    let value = value.replace(['\r', '\n', '\t'], " ");
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch.is_control() || matches!(ch, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            escaped.push(' ');
            continue;
        }
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\\' | '`' | '*' | '_' | '{' | '}' | '[' | ']' | '(' | ')' | '#' | '+' | '-' | '.'
            | '!' | '|' | '~' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            _ => escaped.push(ch),
        }
    }
    escaped
}

pub(crate) fn redact(value: &str) -> String {
    static PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            (
                r"(?is)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?-----END [A-Z ]*PRIVATE KEY-----",
                "[REDACTED PRIVATE KEY]",
            ),
            (
                r#"(?i)\b((?:password|passwd|pwd|secret|token|api[_-]?key|access[_-]?token|refresh[_-]?token|client[_-]?secret)\b\s*[:=]\s*)(?:\"[^\"]*\"|'[^']*'|[^\s,;]+)"#,
                "$1[REDACTED]",
            ),
            (r"(?i)\bBearer\s+[A-Za-z0-9._~+/=-]+", "Bearer [REDACTED]"),
            (
                r"\b(?:sq[apu]_[A-Za-z0-9]{20,}|gh[pousr]_[A-Za-z0-9_]{20,}|github_pat_[A-Za-z0-9_]{20,}|sk-[A-Za-z0-9_-]{20,})\b",
                "[REDACTED TOKEN]",
            ),
            (r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b", "[REDACTED KEY]"),
        ]
        .into_iter()
        .map(|(pattern, replacement)| {
            (Regex::new(pattern).expect("static secret-redaction regex is valid"), replacement)
        })
        .collect()
    });
    patterns
        .iter()
        .fold(value.to_owned(), |text, (pattern, replacement)| {
            pattern.replace_all(&text, *replacement).into_owned()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({
            "tool": "sonda",
            "version": "0.4.1",
            "report_version": 1,
            "measures": {
                "files": 2.0,
                "lines": 13.0,
                "ncloc": 13.0,
                "issues": 1.0,
                "bugs": 1.0,
                "coverage": 50.0,
                "new_lines": 13.0,
                "new_issues": 1.0,
                "new_bugs": 1.0
            },
            "gate": {
                "passed": false,
                "conditions": [{
                    "metric": "new_bugs",
                    "op": "gt",
                    "threshold": 0.0,
                    "actual": 1.0,
                    "status": "error"
                }]
            },
            "warnings": [],
            "issues": [{
                "path": "src/main.rs",
                "line": 7,
                "column": 3,
                "severity": "major",
                "category": "bug",
                "rule": "rs/example",
                "message": "Fix this issue."
            }],
            "active_rules": ["a/very-large-catalog-is-not-rendered"]
        })
    }

    #[test]
    fn preserves_all_seven_reference_findings_once() -> Result<()> {
        let report: Value = serde_json::from_str(include_str!("../tests/fixtures/seven.json"))?;
        let rendered = render(&report)?;
        assert!(rendered.contains("**RESULTADO: NO APROBADO**"));
        assert!(rendered.contains("- Hallazgos: **7**"));
        assert!(rendered.contains("| Errores | 2 |"));
        assert!(rendered.contains("| Problemas de mantenibilidad | 5 |"));
        let (_, findings) = rendered.split_once("## Hallazgos\n\n").unwrap();
        assert_eq!(findings.matches(" | Error | ").count(), 2);
        assert_eq!(findings.matches(" | Mantenibilidad | ").count(), 5);
        let issues = report["issues"].as_array().unwrap();
        assert_eq!(issues.len(), 7);
        for issue in issues {
            let location = format!(
                "| {}:{}:{} | ",
                escape_markdown(issue["path"].as_str().unwrap()),
                issue["line"],
                issue["column"]
            );
            let detail = format!(
                " | {} | {} | {} |",
                escape_markdown(issue["rule"].as_str().unwrap()),
                escape_markdown(issue["message"].as_str().unwrap()),
                issue["fingerprint"].as_str().unwrap()
            );
            let mut rows = findings.lines().filter(|line| line.starts_with(&location));
            assert!(rows.next().unwrap().ends_with(&detail));
            assert!(rows.next().is_none(), "duplicate row for {location}");
        }
        Ok(())
    }

    #[test]
    fn confirmed_review_overrides_a_passing_engine_gate() {
        let mut report = sample();
        report["gate"]["passed"] = json!(true);
        report["gate"]["conditions"][0]["status"] = json!("ok");
        report["gate"]["conditions"][0]["actual"] = json!(0);
        assert!(render(&report).unwrap().contains("RESULTADO: APROBADO"));
        report["quality"] = json!({"status":"failed"});
        assert!(render(&report).unwrap().contains("RESULTADO: NO APROBADO"));
        report["quality"] = Value::Null;
        report["confirmed_vulnerabilities"] = json!(1);
        let rendered = render(&report).unwrap();
        assert!(rendered.contains("RESULTADO: NO APROBADO"));
        assert!(rendered.contains("Bloqueo local: 1"));
        assert!(!rendered.contains("RESULTADO: APROBADO"));
        report["confirmed_vulnerabilities"] = json!(-1);
        assert!(render(&report).is_err());
    }

    #[test]
    fn optional_fingerprints_are_not_trusted_markup() {
        let mut report = sample();
        report["issues"][0]["fingerprint"] = json!("id|token=placeholder\n# heading");
        let rendered = render(&report).unwrap();
        assert!(rendered.contains("id\\|token=\\[REDACTED\\] \\# heading"));
        assert!(!rendered.contains("placeholder"));
        report["issues"][0]["fingerprint"] = json!(1);
        assert!(render(&report).is_err());
    }

    #[test]
    fn preserves_unicode_and_neutralizes_direction_and_line_overrides() {
        let mut report = sample();
        report["issues"][0]["path"] = json!("módulo/東京.rs");
        report["issues"][0]["message"] = json!("Revisar 🧪\u{2028}# falsa\u{202e} | fila");
        let rendered = render(&report).unwrap();
        assert!(rendered.contains("módulo/東京\\.rs:7:3"));
        assert!(rendered.contains("Revisar 🧪 \\# falsa  \\| fila"));
        assert!(!rendered.contains(['\u{2028}', '\u{202e}']));
    }

    #[test]
    fn renders_gate_metrics_and_every_finding_without_rule_catalog_or_source() {
        let rendered = render(&sample()).unwrap();
        assert!(rendered.contains("RESULTADO: NO APROBADO"));
        assert!(rendered.contains("| Errores en código nuevo | 1 |"));
        assert!(rendered.contains("src/main\\.rs:7:3"));
        assert!(rendered.contains("rs/example"));
        assert!(!rendered.contains("a/very-large-catalog-is-not-rendered"));
        assert!(!rendered.contains("source_code"));
    }

    #[test]
    fn renders_warnings_and_marks_conditions_without_data_as_incomplete() {
        let mut report = sample();
        report["gate"]["passed"] = json!(true);
        report["gate"]["conditions"][0]["status"] = json!("no_data");
        report["gate"]["conditions"][0]["actual"] = Value::Null;
        report["gate"]["conditions"][0]["reason"] = json!("no advisory data");
        report["warnings"] = json!(["coverage report missing"]);

        let rendered = render(&report).unwrap();
        assert!(rendered.contains("Advertencias e información incompleta"));
        assert!(rendered.contains("coverage report missing"));
        assert!(rendered.contains("no advisory data"));
    }

    #[test]
    fn escapes_untrusted_markdown_and_redacts_basic_secrets() {
        let mut report = sample();
        report["issues"][0]["path"] = json!("[click](https://evil.test)|x\n# heading");
        report["issues"][0]["message"] = json!("password=hunter2 Bearer abc.def.ghi <script>");

        let rendered = render(&report).unwrap();
        assert!(rendered.contains("\\[click\\]\\(https://evil\\.test\\)\\|x \\# heading"));
        assert!(rendered.contains("password=\\[REDACTED\\]"));
        assert!(rendered.contains("Bearer \\[REDACTED\\]"));
        assert!(!rendered.contains("hunter2"));
        assert!(!rendered.contains("abc.def.ghi"));
        assert!(rendered.contains("&lt;script&gt;"));
    }

    #[test]
    fn rejects_malformed_or_inconsistent_reports_instead_of_rendering_partial_output() {
        assert!(render(&json!([])).is_err());

        let mut malformed = sample();
        malformed["issues"][0]["column"] = Value::Null;
        assert!(render(&malformed).is_err());

        let mut inconsistent = sample();
        inconsistent["gate"]["passed"] = json!(true);
        assert!(render(&inconsistent).is_err());
    }

    #[test]
    fn renders_all_findings_in_large_results() {
        let mut report = sample();
        let mut findings = Vec::new();
        for line in 1..=250 {
            findings.push(json!({
                "path": "src/generated.rs",
                "line": line,
                "column": 1,
                "severity": "minor",
                "category": "code_smell",
                "rule": "rs/example",
                "message": format!("Finding {line}")
            }));
        }
        report["issues"] = Value::Array(findings);
        let rendered = render(&report).unwrap();
        assert!(rendered.contains("Finding 1"));
        assert!(rendered.contains("Finding 250"));
        assert_eq!(rendered.matches("| src/generated\\.rs:").count(), 250);
    }
}
