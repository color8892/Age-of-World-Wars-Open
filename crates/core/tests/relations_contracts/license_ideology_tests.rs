use super::{GER, POL, license_acceptance_world};
use aoww_core::modifiers::FixedModifiers;
use aoww_core::sim::CountryId;
use aoww_core::sim::{WarMode, World};
use aoww_core::testkit::steps::ai_license_acceptance;
use aoww_core::testkit::steps::set_power_balance;
use aoww_core::testkit::steps::set_power_balance_modifier;
use aoww_core::testkit::steps::tick_license_replies;
use std::sync::Arc;

use aoww_core::testkit::script;
fn idea(w: &mut World, id: &str, text: &str) {
    let block = aoww_core::pdx::parse(text).0;
    let modifiers = block.items.iter().filter_map(|item| Some((item.key?.to_owned(), item.value.as_f64()? as f32))).collect();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        id.into(),
        aoww_core::ideas_data::IdeaDef {
            modifiers,
            ideology_acceptance: FixedModifiers::native_from_block(&block, &HashMap::new()),
            ..Default::default()
        },
    );
}

#[test]
fn license_ideology_selects_buyer_group_and_seller_sources_without_float_reconstruction() {
    let mut w = license_acceptance_world();
    idea(
        &mut w,
        "reasons",
        "democratic_acceptance = 75 fascism_acceptance = -40 communism_acceptance = 4.9999999 neutrality_acceptance = 5",
    );
    w.politics.ideas[GER as usize].push("reasons".into());
    for (group, points) in [
        (aoww_core::country_ai::Ideology::Democratic, 15),
        (aoww_core::country_ai::Ideology::Fascism, -8),
        (aoww_core::country_ai::Ideology::Communism, 0),
        (aoww_core::country_ai::Ideology::Neutrality, 1),
    ] {
        w.politics.ideology[POL as usize] = group;
        assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), Some(points));
        assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), None), points as f64);
        assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(POL), CountryId(GER)), Some(0));
    }
    w.politics.ideology[GER as usize] = aoww_core::country_ai::Ideology::Communism;
    assert_eq!(
        aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)),
        Some(1),
        "seller government does not select the key"
    );
    aoww_core::assert_world_unchanged!(w, {
        assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), Some(1));
    });
}

#[test]
fn license_ideology_quantizes_after_source_sum_and_tracks_removal() {
    let mut w = license_acceptance_world();
    idea(&mut w, "first", "neutrality_acceptance = 2.999999");
    idea(&mut w, "second", "neutrality_acceptance = 2.000019");
    idea(&mut w, "cancel", "neutrality_acceptance = -5");
    w.politics.ideas[0] = vec!["first".into(), "second".into()];
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), Some(1));
    w.politics.ideas[0].push("cancel".into());
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), Some(0));
    w.politics.ideas[0] = vec!["cancel".into()];
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), Some(-1));
    w.politics.ideas[0].clear();
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), Some(0));
}

#[test]
fn license_ideology_unrepresented_sources_and_custom_group_identity_stay_unknown() {
    let mut w = license_acceptance_world();
    idea(&mut w, "old_float", "neutrality_acceptance = 75");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.get_mut("old_float").unwrap().ideology_acceptance =
        FixedModifiers::default();
    w.politics.ideas[0].push("old_float".into());
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), None);
    assert!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), None).is_nan());
    w.politics.ideas[0].clear();
    idea(&mut w, "large", "neutrality_acceptance = 1000000000");
    w.politics.ideas[0].push("large".into());
    assert_eq!(
        aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)),
        None,
        "a contribution that overflows when weighted by the script-number scale is unknown"
    );
    w.politics.ideas[0].clear();
    for id in ["a", "b", "c"] {
        idea(&mut w, id, "neutrality_acceptance = 900000000");
        w.politics.ideas[0].push(id.into());
    }
    assert_eq!(
        aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)),
        None,
        "the whole-unit aggregate must fit i32 before division by the ideology divisor"
    );
    w.politics.ideas[0].clear();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).ideology_groups).insert("custom_subtype".into(), "custom_group".into());
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), None);
}

