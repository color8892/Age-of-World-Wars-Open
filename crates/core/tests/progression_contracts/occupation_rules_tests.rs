//! Runtime admission uses the full loaded law scripts, with stable legacy indices.
use std::sync::Arc;

use aoww_core::sim::World;
use aoww_core::sim::{Command, CountryId, NONE, WarMode};

const LAWS: &str = r#"
    baseline = { default_law = yes gui_order = 10 }
    legacy_unknown_available = { gui_order = 20 available = { unknown_occupation_gate = yes } }
    hidden = { visible = { always = no } }
    scoped = {
        gui_order = 2 visible = { ROOT = { tag = GER } }
        available = { ROOT = { tag = GER } FROM = { tag = POL } has_country_flag = allow_occupation }
    }
    no_from_visible = { visible = { FROM = { always = yes } } }
    unknown_visible = { visible = { unknown_occupation_gate = yes } }
    visible_unavailable = { visible = { always = yes } available = { always = no } }
    malformed_visible = { visible = broken }
    repeated_visible = { visible = { always = yes } visible = { always = yes } }
    malformed_available = { available = broken }
    repeated_available = { available = { always = yes } available = { always = yes } }
    malformed_not_visible = { visible = { NOT = yes } }
    malformed_or_visible = { visible = { OR = yes } }
    malformed_and_visible = { visible = { AND > { always = yes } } }
    malformed_if_visible = { visible = { if = yes } }
    malformed_limit_visible = { visible = { if = { limit = yes } } }
    malformed_not_available = { available = { NOT = yes } }
    malformed_or_available = { available = { OR = yes } }
    malformed_and_available = { available = { AND > { always = yes } } }
    malformed_if_available = { available = { if = yes } }
    malformed_limit_available = { available = { if = { limit = yes } } }
"#;

fn fixture() -> (World, u16, u16) {
    // Use the production loader rather than constructing only its interpreted fields.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    struct Directory(std::path::PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let dir = Directory(std::env::temp_dir().join(format!(
        "aoww-occupation-rules-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )));
    std::fs::create_dir(&dir.0).unwrap();
    std::fs::write(dir.0.join("laws.txt"), LAWS).unwrap();
    let catalog = aoww_core::occupation_laws::load(&dir.0);
    assert_eq!(catalog.laws.len(), 21);
    assert!(catalog.laws.iter().any(|law| !law.legacy_visible));
    let (mut w, data) = aoww_core::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let default = catalog.default;
    Arc::make_mut(&mut w.st).occupation_laws = Arc::new(catalog);
    w.occupation.default_occupation_law.fill(default);
    (w, ger, pol)
}

fn law(w: &World, id: &str) -> u16 {
    w.st.occupation_laws.laws.iter().position(|law| law.id == id).unwrap() as u16
}

#[test]
fn occupation_rules_country_context_has_occupier_root_and_only_available_from() {
    let (mut w, ger, pol) = fixture();
    let scoped = law(&w, "scoped");
    w.script_vars.flags[ger as usize].insert("allow_occupation".into());
    w.event_queue.script_from = ger; // Deliberately conflicts with the declared occupied country.
    w.event_queue.script_from_state = w.state_owner.iter().position(|&owner| owner == ger).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let caller = (w.event_queue.script_from, w.event_queue.script_from_state);
    assert_eq!(aoww_core::sim::occupation_rules::occupation_law_visible(&w, CountryId(ger), scoped), Some(true));
    assert_eq!(aoww_core::sim::occupation_rules::occupation_law_visible(&w, CountryId(pol), scoped), Some(false));
    assert_eq!(
        aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), Some(pol), scoped).map_err(|e| e.to_string()),
        Ok(())
    );
    assert_eq!(
        aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), None, scoped).map_err(|e| e.to_string()),
        Err("occupation law availability cannot be determined".to_string())
    );
    assert_eq!(
        aoww_core::sim::occupation_rules::occupation_law_visible(&w, CountryId(ger), law(&w, "no_from_visible")),
        None,
        "visibility cannot borrow the caller's country/state FROM"
    );
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), caller);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "read-only admission must not change the world");
    assert_eq!(
        aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), None, law(&w, "baseline")).map_err(|e| e.to_string()),
        Ok(()),
        "a law without an available block needs no target"
    );
}

#[test]
fn occupation_rules_unknown_malformed_duplicate_and_invalid_inputs_fail_closed() {
    let (w, ger, pol) = fixture();
    for id in ["unknown_visible", "malformed_visible", "repeated_visible", "no_from_visible"] {
        assert_eq!(aoww_core::sim::occupation_rules::occupation_law_visible(&w, CountryId(ger), law(&w, id)), None, "{id}");
        assert_eq!(
            aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), Some(pol), law(&w, id)).map_err(|e| e.to_string()),
            Err("occupation law visibility cannot be determined".to_string()),
            "{id}"
        );
    }
    for id in ["legacy_unknown_available", "malformed_available", "repeated_available"] {
        assert_eq!(aoww_core::sim::occupation_rules::occupation_law_visible(&w, CountryId(ger), law(&w, id)), Some(true), "{id}");
        assert_eq!(
            aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), Some(pol), law(&w, id)).map_err(|e| e.to_string()),
            Err("occupation law availability cannot be determined".to_string()),
            "{id}"
        );
    }
    let base = law(&w, "baseline");
    assert_eq!(aoww_core::sim::occupation_rules::occupation_law_visible(&w, CountryId(NONE), base), Some(false));
    assert_eq!(aoww_core::sim::occupation_rules::occupation_law_visible(&w, CountryId(ger), u16::MAX), Some(false));
    assert_eq!(
        aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(NONE), Some(pol), base).map_err(|e| e.to_string()),
        Err("invalid occupying country".to_string())
    );
    assert_eq!(
        aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), Some(pol), u16::MAX).map_err(|e| e.to_string()),
        Err("invalid occupation law".to_string())
    );
    assert_eq!(
        aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), Some(ger), base).map_err(|e| e.to_string()),
        Err("invalid occupied country".to_string())
    );
    assert_eq!(
        aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), Some(NONE), base).map_err(|e| e.to_string()),
        Err("invalid occupied country".to_string())
    );
}

