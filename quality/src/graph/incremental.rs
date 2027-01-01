//! Cache only source-local facts. File inventory changes can affect any resolution.
use super::{Digest, GraphBuild, HashSet, Path, Result, Sha256, Source, collect_source, hex_bytes};
use crate::web::cache::Cache;

pub(super) struct Shard<'a> {
    pub home: &'a Path,
    pub root: &'a Path,
    pub revision: String,
}

impl<'a> Shard<'a> {
    pub fn new(home: &'a Path, root: &'a Path, sources: &[Source]) -> Self {
        let mut h = Sha256::new();
        h.update(
            concat!(
                include_str!("../graph.rs"),
                include_str!("api.rs"),
                include_str!("links.rs"),
                include_str!("incremental.rs")
            )
            .as_bytes(),
        );
        for source in sources {
            h.update((source.path.len() as u64).to_le_bytes());
            h.update(&source.path);
        }
        Self {
            home,
            root,
            revision: hex_bytes(&h.finalize()),
        }
    }

    pub fn collect(
        &self,
        file: &str,
        sources: &[Source],
        paths: &HashSet<String>,
        data: &mut GraphBuild,
    ) -> Result<usize> {
        let cache = Cache::open_store(self.home, self.root, file).ok();
        let mut hits = 0;
        for source in sources {
            let Some(store) = &cache else {
                collect_source(source, paths, data)?;
                continue;
            };
            let key = store.key(
                &source.path,
                &format!("{}:{}", self.revision, source.hash),
                false,
            );
            let facts = if let Some(old) = store.load(&key) {
                hits += 1;
                old
            } else {
                let mut fresh = GraphBuild::default();
                collect_source(source, paths, &mut fresh)?;
                let _ = store.save(&key, &fresh);
                fresh
            };
            super::merge(data, facts);
        }
        if let Some(store) = cache {
            let _ = store.finish();
        }
        Ok(hits)
    }
}

#[test]
fn edit_reuses_only_unchanged_facts() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let mut sources = ["import {a} from './b';", "export const a=1;"]
        .into_iter()
        .zip(["a.ts", "b.ts"])
        .map(|(text, path)| Source {
            path: path.into(),
            hash: super::hex_digest(text.as_bytes()),
            text: text.into(),
            language: super::SourceLanguage::TypeScript,
        })
        .collect::<Vec<_>>();
    let run = |files: &[Source]| -> Result<usize> {
        let paths = files.iter().map(|s| s.path.clone()).collect();
        let mut data = GraphBuild::default();
        let hits = Shard::new(dir, dir, files).collect("index.sqlite", files, &paths, &mut data)?;
        let mut clean = GraphBuild::default();
        super::collect_part(files, &paths, &mut clean)?;
        assert_eq!(data.edges, clean.edges);
        assert_eq!(data.unresolved, clean.unresolved);
        Ok(hits)
    };
    assert_eq!(run(&sources)?, 0);
    sources[1].text.push(' ');
    sources[1].hash = super::hex_digest(sources[1].text.as_bytes());
    assert_eq!(run(&sources)?, 1);
    assert_eq!(run(&sources[..1])?, 0);
    Ok(())
}
