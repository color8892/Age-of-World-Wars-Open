//! Source-driven mastery reserve, live gain and v138 continuation tests.
use aoww_core::doctrines::DoctrineNode;
use aoww_core::doctrines::DoctrineReward;
use aoww_core::doctrines::DoctrineTrack;
use aoww_core::doctrines::MasteryRule;
use aoww_core::save::Bin;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::Fleet;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::branch_doctrine_mastery::BranchMasteryContribution;
use aoww_core::sim::branch_doctrine_mastery::branch_doctrine_mastery_valid;
use aoww_core::sim::branch_doctrine_mastery::naval_mission_mastery_factor;
use aoww_core::testkit::scenarios::add_faction_initiative;
use aoww_core::testkit::scenarios::add_timed_doctrine_mastery;
use aoww_core::testkit::scenarios::award_theater_mastery_transfer;
use aoww_core::testkit::scenarios::doctrine_mastery_bank;
use aoww_core::testkit::scenarios::doctrine_mastery_gain_factor;
#[cfg(test)]
use aoww_core::testkit::scenarios::faction_theater_unit_mastery_bonus;
use aoww_core::testkit::scenarios::gain_land_unit_mastery;
use aoww_core::testkit::scenarios::grant_script_doctrine_mastery;
use aoww_core::testkit::scenarios::prepare_active_air_unit_mastery;
use aoww_core::testkit::scenarios::prepare_active_naval_mission_mastery;
use aoww_core::testkit::scenarios::raw_unit_mastery_milli;
use aoww_core::testkit::scenarios::settle_branch_unit_mastery;
use aoww_core::testkit::scenarios::tick_daily_doctrine_mastery;
use aoww_core::testkit::scenarios::use_doctrine_mastery_bank;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::set_sub_doctrine;
use aoww_save::Saveable;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use aoww_core::testkit::script;
fn world() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &["GER", "FRA", "ENG", "USA"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let st = Arc::make_mut(&mut w.st);
    let defines = Arc::make_mut(&mut st.defines);
    defines.mastery_target_manpower = 1000.0;
    defines.mastery_max_monthly = 31.0;
    Arc::make_mut(&mut st.unit_data).sub_units.insert(
        "infantry".into(),
        aoww_core::units_data::SubUnit {
            name: "infantry".into(),
            categories: vec!["category_all_infantry".into()],
            manpower: 1000,
            ..Default::default()
        },
    );
    let data = Arc::make_mut(&mut st.doctrine_data);
    data.nodes.insert(
        "grand".into(),
        DoctrineNode { id: "grand".into(), folder: "land".into(), tracks: vec!["infantry".into()], ..Default::default() },
    );
    data.tracks.insert(
        "infantry".into(),
        DoctrineTrack {
            id: "infantry".into(),
            mastery: Some(MasteryRule { categories: vec!["category_all_infantry".into()], ..Default::default() }),
            ..Default::default()
        },
    );
    for sub in ["alpha", "beta"] {
        data.nodes.insert(
            sub.into(),
            DoctrineNode {
                id: sub.into(),
                track: "infantry".into(),
                xp_type: "army".into(),
                rewards: vec![DoctrineReward {
                    mastery: 100_000,
                    modifiers: std::collections::BTreeMap::from([("army_attack_factor".into(), 0.2)]),
                    effect: Some(script("add_political_power = 1")),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
    }
    for owner in 0..4 {
        set_grand_doctrine(&mut w, CountryId(owner), "grand");
        w.training_state.templates[owner as usize] = vec![DivisionTemplate { id: 0, infantry_battalions: 1, ..Default::default() }];
    }
    let __cap = w.capital[1].raw();
    let mut div = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), __cap, DivisionKind::Infantry, 0);
    div.strength = FULL;
    div.org = FULL;
    w.divisions = vec![div];
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w
}
fn progress(w: &World, owner: u16) -> u32 {
    w.research.doctrines.doctrine_progress[owner as usize].iter().find(|p| p.track == "infantry").unwrap().mastery
}

#[test]
fn accepted_air_naval_source_snapshots_share_only_actual_commander_fraction() {
    let mut w = world();
    for owner in 0..3 {
        set_sub_doctrine(&mut w, CountryId(owner), "infantry", "alpha", false).unwrap();
    }
    let mut base = w.clone();
    let source = BranchMasteryContribution {
        zone: 0,
        owner: 1,
        track: "infantry".into(),
        micro: 1_000_000_000,
        theater: vec![(0, (250_000_000.0f64).to_bits())],
    };
    let rejected = BranchMasteryContribution {
        zone: 1,
        owner: 1,
        track: "infantry".into(),
        micro: 10_000_000_000,
        theater: vec![(2, (5_000_000_000.0f64).to_bits())],
    };
    let mut ordinary = source.clone();
    ordinary.theater.clear();
    settle_branch_unit_mastery(&mut base, &[ordinary], &BTreeSet::from([0]));
    settle_branch_unit_mastery(&mut w, &[rejected, source], &BTreeSet::from([0]));
    assert_eq!(progress(&w, 1), progress(&base, 1), "unit owner's ordinary source is unchanged");
    assert!(progress(&w, 0) > 0, "the actual commander's country receives its extra fraction");
    assert_eq!(progress(&w, 2), 0, "a refused combat zone contributes neither source nor recipient");
    assert!(
        !w.experience.unit_mastery_daily.iter().any(|row| row.country == 0),
        "the extra transfer cannot become a natural-unit source again"
    );
}

#[test]
fn actual_theater_fractional_transfer_carry_survives_restore_and_rejects_forged_remainder() {
    let mut w = world();
    set_sub_doctrine(&mut w, CountryId(0), "infantry", "alpha", false).unwrap();
    for _ in 0..3 {
        award_theater_mastery_transfer(&mut w, 0, "infantry", 0.4);
    }
    assert_eq!(progress(&w, 0), 1);
    assert_eq!(w.army_command.theater_mastery_carry[0].micro, 200_000);
    let bytes = save(&w).unwrap();
    let mut resumed = w.clone();
    load(&mut resumed, bytes.clone()).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&resumed));
    let mut record = w.army_command.theater_mastery_carry[0].clone();
    let mut leaf = Bin::writer();
    record.state(&mut leaf);
    let payload = leaf.written().unwrap();
    let locations: Vec<_> = bytes.windows(payload.len()).enumerate().filter_map(|(i, p)| (p == payload).then_some(i)).collect();
    assert_eq!(locations.len(), 1);
    let mut malformed = bytes;
    let at = locations[0] + payload.len() - 4;
    malformed[at..at + 4].copy_from_slice(&1_000_000u32.to_le_bytes());
    assert!(load(&mut world(), malformed).unwrap_err().contains("theater mastery"));
    for state in [&mut w, &mut resumed] {
        state.day += 1;
        for _ in 0..2 {
            award_theater_mastery_transfer(state, 0, "infantry", 0.4);
        }
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&resumed));
    assert_eq!(progress(&w, 0), 2);
    assert!(w.army_command.theater_mastery_carry.is_empty());
}

