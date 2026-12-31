//! Differential check on the local web sources; optional timing uses release mode.
use crate::dispatch::{Engine, Mode};
use anyhow::Result;
use std::{hint::black_box, time::Instant};

fn corpus() -> Result<Vec<(String, String)>> {
    let mut files = Vec::new();
    for entry in ignore::WalkBuilder::new("../web/src")
        .follow_links(false)
        .build()
    {
        let entry = entry?;
        let path = entry.path().to_string_lossy();
        if entry.file_type().is_some_and(|ty| ty.is_file())
            && crate::protocol::grammar(&path).is_some()
        {
            files.push((path.into_owned(), std::fs::read_to_string(entry.path())?));
        }
    }
    files.sort_unstable();
    Ok(files)
}

fn elapsed(engine: &Engine, files: &[(String, String)]) -> Result<u128> {
    let start = Instant::now();
    for (name, text) in files {
        black_box(engine.detect(name, text)?);
    }
    Ok(start.elapsed().as_nanos())
}

#[test]
fn compare_web_rules() -> Result<()> {
    let dir = tempfile::tempdir()?;
    crate::rules::run(
        dir.path(),
        crate::rules::Action::Install {
            file: "rules/web.yaml".into(),
        },
    )?;
    let declarative = Engine::load(Mode::Declarative, dir.path())?;
    let native = Engine::Native;
    let files = corpus()?;
    assert!(!files.is_empty());
    let mut count = 0;
    for (name, text) in &files {
        let expected = native.detect(name, text)?;
        assert_eq!(declarative.detect(name, text)?, expected, "{name}");
        count += expected.len();
    }
    println!("files={} hits={count}", files.len());
    let rounds = if std::env::var_os("QUALITY_BENCH_RULES").is_some() {
        40
    } else {
        2
    };
    let engines = [native, declarative];
    let mut samples = [Vec::new(), Vec::new()];
    for i in 0..rounds {
        for k in [i % 2, 1 - i % 2] {
            samples[k].push(elapsed(&engines[k], &files)?);
        }
    }
    for (engine, mut times) in engines.iter().zip(samples) {
        times.sort_unstable();
        let median = (times[rounds / 2 - 1] + times[rounds / 2]) / 2;
        println!("{} n={rounds} median_ns={median}", engine.label());
    }
    Ok(())
}
