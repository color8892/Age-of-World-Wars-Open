use super::*;

#[test]
fn credits_include_attributed_assets_and_omit_cc0() {
    let entries = credit_entries();
    assert_eq!(entries[0].author, "color8892", "the designer is credited first");
    assert_eq!(entries[1].author, "Claude (Anthropic)");
    assert!(entries.iter().any(|e| e.title.contains("Noto Sans TC")));
    assert!(entries.iter().any(|e| e.title.contains("Material Symbols")));
    assert!(!entries.iter().any(|e| e.license == "CC0-1.0"));
}

#[test]
fn credits_list_every_generated_rust_crate_with_its_licence() {
    let entries = credit_entries();
    let crates: Vec<_> = entries.iter().filter(|e| e.kind == "rust-crate").collect();
    let listed = RUST_CRATES_TSV.lines().filter(|l| !l.starts_with('#') && !l.starts_with("name\t") && !l.trim().is_empty()).count();
    assert_eq!(crates.len(), listed);
    assert!(crates.iter().any(|e| e.title.starts_with("wgpu ") && !e.license.is_empty()));
    assert!(crates.iter().all(|e| !e.license.is_empty() && e.license != "UNKNOWN"), "every shipped crate has a licence");
}

#[test]
fn credits_pagination_clamps_to_valid_pages() {
    let mut state = CreditsUi::default();
    assert!(!click(&mut state, "unknown"));
    assert!(click(&mut state, "credits_next"));
    assert!(click(&mut state, "credits_prev"));
    assert_eq!(state.page, 0);
}
