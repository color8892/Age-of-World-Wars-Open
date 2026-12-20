use super::load;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_aliases_include_cosmetic_tag_conditions() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    let aliases = load(&dir.join("common/country_tag_aliases"));
    let spa = &aliases["SPA"];
    assert_eq!(spa.original_tag.as_deref(), Some("SPR"));
    assert_eq!(spa.triggers.items.len(), 1, "the OR block");
    assert_eq!(aliases["SB1"].variable.as_deref(), Some("SWI.SWI_country_to_appease_1"));
    assert!(aliases["SOU"].scored && aliases["FGR"].scored);
    for cosmetic in ["SOS", "SOT", "SOB", "SOP"] {
        assert_eq!(aliases[cosmetic].original_tag.as_deref(), Some("SOV"));
    }
}