#[test]
fn occupation_rules_command_rechecks_changed_admission_and_preserves_policy_on_rejection() {
    let (mut w, ger, pol) = fixture();
    let scoped = law(&w, "scoped");
    let base = law(&w, "baseline");
    let command =
        Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law: scoped });
    w.script_vars.flags[ger as usize].insert("allow_occupation".into());
    assert_eq!(
        aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), Some(pol), scoped).map_err(|e| e.to_string()),
        Ok(())
    );
    w.script_vars.flags[ger as usize].remove("allow_occupation");
    aoww_core::testkit::diplomacy::apply(&mut w, &command);
    assert!(w.occupation.occupation_policies.is_empty(), "stale UI admission cannot change the policy");
    w.script_vars.flags[ger as usize].insert("allow_occupation".into());
    aoww_core::testkit::diplomacy::apply(&mut w, &command);
    assert_eq!(aoww_core::sim::occupation::occupation_law_for(&w, ger, pol), scoped);
    let selected = w.occupation.occupation_policies.clone();
    for rejected in [law(&w, "hidden"), law(&w, "unknown_visible"), law(&w, "visible_unavailable")] {
        aoww_core::testkit::assert_statecraft_matches_preview(
            &w,
            &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law: rejected }),
        );
        aoww_core::testkit::diplomacy::apply(
            &mut w,
            &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law: rejected }),
        );
        assert_eq!(w.occupation.occupation_policies, selected);
    }
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: None, law: scoped }),
    );
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: None, law: scoped }),
    );
    assert_eq!(w.occupation.default_occupation_law[ger as usize], base, "default selection has no occupied FROM");
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: None, law: base }),
    );
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: None, law: base }),
    );
    assert_eq!(w.occupation.default_occupation_law[ger as usize], base);
}

#[test]
fn occupation_rules_malformed_nested_control_wrappers_do_not_admit_laws() {
    let (mut w, ger, pol) = fixture();
    let default = w.occupation.default_occupation_law.clone();
    for kind in ["not", "or", "and", "if", "limit"] {
        let visible = law(&w, &format!("malformed_{kind}_visible"));
        assert_eq!(aoww_core::sim::occupation_rules::occupation_law_visible(&w, CountryId(ger), visible), None, "{kind}");
        assert_eq!(
            aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), Some(pol), visible).map_err(|e| e.to_string()),
            Err("occupation law visibility cannot be determined".to_string()),
            "{kind}"
        );
        let available = law(&w, &format!("malformed_{kind}_available"));
        assert_eq!(aoww_core::sim::occupation_rules::occupation_law_visible(&w, CountryId(ger), available), Some(true), "{kind}");
        assert_eq!(
            aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), Some(pol), available).map_err(|e| e.to_string()),
            Err("occupation law availability cannot be determined".to_string()),
            "{kind}"
        );
        for rejected in [visible, available] {
            aoww_core::testkit::assert_statecraft_matches_preview(
                &w,
                &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw {
                    owner: CountryId(ger),
                    target: Some(pol),
                    law: rejected,
                }),
            );
            aoww_core::testkit::diplomacy::apply(
                &mut w,
                &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw {
                    owner: CountryId(ger),
                    target: Some(pol),
                    law: rejected,
                }),
            );
            aoww_core::testkit::assert_statecraft_matches_preview(
                &w,
                &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: None, law: rejected }),
            );
            aoww_core::testkit::diplomacy::apply(
                &mut w,
                &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: None, law: rejected }),
            );
        }
        assert!(w.occupation.occupation_policies.is_empty(), "{kind}");
        assert_eq!(w.occupation.default_occupation_law, default, "{kind}");
    }
}

#[test]
fn occupation_rules_public_save_preserves_new_selection_and_old_header_refusal_is_atomic() {
    let (mut w, ger, pol) = fixture();
    let scoped = law(&w, "scoped");
    w.script_vars.flags[ger as usize].insert("allow_occupation".into());
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law: scoped }),
    );
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::Country(aoww_core::sim::CountryCommand::SetOccupationLaw { owner: CountryId(ger), target: Some(pol), law: scoped }),
    );
    let path = aoww_core::testkit::TempSave::new("occupation-public");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _, _) = fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(aoww_core::sim::occupation::occupation_law_for(&loaded, ger, pol), scoped);
    assert_eq!(&aoww_core::save::read(&path).unwrap()[5..9], &aoww_core::save::version().to_le_bytes());
}
