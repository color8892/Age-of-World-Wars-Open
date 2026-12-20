//! Public core contracts compiled separately from the core unit-test harness.
//! Requires only the existing `test-support` fixture feature.
#[path = "public_contracts/codec.rs"]
mod codec;
#[path = "public_contracts/commands.rs"]
mod commands;
#[path = "public_contracts/runtime.rs"]
mod runtime;
#[path = "public_contracts/save_boundary.rs"]
mod save_boundary;

fn temporary_file(label: &str) -> std::path::PathBuf {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("aoww-contract-{label}-{}-{nonce}.aoww", std::process::id()))
}