#[test]
fn actual_unique_theater_contributes_to_commander_country_and_ambiguous_overlap_preserves_base() {
    let mut w = world();
    set_sub_doctrine(&mut w, CountryId(1), "infantry", "alpha", false).unwrap();
    set_sub_doctrine(&mut w, CountryId(0), "infantry", "alpha", false).unwrap();
    let p = w.divisions[0].loc;
    let id = w.divisions[0].id;
    let st = Arc::make_mut(&mut w.st);
    st.installed_dlcs.insert("Thunder at Our Gates".into());
    st.region_ids = vec![1];
    st.prov_air_zone[p as usize] = 0;
    Arc::make_mut(&mut st.defines).mastery_hq_per_skill = 0.1;
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    let mut commanders = Vec::new();
    for n in 0..2 {
        let name = format!("mastery_theater_{n}");
        let data = Arc::make_mut(&mut w.people.character_data);
        let ch = data.characters.len() as u32;
        data.characters.push(aoww_core::characters::Character {
            id: name.clone(),
            leader: Some(aoww_core::characters::Leader {
                rank: "field_marshal".into(),
                skill: 5,
                attack_skill: 3,
                defense_skill: 2,
                ..Default::default()
            }),
            ..Default::default()
        });
        data.by_id.insert(name.clone(), ch);
        w.people.characters[0].insert(name);
        commanders.push(ch);
    }
    add_faction_initiative(&mut w, CountryId(0), 2.0).unwrap();
    let mut ordinary = w.clone();
    gain_land_unit_mastery(&mut ordinary, &[(id, 24)], false);
    let base = progress(&ordinary, 1);
    assert!(base > 0);
    aoww_core::sim::faction_theaters::set_faction_theater(&mut w, CountryId(0), 0, commanders[0], &[1], &[1]).unwrap();
    assert_eq!(faction_theater_unit_mastery_bonus(&w, CountryId(1), p), Some(0.5));
    let mut unique = w.clone();
    gain_land_unit_mastery(&mut unique, &[(id, 24)], false);
    assert_eq!(progress(&unique, 1), base);
    assert_eq!(progress(&unique, 0), (base as f64 * 0.5).floor() as u32);
    aoww_core::sim::faction_theaters::set_faction_theater(&mut w, CountryId(0), 0, commanders[1], &[1], &[1]).unwrap();
    assert_eq!(faction_theater_unit_mastery_bonus(&w, CountryId(1), p), None);
    gain_land_unit_mastery(&mut w, &[(id, 24)], false);
    assert_eq!(progress(&w, 1), base, "uncertain overlap suppresses only the unproved extra contribution");
    assert_eq!(progress(&w, 0), 0);
}