#[test]
fn license_ideology_dynamic_conditions_and_active_decision_expiry_keep_unknown_separate() {
    let mut w = license_acceptance_world();
    let insert = |w: &mut World, text: &str| {
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert("live".into(), script(text));
    };
    w.countries.country_dynamic_mods[0].insert("live".into());
    insert(&mut w, "enable = { always = no } neutrality_acceptance = missing_variable");
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), Some(0));
    insert(&mut w, "enable = { always = yes } neutrality_acceptance = -40");
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), Some(-8));
    insert(&mut w, "enable = { unknown_condition = yes } neutrality_acceptance = 75");
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), None);
    insert(&mut w, "enable = { always = yes } neutrality_acceptance = missing_variable");
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), None);
    w.countries.country_dynamic_mods[0].clear();
    let index = w.st.decision_data.decisions.len() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data).decisions.push(aoww_core::decisions::Decision {
        id: "acceptance_decision".into(),
        modifier: Some(script("neutrality_acceptance = 75")),
        ideology_acceptance: Some(FixedModifiers::acceptance_from_script(&script("neutrality_acceptance = 75"))),
        ..Default::default()
    });
    w.statecraft.decisions.decisions_active[0].push((index, w.day + 1));
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, GER);
    assert!(!w.event_queue.script_reward_failures.iter().any(|(_, key)| key == "neutrality_acceptance"));
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), Some(15));
    w.day += 1;
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), Some(0));
}

#[test]
fn license_ideology_pending_reply_restores_source_membership_and_does_not_repeat() {
    let mut w = license_acceptance_world();
    idea(&mut w, "acceptance", "neutrality_acceptance = 75");
    w.politics.ideas[0].push("acceptance".into());
    aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(POL), aoww_types::CountryId(GER))
        .unwrap();
    let path = aoww_core::testkit::TempSave::new("license-ideology");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.politics.ideas[0].clear();
    loaded.commerce.equipment_market.production_licensing.requests.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    for current in [&mut w, &mut loaded] {
        assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(current, CountryId(GER), CountryId(POL)), Some(15));
        current.day += 1;
        tick_license_replies(current);
        assert!(aoww_core::sim::licenses::license_versions::has_license_access(
            current,
            aoww_types::CountryId(POL),
            aoww_types::CountryId(GER)
        ));
        let bytes = aoww_core::testkit::world_bytes(current);
        tick_license_replies(current);
        assert_eq!(aoww_core::testkit::world_bytes(current), bytes);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn license_ideology_native_trait_tokens_are_retained_by_real_loaders() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    assert_eq!(w.st.leader_acceptance["collaborator_king"].get("fascism_acceptance"), Some(Some(7_500_000)));
    assert_eq!(w.st.leader_acceptance["SIK_communist_in_name_only"].get("communism_acceptance"), Some(Some(-4_000_000)));
}

#[test]
fn license_ideology_counts_active_balance_direct_side_range_and_static_sources() {
    let mut w = license_acceptance_world();
    w.politics.ideology[POL as usize] = aoww_core::country_ai::Ideology::Neutrality;
    Arc::make_mut(&mut w.st).bop = Arc::new(aoww_core::bop::from_texts(
        &["@own = 10 b = { modifier = { neutrality_acceptance = @own }
            range = { id = mid min = -0.1 max = 0.1 modifier = { neutrality_acceptance = 5 } }
            side = { id = l modifier = { neutrality_acceptance = 20 } range = { id = l1 min = -1 max = -0.1 } } }"
            .into()],
        &["extra = { neutrality_acceptance = 15 }".into()],
    ));
    assert!(set_power_balance(&mut w, GER, "b", None, None, Some(0.0)));
    assert_eq!(
        aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)),
        Some(3),
        "balance 10 + central range 5"
    );
    assert!(set_power_balance(&mut w, GER, "b", None, None, Some(-0.5)));
    assert_eq!(
        aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)),
        Some(6),
        "balance 10 + side 20"
    );
    assert!(set_power_balance_modifier(&mut w, GER, "b", "extra", true));
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), Some(9));
    assert_eq!(ai_license_acceptance(&w, CountryId(GER), CountryId(POL), None), 9.0);
    // A numeric value without its raw token stays unknown instead of becoming zero.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).bop).defs[0].direct_modifiers[0].native = FixedModifiers::default();
    assert_eq!(aoww_core::testkit::licenses::license_ideological_acceptance_points(&w, CountryId(GER), CountryId(POL)), None);
}

use std::collections::HashMap;
