//! Private metadata index for fast data validation. Content fingerprints remain
//! defined by data_mount_cache and never include file times or this index.
use super::fingerprint::Sha256;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Stamp {
    pub size: u64,
    pub modified_nanos: String,
}
impl Stamp {
    pub fn read(path: &Path) -> Result<Self, String> {
        let m = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if m.file_type().is_symlink() || !m.is_file() {
            return Err(format!("{}: expected regular file", path.display()));
        }
        let t = m.modified().map_err(|e| format!("{}: {e}", path.display()))?;
        let signed = match t.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => d.as_nanos().to_string(),
            Err(e) => format!("-{}", e.duration().as_nanos()),
        };
        Ok(Self { size: m.len(), modified_nanos: signed })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct FileRecord {
    pub stamp: Stamp,
    pub digest: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct RawRecord {
    pub stamp: Stamp,
    pub bytes: Vec<u8>,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Index {
    pub schema: u32,
    pub files: BTreeMap<String, FileRecord>,
    #[serde(default)]
    pub descriptors: BTreeMap<String, RawRecord>,
}
#[derive(Serialize, Deserialize)]
struct Envelope {
    payload: String,
    checksum: String,
}
fn canonical_digest(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn checksum(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.hex()
}
fn profile(stage: &str, started: std::time::Instant, bytes: usize, count: usize) {
    if std::env::var("AOWW_MOUNT_PROFILE").as_deref() == Ok("1") {
        eprintln!(
            "AOWW_MOUNT_PROFILE {}",
            serde_json::json!({"stage":stage,"elapsed_ms":started.elapsed().as_secs_f64()*1000.0,"bytes":bytes,"count":count})
        );
    }
}
impl Index {
    pub fn load(path: &Path) -> Result<Self, String> {
        super::check_cancel()?;
        let read_started = std::time::Instant::now();
        let empty = || Self { schema: 1, ..Default::default() };
        if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Ok(empty());
        }
        let mut file = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(_) => return Ok(empty()),
        };
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 65536];
        loop {
            super::check_cancel()?;
            let n = match file.read(&mut buffer) {
                Ok(n) => n,
                Err(_) => return Ok(empty()),
            };
            if n == 0 {
                break;
            }
            if bytes.len().saturating_add(n) > 512 * 1024 * 1024 {
                return Ok(empty());
            }
            bytes.extend_from_slice(&buffer[..n]);
        }
        super::check_cancel()?;
        profile("index_read", read_started, bytes.len(), 1);
        let envelope_started = std::time::Instant::now();
        let outer = serde_json::from_slice::<Envelope>(&bytes).ok();
        profile("index_envelope_parse", envelope_started, bytes.len(), 1);
        let parsed = if let Some(outer) = outer {
            let hash_started = std::time::Instant::now();
            let valid = checksum(outer.payload.as_bytes()) == outer.checksum;
            profile("index_checksum", hash_started, outer.payload.len(), 1);
            if valid {
                let parse_started = std::time::Instant::now();
                let decoded = serde_json::from_str::<Self>(&outer.payload).ok();
                profile("index_payload_parse", parse_started, outer.payload.len(), decoded.as_ref().map_or(0, |i| i.files.len()));
                decoded.filter(|index| index.schema == 1 && index.files.values().all(|r| canonical_digest(&r.digest)))
            } else {
                None
            }
        } else {
            None
        };
        super::check_cancel()?;
        Ok(parsed.unwrap_or_else(empty))
    }
    pub fn digest(&self, key: &str, stamp: &Stamp, verify: bool) -> Option<&str> {
        if verify {
            return None;
        }
        self.files.get(key).filter(|r| &r.stamp == stamp && canonical_digest(&r.digest)).map(|r| r.digest.as_str())
    }
    pub fn insert(&mut self, key: String, stamp: Stamp, digest: String) {
        self.files.insert(key, FileRecord { stamp, digest });
    }
    /// Caller holds the source-index publication lock. A crash between renames
    /// causes a safe full rebuild rather than acceptance of a partial index.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        super::check_cancel()?;
        if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(format!("symbolic index is not allowed: {}", path.display()));
        }
        let encode_started = std::time::Instant::now();
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        profile("index_payload_encode", encode_started, text.len(), self.files.len());
        let envelope_started = std::time::Instant::now();
        let bytes = serde_json::to_vec(&Envelope { checksum: checksum(text.as_bytes()), payload: text }).map_err(|e| e.to_string())?;
        profile("index_envelope_encode", envelope_started, bytes.len(), 1);
        let write_started = std::time::Instant::now();
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let suffix = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let temp = path.with_extension(format!("tmp-{suffix}"));
        super::check_cancel()?;
        let mut output =
            std::fs::OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|e| format!("{}: {e}", temp.display()))?;
        for chunk in bytes.chunks(65536) {
            if let Err(e) = super::check_cancel() {
                drop(output);
                let _ = std::fs::remove_file(&temp);
                return Err(e);
            }
            if let Err(e) = output.write_all(chunk) {
                drop(output);
                let _ = std::fs::remove_file(&temp);
                return Err(format!("{}: {e}", temp.display()));
            }
        }
        drop(output);
        if let Err(e) = super::check_cancel() {
            let _ = std::fs::remove_file(&temp);
            return Err(e);
        }
        let backup = path.with_extension(format!("old-{suffix}"));
        if std::fs::symlink_metadata(&backup).is_ok() {
            let _ = std::fs::remove_file(&temp);
            return Err(format!("index backup already exists: {}", backup.display()));
        }
        if path.exists()
            && let Err(e) = std::fs::rename(path, &backup)
        {
            let _ = std::fs::remove_file(&temp);
            return Err(format!("{}: {e}", path.display()));
        }
        match std::fs::rename(&temp, path) {
            Ok(()) => {
                if backup.exists() {
                    std::fs::remove_file(backup).map_err(|e| e.to_string())?;
                }
                profile("index_write", write_started, bytes.len(), 1);
                Ok(())
            }
            Err(e) => {
                if backup.exists() {
                    let _ = std::fs::rename(backup, path);
                }
                let _ = std::fs::remove_file(temp);
                Err(e.to_string())
            }
        }
    }
}
/// Keys use an unambiguous length prefix.
pub(super) fn resource_key(path: &Path) -> Result<String, String> {
    let p = path.to_str().ok_or("resource path is not UTF-8")?;
    Ok(format!("{}:{}", p.len(), p))
}