#[test]
fn faction_sharing_actual_selected_entity_monthly_snapshot_and_save_resume() {
    let mut w = world();
    Arc::make_mut(&mut w.st).installed_dlcs.insert("Thunder at Our Gates".into());
    for owner in 0..4 {
        w.diplomacy.factions.leader[owner] = Some(0);
        set_sub_doctrine(&mut w, CountryId(owner as u16), "infantry", if owner == 3 { "beta" } else { "alpha" }, false).unwrap();
    }
    w.research.doctrines.doctrine_progress[0][0].mastery = 65_000;
    w.research.doctrines.doctrine_progress[2][0].mastery = 30_000;
    w.research.doctrines.doctrine_progress[3][0].mastery = 90_000;
    add_faction_initiative(&mut w, CountryId(0), 1.0).unwrap();
    aoww_core::sim::faction_theaters::set_faction_doctrine_sharing(&mut w, CountryId(0), "land", true).unwrap();
    tick_daily_doctrine_mastery(&mut w);
    assert_eq!((progress(&w, 0), progress(&w, 1), progress(&w, 2), progress(&w, 3)), (65_000, 10_000, 40_000, 90_000));
    let before = aoww_core::sim::world_day::checksum(&w);
    tick_daily_doctrine_mastery(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let bytes = save(&w).unwrap();
    let mut resumed = w.clone();
    load(&mut resumed, bytes).unwrap();
    tick_daily_doctrine_mastery(&mut resumed);
    assert_eq!(aoww_core::sim::world_day::checksum(&resumed), before, "same saved month cannot settle twice");
    let (year, month, _) = aoww_core::sim::world_day::date_of(w.day);
    let next = aoww_core::sim::world_day::day_of(if month == 12 { (year + 1, 1, 1) } else { (year, month + 1, 1) });
    for state in [&mut w, &mut resumed] {
        state.day = next;
        tick_daily_doctrine_mastery(state);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&resumed));
    assert_eq!(progress(&w, 1), 20_000);
    assert_eq!(progress(&w, 2), 50_000);
    assert_eq!(progress(&w, 3), 90_000);
}
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::testkit::decode_world as load;
use aoww_core::testkit::encode_world as save;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::named_naval_combat_hour;
use aoww_core::testkit::scenarios::set_grand_doctrine;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::synchronize_aircraft_service;

#[test]
fn mastery_empty_completed_reserve_actual_land_and_selection_rewards() {
    let mut w = world();
    let id = w.divisions[0].id;
    gain_land_unit_mastery(&mut w, &[(id, 24)], false);
    assert_eq!(doctrine_mastery_bank(&w, CountryId(1), "infantry"), 125, "actual 500 milli natural gain reserves the native 25%");
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::SetSubDoctrine {
            owner: CountryId(1),
            track: "infantry".into(),
            doctrine: "alpha".into(),
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::SetSubDoctrine {
            owner: CountryId(1),
            track: "infantry".into(),
            doctrine: "alpha".into(),
        })],
    );
    assert_eq!(progress(&w, 1), 125);
    assert_eq!(doctrine_mastery_bank(&w, CountryId(1), "infantry"), 0);
    aoww_core::sim::doctrine_progress::add_doctrine_mastery(&mut w, CountryId(1), "infantry", 1000.0);
    assert!(w.research.doctrines.doctrine_progress[1][0].milestone);
    assert_eq!(w.research.doctrines.doctrine_progress[1][0].unlocked, 1);
    assert_eq!(w.countries.country_mods[1].army_attack, 0.2);
    assert_eq!(doctrine_mastery_bank(&w, CountryId(1), "infantry"), 200_000, "finished-track overflow has the original reserve ceiling");
    let pp = w.politics.political_power[1];
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::SetSubDoctrine {
            owner: CountryId(1),
            track: "infantry".into(),
            doctrine: "beta".into(),
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::SetSubDoctrine {
            owner: CountryId(1),
            track: "infantry".into(),
            doctrine: "beta".into(),
        })],
    );
    assert_eq!(doctrine_mastery_bank(&w, CountryId(1), "infantry"), 100_000);
    assert!(w.research.doctrines.doctrine_progress[1][0].milestone);
    assert_eq!(w.politics.political_power[1], pp + 100);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(use_doctrine_mastery_bank(&mut w, CountryId(1), "infantry", 1.0).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.day += 1;
    gain_land_unit_mastery(&mut w, &[(id, 24)], false);
    assert_eq!(doctrine_mastery_bank(&w, CountryId(1), "infantry"), 100_125, "completed tracks continue real natural reserve gain");
    assert_eq!(w.politics.political_power[1], pp + 100, "banking does not rerun a completed reward");
}

#[test]
fn mastery_grand_switch_clears_own_bank_and_rewards_preserves_other_branches() {
    let mut w = world();
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).doctrine_data);
    data.nodes.insert(
        "replacement".into(),
        DoctrineNode { id: "replacement".into(), folder: "land".into(), tracks: vec!["infantry".into()], ..Default::default() },
    );
    data.nodes.insert(
        "air_grand".into(),
        DoctrineNode { id: "air_grand".into(), folder: "air".into(), tracks: vec!["air_track".into()], ..Default::default() },
    );
    data.tracks.insert(
        "air_track".into(),
        DoctrineTrack {
            id: "air_track".into(),
            mastery: Some(MasteryRule { equipment: vec!["fighter".into()], ..Default::default() }),
            ..Default::default()
        },
    );
    set_grand_doctrine(&mut w, CountryId(1), "air_grand");
    set_sub_doctrine(&mut w, CountryId(1), "infantry", "alpha", false).unwrap();
    aoww_core::sim::doctrine_progress::add_doctrine_mastery(&mut w, CountryId(1), "infantry", 1000.0);
    aoww_core::sim::doctrine_progress::add_doctrine_mastery(&mut w, CountryId(1), "air_track", 1.0);
    aoww_core::sim::doctrine_progress::add_doctrine_mastery(&mut w, CountryId(2), "infantry", 1.0);
    assert_eq!(w.countries.country_mods[1].army_attack, 0.2);
    assert_eq!(doctrine_mastery_bank(&w, CountryId(1), "infantry"), 200_000);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_grand_doctrine = replacement"), 1);
    assert!(w.research.doctrines.doctrine_progress[1].is_empty());
    assert_eq!(w.countries.country_mods[1].army_attack, 0.0);
    assert_eq!(doctrine_mastery_bank(&w, CountryId(1), "infantry"), 0);
    assert_eq!(doctrine_mastery_bank(&w, CountryId(1), "air_track"), 250);
    assert_eq!(doctrine_mastery_bank(&w, CountryId(2), "infantry"), 250);
    assert!(branch_doctrine_mastery_valid(&w));
    let bytes = save(&w).unwrap();
    let mut resumed = w.clone();
    load(&mut resumed, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&resumed), aoww_core::sim::world_day::checksum(&w));
    set_grand_doctrine(&mut resumed, CountryId(1), "grand");
    assert_eq!(
        doctrine_mastery_bank(&resumed, CountryId(1), "infantry"),
        0,
        "switching back cannot recover the discarded doctrine reserve"
    );
}

