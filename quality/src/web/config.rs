//! Bounded, fail-closed JSONC reader for an effective local TypeScript setting.
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use std::collections::HashSet;
use std::fmt;
use std::path::Path;

const MAX_CONFIG_BYTES: usize = 64 * 1024;

#[derive(Default)]
pub(super) struct Settings {
    dirs: std::collections::HashMap<std::path::PathBuf, bool>,
}

impl Settings {
    pub(super) fn loose(&mut self, root: &Path, file: &str) -> bool {
        let dir = Path::new(file).parent().unwrap_or(Path::new(""));
        *self.dirs.entry(dir.to_owned()).or_insert_with(|| {
            for parent in dir.ancestors() {
                let config = parent.join("tsconfig.json");
                match root.join(&config).symlink_metadata() {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    _ => return effective(root, &config) == Some(false),
                }
            }
            false
        })
    }
}

fn effective(root: &Path, config: &Path) -> Option<bool> {
    let mut path = config.to_owned();
    let mut nulls = None;
    let mut strict = None;
    let mut seen = HashSet::new();
    for _ in 0..8 {
        if !seen.insert(path.clone()) {
            return None;
        }
        let config = read_config(root, &path)?;
        if let Some(opts) = config.get("compilerOptions") {
            let opts = opts.as_object()?;
            if let Some(v) = opts.get("strictNullChecks") {
                nulls.get_or_insert(v.as_bool()?);
            }
            if let Some(v) = opts.get("strict") {
                strict.get_or_insert(v.as_bool()?);
            }
        }
        let Some(base) = config.get("extends") else {
            return nulls.or(strict);
        };
        path = relative_base(path.parent()?, base.as_str()?)?;
    }
    None
}

fn relative_base(parent: &Path, raw: &str) -> Option<std::path::PathBuf> {
    if !raw.starts_with("./") && !raw.starts_with("../") {
        return None;
    }
    let mut path = parent.to_owned();
    for part in raw.split('/') {
        match part {
            "." => (),
            ".." => {
                path = path.parent()?.to_owned();
            }
            "" => return None,
            name if !name.contains([':', '\\']) => path.push(name),
            _ => return None,
        }
    }
    raw.ends_with(".json").then_some(path)
}

fn read_config(root: &Path, path: &Path) -> Option<Value> {
    let meta = root.join(path).symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_CONFIG_BYTES as u64 {
        return None;
    }
    let bytes = crate::graph::read_reported_file(root, path.to_str()?).ok()??;
    if bytes.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let clean = normalize_jsonc(&bytes)?;
    serde_json::from_slice::<UniqueValue>(&clean).ok()?;
    let config: Value = serde_json::from_slice(&clean).ok()?;
    config
        .as_object()?
        .keys()
        .all(|k| matches!(k.as_str(), "compilerOptions" | "extends"))
        .then_some(config)
}

#[cfg(test)]
fn loose_root(root: &Path) -> bool {
    Settings::default().loose(root, "index.ts")
}

// Preserve offsets and token boundaries; comment text must not join tokens.
fn normalize_jsonc(input: &[u8]) -> Option<Vec<u8>> {
    std::str::from_utf8(input).ok()?;
    let mut out = input.to_vec();
    let mut i = 0;
    let mut previous = None;
    while i < input.len() {
        let rest = &input[i..];
        let size = comment_length(rest)?;
        if size > 0 {
            out[i..i + size].fill(b' ');
            i += size;
            continue;
        }
        let byte = input[i];
        if matches!(byte, b'}' | b']') {
            trim_comma(&mut out, previous)?;
        }
        if !byte.is_ascii_whitespace() {
            previous = Some(i);
        }
        i += if byte == b'"' {
            string_length(rest)?
        } else {
            1
        };
    }
    Some(out)
}

fn trim_comma(out: &mut [u8], previous: Option<usize>) -> Option<()> {
    let index = previous?;
    if out[index] == b',' {
        let prior = out[..index]
            .iter()
            .rev()
            .find(|b| !b.is_ascii_whitespace())?;
        if matches!(*prior, b'[' | b'{' | b',') {
            return None;
        }
        out[index] = b' ';
    }
    Some(())
}

