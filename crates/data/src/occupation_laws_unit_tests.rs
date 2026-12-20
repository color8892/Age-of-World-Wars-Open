use super::*;

struct CatalogDir(std::path::PathBuf);
impl CatalogDir {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "aoww-occupation-inputs-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }
}
impl Drop for CatalogDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn complete_law_inputs_append_hidden_definitions_without_renumbering_legacy_prefix() {
    let dir = CatalogDir::new();
    // Creation order must not control the file/source tie order.
    dir.write(
        "b.txt",
        r#"
            old_tie_b = { gui_order=10 visible={has_government=fascism} }
            complex = { gui_order=-200 main_fallback_law=yes
                visible={OR={has_dlc="example" has_government=neutrality}}
                available={FROM={exists=yes}} fallback_law=old_default }
        "#,
    );
    dir.write(
        "a.txt",
        r#"
            old_tie_a = { gui_order=10
                visible={if={limit={has_dlc="example"} always=no}} }
            old_default = { gui_order=5 default_law=yes fallback_law=hidden
                available={FROM={has_war=yes}}
                state_modifier={local_factories=.2 custom_value=state_variable}
                suppressed_state_modifier={local_factories=-.1} }
            hidden = { gui_order=-99 visible={always=no} missing_garrison_law=yes
                state_modifier={local_factories=-.8} }
        "#,
    );
    dir.write("ignored.dat", "ignored={}");
    let laws = load(&dir.0);
    assert_eq!(laws.laws.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["old_default", "old_tie_a", "old_tie_b", "hidden", "complex"]);
    assert_eq!(laws.default, 0);
    let normal = &laws.laws[0];
    assert!(normal.default_law);
    assert_eq!(normal.fallback_law.as_deref(), Some("hidden"));
    assert_eq!(normal.local_factories, 0.2);
    assert_eq!(normal.state_modifier.as_ref().unwrap().get_str("custom_value"), Some("state_variable"));
    assert_eq!(normal.suppressed_state_modifier.as_ref().unwrap().get("local_factories").unwrap().as_f64(), Some(-0.1));
    assert!(normal.available.as_ref().unwrap().get("FROM").unwrap().as_block().is_some());
    assert!(laws.laws[1].visible_for("democratic"));
    assert!(laws.laws[2].visible_for("fascism"));
    assert!(!laws.laws[2].visible_for("democratic"));
    assert!(laws.laws[3].missing_garrison_law);
    assert!(!laws.laws[3].visible_for("fascism"));
    assert!(laws.laws[4].main_fallback_law);
    assert!(!laws.laws[4].visible_for("neutrality"));
    assert!(laws.laws[4].visible.as_ref().unwrap().get("OR").is_some());
    assert_eq!(laws.laws[4].script.get_str("fallback_law"), Some("old_default"));
}

#[test]
fn resistance_compliance_metadata_keeps_scoped_scripts_and_unresolved_values() {
    let dir = CatalogDir::new();
    dir.write(
        "b.txt",
        r#"
            local_bonus={type=state_compliance_modifier threshold=threshold_variable
                is_dynamic=yes state_modifier={local_factories=state_bonus}}
            unfamiliar={type=future_modifier threshold=inf margin=margin_variable
                country_modifier={custom_effect=.3}}
        "#,
    );
    dir.write(
        "a.txt",
        r#"
            core_bonus={type=core_compliance_modifier threshold=40 margin=2
                visible={has_dlc="example"} enabled={FROM={exists=yes}}
                on_enable={country_event={id=occupied.1 days=2}}
                on_disable={FROM={set_country_flag=gone}}
                state_modifier={local_factories=.1}}
            resistance={type=core_resistance_modifier threshold=90 margin=2}
            local_resistance={type=state_resistance_modifier threshold=25 margin=2}
        "#,
    );
    let modifiers = load_resistance_compliance(&dir.0);
    assert_eq!(modifiers.len(), 5);
    let core = &modifiers["core_bonus"];
    assert_eq!(core.kind, Some(ResistanceComplianceKind::CoreCompliance));
    assert_eq!((core.threshold, core.margin), (Some(40.0), Some(2.0)));
    assert_eq!(core.visible.as_ref().unwrap().get_str("has_dlc"), Some("example"));
    assert!(core.enabled.as_ref().unwrap().get("FROM").unwrap().as_block().is_some());
    assert!(core.on_enable.as_ref().unwrap().get("country_event").is_some());
    assert!(core.on_disable.as_ref().unwrap().get("FROM").is_some());
    assert_eq!(core.state_modifier.as_ref().unwrap().get("local_factories").unwrap().as_f64(), Some(0.1));
    let local = &modifiers["local_bonus"];
    assert!(local.is_dynamic);
    assert_eq!((local.threshold, local.margin), (None, Some(0.0)));
    assert_eq!(local.script.get_str("threshold"), Some("threshold_variable"));
    assert_eq!(local.state_modifier.as_ref().unwrap().get_str("local_factories"), Some("state_bonus"));
    assert_eq!(modifiers["resistance"].kind, Some(ResistanceComplianceKind::CoreResistance));
    assert_eq!(modifiers["local_resistance"].kind, Some(ResistanceComplianceKind::StateResistance));
    assert_eq!(modifiers["unfamiliar"].kind, Some(ResistanceComplianceKind::Other("future_modifier".into())));
    assert_eq!(modifiers["unfamiliar"].threshold, None);
    assert!(modifiers["unfamiliar"].script.get("country_modifier").is_some());
    assert_eq!(load_core_compliance(&dir.0).into_iter().collect::<Vec<_>>(), [("core_bonus".into(), 40.0)]);
}