#[test]
fn mastery_native_script_empty_track_bank_variables_and_invalid_filters_are_atomic() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_variable = { grant = 4 } add_mastery = { amount = grant folder = land grand_doctrine = grand track = infantry index = 0 }",
        ),
        1,
    );
    assert_eq!(doctrine_mastery_bank(&w, CountryId(1), "infantry"), 1000, "a real script grants an empty track's reserve");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_sub_doctrine = alpha"), 1);
    assert_eq!(progress(&w, 1), 1000);
    for text in [
        "amount = 1 index = -1",
        "amount = 1 index = 0.5",
        "amount = missing",
        "amount = 1 track = invented",
        "amount = 1 unsupported = yes",
    ] {
        let before = aoww_core::sim::world_day::checksum(&w);
        assert!(grant_script_doctrine_mastery(&mut w, CountryId(1), &script(text)).is_err());
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_mastery = { amount = 1 index = 1 }"), 1);
    assert_eq!(progress(&w, 1), 1000, "folder ordinal is zero-indexed and an absent ordinal matches nothing");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_mastery = { amount = 1 sub_doctrine = beta }"), 1);
    assert_eq!(progress(&w, 1), 1000);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_mastery = { amount = 1 sub_doctrine = alpha }"), 1);
    assert_eq!(progress(&w, 1), 2000);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).doctrine_data).tracks.get_mut("infantry").unwrap().active =
        Some(script("unsupported_mastery_gate = yes"));
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_mastery = { amount = 100 }"), 1);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "unknown active gates cannot be bypassed by script mastery");
}

#[test]
fn mastery_full_gain_families_and_live_dynamic_variables() {
    let mut w = world();
    set_sub_doctrine(&mut w, CountryId(1), "infantry", "alpha", false).unwrap();
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.idea_data).ideas.insert(
        "gain".into(),
        aoww_core::ideas_data::IdeaDef {
            modifiers: std::collections::BTreeMap::from([
                ("land_mastery_gain_factor".into(), 0.1),
                ("land_track_mastery_gain_factor".into(), 0.2),
                ("grand_mastery_gain_factor".into(), 0.3),
                ("alpha_mastery_gain_factor".into(), 0.4),
                ("infantry_track_mastery_gain_factor".into(), 0.5),
            ]),
            ..Default::default()
        },
    );
    Arc::make_mut(&mut st.doctrine_data)
        .dynamic_mastery_modifiers
        .insert("live".into(), script("enable = { always = yes } land_mastery_gain_factor = loss"));
    w.politics.ideas[1].push("gain".into());
    w.countries.country_dynamic_mods[1].insert("live".into());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { loss = -0.5 }"), 1);
    assert!((doctrine_mastery_gain_factor(&w, CountryId(1), "infantry").unwrap() - 2.0).abs() < 0.000001);
    let id = w.divisions[0].id;
    gain_land_unit_mastery(&mut w, &[(id, 24)], false);
    assert_eq!(progress(&w, 1), 1000);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { loss = -2.5 }"), 1);
    w.day += 1;
    gain_land_unit_mastery(&mut w, &[(id, 24)], false);
    assert_eq!(progress(&w, 1), 1000, "live losses can stop actual natural gain");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clear_variable = loss"), 1);
    assert_eq!(doctrine_mastery_gain_factor(&w, CountryId(1), "infantry"), None);
    assert!(w.st.doctrine_data.supports_mastery_gain_modifier("grand_mastery_gain_factor"));
    assert!(!w.st.doctrine_data.supports_mastery_gain_modifier("made_up_mastery_gain_factor"));
}

