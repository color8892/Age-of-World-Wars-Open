use super::{strip_trailer, with_trailer};

#[test]
fn autosave_distinguishes_staging_and_post_commit_failures_and_retries() {
    use super::{SaveError, SaveOperation, read, write_autosave, write_autosave_with};
    let dir = crate::file::tests::TestDir::new();
    let main = dir.0.join("current");
    let backup = dir.0.join("recovery");
    write_autosave(&main, &backup, vec![1]).unwrap();
    write_autosave(&main, &backup, vec![2]).unwrap();
    let error = write_autosave(&main, &backup.join("missing"), vec![3]).unwrap_err();
    assert!(matches!(error, SaveError::Io { operation: SaveOperation::StageBackup, .. }));
    assert_eq!((read(&main).unwrap(), read(&backup).unwrap()), (vec![2], vec![1]));
    let error = write_autosave_with(&main, &backup, vec![3], |_, _| Err(std::io::Error::other("rename denied"))).unwrap_err();
    assert!(matches!(&error, SaveError::Io { operation: SaveOperation::PublishBackup, path, .. } if path == &backup));
    assert!(error.to_string().contains("主存檔已更新"));
    assert_eq!((read(&main).unwrap(), read(&backup).unwrap()), (vec![3], vec![1]));
    write_autosave(&main, &backup, vec![4]).unwrap();
    assert_eq!((read(&main).unwrap(), read(&backup).unwrap()), (vec![4], vec![3]));
}

#[test]
fn autosave_rotation_keeps_last_intact_payload_after_corruption() {
    let dir = crate::file::tests::TestDir::new();
    let current = dir.0.join("rotation");
    let backup = dir.0.join("previous");
    super::write_autosave(&current, &backup, vec![1, 2]).unwrap();
    assert!(!backup.exists());
    super::write_autosave(&current, &backup, vec![3]).unwrap();
    assert_eq!(super::read(&backup).unwrap(), [1, 2]);
    std::fs::write(&current, b"truncated").unwrap();
    super::write_autosave(&current, &backup, vec![4]).unwrap();
    assert_eq!(super::read(&backup).unwrap(), [1, 2]);
    super::write_autosave(&current, &backup, vec![5]).unwrap();
    assert_eq!(super::read(&backup).unwrap(), [4]);
    assert_eq!(super::read(&current).unwrap(), [5]);
}

#[test]
fn trailer_round_trips_and_detects_any_single_byte_damage() {
    let payload: Vec<u8> = (0..300u32).map(|i| (i * 7 % 251) as u8).collect();
    let sealed = with_trailer(payload.clone());
    assert_eq!(strip_trailer(sealed.clone()).unwrap(), payload);
    for i in 0..sealed.len() {
        let mut damaged = sealed.clone();
        damaged[i] ^= 0x01;
        assert!(strip_trailer(damaged).is_err(), "flip at byte {i} must be rejected");
    }
    for cut in 0..sealed.len() {
        assert!(strip_trailer(sealed[..cut].to_vec()).is_err(), "cut to {cut} bytes must be rejected");
    }
    let mut padded = sealed;
    padded.push(0);
    assert!(strip_trailer(padded).is_err(), "bytes after the trailer must be rejected");
}
