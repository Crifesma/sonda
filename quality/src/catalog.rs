//! Pinned local preview catalog. Only the public verification key is shipped.
use anyhow::{Context, Result, ensure};
use ring::signature;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(feature = "local-m3")]
pub const ENGINE: &str = "0.4.1-m3";
#[cfg(not(feature = "local-m3"))]
pub const ENGINE: &str = "0.4.1";

macro_rules! catalog_file {
    ($suffix:literal) => {{
        #[cfg(feature = "local-m3")]
        let bytes = include_bytes!(concat!(env!("QUALITY_M3_CATALOG"), "/local-v1.", $suffix));
        #[cfg(not(feature = "local-m3"))]
        let bytes = include_bytes!(concat!("../catalog/local-v1.", $suffix));
        bytes
    }};
}

const DATA: &[u8] = catalog_file!("json");
const SIG: &[u8] = catalog_file!("sig");
const KEY: &[u8] = catalog_file!("pub");

#[derive(Deserialize)]
pub struct Asset {
    pub suffix: String,
    pub bytes: u64,
    pub digest: String,
}

#[derive(Deserialize)]
pub struct Catalog {
    pub revision: u32,
    expires: u64,
    pub engine: String,
    pub license: String,
    assets: BTreeMap<String, Asset>,
    pub policies: BTreeMap<String, Vec<String>>,
}

fn authenticate(data: &[u8], sig: &[u8]) -> Result<Catalog> {
    signature::UnparsedPublicKey::new(&signature::ED25519, KEY)
        .verify(data, sig)
        .map_err(|_| anyhow::anyhow!("Firma del catálogo inválida"))?;
    let catalog: Catalog = serde_json::from_slice(data)?;
    ensure!(
        catalog.revision == 1 && catalog.engine == ENGINE,
        "Versión de catálogo no autorizada"
    );
    Ok(catalog)
}

pub fn load() -> Result<Catalog> {
    authenticate(DATA, SIG)
}
pub fn fingerprint() -> String {
    crate::graph::hex_digest(DATA)
}
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

impl Catalog {
    pub fn asset(&self, target: &str) -> Result<&Asset> {
        self.assets
            .get(target)
            .context("Plataforma sin motor publicado")
    }
    pub fn fresh(&self) -> Result<()> {
        self.at(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
    }
    fn at(&self, now: u64) -> Result<()> {
        ensure!(
            now < self.expires,
            "Catálogo vencido: actualiza la CLI antes de instalar"
        );
        Ok(())
    }
    pub fn resolve(&self, names: &[String]) -> Result<Vec<String>> {
        let mut resolved = BTreeSet::new();
        for name in names {
            if name == "core" {
                continue;
            }
            ensure!(self.policies.contains_key(name), "Paquete no reconocido");
            if matches!(name.as_str(), "react" | "vue") {
                resolved.insert("web".to_owned());
            }
            resolved.insert(name.clone());
        }
        Ok(resolved.into_iter().collect())
    }
    pub fn descriptor(&self, name: &str) -> Result<Vec<u8>> {
        let rules = self.policies.get(name).context("Paquete no reconocido")?;
        Ok(serde_json::to_vec(
            &serde_json::json!({"catalog_sha256":fingerprint(),"name":name,"revision":self.revision,"enabled":rules}),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_metadata_rejects_tampering_and_wrong_platform() -> Result<()> {
        let mut bytes = DATA.to_vec();
        bytes[0] ^= 1;
        assert!(authenticate(&bytes, SIG).is_err());
        assert!(authenticate(DATA, &SIG[1..]).is_err());
        let c = load()?;
        assert!(c.asset("other").is_err());
        assert!(c.at(c.expires).is_err());
        assert!(c.at(c.expires - 1).is_ok());
        assert!(c.resolve(&["../vue".into()]).is_err());
        assert_eq!(
            c.resolve(&["react".into(), "web".into(), "vue".into()])?,
            ["react", "vue", "web"]
        );
        assert_eq!(c.resolve(&["core".into()])?.len(), 0);
        Ok(())
    }
}