#[test]
fn mastery_timed_native_scripts_expire_once_and_resume() {
    let mut w = world();
    set_sub_doctrine(&mut w, CountryId(1), "infantry", "alpha", false).unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_daily_mastery = { amount = 0.1 days = 2 name = daily folder = land track = infantry } add_mastery_bonus = { bonus = 0.5 days = 2 name = boost sub_doctrine = alpha }",
        ),
        1,
    );
    assert_eq!(w.research.doctrines.mastery_effects.len(), 2);
    assert_eq!(doctrine_mastery_gain_factor(&w, CountryId(1), "infantry"), Some(1.5));
    tick_daily_doctrine_mastery(&mut w);
    assert_eq!(progress(&w, 1), 100);
    let before = aoww_core::sim::world_day::checksum(&w);
    tick_daily_doctrine_mastery(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "same-day tick is idempotent");
    let id = w.divisions[0].id;
    gain_land_unit_mastery(&mut w, &[(id, 24)], false);
    assert_eq!(progress(&w, 1), 850);
    let bytes = save(&w).unwrap();
    let mut resumed = world();
    load(&mut resumed, bytes).unwrap();
    for state in [&mut w, &mut resumed] {
        tick_daily_doctrine_mastery(state);
        state.day += 1;
        tick_daily_doctrine_mastery(state);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&resumed));
    assert_eq!(progress(&w, 1), 950);
    w.day += 1;
    tick_daily_doctrine_mastery(&mut w);
    assert!(w.research.doctrines.mastery_effects.is_empty());
    assert_eq!(doctrine_mastery_gain_factor(&w, CountryId(1), "infantry"), Some(1.0));
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(add_timed_doctrine_mastery(&mut w, CountryId(1), &script("amount = 1 days = -1"), false).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(add_timed_doctrine_mastery(&mut w, CountryId(1), &script("amount = 1 days = 3 bonus = 0.5"), false).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let defines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defines.mastery_min_daily = 0.2;
    assert_eq!(raw_unit_mastery_milli(&w, 1, w.day), 200);
    assert_eq!(raw_unit_mastery_milli(&w, 0, w.day), 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mastery_real_original_defines_track_crew_and_dynamic_sources() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!((d.mastery_min_daily, d.mastery_bank_rate, d.mastery_bank_max, d.mastery_hq_per_skill), (0.0, 0.25, 200.0, 0.01));
    assert_eq!(d.naval_mission_mastery_factors, vec![0.0, 0.2, 0.05, 0.3, 0.2, 0.2, 0.2, 0.0, 0.0, 0.0]);
    assert_eq!(naval_mission_mastery_factor(&w, NavalMission::ConvoyRaiding), 0.3);
    assert_eq!(naval_mission_mastery_factor(&w, NavalMission::ConvoyEscort), 0.2);
    assert_eq!(w.st.doctrine_data.tracks["fighter_aircraft"].mastery.as_ref().unwrap().multiplier, 8.0);
    let catalog = aoww_core::sim::aircraft_designs::aircraft_catalog(&w).unwrap();
    let plane = catalog.resolve_airframe("small_plane_airframe_1").unwrap();
    assert_eq!(plane.stats["manpower"], "20");
    assert_eq!(w.st.doctrine_data.tracks["capital_ships"].mastery.as_ref().unwrap().multiplier, 2.0);
    assert_eq!(w.st.doctrine_data.nodes["new_fleet_in_being"].folder, "naval", "the sea filename does not change the original folder ID");
    assert!(w.st.doctrine_data.dynamic_mastery_modifiers["SOV_the_red_army_dynamic_modifier"].get("land_mastery_gain_factor").is_some());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mastery_real_air_combat_actual_model_batches_and_reserved_rewards() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let owner = data.tag("GER").unwrap();
    let enemy = data.tag("POL").unwrap();
    let c = owner as usize;
    let e = enemy as usize;
    set_grand_doctrine(&mut w, CountryId(owner), "new_operational_integrity");
    set_grand_doctrine(&mut w, CountryId(enemy), "new_operational_integrity");
    w.research.researched[c].fill(true);
    w.air.experience[c] = 10_000;
    let (model, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(owner),
        "small_plane_airframe_1",
        "Mastery actual fighter",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "light_mg_2x".into())]),
    )
    .unwrap();
    let mut owner_base = w.air.wings.iter().find(|a| a.owner == owner && a.wing_type == AirWingType::Fighter).unwrap().base_state;
    let mut enemy_base = w.air.wings.iter().find(|a| a.owner == enemy).unwrap().base_state;
    for a in &mut w.air.wings {
        a.mission = AirMission::None;
    }
    // Native-size wings: the original fighter unit refuses more than 100 planes.
    let mut a = new_wing(&mut w, CountryId(owner), owner_base, AirWingType::Fighter, 100);
    let mut b = new_wing(&mut w, CountryId(enemy), enemy_base, AirWingType::Fighter, 100);
    // The fitted short-range model must share a positive province footprint;
    // the first historical airport in each country need not do so.
    let own_bases = (0..w.st.states.len()).filter(|&s| is_air_base_of(&w, s, CountryId(owner))).collect::<Vec<_>>();
    let enemy_bases = (0..w.st.states.len()).filter(|&s| is_air_base_of(&w, s, CountryId(enemy))).collect::<Vec<_>>();
    let mut choice = None;
    'bases: for gb in own_bases {
        for &pb in &enemy_bases {
            a.base_state = gb as u16;
            b.base_state = pb as u16;
            for (p, &z) in w.st.prov_air_zone.iter().enumerate() {
                if z != NONE
                    && aoww_core::testkit::scenarios::province_weight(&w.st, p) > 0
                    && aircraft_batch_reaches(&w, &a, Some(model), p)
                    && aircraft_batch_reaches(&w, &b, None, p)
                {
                    choice = Some((gb as u16, pb as u16, z));
                    break 'bases;
                }
            }
        }
    }
    let (gb, pb, zone) = choice.expect("German and Polish fitted fighters have a common reachable region");
    owner_base = gb;
    enemy_base = pb;
    a.base_state = gb;
    b.base_state = pb;
    a.target_zone = Some(zone);
    b.target_zone = Some(zone);
    a.mission_efficiency = 100;
    b.mission_efficiency = 100;
    let wing = a.id;
    let enemy_wing = b.id;
    w.pools.fighters[e] += 100;
    w.air.wings.extend([a, b]);
    change_named_aircraft_stock(&mut w, CountryId(owner), model, EquipmentType::Fighter, 1000).unwrap();
    synchronize_aircraft_service(&mut w).unwrap();
    assign_aircraft_models(&mut w, CountryId(owner), wing, &[(Some(model), 100)]).unwrap();
    // Choose after fitting the physical model, including its range and fuel cost.
    w.buildings.state_air_base[owner_base as usize] = u8::MAX;
    w.buildings.state_air_base[enemy_base as usize] = u8::MAX;
    w.pools.fuel[c] = 1_000_000;
    w.pools.fuel[e] = 1_000_000;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let zone = (0..w.st.num_air_zones as u16)
        .filter_map(|z| {
            let mut a = *w.air.wings.iter().find(|a| a.id == wing).unwrap();
            let mut b = *w.air.wings.iter().find(|a| a.id == enemy_wing).unwrap();
            a.target_zone = Some(z);
            b.target_zone = Some(z);
            let score = aoww_core::sim::air_operations::air_mission_assessment(&w, &a)
                .sorties
                .min(aoww_core::sim::air_operations::air_mission_assessment(&w, &b).sorties);
            let overlap = w.st.prov_air_zone.iter().enumerate().any(|(p, &zone)| {
                zone == z
                    && aoww_core::testkit::scenarios::province_weight(&w.st, p) > 0u64
                    && aircraft_batch_reaches(&w, &a, Some(model), p)
                    && aircraft_batch_reaches(&w, &b, None, p)
            });
            (score > 0 && overlap).then_some((score, z))
        })
        .max_by_key(|&(score, z)| (score, std::cmp::Reverse(z)))
        .expect("fitted models share reachable airspace")
        .1;
    for a in w.air.wings.iter_mut().filter(|a| a.id == wing || a.id == enemy_wing) {
        a.target_zone = Some(zone);
    }
    // Fuel both actual airport stores before measuring, as air combat's daily phase does.
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    let flown = aoww_core::sim::air_operations::air_mission_assessment(&w, w.air.wings.iter().find(|a| a.id == wing).unwrap()).sorties;
    assert!(prepare_active_air_unit_mastery(&w, 24).is_empty(), "peaceful sorties are not an accepted combat source");
    w.wars.declare(owner, enemy);
    assert!(!prepare_active_air_unit_mastery(&w, 24).is_empty());
    let before = doctrine_mastery_bank(&w, CountryId(owner), "fighter_aircraft");
    aoww_core::testkit::scenarios::air_combat(&mut w);
    assert!(
        doctrine_mastery_bank(&w, CountryId(owner), "fighter_aircraft") > before,
        "actual accepted air combat earns mastery before casualties remove its model batches"
    );
    let natural = w.experience.unit_mastery_daily.iter().find(|p| p.country == owner && p.track == "fighter_aircraft").unwrap();
    assert_eq!(
        natural.contribution_micro,
        flown as u64 * 20 * 8 * 1_000_000,
        "actual flying fighter count × inherited original manpower × track multiplier"
    );
    let bytes = save(&w).unwrap();
    let mut loaded = w.clone();
    load(&mut loaded, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    let amount = doctrine_mastery_bank(&w, CountryId(owner), "fighter_aircraft");
    let mut choices: Vec<_> =
        w.st.doctrine_data
            .nodes
            .values()
            .filter(|n| {
                n.supports_track("fighter_aircraft")
                    && n.available.as_ref().is_none_or(|gate| aoww_core::script::conditions::trigger(&w, gate, owner) == Some(true))
            })
            .map(|n| n.id.clone())
            .collect();
    choices.sort();
    let sub = choices
        .into_iter()
        .find(|id| set_sub_doctrine(&mut w, CountryId(owner), "fighter_aircraft", id, false).is_ok())
        .expect("an original fighter subdoctrine is selectable");
    assert!(doctrine_mastery_bank(&w, CountryId(owner), "fighter_aircraft") < amount);
    assert!(w.research.doctrines.doctrine_progress[c].iter().any(|p| p.sub == sub && p.mastery > 0));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mastery_real_naval_missions_combat_hours_and_save_resume() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let owner = data.tag("GER").unwrap();
    let enemy = data.tag("ENG").unwrap();
    for country in [owner, enemy] {
        set_grand_doctrine(&mut w, CountryId(country), "new_fleet_in_being");
    }
    let unboosted = doctrine_mastery_gain_factor(&w, CountryId(owner), "capital_ships").unwrap();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_mastery_bonus = { bonus = 0.1 days = 2 folder = naval }"), owner);
    assert!((doctrine_mastery_gain_factor(&w, CountryId(owner), "capital_ships").unwrap() - unboosted - 0.1).abs() < 0.000001);
    let start = aoww_core::testkit::observation::depart_real_naval_pair(&mut w, owner, enemy);
    assert!(!prepare_active_naval_mission_mastery(&w, 1).is_empty());
    for hour in start..start + 24 {
        named_naval_combat_hour(&mut w, hour);
    }
    let mission =
        w.experience.unit_mastery_daily.iter().find(|p| p.country == owner && p.track == "capital_ships").unwrap().contribution_micro;
    assert!(
        mission > 0 && doctrine_mastery_bank(&w, CountryId(owner), "capital_ships") > 0,
        "real named patrol crews use native .2 mission gain"
    );
    let duplicate = aoww_core::sim::world_day::checksum(&w);
    named_naval_combat_hour(&mut w, start + 23);
    assert_eq!(duplicate, aoww_core::sim::world_day::checksum(&w));
    let bytes = save(&w).unwrap();
    let mut loaded = w.clone();
    load(&mut loaded, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    for state in [&mut w, &mut loaded] {
        state.day += 1;
        state.wars.declare(owner, enemy);
        Arc::make_mut(&mut Arc::make_mut(&mut state.st).defines).naval_search.base = 10_000.0;
        for hour in start + 24..start + 32 {
            tick_naval_search(state, hour as u64);
            named_naval_combat_hour(state, hour);
        }
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert!(!w.naval.battles.is_empty(), "real naval engagement settled ship outcomes");
    let combat =
        w.experience.unit_mastery_daily.iter().find(|p| p.country == owner && p.track == "capital_ships").unwrap().contribution_micro;
    assert!(combat > mission / 3, "eight real combat hours yield more than eight .2 patrol hours");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mastery_real_naval_sub_unit_rule_overrides_track_equipment() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let owner = data.tag("GER").unwrap();
    set_grand_doctrine(&mut w, CountryId(owner), "new_fleet_in_being");
    for fleet in &mut w.naval.fleet_registry.fleets {
        if fleet.owner == owner {
            fleet.mission = NavalMission::Patrol;
            fleet.target_zone = Some(0);
            fleet.mission_efficiency = 100;
        }
    }
    let destroyer =
        w.naval.runtime.active_ships().find(|s| s.owner == owner && s.class == "destroyer" && s.fleet.is_some()).unwrap().clone();
    let exposure = [(destroyer.id.0, 24, true)];
    assert!(
        !aoww_core::testkit::scenarios::prepare_naval_unit_mastery(&w, &exposure, false)
            .iter()
            .any(|r| r.owner == owner && r.track == "carriers")
    );
    set_sub_doctrine(&mut w, CountryId(owner), "carriers", "light_task_forces", false).unwrap();
    let rule = w.st.doctrine_data.nodes["light_task_forces"].mastery.as_ref().unwrap();
    assert_eq!(rule.multiplier, 2.0);
    assert_eq!(rule.sub_units, vec!["carrier", "destroyer"]);
    assert!(rule.equipment.is_empty());
    let contribution = aoww_core::testkit::scenarios::prepare_naval_unit_mastery(&w, &exposure, false)
        .into_iter()
        .find(|r| r.owner == owner && r.track == "carriers")
        .unwrap();
    let crew = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(&w, &destroyer).unwrap().stats.manpower as f64;
    assert_eq!(contribution.micro, (crew * 2.0 * 1_000_000.0).round() as u64);
    settle_branch_unit_mastery(&mut w, &[contribution], &std::collections::BTreeSet::from([0]));
    assert!(
        w.research.doctrines.doctrine_progress[owner as usize].iter().any(|p| p.track == "carriers" && p.mastery > 0),
        "the original destroyer selector yields actual carrier-track mastery"
    );
}

fn naval_local_inputs_world() -> (World, u64, u64) {
    use aoww_core::naval_ship_catalog::ShipClass;
    use aoww_core::naval_ship_catalog::ShipRole;
    use aoww_core::naval_ship_runtime::ShipDraft;
    let mut w = aoww_core::testkit::fleet::hourly_navy();
    let first = w.naval.runtime.active_ships().find(|s| s.owner == 0).unwrap().clone();
    {
        let st = Arc::make_mut(&mut w.st);
        let defines = Arc::make_mut(&mut st.defines);
        defines.naval_mission_mastery_factors[1] = 0.2;
        defines.naval_mission_mastery_factors[2] = 0.05;
        let catalog = Arc::make_mut(&mut st.naval_catalog);
        catalog.hulls.get_mut("clock_hull").unwrap().stats.insert("manpower".into(), 120.0);
        catalog.classes.insert(
            "clock_screen".into(),
            ShipClass { name: "clock_screen".into(), categories: vec!["mastery_type_a".into()], ..Default::default() },
        );
        catalog.classes.insert("other_screen".into(), ShipClass { name: "other_screen".into(), ..Default::default() });
        let doctrines = Arc::make_mut(&mut st.doctrine_data);
        doctrines.nodes.insert(
            "naval_local_grand".into(),
            DoctrineNode {
                id: "naval_local_grand".into(),
                folder: "naval".into(),
                tracks: vec!["naval_local_track".into()],
                ..Default::default()
            },
        );
        doctrines.tracks.insert(
            "naval_local_track".into(),
            DoctrineTrack {
                id: "naval_local_track".into(),
                mastery: Some(MasteryRule { equipment: vec!["mastery_type_a".into()], ..Default::default() }),
                ..Default::default()
            },
        );
    }
    set_grand_doctrine(&mut w, CountryId(0), "naval_local_grand");
    let before = named_counts(&w);
    let other = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "other_screen".into(),
            role: ShipRole::Screen,
            hull: first.hull.clone(),
            variant: first.variant.clone(),
            name: "Other class, same design".into(),
            fleet: first.fleet,
            home_port: first.home_port,
            hp: first.hp,
            hp_max: first.hp_max,
            experience: first.experience,
            pride: false,
        })
        .unwrap();
    synchronize_naval_counts(&mut w, &before);
    (w, first.id.0, other.0)
}

