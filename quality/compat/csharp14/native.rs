//! Build in isolation with the chosen C# grammar; see README.md.
use std::{env, fs, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(env::args_os().nth(1).ok_or("Missing corpus path")?)? {
        let path = entry?.path();
        if path.is_file() && path.extension().is_some_and(|ext| ext == "cs") {
            files.push(path);
        }
    }
    files.sort();
    let sources = files.iter().map(fs::read).collect::<Result<Vec<_>, _>>()?;
    if sources.is_empty() {
        return Err("Empty corpus".into());
    }
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&tree_sitter_c_sharp::LANGUAGE.into())?;
    for round in 0..=31 {
        let start = Instant::now();
        let mut errors = 0;
        for source in &sources {
            let tree = parser.parse(source, None).ok_or("Interrupted parse")?;
            errors += usize::from(tree.root_node().has_error());
        }
        let ns = start.elapsed().as_nanos();
        println!("{round},{},{errors},{ns}", sources.len());
    }
    Ok(())
}
