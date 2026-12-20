//! Synthetic source-domain regression, not native new-game history acceptance.
use aoww_core::script::contract::apply_collaboration;
use aoww_core::script::contract::trigger_in_country;
use aoww_core::sim::WarMode;
use aoww_core::testkit::steps::country_collaboration_raw;
use aoww_core::{pdx::ScriptValue, script::contract::CollaborationScope as Scope, sim::World};

use aoww_core::testkit::script;

fn world() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    std::sync::Arc::make_mut(&mut w.st).installed_dlcs.insert("La Resistance".into());
    w
}

fn apply(w: &mut World, text: &str, root: u16, scope: Scope) {
    let parsed = script(text);
    let item = &parsed.items[0];
    let key = item.key.as_deref().unwrap();
    apply_collaboration(w, key, &item.value, root, scope);
}

#[test]
fn collaboration_checked_effect_uses_signed_script_numbers_and_directed_shared_ledger() {
    let mut w = world();
    assert!(w.people.agency.iter().all(Option::is_none));
    for (text, expected) in [
        ("set_collaboration = { target = POL value = 0.000019 }", 1), // five decimal places
        ("add_collaboration = { target = POL value = -0.000019 }", 0),
        ("set_collaboration = { target = POL value = 0.3 }", 30_000),
        ("add_collaboration = { target = POL value = 0.45 }", 75_000),
        ("add_collaboration = { target = POL value = 0.45 }", 100_000),
        ("set_collaboration = { target = POL value = -0.1 }", 0),
        // 0.12345, not the old scoped reading of 1.23456 that clamped to 100 %.
        ("set_collaboration = { target = POL value = 0.123456 }", 12_345),
    ] {
        apply(&mut w, text, 0, Scope::Country(0));
        assert_eq!(country_collaboration_raw(&w, 0, 1).unwrap(), expected, "{text}");
        assert_eq!(country_collaboration_raw(&w, 1, 0).unwrap(), 0);
    }
    assert!(w.people.agency.iter().all(Option::is_none));
}

#[test]
fn collaboration_checked_effect_uses_current_actor_raw_variable_and_actual_target_scope() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { share = 0.000019 }"), 1);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { share = 0.3 }"), 0);
    // ROOT is GER, current actor POL; neither actor nor operand is borrowed from ROOT.
    apply(&mut w, "set_collaboration = { target = ROOT value = share }", 0, Scope::Country(1));
    assert_eq!(country_collaboration_raw(&w, 1, 0).unwrap(), 1, "0.000019 is read to five decimal places");
    assert_eq!(country_collaboration_raw(&w, 0, 1).unwrap(), 0);
    w.script_vars.country_vars[1].insert("share".into(), 0.5); // unproven float overwrites raw provenance
    aoww_core::assert_world_unchanged!(w, {
        apply(&mut w, "add_collaboration = { target = ROOT value = share }", 0, Scope::Country(1));
    });
}

#[test]
fn collaboration_checked_effect_exact_pack_gate_has_no_mutation() {
    for enabled in [false, true] {
        let mut w = world();
        let dlcs = &mut std::sync::Arc::make_mut(&mut w.st).installed_dlcs;
        dlcs.remove("La Resistance");
        if enabled {
            dlcs.insert("La Resistance Preorder Bonus".into());
        }
        aoww_core::assert_world_unchanged!(w, {
            apply(&mut w, "add_collaboration = { target = POL value = 0.3 }", 0, Scope::Country(0));
        });
        assert!(w.people.agency.iter().all(Option::is_none));
    }
}

#[test]
fn collaboration_checked_effect_rejects_unknown_malformed_and_nonoriginal_values_atomically() {
    let mut w = world();
    apply(&mut w, "set_collaboration = { target = POL value = 0.3 }", 0, Scope::Country(0));
    let before = aoww_core::testkit::world_bytes(&w);
    for fields in [
        "target = POL",
        "value = 0.1",
        "target = POL target = GER value = 0.1",
        "target = POL value = 0.1 value = 0.2",
        "target = POL value > 0.1",
        "target = POL value = 0.1 extra = yes",
        "target = missing value = 0.1",
        "target = POL value = missing",
        "target = POL value = temp:share",
        "target = POL value = GER.share",
        "target = POL value = { value = 0.1 }",
        "target = POL value = 1e-1",
        "target = POL value = \"0.1\"",
        "target = POL value = 9223372036854775807",
    ] {
        apply(&mut w, &format!("add_collaboration = {{ {fields} }}"), 0, Scope::Country(0));
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "{fields}");
    }
    apply(&mut w, "add_collaboration = { target = POL value = 0.1 }", 0, Scope::State(0));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    let mut parsed = script("target = POL value = 0.1");
    parsed.items[1].value = ScriptValue::Scalar("0.1".into());
    apply_collaboration(&mut w, "add_collaboration", &ScriptValue::Block(parsed), 0, Scope::Country(0));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}

#[test]
fn collaboration_checked_effect_requires_actor_and_target_owned_states() {
    for landless in [0, 1] {
        let mut w = world();
        for owner in &mut w.state_owner {
            if *owner == landless {
                *owner = aoww_types::CountryId(1 - landless);
            }
        }
        let before = aoww_core::testkit::world_bytes(&w);
        apply(&mut w, "set_collaboration = { target = POL value = 0.3 }", 0, Scope::Country(0));
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "landless={landless}");
    }
}