#[test]
fn naval_mastery_local_inputs_preserve_first_alias_and_class_admission() {
    use aoww_core::naval_ship_runtime::ShipId;
    let (mut w, first, other) = naval_local_inputs_world();
    let runtime = w.naval.runtime.ship(ShipId(first)).unwrap().fleet.unwrap();
    let base = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap().clone();
    // Deliberately ambiguous formation aliases exercise this query's existing
    // first-match contract. This edge-case World is never saved or simulated.
    let zero = Fleet { id: 100, mission_efficiency: 0, target_zone: Some(0), ..base.clone() };
    let foreign = Fleet { id: 101, owner: 1, mission: NavalMission::Hold, mission_efficiency: 100, target_zone: Some(0), ..base.clone() };
    let first_match = Fleet { id: 102, mission: NavalMission::Patrol, mission_efficiency: 100, target_zone: None, ..base.clone() };
    let later = Fleet { id: 103, mission: NavalMission::StrikeForce, mission_efficiency: 100, target_zone: Some(0), ..base };
    w.naval.fleet_registry.fleets = vec![zero, foreign, first_match, later];
    for fleet in &w.naval.fleet_registry.fleets {
        w.naval.fleets.insert(fleet.id, runtime);
    }
    let exposure = [(first, 24, false), (other, 24, false)];
    assert!(
        aoww_core::testkit::scenarios::prepare_naval_unit_mastery(&w, &exposure, false).is_empty(),
        "the first eligible alias has no target; a later one cannot replace it"
    );
    w.naval.fleet_registry.fleets[2].target_zone = Some(0);
    // 120 manpower * 24/24 hours * 1 multiplier * .2 Patrol * 1_000_000.
    // The second ship has the same design but a nonmatching class category.
    let expected =
        vec![BranchMasteryContribution { zone: 0, owner: 0, track: "naval_local_track".into(), micro: 24_000_000, theater: Vec::new() }];
    assert_eq!(aoww_core::testkit::scenarios::prepare_naval_unit_mastery(&w, &exposure, false), expected);
    w.naval.runtime.set_dockyard_unavailable(0, ShipId(first), true).unwrap();
    assert!(
        aoww_core::testkit::scenarios::prepare_naval_unit_mastery(&w, &exposure, false).is_empty(),
        "an unavailable matching-class ship cannot contribute"
    );
    w.naval.runtime.set_dockyard_unavailable(0, ShipId(first), false).unwrap();
    assert_eq!(aoww_core::testkit::scenarios::prepare_naval_unit_mastery(&w, &exposure, false), expected);
}