#[test]
fn law_raw_definition_preserves_duplicate_scalar_and_non_eq_predicates() {
    let dir = CatalogDir::new();
    dir.write(
        "a.txt",
        r#"
            malformed={visible=no visible={always=yes} available>{always=yes}
                state_modifier={local_factories=unresolved}}
        "#,
    );
    let laws = load(&dir.0);
    let raw = &laws.laws[0].script;
    let visible = raw.items.iter().filter(|i| i.key.as_deref() == Some("visible")).collect::<Vec<_>>();
    assert_eq!(visible.len(), 2);
    assert_eq!(visible[0].value.as_str(), Some("no"));
    assert!(visible[1].value.as_block().is_some());
    assert_eq!(raw.items.iter().find(|i| i.key.as_deref() == Some("available")).unwrap().op, pdx::Op::Gt);
    assert_eq!(raw.get("state_modifier").unwrap().as_block().unwrap().get_str("local_factories"), Some("unresolved"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_no_garrison_law_is_available() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    let laws = super::load(&dir.join("common/occupation_laws"));
    let law = laws.laws.iter().find(|law| law.id == "no_garrison").expect("base law must be loaded");
    assert_eq!(law.required_garrison_factor, -1.0);
    assert!(law.no_compliance_gain);
    assert!(law.visible_for("fascism"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn native_occupation_inputs_preserve_order_and_twenty_two_laws() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    let laws = load(&dir.join("common/occupation_laws"));
    assert_eq!(laws.laws.len(), 22);
    assert_eq!(
        laws.laws[..11].iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
        [
            "no_garrison",
            "autonomous_occupation",
            "foreign_civilian_oversight",
            "local_police_force_garrison",
            "secret_police_oversight",
            "liberate_workers_occupation",
            "military_governor_occupation",
            "martial_law_occupation",
            "forced_labor_occupation",
            "harsh_quotas_occupation",
            "brutally_oppressive_occupation",
        ]
    );
    assert_eq!(laws.default, 6);
    let hidden = laws.laws.iter().position(|l| l.id == "missing_garrison_scaled_effect").unwrap();
    assert!(hidden >= 11);
    assert!(laws.laws[hidden].missing_garrison_law);
    assert!(!laws.laws[hidden].visible_for("fascism"));
    assert_eq!(laws.laws[hidden].visible.as_ref().unwrap().get_str("always"), Some("no"));
    assert!(laws.laws[0].suppressed_state_modifier.is_some());
    let colonial = laws.laws.iter().find(|l| l.id == "colonial_police").unwrap();
    assert_eq!(colonial.fallback_law.as_deref(), Some("colonial_police_improved"));
    assert!(colonial.visible.is_some());
    let modifiers_dir = dir.join("common/resistance_compliance_modifiers");
    let modifiers = load_resistance_compliance(&modifiers_dir);
    let compliance = &modifiers["compliance_40"];
    assert_eq!(compliance.kind, Some(ResistanceComplianceKind::CoreCompliance));
    assert_eq!((compliance.threshold, compliance.margin), (Some(40.0), Some(2.0)));
    assert_eq!(compliance.state_modifier.as_ref().unwrap().get("local_factories").unwrap().as_f64(), Some(0.1));
    assert_eq!(modifiers["resistance_90"].state_modifier.as_ref().unwrap().get("local_factories").unwrap().as_f64(), Some(-0.03));
    let collaboration = &modifiers["compliance_80"];
    assert!(collaboration.visible.is_some());
    assert!(collaboration.enabled.is_some());
    assert!(collaboration.on_enable.as_ref().unwrap().get("country_event").is_some());
    assert_eq!(load_core_compliance(&modifiers_dir)["compliance_40"], 40.0);
}
