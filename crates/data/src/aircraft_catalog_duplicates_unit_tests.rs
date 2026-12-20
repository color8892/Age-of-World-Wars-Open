use super::*;
fn catalog(label: &str, extra: &str) -> AircraftCatalog {
    let root = super::super::tests::fixture_dir(
        label,
        &[
            (
                "common/units/equipment/plane_airframes.txt",
                r#"equipments={limit={has_dlc=Modern} base={is_archetype=yes type=fighter air_superiority=1 carrier_capable=yes alias=old_alias derived_variant_name=old_name module_slots={w={allowed_module_categories={gun}}} default_modules={w=empty}} base_0={archetype=base year=1933 air_range=500} base_1={archetype=base parent=base_0 year=1936 air_range=700} base_named={archetype=base air_range=900}}"#,
            ),
            ("common/units/equipment/x_plane_airframes.txt", extra),
            ("common/units/equipment/modules/00_plane_modules.txt", "equipment_modules={gun={category=gun add_stats={air_attack=2}}}"),
        ],
    );
    let cat = AircraftCatalog::load(&root).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    cat
}
#[test]
fn aircraft_duplicate_generated_family_preserves_parent_slots_and_declared_types_without_gui_alias_borrow() {
    let c = catalog(
        "duplicate-family",
        "duplicate_archetypes={role={archetype=base type=cas air_map_icon_frame=17 variant_name={role_1=fixed_legacy}}} equipments={limit={NOT={has_dlc=Modern}}}",
    );
    let r = c.resolve_airframe("role_1").unwrap();
    assert_eq!(r.chain, vec!["role_1", "role_0", "role"]);
    assert_eq!(r.types, vec!["cas"]);
    assert_eq!(r.year, Some(1936));
    assert_eq!(r.stats["air_range"], "700");
    assert_eq!(r.stats["carrier_capable"], "yes");
    assert!(matches!(r.module_slots, ResolvedSlots::Block(_)));
    assert!(!r.stats.contains_key("alias") && !r.stats.contains_key("derived_variant_name"));
    assert!(!c.airframes.contains_key("role_named") && !c.airframes.contains_key("fixed_legacy"));
    assert!(r.sources.iter().all(|s| s == "common/units/equipment/plane_airframes.txt"));
    assert_eq!(r.stat_sources["air_map_icon_frame"], "common/units/equipment/x_plane_airframes.txt");
    assert_eq!(c.duplicate_origins["role_1"].source_model, "base_1");
}
#[test]
fn aircraft_duplicate_for_each_literal_sets_apply_to_numbered_models_only_with_exact_override_provenance() {
    let c =
        catalog("duplicate-sets", "duplicate_archetypes={role={archetype=base type=heavy_fighter for_each={air_superiority={set=1.25}}}}");
    assert_eq!(c.resolve_airframe("role").unwrap().stats["air_superiority"], "1");
    let r = c.resolve_airframe("role_0").unwrap();
    assert_eq!(r.stats["air_superiority"], "1.25");
    assert_eq!(r.stat_sources["air_superiority"], "common/units/equipment/x_plane_airframes.txt");
    assert_eq!(c.resolve_airframe("base_0").unwrap().stats["air_superiority"], "1");
}
#[test]
fn aircraft_duplicate_explicit_no_slots_stops_inheritance_without_changing_source_family() {
    let c = catalog(
        "duplicate-no-slots",
        r#"duplicate_archetypes={fixed={archetype=base type=interceptor module_slots=none}} equipments={direct={archetype=base module_slots=none}}"#,
    );
    for id in ["fixed", "fixed_0", "fixed_1", "direct"] {
        let r = c.resolve_airframe(id).unwrap();
        assert!(matches!(r.module_slots,ResolvedSlots::Block(ref slots) if slots.is_empty()), "{id}: {:?}", r.module_slots);
        assert!(matches!(
            crate::aircraft_design_draft::AircraftDraft::new(&c, id),
            Err(crate::aircraft_design_draft::DraftError::NoSlots { .. })
        ));
    }
    assert!(matches!(c.resolve_airframe("base_1").unwrap().module_slots,ResolvedSlots::Block(ref slots) if !slots.is_empty()));
}
#[test]
fn aircraft_duplicate_explicit_models_override_generated_defaults_and_keep_their_own_parent_rules() {
    let c = catalog(
        "duplicate-explicit",
        "duplicate_archetypes={role={archetype=base type=cas for_each={air_superiority={set=0}}}} equipments={role_0={archetype=role year=1930 air_superiority=.3 air_range=123}}",
    );
    assert_eq!(c.resolve_airframe("role_0").unwrap().stats["air_superiority"], ".3");
    assert_eq!(c.resolve_airframe("role_0").unwrap().stats["air_range"], "123");
    assert!(!c.duplicate_origins.contains_key("role_0"));
}
#[test]
fn aircraft_duplicate_unsupported_operations_and_missing_or_cyclic_sources_remain_unexpanded() {
    let c = catalog(
        "duplicate-errors",
        "duplicate_archetypes={bad={archetype=base type=cas for_each={air_superiority={add=1}}} missing={archetype=no_source type=cas} cycle_a={archetype=cycle_b type=cas} cycle_b={archetype=cycle_a type=cas}}",
    );
    assert!(!c.airframes.contains_key("bad") && !c.airframes.contains_key("missing") && !c.airframes.contains_key("cycle_a"));
    assert_eq!(c.issues.iter().filter(|i| i.kind == "unexpanded_duplicate_archetype").count(), 4);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native duplicate archetype source tables")]
fn native_aircraft_duplicate_carrier_and_heavy_scout_frames_match_explicit_native_copy_and_sets() {
    let dir = crate::pdx::test_game_dir().expect("native data required");
    let c = AircraftCatalog::load(&dir).unwrap();
    for (kind, role) in [("cv_small_plane_cas_airframe_0", "cas"), ("cv_small_plane_naval_bomber_airframe_0", "naval_bomber")] {
        let r = c.resolve_airframe(kind).unwrap();
        assert_eq!(r.types, vec![role]);
        assert_eq!(r.stats["carrier_capable"], "yes");
        assert!(matches!(r.module_slots, ResolvedSlots::Block(_)));
        assert_eq!(r.stats["air_range"], c.resolve_airframe("cv_small_plane_airframe_0").unwrap().stats["air_range"]);
    }
    assert_eq!(c.resolve_airframe("medium_plane_fighter_airframe_1").unwrap().stats["air_superiority"], "1.25");
    assert_eq!(c.resolve_airframe("medium_plane_scout_plane_airframe_1").unwrap().stats["air_superiority"], "0");
    assert!(!c.issues.iter().any(|i| i.kind == "unexpanded_duplicate_archetype"), "{:?}", c.issues);
}
