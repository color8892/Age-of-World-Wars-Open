//! Save-format helpers shared by unit tests: encode or decode the complete
//! `state_all` walk, and round-trip a world through a real save file.

use crate::save::{Bin, Header};
use crate::sim::World;
use std::path::PathBuf;

/// `state_all` behind a zeroed header, without save normalisation.
pub fn encode_world(w: &World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    crate::sim::save_state::sections::state_all(&mut w.clone(), &mut b);
    b.written().map_err(String::from)
}

/// `state_all` behind the header a complete load checks, without save normalisation.
pub fn encode_world_with_header(w: &World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut crate::sim::save_state::save_header(w));
    crate::sim::save_state::sections::state_all(&mut w.clone(), &mut b);
    b.written().map_err(String::from)
}

/// Reads `encode_world` / `encode_world_with_header` bytes back into `w`
/// with the bare `state_all` walk (no derived-state rebuilds).
pub fn decode_world(w: &mut World, bytes: Vec<u8>) -> Result<(), String> {
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    crate::sim::save_state::sections::state_all(w, &mut b);
    b.done().map_err(String::from)
}

/// A unique temporary save path, removed when dropped.
pub struct TempSave(pub PathBuf);

impl TempSave {
    pub fn new(label: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!("aoww-{label}-{}-{n}.aoww", std::process::id())))
    }
}

impl std::ops::Deref for TempSave {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}

impl AsRef<std::path::Path> for TempSave {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempSave {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Saves `w` through `save_to` and loads the file into `into` through `load_from`.
pub fn reload_into(w: &World, mut into: World) -> Result<World, String> {
    let path = TempSave::new("reload");
    crate::sim::save_state::save_to(w, &path).map_err(|e| e.to_string())?;
    crate::sim::save_state::load_from(&mut into, &path).map_err(|e| e.to_string())?;
    Ok(into)
}

/// `reload_into` a clone of `w`, panicking on any save or load failure.
pub fn reload(w: &World) -> World {
    reload_into(w, w.clone()).expect("save/load round trip")
}

/// The complete save file bytes `save_to` writes for `w`.
pub fn save_file_bytes(w: &World) -> Vec<u8> {
    let path = TempSave::new("file-bytes");
    crate::sim::save_state::save_to(w, &path).expect("save_to");
    crate::save::read(&path).expect("read saved file")
}
