use super::*;
#[test]
fn quoted_windows_paths_and_comments_are_literal() {
    assert_eq!(
        words(r#"save "C:\Example\Player\My Saves\file #1.aoww" # comment"#).unwrap(),
        vec!["save", r"C:\Example\Player\My Saves\file #1.aoww"]
    );
    assert_eq!(words("army new 'First Army'").unwrap(), vec!["army", "new", "First Army"]);
    assert!(words("save \"unfinished").is_err());
}
