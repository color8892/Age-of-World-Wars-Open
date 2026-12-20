//! Definition metadata only: no active membership, scope, hysteresis or callback
//! scheduling is asserted by this loader regression suite.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "aoww-occupation-threshold-definition-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, source: &str) {
        std::fs::write(self.0.join(name), source).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn occupation_threshold_definition_missing_scalars_use_native_constructor_zero() {
    let f = Fixture::new();
    f.write(
        "a.txt",
        "empty={type=core_compliance_modifier} explicit={type=state_resistance_modifier threshold=0 margin=0 visible={} enabled={}}",
    );
    let catalog = load_resistance_compliance(&f.0);
    for id in ["empty", "explicit"] {
        assert_eq!((catalog[id].threshold_raw, catalog[id].margin_raw), (Some(0), Some(0)));
        assert_eq!((catalog[id].threshold, catalog[id].margin), (Some(0.0), Some(0.0)));
    }
    assert!(catalog["empty"].visible.is_none());
    assert!(catalog["explicit"].visible.as_ref().unwrap().items.is_empty());
    assert!(catalog["explicit"].enabled.as_ref().unwrap().items.is_empty());
    assert_eq!(load_core_compliance(&f.0).get("empty"), Some(&0.0));
}

#[test]
fn occupation_threshold_definition_retains_signed_five_digit_tokens_without_float_roundtrip() {
    let f = Fixture::new();
    f.write("a.txt","precise={type=core_compliance_modifier threshold=4.9999999999999999 margin=-0.1234599} endpoints={threshold=92233720368547.75807 margin=-92233720368547.75808} signed={threshold=-0.000019 margin=+2.000019}");
    let catalog = load_resistance_compliance(&f.0);
    assert_eq!(catalog["precise"].threshold_raw, Some(499_999));
    assert_eq!(catalog["precise"].margin_raw, Some(-12_345));
    assert_eq!(catalog["precise"].threshold, Some(4.99999));
    assert_eq!(catalog["precise"].script.get_str("threshold"), Some("4.9999999999999999"));
    assert_eq!(catalog["endpoints"].threshold_raw, Some(i64::MAX));
    assert_eq!(catalog["endpoints"].margin_raw, Some(i64::MIN));
    assert_eq!((catalog["signed"].threshold_raw, catalog["signed"].margin_raw), (Some(-1), Some(200_001)));
}

#[test]
fn occupation_threshold_definition_valid_duplicate_fields_follow_source_order_and_last_definition() {
    let f = Fixture::new();
    f.write("z.txt", "replace={type=core_compliance_modifier threshold=3}");
    f.write("a.txt","replace={type=core_compliance_modifier threshold=99 margin=7} fields={type=core_compliance_modifier threshold=40 margin=2 threshold=38.000009 margin=1.123456}");
    let catalog = load_resistance_compliance(&f.0);
    let fields = &catalog["fields"];
    assert_eq!((fields.threshold_raw, fields.margin_raw), (Some(3_800_000), Some(112_345)));
    assert_eq!(fields.script.get_str("threshold"), Some("40"), "Script preserves first-key lookup; raw loader must traverse all fields");
    assert_eq!((catalog["replace"].threshold_raw, catalog["replace"].margin_raw), (Some(300_000), Some(0)));
    let legacy = load_core_compliance(&f.0);
    assert_eq!(legacy["fields"], 38.0);
    assert_eq!(legacy["replace"], 3.0);
}

