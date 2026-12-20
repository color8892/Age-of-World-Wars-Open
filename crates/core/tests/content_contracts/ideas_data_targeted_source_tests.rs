use aoww_core::ideas_data::load;
use aoww_core::pdx;
use std::path::Path;

#[test]
fn idea_targeted_rows_keep_order_exact_tokens_and_file_constants() {
    let dir = Path::new("target").join(format!("idea_targeted_source_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("00_fixture.txt"),
        r#"
@precise = 0.9876543210123
@precise = 0.111
ideas = { country = { source_idea = {
    targeted_modifier = { tag = HUN attack_bonus_against = 0.350000000123 }
    targeted_modifier = { tag = AUS attack_bonus_against = @precise }
} } }
"#,
    )
    .unwrap();

    let data = load(&dir);
    let rows = &data.ideas["source_idea"].targeted_modifiers;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.iter().map(|row| row.ordinal).collect::<Vec<_>>(), vec![0, 1]);
    assert_eq!(rows.iter().map(|row| row.source_id.as_str()).collect::<Vec<_>>(), vec!["source_idea", "source_idea"]);
    assert_eq!(rows[0].source_file, "common/ideas/00_fixture.txt");
    assert!(matches!(rows[0].block.get("attack_bonus_against"), Some(pdx::ScriptValue::OriginalScalar(v)) if v == "0.350000000123"));
    assert!(matches!(rows[1].block.get("attack_bonus_against"), Some(pdx::ScriptValue::OriginalScalar(v)) if v == "@precise"));
    assert_eq!(rows[1].constants.get("@precise").map(String::as_str), Some("0.9876543210123"));
    std::fs::remove_dir_all(&dir).unwrap();
}
