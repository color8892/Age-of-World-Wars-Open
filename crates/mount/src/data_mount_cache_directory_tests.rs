use super::cache_directory_from;
use std::path::PathBuf;

#[test]
fn cache_directory_uses_the_override_then_local_app_data_and_ignores_home() {
    let override_dir = Some("D:\\cache".into());
    assert_eq!(cache_directory_from(override_dir, Some("C:\\Local".into())).unwrap(), PathBuf::from("D:\\cache"));
    assert_eq!(
        cache_directory_from(None, Some("C:\\Local".into())).unwrap(),
        PathBuf::from("C:\\Local").join("AgeOfWorldWars").join("cache").join("dlc")
    );
    assert!(cache_directory_from(Some("".into()), Some("C:\\Local".into())).unwrap_err().contains("AOWW_CACHE_DIR is empty"));
    assert!(cache_directory_from(None, None).unwrap_err().contains("LOCALAPPDATA"));
    assert!(cache_directory_from(None, Some("".into())).unwrap_err().contains("LOCALAPPDATA"));
}