#[test]
fn occupation_threshold_definition_unknown_or_outside_ordinary_domain_preserves_source() {
    let f = Fixture::new();
    f.write("a.txt","variable={type=core_compliance_modifier threshold=threshold_variable margin=@missing} overflow={threshold=92233720368547.75808 margin=-92233720368547.75809} exponent={threshold=1e1} malformed={threshold={value=4}} comparison={threshold>4} recovery={threshold=bad threshold=4}");
    let catalog = load_resistance_compliance(&f.0);
    for id in ["variable", "overflow", "exponent", "malformed", "comparison", "recovery"] {
        assert_eq!(catalog[id].threshold_raw, None, "{id}");
        assert_eq!(catalog[id].threshold, None, "{id}");
        assert!(catalog[id].script.get("threshold").is_some(), "{id} retains source");
    }
    assert_eq!(catalog["variable"].margin_raw, None);
    assert_eq!(catalog["overflow"].margin_raw, None);
    assert_eq!(catalog["variable"].script.get_str("margin"), Some("@missing"));
    assert!(!load_core_compliance(&f.0).contains_key("variable"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn original_occupation_threshold_definition_compliance40_retains_exact_threshold_and_margin() {
    let Some(dir) = crate::pdx::test_game_dir() else {
        return;
    };
    let path = dir.join("common/resistance_compliance_modifiers");
    let catalog = load_resistance_compliance(&path);
    let compliance = &catalog["compliance_40"];
    assert_eq!(compliance.kind, Some(ResistanceComplianceKind::CoreCompliance));
    assert_eq!((compliance.threshold_raw, compliance.margin_raw), (Some(4_000_000), Some(200_000)));
    assert_eq!((compliance.threshold, compliance.margin), (Some(40.0), Some(2.0)));
    assert_eq!(load_core_compliance(&path)["compliance_40"], 40.0);
}

#[test]
fn occupation_threshold_catalog_orders_by_raw_not_id_and_excludes_dynamic_templates() {
    let f = Fixture::new();
    f.write("a.txt", "z_early={type=core_compliance_modifier threshold=-0.00001} a_late={type=core_compliance_modifier threshold=40} attached_only={type=core_compliance_modifier threshold=0 is_dynamic=yes} other_kind={type=state_resistance_modifier threshold=2}");
    let laws = OccupationLaws { resistance_compliance: load_resistance_compliance(&f.0), ..Default::default() };
    let candidates = laws.threshold_candidates(&ResistanceComplianceKind::CoreCompliance).unwrap();
    assert_eq!(candidates.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["z_early", "a_late"]);
    assert_eq!(candidates.iter().map(|d| d.threshold_raw.unwrap()).collect::<Vec<_>>(), [-1, 4_000_000]);
    assert!(laws.threshold_candidates(&ResistanceComplianceKind::StateCompliance).unwrap().is_empty());
}

#[test]
fn occupation_threshold_catalog_unknown_or_equal_order_is_not_replaced_by_id_order() {
    let f = Fixture::new();
    f.write("a.txt", "first={type=core_compliance_modifier threshold=40} second={type=core_compliance_modifier threshold=40} variable={type=state_resistance_modifier threshold=unknown}");
    let laws = OccupationLaws { resistance_compliance: load_resistance_compliance(&f.0), ..Default::default() };
    assert!(laws.threshold_candidates(&ResistanceComplianceKind::CoreCompliance).unwrap_err().contains("equal-threshold"));
    assert!(laws.threshold_candidates(&ResistanceComplianceKind::StateResistance).unwrap_err().contains("unresolved occupation threshold"));
    assert!(laws.threshold_candidates(&ResistanceComplianceKind::Other("unsupported".into())).is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native threshold catalogs")]
fn original_occupation_threshold_catalog_preserves_all_four_native_sorted_categories() {
    let Some(dir) = crate::pdx::test_game_dir() else {
        return;
    };
    let laws = OccupationLaws {
        resistance_compliance: load_resistance_compliance(&dir.join("common/resistance_compliance_modifiers")),
        ..Default::default()
    };
    for (kind, expected) in [
        (ResistanceComplianceKind::CoreResistance, 1),
        (ResistanceComplianceKind::StateResistance, 3),
        (ResistanceComplianceKind::CoreCompliance, 5),
        (ResistanceComplianceKind::StateCompliance, 0),
    ] {
        let candidates = laws.threshold_candidates(&kind).unwrap();
        assert_eq!(candidates.len(), expected);
        assert!(candidates.windows(2).all(|pair| pair[0].threshold_raw < pair[1].threshold_raw));
    }
}
