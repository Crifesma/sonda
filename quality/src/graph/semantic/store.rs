//! Cache per-source semantic facts, not paths to other files or graph snapshots.
use super::{Index, Source, analyze};
use crate::{graph::hex_digest, web::cache::Cache};
use std::path::Path;

pub(super) struct Store {
    cache: Cache,
    version: String,
}

impl Store {
    pub(super) fn open(home: &Path, root: &Path) -> Option<Self> {
        let version = hex_digest(
            concat!(
                include_str!("../semantic.rs"),
                include_str!("index.rs"),
                include_str!("refs.rs"),
                include_str!("modules.rs"),
                include_str!("unused.rs"),
                include_str!("review.rs"),
                include_str!("store.rs")
            )
            .as_bytes(),
        );
        Some(Self {
            version,
            cache: Cache::open_store(home, root, "oxc-cache.sqlite").ok()?,
        })
    }
    pub(super) fn finish(self) {
        let _ = self.cache.finish();
    }
}

pub(super) fn load(store: Option<&Store>, source: &Source) -> (Option<Index>, bool) {
    let Some(store) = store else {
        return (analyze(&source.path, &source.text), false);
    };
    let key = store.cache.key(
        &source.path,
        &format!("{}:{}", store.version, source.hash),
        false,
    );
    if let Some(index) = store.cache.load(&key) {
        return (Some(index), true);
    }
    let parsed = analyze(&source.path, &source.text);
    if let Some(item) = &parsed {
        let _ = store.cache.save(&key, item);
    }
    (parsed, false)
}

#[test]
fn cache_is_snapshot_specific() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let mut file = Source {
        path: "a.ts".into(),
        text: "const n=1;".into(),
        hash: "first".into(),
        language: crate::graph::SourceLanguage::TypeScript,
    };
    let store = Store::open(home, home).unwrap();
    assert!(!load(Some(&store), &file).1);
    store.finish();
    let store = Store::open(home, home).unwrap();
    let (index, hit) = load(Some(&store), &file);
    assert!(hit);
    assert_eq!(index.unwrap().bindings[0].name, "n");
    file.hash = "second".into();
    file.text = "const v=2;".into();
    let (index, hit) = load(Some(&store), &file);
    assert!(!hit);
    assert_eq!(index.unwrap().bindings[0].name, "v");
}
