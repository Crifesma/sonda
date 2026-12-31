//! Local review ledger. Scan reports stay immutable.
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Subcommand)]
pub enum Action {
    /// Registra una decisión sobre el último análisis del proyecto
    Review {
        id: String,
        #[arg(long)]
        analysis: String,
        #[arg(long,value_parser=["pending","safe","confirmed","fixed"])]
        status: String,
        #[arg(long)]
        reviewer: String,
        #[arg(long)]
        reason: String,
    },
    /// Muestra el historial de decisiones en orden cronológico
    History { id: String },
}

fn open(home: &Path) -> Result<Connection> {
    crate::private_dir(home)?;
    let path = home.join("reviews.sqlite");
    ensure!(!path.is_symlink(), "Registro no válido");
    let db = Connection::open(path)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS latest(project TEXT PRIMARY KEY,run TEXT,complete INTEGER);
        CREATE TABLE IF NOT EXISTS evidence(id TEXT PRIMARY KEY,project TEXT,path TEXT,last_seen TEXT);
        CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY,id TEXT,run TEXT,status TEXT,reviewer TEXT,reason TEXT,created TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE INDEX IF NOT EXISTS by_id ON events(id,seq);")?;
    Ok(db)
}

fn current(db: &Connection, id: &str) -> Result<String> {
    let status: Option<String> = db
        .query_row(
            "SELECT status FROM events WHERE id=?1 ORDER BY seq DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(status.unwrap_or_else(|| "pending".into()))
}

fn event(
    db: &Connection,
    id: &str,
    run: &str,
    status: &str,
    reviewer: &str,
    reason: &str,
) -> Result<()> {
    for value in [reviewer, reason] {
        ensure!(
            !value.trim().is_empty() && value.len() <= 1024 && !value.chars().any(char::is_control),
            "Indica autor y motivo en una línea (máximo 1024 bytes)"
        );
    }
    db.execute(
        "INSERT INTO events(id,run,status,reviewer,reason) VALUES(?,?,?,?,?)",
        params![id, run, status, reviewer, reason],
    )?;
    Ok(())
}

pub fn register(home: &Path, run: &str, report: &mut Value) -> Result<bool> {
    let mut db = open(home)?;
    let tx = db.transaction()?;
    let project = report["hotspot_project"]
        .as_str()
        .context("Falta proyecto")?
        .to_owned();
    tx.execute(
        "INSERT OR REPLACE INTO latest VALUES(?,?,?)",
        params![project, run, report["hotspot_complete"] == true],
    )?;
    let mut confirmed = 0;
    for hit in report["hotspots"]
        .as_array_mut()
        .context("Faltan hotspots")?
    {
        let id = hit["id"].as_str().context("Falta ID")?;
        let path = hit["path"].as_str().context("Falta ruta")?;
        tx.execute(
            "INSERT OR REPLACE INTO evidence VALUES(?,?,?,?)",
            params![id, project, path, run],
        )?;
        let mut status = current(&tx, id)?;
        if status == "fixed" {
            status = "pending".into();
            event(
                &tx,
                id,
                run,
                &status,
                "quality",
                "Evidence returned after fix",
            )?;
        }
        confirmed += usize::from(status == "confirmed");
        hit["status"] = json!(status);
    }
    tx.commit()?;
    report["confirmed_vulnerabilities"] = json!(confirmed);
    Ok(confirmed > 0)
}

fn validate(db: &Connection, id: &str, run: &str, status: &str, home: &Path) -> Result<()> {
    let (seen,latest,complete,path,project):(String,String,bool,String,String)=db.query_row(
        "SELECT last_seen,run,complete,path,project FROM evidence JOIN latest USING(project) WHERE id=?",
        [id], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).context("Hotspot desconocido")?;
    ensure!(latest == run, "Usa el último análisis del proyecto");
    let file = home.join("reports").join(&latest).join("result.json");
    let report: Value = serde_json::from_reader(std::fs::File::open(file)?)?;
    ensure!(report["hotspot_project"] == project, "Proyecto incorrecto");
    let hits = report["hotspots"].as_array().context("Faltan hotspots")?;
    if status != "fixed" {
        ensure!(
            seen == run && hits.iter().any(|h| h["id"] == id),
            "El hotspot ya no está presente"
        );
        return Ok(());
    }
    let previous = home.join("reports").join(&seen).join("result.json");
    let original: Value = serde_json::from_reader(std::fs::File::open(previous)?)?;
    let extensions = |r: &Value| {
        r.get("hotspot_extensions")
            .cloned()
            .unwrap_or_else(|| json!([]))
    };
    ensure!(
        extensions(&original) == extensions(&report),
        "Verifica la corrección con el mismo catálogo"
    );
    let tracked = report["files"]
        .as_array()
        .context("Falta inventario")?
        .iter()
        .any(|f| f["path"] == path);
    ensure!(
        complete && tracked && seen != run && !hits.iter().any(|h| h["path"] == path),
        "Se requiere un nuevo análisis de protocolos completo y sin candidatos en el archivo original"
    );
    Ok(())
}

fn history(db: &Connection, id: &str) -> Result<String> {
    let mut q = db
        .prepare("SELECT created,run,status,reviewer,reason FROM events WHERE id=? ORDER BY seq")?;
    let rows = q.query_map([id], |r| {
        (0..5)
            .map(|i| r.get::<_, String>(i))
            .collect::<rusqlite::Result<Vec<_>>>()
    })?;
    let mut md = String::from("# Historial de seguridad (UTC)\n");
    for row in rows {
        let fields = row?
            .iter()
            .map(|s| crate::markdown::escape_markdown(&crate::markdown::redact(s)))
            .collect::<Vec<_>>();
        md.push_str(&format!("\n- {}", fields.join(" · ")));
    }
    Ok(md)
}

pub fn run(home: &Path, action: Action) -> Result<()> {
    let mut db = open(home)?;
    match action {
        Action::Review {
            id,
            analysis,
            status,
            reviewer,
            reason,
        } => {
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            validate(&tx, &id, &analysis, &status, home)?;
            event(&tx, &id, &analysis, &status, &reviewer, &reason)?;
            tx.commit()?;
            println!("{}", history(&db, &id)?);
        }
        Action::History { id } => {
            let _: String = db
                .query_row("SELECT id FROM evidence WHERE id=?", [&id], |r| r.get(0))
                .context("Hotspot desconocido")?;
            println!("{}\n\nEstado: {}", history(&db, &id)?, current(&db, &id)?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn snapshot(home: &Path, run: &str, present: bool, complete: bool) -> Result<bool> {
        let dir = home.join("reports").join(run);
        fs::create_dir_all(&dir)?;
        let mut report = json!({"hotspot_project":"p","hotspot_complete":complete,
            "files":[{"path":"a.ts"}],"hotspots":[]});
        if present {
            report["hotspots"] = json!([{"path":"a.ts","id":"sample"}]);
        }
        let blocked = register(home, run, &mut report)?;
        fs::write(dir.join("result.json"), serde_json::to_vec(&report)?)?;
        Ok(blocked)
    }
    fn decide(home: &Path, run_id: &str, status: &str, reason: &str) -> Result<()> {
        run(
            home,
            Action::Review {
                id: "sample".into(),
                analysis: run_id.into(),
                status: status.into(),
                reviewer: "test".into(),
                reason: reason.into(),
            },
        )
    }
    #[test]
    fn decisions_are_scoped_and_auditable() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path();
        assert!(!snapshot(home, "first", true, true)?);
        assert!(decide(home, "first", "safe", " ").is_err());
        assert!(decide(home, "first", "fixed", "still there").is_err());
        decide(home, "first", "safe", "fixture")?;
        assert!(!snapshot(home, "second", true, true)?);
        let db = open(home)?;
        assert_eq!(current(&db, "sample")?, "safe");
        assert!(decide(home, "first", "confirmed", "stale").is_err());
        decide(home, "second", "confirmed", "real transport")?;
        assert!(snapshot(home, "third", true, true)?);
        assert!(history(&db, "sample")?.contains("fixture"));
        run(
            home,
            Action::History {
                id: "sample".into(),
            },
        )?;
        Ok(())
    }
    #[test]
    fn fixes_require_clean_evidence_and_regressions_reopen() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path();
        snapshot(home, "original", true, true)?;
        snapshot(home, "partial", false, false)?;
        assert!(decide(home, "partial", "fixed", "missing data").is_err());
        snapshot(home, "clean", false, true)?;
        assert!(decide(home, "clean", "safe", "absent").is_err());
        decide(home, "clean", "fixed", "now uses HTTPS")?;
        let db = open(home)?;
        assert_eq!(current(&db, "sample")?, "fixed");
        snapshot(home, "regression", true, true)?;
        assert_eq!(current(&db, "sample")?, "pending");
        assert!(history(&db, "sample")?.contains("Evidence returned"));
        Ok(())
    }
    #[test]
    fn disabling_a_rule_is_not_a_fix() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path();
        snapshot(home, "before", true, true)?;
        let file = home.join("reports/before/result.json");
        let mut report: Value = serde_json::from_slice(&fs::read(&file)?)?;
        report["hotspot_extensions"] = json!(["custom/legacy:telnet:true"]);
        fs::write(file, serde_json::to_vec(&report)?)?;
        snapshot(home, "after", false, true)?;
        assert!(decide(home, "after", "fixed", "changed catalog").is_err());
        Ok(())
    }
}
