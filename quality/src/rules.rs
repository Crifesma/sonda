//! Compile trusted local catalogs into a sorted, bounded protocol dispatch table.
use crate::syntax::Pattern;
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const BASE: &str = "web/cleartext-protocol";
const MAGIC: &[u8] = b"SQWEB01";
const EXTENDED: &[u8] = b"SQWEB02";
const CACHE: &str = "web-rules.bin";
const LIMIT: u64 = 65536;

#[derive(Subcommand)]
pub enum Action {
    /// Valida un catálogo YAML sin instalarlo
    Validate { file: PathBuf },
    /// Compila un catálogo en la caché privada
    Install { file: PathBuf },
    /// Muestra las reglas instaladas
    List,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    version: u8,
    rules: Vec<Rule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProtocolRule {
    id: String,
    operator: String,
    schemes: Vec<String>,
    exclude_loopback: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Rule {
    Protocol(ProtocolRule),
    Syntax(Pattern),
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Table {
    pub protocols: Vec<Entry>,
    pub patterns: Vec<Pattern>,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Entry {
    pub scheme: String,
    pub id: String,
    pub exclude_loopback: bool,
}

fn validate(entry: &Entry) -> Result<()> {
    let Entry {
        scheme,
        id,
        exclude_loopback,
    } = entry;
    valid_id(id)?;
    validate_scheme(scheme, id, *exclude_loopback)
}
fn valid_id(id: &str) -> Result<()> {
    ensure!(
        (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"/-".contains(&b)),
        "ID de regla inválido"
    );
    Ok(())
}
fn validate_scheme(scheme: &str, id: &str, exclude_loopback: bool) -> Result<()> {
    ensure!(
        (1..=32).contains(&scheme.len())
            && scheme.as_bytes()[0].is_ascii_lowercase()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b)),
        "Protocolo inválido"
    );
    let baseline = matches!(scheme, "http" | "ftp");
    ensure!(
        baseline == (id == BASE) && (!baseline || exclude_loopback),
        "No se puede redefinir la regla base"
    );
    Ok(())
}

fn check(entries: &[Entry]) -> Result<()> {
    ensure!(
        (2..=256).contains(&entries.len()),
        "Se admiten de 2 a 256 protocolos"
    );
    for entry in entries {
        validate(entry)?;
    }
    ensure!(
        entries.windows(2).all(|w| w[0].scheme < w[1].scheme),
        "Protocolos repetidos o desordenados"
    );
    ensure!(
        entries.iter().filter(|e| e.id == BASE).count() == 2,
        "Falta HTTP o FTP en la regla base"
    );
    Ok(())
}

fn check_table(table: &Table) -> Result<()> {
    check(&table.protocols)?;
    ensure!(table.patterns.len() <= 256, "Máximo 256 reglas sintácticas");
    let mut ids = table
        .protocols
        .iter()
        .map(|p| p.id.as_str())
        .collect::<BTreeSet<_>>();
    for pattern in &table.patterns {
        valid_id(&pattern.id)?;
        ensure!(ids.insert(&pattern.id), "ID duplicado");
        pattern.validate()?;
    }
    Ok(())
}

fn compile(input: &[u8]) -> Result<Table> {
    let catalog: Catalog =
        serde_yaml_ng::from_slice(input).map_err(|_| anyhow::anyhow!("YAML de reglas inválido"))?;
    ensure!(catalog.version == 1, "Versión de catálogo incompatible");
    let mut ids = BTreeSet::new();
    let mut entries = Vec::new();
    let mut patterns = Vec::new();
    for definition in catalog.rules {
        let rule = match definition {
            Rule::Syntax(pattern) => {
                patterns.push(pattern);
                continue;
            }
            Rule::Protocol(rule) => rule,
        };
        ensure!(rule.operator == "web_url_literal", "Operador desconocido");
        ensure!(
            ids.insert(rule.id.clone()) && !rule.schemes.is_empty(),
            "ID repetido o regla vacía"
        );
        for scheme in rule.schemes {
            entries.push(Entry {
                scheme,
                id: rule.id.clone(),
                exclude_loopback: rule.exclude_loopback,
            });
        }
    }
    entries.sort_unstable_by(|a, b| a.scheme.cmp(&b.scheme));
    patterns.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    let table = Table {
        protocols: entries,
        patterns,
    };
    check_table(&table)?;
    Ok(table)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)
        .context("No se encontró el catálogo; usa quality rules install")?;
    ensure!(
        meta.is_file() && meta.len() <= LIMIT,
        "Se requiere un archivo regular de hasta 64 KiB"
    );
    Ok(fs::read(path)?)
}

fn decode(data: &[u8]) -> Result<(&[u8], Table)> {
    let legacy = data.starts_with(MAGIC);
    let body = data
        .strip_prefix(if legacy { MAGIC } else { EXTENDED })
        .context("Caché incompatible")?;
    ensure!(body.len() > 64, "Caché truncada");
    let (checksum, payload) = body.split_at(32);
    ensure!(Sha256::digest(payload)[..] == *checksum, "Caché dañada");
    let (source, table) = payload.split_at(32);
    let (entries, rest) = if legacy {
        let (protocols, rest) = postcard::take_from_bytes(table)?;
        (
            Table {
                protocols,
                patterns: vec![],
            },
            rest,
        )
    } else {
        postcard::take_from_bytes::<Table>(table)?
    };
    ensure!(rest.is_empty(), "Datos inesperados");
    check_table(&entries)?;
    Ok((source, entries))
}

pub fn load(home: &Path) -> Result<Table> {
    Ok(decode(&read(&home.join(CACHE))?)?.1)
}

fn install(home: &Path, input: &[u8]) -> Result<bool> {
    let path = home.join(CACHE);
    let source = Sha256::digest(input);
    if let Ok(bytes) = read(&path)
        && let Ok((hash, _)) = decode(&bytes)
        && hash == &source[..]
    {
        return Ok(false);
    }
    let mut payload = source.to_vec();
    payload.extend(postcard::to_allocvec(&compile(input)?)?);
    crate::private_dir(home)?;
    let mut temp = tempfile::NamedTempFile::new_in(home)?;
    ensure!(
        payload.len() + 32 + EXTENDED.len() <= LIMIT as usize,
        "Catálogo compilado demasiado grande"
    );
    temp.write_all(EXTENDED)?;
    temp.write_all(&Sha256::digest(&payload))?;
    temp.write_all(&payload)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(true)
}

pub fn run(home: &Path, action: Action) -> Result<()> {
    match action {
        Action::Validate { file } => {
            let table = compile(&read(&file)?)?;
            println!(
                "Catálogo válido: {} protocolos, {} reglas sintácticas",
                table.protocols.len(),
                table.patterns.len()
            )
        }
        Action::Install { file } => {
            let changed = install(home, &read(&file)?)?;
            println!(
                "{}: {}",
                if changed {
                    "Caché instalada"
                } else {
                    "Sin cambios"
                },
                home.join(CACHE).display()
            );
        }
        Action::List => {
            let table = load(home)?;
            for rule in table.patterns {
                println!("- `{}`: `{}`", rule.id, rule.operator.label());
            }
            for entry in table.protocols {
                println!(
                    "- `{}`: `{}` · excluir loopback: {}",
                    entry.id, entry.scheme, entry.exclude_loopback
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    pub const SAMPLE: &str = include_str!("../rules/web.yaml");
    #[test]
    fn cache_reuse_corruption_and_recovery() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path();
        assert!(load(home).is_err());
        assert!(install(home, SAMPLE.as_bytes())?);
        assert!(!install(home, SAMPLE.as_bytes())?);
        assert!(install(home, b"version: 2").is_err());
        assert_eq!(load(home)?, compile(SAMPLE.as_bytes())?);
        let path = home.join(CACHE);
        let mut bytes = fs::read(&path)?;
        bytes[40] ^= 1;
        fs::write(&path, bytes)?;
        assert!(load(home).is_err());
        assert!(install(home, SAMPLE.as_bytes())?);
        assert!(decode(MAGIC).is_err());
        Ok(())
    }
    #[test]
    fn rejects_invalid_catalogs() {
        for (from, to) in [
            ("version: 1", "version: 2"),
            ("web_url_literal", "exec"),
            ("http, ftp", "ftp, ftp"),
            ("http, ftp", "http, smtp"),
            ("true", "false"),
            ("ftp", "bad scheme"),
            ("rules:", "other:"),
        ] {
            assert!(compile(SAMPLE.replace(from, to).as_bytes()).is_err());
        }
    }
    #[test]
    fn actions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = PathBuf::from("rules/web.yaml");
        run(dir.path(), Action::Validate { file: file.clone() })?;
        run(dir.path(), Action::Install { file })?;
        run(dir.path(), Action::List)
    }
}
