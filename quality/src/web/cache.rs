//! Best-effort reuse of supplemental, per-file observations. No source text.
use super::{Finding, symbols::Facts};
use crate::graph::hex_digest;
use anyhow::{Result, ensure};
use rusqlite::{Connection, params};
use std::path::Path;

pub(crate) struct Cache {
    db: Connection,
    revision: String,
}

impl Cache {
    pub(super) fn open(home: &Path, root: &Path) -> Result<Self> {
        Self::open_store(home, root, "web-cache.sqlite")
    }

    pub(crate) fn open_store(home: &Path, root: &Path, file: &str) -> Result<Self> {
        let path = home.join(file);
        ensure!(!path.is_symlink(), "Caché web no válida");
        let db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::ZERO)?;
        db.execute_batch(
            "PRAGMA max_page_count=16384; CREATE TABLE IF NOT EXISTS observations(
            key TEXT PRIMARY KEY, body BLOB NOT NULL, digest TEXT NOT NULL
        ); BEGIN IMMEDIATE",
        )?;
        let revision = hex_digest(
            concat!(
                "v1:",
                include_str!("../web.rs"),
                include_str!("markup.rs"),
                include_str!("members.rs"),
                include_str!("overwrites.rs"),
                include_str!("react.rs"),
                include_str!("vue.rs"),
                include_str!("typescript.rs"),
                include_str!("assertions.rs"),
                include_str!("flow.rs"),
                include_str!("bindings.rs"),
                include_str!("returns.rs"),
                include_str!("symbols.rs"),
                include_str!("../../Cargo.lock")
            )
            .as_bytes(),
        );
        let project = hex_digest(root.as_os_str().as_encoded_bytes());
        Ok(Self {
            db,
            revision: format!("{revision}:{project}"),
        })
    }

    pub(crate) fn key(&self, path: &str, hash: &str, react: bool) -> String {
        hex_digest(format!("{}:{react}:{hash}:{path}", self.revision).as_bytes())
    }

    pub(super) fn get(&self, key: &str) -> Option<(Vec<Finding>, Facts)> {
        self.load(key)
    }

    pub(crate) fn load<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        let (body, digest): (Vec<u8>, String) = self
            .db
            .prepare_cached(
                "SELECT body,digest FROM observations WHERE key=? AND length(body)<=1048576",
            )
            .ok()?
            .query_row([key], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok()?;
        if checksum(key, &body) != digest {
            return None;
        }
        serde_json::from_slice(&body).ok()
    }

    pub(super) fn put(&self, key: &str, findings: &[Finding], facts: &Facts) -> Result<()> {
        self.save(key, &(findings, facts))
    }

    pub(crate) fn save<T: serde::Serialize>(&self, key: &str, data: &T) -> Result<()> {
        let body = serde_json::to_vec(data)?;
        if body.len() <= 1_048_576 {
            self.db
                .prepare_cached("INSERT OR REPLACE INTO observations VALUES (?,?,?)")?
                .execute(params![key, body, checksum(key, &body)])?;
        }
        Ok(())
    }

    pub(crate) fn finish(self) -> Result<()> {
        self.db.execute_batch(
            "DELETE FROM observations WHERE rowid IN
          (SELECT rowid FROM observations ORDER BY rowid DESC LIMIT -1 OFFSET 10000); COMMIT",
        )?;
        Ok(())
    }
}

fn checksum(key: &str, body: &[u8]) -> String {
    hex_digest(&[key.as_bytes(), body].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mismatched_content_or_corrupt_rows_require_a_rescan() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let cache = Cache::open(tmp.path(), tmp.path())?;
        let key = cache.key("App.vue", "old", false);
        cache.put(&key, &[], &Facts::default())?;
        assert_eq!(cache.get(&key), Some((vec![], Facts::default())));
        assert!(cache.get(&cache.key("App.vue", "new", false)).is_none());
        cache
            .db
            .execute("UPDATE observations SET digest = 'invalid'", [])?;
        assert!(cache.get(&key).is_none());
        cache.finish()
    }
}
