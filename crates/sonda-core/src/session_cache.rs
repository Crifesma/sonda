//! Single-generation snapshot for an exclusive, disposable scanner session.
//! Bound both the bytes on disk and the number of index entries.
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_FILES: usize = 32_768;
const HEADER: usize = 64 + 4 + 4;
type Payload = (Vec<u8>, Vec<u8>);

#[derive(Default)]
pub(crate) struct Snapshot {
    entries: HashMap<String, Payload>,
    pending: Mutex<Vec<u8>>,
}

impl Snapshot {
    pub(crate) fn load(path: &Path) -> Self {
        let mut data = Vec::new();
        if let Ok(file) = std::fs::File::open(path)
            && file
                .take(MAX_BYTES as u64 + 1)
                .read_to_end(&mut data)
                .is_ok()
            && data.len() <= MAX_BYTES
        {
            return Self::parse(&data).unwrap_or_default();
        }
        Self::default()
    }

    fn parse(mut bytes: &[u8]) -> Option<Self> {
        let mut snapshot = Self::default();
        while !bytes.is_empty() {
            if snapshot.entries.len() >= MAX_FILES {
                return None;
            }
            let key = std::str::from_utf8(bytes.split_off(..64)?).ok()?;
            let json = u32::from_le_bytes(bytes.split_off(..4)?.try_into().ok()?) as usize;
            let tokens = u32::from_le_bytes(bytes.split_off(..4)?.try_into().ok()?) as usize;
            let payload = (
                bytes.split_off(..json)?.to_vec(),
                bytes.split_off(..tokens)?.to_vec(),
            );
            snapshot.entries.insert(key.to_owned(), payload);
        }
        Some(snapshot)
    }

    pub(crate) fn lookup(&self, key: &str) -> Option<Payload> {
        self.entries.get(key).cloned()
    }

    pub(crate) fn add(&self, key: &str, json: &[u8], tokens: &[u8]) {
        let mut buffer = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        Self::append(&mut buffer, key, json, tokens);
    }

    fn append(buffer: &mut Vec<u8>, key: &str, json: &[u8], tokens: &[u8]) {
        if buffer.len() + HEADER + json.len() + tokens.len() <= MAX_BYTES {
            buffer.extend_from_slice(key.as_bytes());
            buffer.extend_from_slice(&(json.len() as u32).to_le_bytes());
            buffer.extend_from_slice(&(tokens.len() as u32).to_le_bytes());
            buffer.extend_from_slice(json);
            buffer.extend_from_slice(tokens);
        }
    }

    pub(crate) fn finish(&self, used: &HashSet<String>) -> Vec<u8> {
        let mut buffer =
            std::mem::take(&mut *self.pending.lock().unwrap_or_else(|e| e.into_inner()));
        for key in used {
            if let Some((json, tokens)) = self.entries.get(key) {
                Self::append(&mut buffer, key, json, tokens);
            }
        }
        buffer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_evict() {
        let key = "a".repeat(64);
        let original = Snapshot::default();
        original.add(&key, b"{}", b"tokens");
        let buffer = original.finish(&HashSet::new());
        let parsed = Snapshot::parse(&buffer).unwrap();
        assert_eq!(parsed.lookup(&key).unwrap().1, b"tokens");
        assert!(Snapshot::parse(&buffer[..buffer.len() - 1]).is_none());
        assert_eq!(parsed.finish(&HashSet::from([key])), buffer);
        assert!(parsed.finish(&HashSet::new()).is_empty());
    }
}