#[test]
fn collaboration_checked_effect_add_overflow_does_not_saturate_or_partially_publish() {
    let mut w = world();
    apply(&mut w, "set_collaboration = { target = POL value = 1 }", 0, Scope::Country(0));
    let before = aoww_core::testkit::world_bytes(&w);
    // The source constant itself fits i64; adding the existing 100000 does not.
    apply(&mut w, "add_collaboration = { target = POL value = 92233720368547 }", 0, Scope::Country(0));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(country_collaboration_raw(&w, 0, 1).unwrap(), 100_000);
}

#[test]
fn collaboration_checked_trigger_strict_boundaries_and_unclamped_signed_rhs() {
    let mut w = world();
    apply(&mut w, "set_collaboration = { target = POL value = 0.3 }", 0, Scope::Country(0));
    let before = aoww_core::testkit::world_bytes(&w);
    for (comparison, expected) in [
        ("> 0.3", false),
        ("< 0.3", false),
        ("> 0.29999", true),
        ("< 0.30001", true),
        ("> -0.1", true),
        ("< -0.1", false),
        ("< 1.5", true),
        ("> 1.5", false),
    ] {
        assert_eq!(
            aoww_core::script::conditions::trigger(&w, &script(&format!("has_collaboration = {{ target = POL value {comparison} }}")), 0),
            Some(expected),
            "{comparison}"
        );
    }
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_collaboration = { target = GER value > 0 }"), 1),
        Some(false),
        "reverse direction remains zero"
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert!(w.people.agency.iter().all(Option::is_none));
}

#[test]
fn collaboration_checked_trigger_compares_script_numbers_and_current_actor_variables() {
    let mut w = world();
    apply(&mut w, "set_collaboration = { target = ROOT value = 0.00002 }", 0, Scope::Country(1));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { share = 0.00002 }"), 1);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { share = 0.3 }"), 0);
    let before = aoww_core::testkit::world_bytes(&w);
    for (comparison, expected) in [
        ("< 0.00002", false),
        ("> 0.00001", true),
        ("> 0.000019", true),
        ("< 0.000029", false),
        ("< 0.123456", true),
        ("< share", false),
        ("> share", false),
    ] {
        assert_eq!(
            trigger_in_country(
                &w,
                &script(&format!("has_collaboration = {{ target = ROOT value {comparison} }}")),
                0,
                aoww_core::sim::CountryId(1)
            ),
            Some(expected),
            "{comparison}"
        );
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    w.script_vars.country_vars[1].insert("share".into(), 0.5);
    aoww_core::assert_world_unchanged!(w, {
        assert_eq!(
            trigger_in_country(&w, &script("has_collaboration = { target = ROOT value < share }"), 0, aoww_core::sim::CountryId(1)),
            None
        );
    });
}

#[test]
fn collaboration_checked_trigger_reads_without_pack_owned_states_or_agency() {
    for landless in [0, 1] {
        let mut w = world();
        apply(&mut w, "set_collaboration = { target = POL value = 0.00002 }", 0, Scope::Country(0));
        let dlcs = &mut std::sync::Arc::make_mut(&mut w.st).installed_dlcs;
        dlcs.clear();
        dlcs.insert("La Resistance Preorder Bonus".into());
        for owner in &mut w.state_owner {
            if *owner == landless {
                *owner = aoww_types::CountryId(1 - landless);
            }
        }
        let before = aoww_core::testkit::world_bytes(&w);
        assert_eq!(
            aoww_core::script::conditions::trigger(&w, &script("has_collaboration = { target = POL value > 0.00001 }"), 0),
            Some(true)
        );
        assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_collaboration = { target = POL value < 1.0 }"), 0), Some(true));
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
        assert!(w.people.agency.iter().all(Option::is_none));
    }
}

#[test]
fn collaboration_checked_trigger_unsupported_shapes_keep_unknown_and_complete_bytes() {
    let w = world();
    let before = aoww_core::testkit::world_bytes(&w);
    for fields in [
        "target = POL value = 0",
        "target = POL value == 0",
        "target = POL value != 0",
        "target = POL value >= 0",
        "target = POL value <= 0",
        "target > POL value > 0",
        "target = POL",
        "value > 0",
        "target = POL target = GER value > 0",
        "target = POL value > 0 value < 1",
        "target = POL value > 0 extra = yes",
        "target = missing value > 0",
        "target = POL value > missing",
        "target = POL value > GER.share",
        "target = POL value > temp:share",
        "target = POL value > { value = 1 }",
        "target = POL value > \"0.1\"",
        "target = POL value > 1e-1",
    ] {
        assert_eq!(
            aoww_core::script::conditions::trigger(&w, &script(&format!("has_collaboration = {{ {fields} }}")), 0),
            None,
            "{fields}"
        );
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    }
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("1 = { has_collaboration = { target = POL value < 1 } }"), 0), None);
    for outer in [">", "<"] {
        assert_eq!(
            aoww_core::script::conditions::trigger(&w, &script(&format!("has_collaboration {outer} {{ target = POL value < 1 }}")), 0),
            None
        );
    }
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_collaboration = 0.1"), 0), None);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}
