//! One private materialization per workspace and flavor. Never hard-link reports.
#[cfg(test)]
use super::publish_graph;
use super::{
    Connection, Context, Digest, GraphBuild, NamedTempFile, Path, Result, Sha256, Source, bail, fs,
    hex_digest,
};
use std::io::{Read, Write};

pub(super) struct Snapshot {
    path: std::path::PathBuf,
    key: [u8; 32],
}

impl Snapshot {
    pub(super) fn new(home: &Path, root: &Path, files: &[Source], data: &GraphBuild) -> Self {
        let flavor = if cfg!(feature = "oxc-lab") {
            "lab"
        } else {
            "base"
        };
        let scope = hex_digest(root.as_os_str().as_encoded_bytes());
        let path = home.join(format!("graph-{flavor}-{scope}.cache"));
        let mut h = Sha256::new();
        h.update(
            concat!(
                include_str!("../graph.rs"),
                include_str!("snapshot.rs"),
                include_str!("api.rs"),
                include_str!("links.rs"),
                include_str!("incremental.rs"),
                include_str!("semantic.rs"),
                include_str!("semantic/index.rs"),
                include_str!("semantic/refs.rs"),
                include_str!("semantic/modules.rs"),
                include_str!("semantic/store.rs"),
                include_str!("semantic/review.rs"),
                include_str!("semantic/unused.rs"),
                include_str!("../../Cargo.lock")
            )
            .as_bytes(),
        );
        h.update(format!("{scope}:{flavor}:{}:{}", data.stale, data.skipped));
        for f in files {
            h.update((f.path.len() as u64).to_le_bytes());
            h.update(&f.path);
            h.update(&f.hash);
        }
        Self {
            path,
            key: h.finalize().into(),
        }
    }

    pub(super) fn bind_batch(&mut self, dir: &Path, count: u64) -> Result<()> {
        let path = dir.join("snapshot-graph.ndjson");
        if !path.symlink_metadata()?.is_file() || path.metadata()?.len() > 134_217_728 {
            bail!("invalid batch artifact")
        }
        let mut digest = Sha256::new();
        digest.update(self.key);
        digest.update(include_bytes!("../relations/bridge.rs"));
        digest.update(count.to_le_bytes());
        std::io::copy(&mut fs::File::open(path)?, &mut digest)?;
        self.key = digest.finalize().into();
        Ok(())
    }

    pub(super) fn save(&self, db: &Path) -> Result<()> {
        if fs::metadata(db)?.len() > 134_217_728 {
            bail!("snapshot too large")
        }
        let mut tmp = NamedTempFile::new_in(self.path.parent().context("cache directory")?)?;
        tmp.write_all(&self.key)?;
        let sum = transfer(self.key, fs::File::open(db)?, &mut tmp)?;
        tmp.write_all(&sum)?;
        tmp.persist(&self.path)?;
        Ok(())
    }

    pub(super) fn restore(&self, db: &Path) -> Result<usize> {
        if !self.path.symlink_metadata()?.is_file() {
            bail!("not a regular cache")
        }
        let mut input = fs::File::open(&self.path)?;
        let size = input.metadata()?.len();
        let mut key = [0; 32];
        input.read_exact(&mut key)?;
        if key != self.key || !(65..=134_217_792).contains(&size) {
            bail!("snapshot miss")
        }
        let mut tmp = NamedTempFile::new_in(db.parent().context("report directory")?)?;
        let sum = transfer(self.key, Read::by_ref(&mut input).take(size - 64), &mut tmp)?;
        input.read_exact(&mut key)?;
        if key != sum {
            bail!("snapshot checksum mismatch")
        }
        let conn = Connection::open(tmp.path())?;
        conn.execute_batch("PRAGMA trusted_schema=OFF")?;
        #[cfg(feature = "oxc-lab")]
        conn.execute(
            "UPDATE web_analysis SET reused=1 WHERE parsed=1 AND reused=0",
            [],
        )?;
        let count = conn.query_row("SELECT count(*) FROM edges", [], |r| r.get::<_, i64>(0))?;
        drop(conn);
        tmp.persist(db)?;
        Ok(usize::try_from(count)?)
    }
}

fn transfer(key: [u8; 32], mut input: impl Read, output: &mut NamedTempFile) -> Result<[u8; 32]> {
    let mut h = Sha256::new();
    h.update(key);
    let mut buf = [0; 32768];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            return Ok(h.finalize().into());
        }
        h.update(&buf[..n]);
        output.write_all(&buf[..n])?;
    }
}

#[test]
fn snapshot_is_private_and_content_bound() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let db = root.join("first");
    let next = root.join("second");
    let cache = Snapshot::new(root, root, &[], &GraphBuild::default());
    publish_graph(&db, &[], &GraphBuild::default(), None)?;
    cache.save(&db)?;
    let original = fs::read(&db)?;
    assert_eq!(cache.restore(&next)?, 0);
    fs::write(&next, "changed")?;
    assert_eq!(fs::read(db)?, original);
    let stale = GraphBuild {
        stale: 1,
        ..Default::default()
    };
    assert!(
        Snapshot::new(root, root, &[], &stale)
            .restore(&next)
            .is_err()
    );
    let mut bytes = fs::read(&cache.path)?;
    bytes[40] ^= 1;
    fs::write(&cache.path, bytes)?;
    assert!(cache.restore(&next).is_err());
    assert_eq!(fs::read(next)?, b"changed");
    Ok(())
}

#[test]
fn batch_identity_includes_bytes_and_expected_count() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let make = || Snapshot::new(dir, dir, &[], &GraphBuild::default());
    let key = |bytes: &str, count| -> Result<[u8; 32]> {
        fs::write(dir.join("snapshot-graph.ndjson"), bytes)?;
        let mut snapshot = make();
        snapshot.bind_batch(dir, count)?;
        Ok(snapshot.key)
    };
    assert_ne!(make().key, key("one", 1)?);
    assert_ne!(key("one", 1)?, key("two", 1)?);
    assert_ne!(key("one", 1)?, key("one", 2)?);
    Ok(())
}
