//! Compile trusted local catalogs into a sorted, bounded protocol dispatch table.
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
struct Rule {
    id: String,
    operator: String,
    schemes: Vec<String>,
    exclude_loopback: bool,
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
    ensure!(
        (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"/-".contains(&b)),
        "ID de regla inválido"
    );
    ensure!(
        (1..=32).contains(&scheme.len())
            && scheme.as_bytes()[0].is_ascii_lowercase()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b)),
        "Protocolo inválido"
    );
    let baseline = matches!(scheme.as_str(), "http" | "ftp");
    ensure!(
        baseline == (id == BASE) && (!baseline || *exclude_loopback),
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

fn compile(input: &[u8]) -> Result<Vec<Entry>> {
    let catalog: Catalog =
        serde_yaml_ng::from_slice(input).map_err(|_| anyhow::anyhow!("YAML de reglas inválido"))?;
    ensure!(catalog.version == 1, "Versión de catálogo incompatible");
    let mut ids = BTreeSet::new();
    let mut entries = Vec::new();
    for rule in catalog.rules {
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
    check(&entries)?;
    Ok(entries)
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

fn decode(data: &[u8]) -> Result<(&[u8], Vec<Entry>)> {
    let body = data.strip_prefix(MAGIC).context("Caché incompatible")?;
    ensure!(body.len() > 64, "Caché truncada");
    let (checksum, payload) = body.split_at(32);
    ensure!(Sha256::digest(payload)[..] == *checksum, "Caché dañada");
    let (source, table) = payload.split_at(32);
    let (entries, rest) = postcard::take_from_bytes::<Vec<Entry>>(table)?;
    ensure!(rest.is_empty(), "Datos inesperados");
    check(&entries)?;
    Ok((source, entries))
}

pub fn load(home: &Path) -> Result<Vec<Entry>> {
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
    temp.write_all(MAGIC)?;
    temp.write_all(&Sha256::digest(&payload))?;
    temp.write_all(&payload)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(true)
}

pub fn run(home: &Path, action: Action) -> Result<()> {
    match action {
        Action::Validate { file } => println!(
            "Catálogo válido: {} protocolos",
            compile(&read(&file)?)?.len()
        ),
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
            for entry in load(home)? {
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
