//! Test-only, single-thread phase totals. Never record paths or source.
use super::{Config, Instant, Lang, RuleSet, analyze, tests};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Duration;

thread_local! {
    static TIMES: RefCell<BTreeMap<&'static str, Duration>> = const { RefCell::new(BTreeMap::new()) };
}

pub(super) fn mark(start: &mut Instant, name: &'static str) {
    let elapsed = start.elapsed();
    TIMES.with_borrow_mut(|times| *times.entry(name).or_default() += elapsed);
    *start = Instant::now();
}

#[test]
#[ignore = "requires a trusted local UTF-8 C# inventory"]
fn profile_csharp() {
    let root = std::path::PathBuf::from(std::env::var_os("SONDA_PROFILE_ROOT").unwrap())
        .canonicalize()
        .unwrap();
    let inventory = std::fs::read(std::env::var_os("SONDA_PROFILE_FILES").unwrap()).unwrap();
    let files: Vec<String> = serde_json::from_slice(&inventory).unwrap();
    assert!(!files.is_empty());
    let cfg = Config::default();
    let rules = RuleSet::new(&cfg.rules).unwrap();
    for file in &files {
        let path = root.join(file).canonicalize().unwrap();
        assert!(file.ends_with(".cs") && path.starts_with(&root));
        let src = std::fs::read_to_string(path).unwrap();
        let result = analyze(
            file,
            Lang::CSharp,
            &src,
            None,
            &rules,
            &cfg,
            tests::far_deadline(),
        )
        .unwrap();
        assert!(!result.semantic_incomplete);
    }
    eprintln!("files {}", files.len());
    TIMES.with_borrow(|times| {
        for (name, total) in times {
            eprintln!("phase_us {name} {}", total.as_micros());
        }
    });
}