#[test]
fn naval_mastery_local_inputs_rebuild_after_catalog_and_active_gate_changes() {
    let (mut w, first, other) = naval_local_inputs_world();
    let exposure = [(first, 24, false), (other, 24, false)];
    let gate = script("check_variable = { naval_admission = 1 }");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).doctrine_data).tracks.get_mut("naval_local_track").unwrap().active = Some(gate.clone());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { naval_admission = 1 }"), 0);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &gate, 0), Some(true));
    let mut expected =
        vec![BranchMasteryContribution { zone: 0, owner: 0, track: "naval_local_track".into(), micro: 24_000_000, theater: Vec::new() }];
    assert_eq!(aoww_core::testkit::scenarios::prepare_naval_unit_mastery(&w, &exposure, false), expected);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.get_mut("clock_hull").unwrap().stats.insert("manpower".into(), 240.0);
    expected[0].micro = 48_000_000;
    assert_eq!(
        aoww_core::testkit::scenarios::prepare_naval_unit_mastery(&w, &exposure, false),
        expected,
        "a new invocation must read the changed catalog even with the same ship/design keys"
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { naval_admission = 0 }"), 0);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &gate, 0), Some(false));
    assert!(
        aoww_core::testkit::scenarios::prepare_naval_unit_mastery(&w, &exposure, false).is_empty(),
        "the current active trigger still gates every preparation"
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { naval_admission = 1 }"), 0);
    assert_eq!(aoww_core::testkit::scenarios::prepare_naval_unit_mastery(&w, &exposure, false), expected);
}

#[test]
fn streamed_mission_mastery_matches_explicit_reports_after_roster_changes() {
    use aoww_core::testkit::scenarios::{prepare_active_naval_mission_mastery, prepare_naval_unit_mastery};
    let (mut w, first, _) = naval_local_inputs_world();
    for unavailable in [false, true, false] {
        w.naval.runtime.set_dockyard_unavailable(0, aoww_core::naval_ship_runtime::ShipId(first), unavailable).unwrap();
        for hours in [0, 1, 24, 48] {
            let mut reports: Vec<_> = w.naval.runtime.active_ships().map(|s| (s.id.0, hours, false)).collect();
            reports.reverse();
            reports.push((first, 0, true));
            assert_eq!(prepare_active_naval_mission_mastery(&w, hours), prepare_naval_unit_mastery(&w, &reports, false));
        }
    }
}
