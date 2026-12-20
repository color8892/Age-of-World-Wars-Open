//! Private file sealing helpers and public I/O errors.
use super::SaveError;
use super::SaveOperation;
use super::read;
use super::reseal;
use super::version;
use super::write;
use aoww_core::testkit::scenarios::seal;
use aoww_core::testkit::scenarios::unseal;

#[test]
fn write_read_seal_reseal_and_error_paths_work_without_world() {
    assert!(version() > 0);
    let path = crate::testkit::TempSave::new("save-unit");
    let payload = b"aoww-unit-payload".to_vec();

    write(&path, payload.clone()).expect("write sealed file");
    assert_eq!(read(&path).expect("read sealed file"), payload);

    // Tampering with a single byte in the sealed file is caught by read().
    let mut on_disk = std::fs::read(&path).expect("raw bytes exist");
    assert_eq!(unseal(on_disk.clone()), payload);
    on_disk[0] ^= 0xFF;
    std::fs::write(&path, &on_disk).expect("overwrite tampered bytes");
    assert!(matches!(read(&path), Err(SaveError::Invalid(_))));

    // Re-sealing a modified payload produces a valid sealed file.
    let mut edited = seal(b"original".to_vec());
    edited[0] = b'X';
    let resealed = reseal(edited);
    assert_eq!(unseal(resealed), b"Xriginal");

    // Reading a missing path returns SaveError::Io with SaveOperation::Read.
    let missing = crate::testkit::TempSave::new("save-missing");
    match read(&missing) {
        Err(SaveError::Io { operation: SaveOperation::Read, .. }) => {}
        other => panic!("expected SaveError::Io(Read), got {other:?}"),
    }
}
