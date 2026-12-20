use super::*;
#[test]
fn background_payload_is_send_without_transferring_rc_ui_or_native_handles() {
    fn require_send<T: Send>() {}
    require_send::<Loaded>();
    require_send::<StartupProgress>();
}
#[test]
fn portable_backend_accepts_only_wgpu() {
    assert!(portable_backend(Some("wgpu")).unwrap());
    assert!(portable_backend(None).unwrap());
    assert!(portable_backend(Some("native")).is_err());
    assert!(portable_backend(Some("unknown")).is_err());
}