fn string_length(bytes: &[u8]) -> Option<usize> {
    let mut i = 1;
    while let Some(byte) = bytes.get(i) {
        match byte {
            b'"' => return Some(i + 1),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
    None
}

fn comment_length(bytes: &[u8]) -> Option<usize> {
    if bytes.starts_with(b"//") {
        return Some(
            bytes
                .iter()
                .position(|b| matches!(b, b'\n' | b'\r'))
                .unwrap_or(bytes.len()),
        );
    }
    if bytes.starts_with(b"/*") {
        return Some(bytes[2..].windows(2).position(|w| w == b"*/")? + 4);
    }
    Some(0)
}

struct UniqueValue;

impl<'de> Deserialize<'de> for UniqueValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(UniqueVisitor)
    }
}

struct UniqueVisitor;

impl<'de> Visitor<'de> for UniqueVisitor {
    type Value = UniqueValue;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value with unique object keys")
    }

    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(UniqueValue)
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(UniqueValue)
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(UniqueValue)
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(UniqueValue)
    }
    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
        Ok(UniqueValue)
    }
    fn visit_string<E: serde::de::Error>(self, _: String) -> Result<Self::Value, E> {
        Ok(UniqueValue)
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(UniqueValue)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
        while sequence.next_element::<UniqueValue>()?.is_some() {}
        Ok(UniqueValue)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<Self::Value, A::Error> {
        let mut keys = HashSet::new();
        while let Some(key) = object.next_key::<String>()? {
            if !keys.insert(key.clone()) {
                return Err(serde::de::Error::custom(format!("duplicate key: {key}")));
            }
            object.next_value::<UniqueValue>()?;
        }
        Ok(UniqueValue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn root_with(config: &[u8]) -> tempfile::TempDir {
        let root = tempdir().unwrap();
        fs::write(root.path().join("tsconfig.json"), config).unwrap();
        root
    }

    #[test]
    fn accepts_explicit_root_setting_with_jsonc_comments_and_trailing_commas() {
        let root = root_with(
            br#"{
            // root compiler setting
            "compilerOptions": {
                "strictNullChecks": false, /* accepted JSONC */
                "target": "esnext, // still a string",
            },
        }"#,
        );
        assert!(loose_root(&root.path().canonicalize().unwrap()));
    }

    #[test]
    fn rejects_inherited_scoped_ambiguous_and_malformed_configs() {
        for config in [
            br#"{"extends":"./base","compilerOptions":{"strictNullChecks":false}}"#.as_slice(),
            br#"{"compilerOptions":{"strictNullChecks":false},"files":[]}"#,
            br#"{"compilerOptions":{"strictNullChecks":true}}"#,
            br#"{"compilerOptions":{"strictNullChecks":false,"strictNullChecks":true}}"#,
            br#"{"compilerOptions":{"strictNullChecks":false /* unterminated}}"#,
            br#"{"compilerOptions":{"strictNullChecks":false}// no newline"#,
            br#"{"compilerOptions":{"strictNullChecks":null}}"#,
            br#"{"compilerOptions":{"strictNullChecks":false,"x":[,]}}"#,
            br#"{"compilerOptions":{"strictNullChecks":fa/**/lse}}"#,
            b"not json",
        ] {
            let root = root_with(config);
            assert!(
                !loose_root(&root.path().canonicalize().unwrap()),
                "accepted {:?}",
                config
            );
        }
    }

    #[test]
    fn rejects_oversized_and_symlinked_configuration() {
        let root = tempdir().unwrap();
        fs::write(
            root.path().join("tsconfig.json"),
            vec![b' '; MAX_CONFIG_BYTES + 1],
        )
        .unwrap();
        assert!(!loose_root(&root.path().canonicalize().unwrap()));

        fs::remove_file(root.path().join("tsconfig.json")).unwrap();
        fs::write(
            root.path().join("config.json"),
            br#"{"compilerOptions":{"strictNullChecks":false}}"#,
        )
        .unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("config.json", root.path().join("tsconfig.json")).unwrap();
        #[cfg(unix)]
        assert!(!loose_root(&root.path().canonicalize().unwrap()));
    }
}
