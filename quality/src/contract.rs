//! Additive downstream report envelope; keep engine fields unchanged.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

pub fn finish(report: &mut Value, id: &str, policy: &str, gaps: Vec<String>) -> Result<u8> {
    let empty = report["files"]
        .as_array()
        .context("Falta inventario")?
        .is_empty();
    let warnings = report["warnings"]
        .as_array_mut()
        .context("Faltan advertencias")?;
    warnings.extend(gaps.into_iter().map(Value::String));
    if empty {
        warnings.push(json!("Ningún archivo analizable"));
    }
    let incomplete = !warnings.is_empty()
        || report["gate"]["conditions"]
            .as_array()
            .context("Faltan condiciones")?
            .iter()
            .any(|c| c["status"] == "no_data");
    let failed = !report["gate"]["passed"].as_bool().context("Falta gate")?;
    let confirmed = report["confirmed_vulnerabilities"]
        .as_u64()
        .context("Falta revisión")?;
    let (status, exit) = match (confirmed > 0, incomplete, failed) {
        (true, _, _) | (false, false, true) => ("failed", 1),
        (false, true, _) => ("incomplete", 3),
        _ => ("passed", 0),
    };
    let issues = report["issues"].as_array().context("Faltan hallazgos")?;
    ensure!(
        issues
            .iter()
            .all(|i| i["fingerprint"].as_str().is_some_and(|v| !v.is_empty())),
        "Hallazgo sin identificador"
    );
    report["quality"] = json!({
        "schema_version":1,"analysis_id":id,"status":status,"exit_code":exit,
        "complete":!incomplete,"policy_sha256":crate::graph::hex_digest(policy.as_bytes()),
        "engine":"sonda","engine_version":report["version"],
        "counts":{"issues":issues.len(),"confirmed":confirmed,
            "hotspots":report["hotspots"].as_array().context("Faltan hotspots")?.len()}
    });
    Ok(exit)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        let mut r: Value =
            serde_json::from_str(include_str!("../tests/fixtures/seven.json")).unwrap();
        r["confirmed_vulnerabilities"] = json!(0);
        r["hotspots"] = json!([]);
        r
    }
    #[test]
    fn seven_findings_survive_roundtrip() -> Result<()> {
        let mut r = fixture();
        let original = r["issues"].clone();
        assert_eq!(finish(&mut r, "run-demo", "default", vec![])?, 1);
        let restored: Value = serde_json::from_slice(&serde_json::to_vec(&r)?)?;
        assert_eq!(restored["quality"]["counts"]["issues"], 7);
        assert_eq!(restored["issues"], original);
        assert_eq!(restored["quality"]["status"], "failed");
        Ok(())
    }
    #[test]
    fn incomplete_is_not_a_pass() -> Result<()> {
        let mut r = fixture();
        r["gate"] = json!({"passed":true,"conditions":[]});
        assert_eq!(finish(&mut r, "run-a", "test", vec![])?, 0);
        assert_eq!(finish(&mut r, "run-b", "test", vec!["partial".into()])?, 3);
        assert_eq!(r["quality"]["complete"], false);
        r["confirmed_vulnerabilities"] = json!(1);
        assert_eq!(finish(&mut r, "run-c", "test", vec![])?, 1);
        r["issues"][0]["fingerprint"] = Value::Null;
        assert!(finish(&mut r, "run-d", "test", vec![]).is_err());
        Ok(())
    }
    #[test]
    fn no_files_or_missing_data_are_incomplete() -> Result<()> {
        let mut r = fixture();
        r["gate"] = json!({"passed":true,"conditions":[{"status":"no_data"}]});
        assert_eq!(finish(&mut r, "run-a", "test", vec![])?, 3);
        r["gate"]["conditions"] = json!([]);
        r["files"] = json!([]);
        assert_eq!(finish(&mut r, "run-b", "test", vec![])?, 3);
        Ok(())
    }
}