#[cfg(test)]
mod tests {
    use super::{Index, Stamp};
    #[test]
    fn verify_bypasses_cached_digest_and_changed_stamp_misses() {
        let mut i = Index { schema: 1, ..Default::default() };
        let stamp = Stamp { size: 3, modified_nanos: "42".into() };
        i.insert("k".into(), stamp.clone(), "a".repeat(64));
        assert!(i.digest("k", &stamp, false).is_some());
        assert!(i.digest("k", &stamp, true).is_none());
        assert!(i.digest("k", &Stamp { size: 4, ..stamp }, false).is_none());
    }
    #[test]
    fn corrupted_index_is_a_miss() {
        let path = std::env::temp_dir().join(format!("aoww-index-corrupt-{}", std::process::id()));
        std::fs::write(&path, b"{broken").unwrap();
        assert!(Index::load(&path).unwrap().files.is_empty());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn uppercase_digest_is_not_accepted_even_with_valid_envelope() {
        let path = std::env::temp_dir().join(format!("aoww-index-uppercase-{}", std::process::id()));
        let stamp = Stamp { size: 1, modified_nanos: "1".into() };
        let mut index = Index { schema: 1, ..Default::default() };
        index.insert("x".into(), stamp.clone(), "A".repeat(64));
        assert!(index.digest("x", &stamp, false).is_none());
        index.save(&path).unwrap();
        assert!(Index::load(&path).unwrap().files.is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
