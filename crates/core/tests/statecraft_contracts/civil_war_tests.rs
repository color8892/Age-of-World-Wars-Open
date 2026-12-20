//! Dynamic countries and civil wars: the split and its conservation, the
//! script wiring (`start_civil_war`, `create_dynamic_country`,
//! `add_civil_war_target`, `has_civil_war`, `original_tag`), how a war ends
//! (annexation and the AI capitulation path) and the v113 save.

use aoww_core::sim::AirMission;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::FULL;
use aoww_core::sim::KINDS;
use aoww_core::sim::NONE;
use aoww_core::sim::Sailing;
use aoww_core::sim::Training;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_families;
use aoww_core::sim::equipment_inventory::draw_equipment_named;
use aoww_core::testkit::contracts::cancel_training_at;
use aoww_core::testkit::contracts::refresh_line_costs_of;
use aoww_core::testkit::diplomacy::free_dynamic_country;
use aoww_core::testkit::diplomacy::tick_civil_wars;
use aoww_core::testkit::scenarios::inherit_civil_war_loser;
use aoww_sim_politics::civil_war::dynamic_reservations_valid;
use aoww_sim_politics::civil_war::end_subject_script_wars;
use aoww_sim_politics::civil_war::in_civil_war;
use aoww_sim_politics::civil_war::reserve_dynamic_country;

/// A synthetic world whose tag list includes free dynamic countries, like the
/// real `common/country_tags/zz_dynamic_countries.txt` (`D01` and on).
use aoww_core::testkit::evacuation::dynamic_world;
fn assert_valid_civil_aviation(w: &World, stage: &str) {
    let r = &w.air.hour_runtime;
    let limit = w.day as u64 * 24 + 24;
    let country = |c: u16| (c as usize) < w.st.n_countries;
    let bad_wing = r.wings.iter().find(|clock| {
        !country(clock.owner)
            || !w.air.wings.iter().any(|a| a.id == clock.wing && a.owner == clock.owner)
            || clock.next_strike > limit.saturating_add(air_combat_interval(w, clock.mission))
            || clock.combat_ready > limit.saturating_add(air_combat_interval(w, AirMission::AirSuperiority))
            || clock.zone.is_some_and(|z| z as usize >= w.st.num_air_zones)
    });
    let bad_window = r.windows.iter().find(|row| {
        !country(row.owner)
            || row.zone as usize >= w.st.num_air_zones
            || row.start > limit
            || row.due != row.start.saturating_add(air_combat_interval(w, AirMission::AirSuperiority))
            || !row.no_contact.is_finite()
            || !(0.0..=1.0).contains(&row.no_contact)
            || !row.efficiency.is_finite()
            || !(0.0..=1.0).contains(&row.efficiency)
    });
    let xp_cap = (w.st.defines.air_field_experience_max_per_day as f64 * 1_000_000.0).round() as u64;
    let bad_xp = r.daily_country_xp.iter().find(|row| !country(row.owner) || row.day > w.day || row.micro == 0 || row.micro > xp_cap);
    let bad_carry = r.naval_carries.iter().find(|row| {
        !country(row.attacker)
            || !country(row.defender)
            || row.attacker == row.defender
            || row.zone as usize >= w.st.num_sea_zones
            || row.kind > 1
            || row.owed.iter().any(|&n| n >= 24)
    });
    let bad_receipt = r.combat_receipts.iter().find(|row| {
        !country(row.owner)
            || row.wing >= w.air.air_service.next_wing_id
            || row.day > w.day
            || row.carrier_combat_micro > 1_000_000
            || row.carrier_ground_micro > 1_000_000
            || (row.lease_planes == 0 && row.carrier_combat_micro == 0 && row.carrier_ground_micro == 0)
    });
    let bad_sortie = r.sorties.iter().find(|row| {
        !w.air.wings.iter().any(|a| a.id == row.wing && a.owner == row.owner)
            || w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(row.carrier)).is_none()
            || row.launched > limit
            || !row.attacked
            || !matches!(
                row.phase,
                aoww_sim_naval_air::air_hour_runtime::CarrierSortie::RETURNING
                    | aoww_sim_naval_air::air_hour_runtime::CarrierSortie::READYING
            )
            || row.due
                != row.launched.saturating_add(if row.phase == aoww_sim_naval_air::air_hour_runtime::CarrierSortie::RETURNING {
                    2
                } else {
                    3
                })
            || (row.phase == aoww_sim_naval_air::air_hour_runtime::CarrierSortie::RETURNING
                && !aoww_core::sim::carrier_recovery::carrier_recovery(w, row.wing).is_some_and(|c| {
                    c.owner == row.owner && c.carrier == row.carrier && c.launched_hour == row.launched && c.recover_hour == row.due
                }))
    });
    let orders = (
        r.windows.windows(2).all(|x| (x[0].zone, x[0].owner) < (x[1].zone, x[1].owner)),
        r.wings.windows(2).all(|x| x[0].wing < x[1].wing),
        r.sorties.windows(2).all(|x| x[0].wing < x[1].wing),
        r.naval_carries
            .windows(2)
            .all(|x| (x[0].zone, x[0].attacker, x[0].defender, x[0].kind) < (x[1].zone, x[1].attacker, x[1].defender, x[1].kind)),
        r.combat_receipts.windows(2).all(|x| x[0].wing < x[1].wing),
        r.daily_country_xp.windows(2).all(|x| x[0].owner < x[1].owner),
    );
    assert!(
        air_hour_runtime_valid(w),
        "{stage}: day={} clocks={:?}; carrier_attacks={}; orders(window,wing,sortie,naval,receipt,xp)={orders:?}; bad_wing={bad_wing:?}; bad_window={bad_window:?}; bad_xp={bad_xp:?}; bad_carry={bad_carry:?}; bad_receipt={bad_receipt:?}; bad_sortie={bad_sortie:?}",
        w.day,
        [r.last_search_hour, r.last_combat_hour, r.last_strike_hour, r.last_navy_hour],
        r.carrier_attacks.len()
    );
}

#[test]
fn dynamic_reservation_prevents_allocation_and_dead_recycling() {
    let (mut w, _) = dynamic_world();
    evacuate_into(&mut w, 2, 0);
    evacuate_into(&mut w, 3, 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("reserve_dynamic_country = yes"), 2);
    assert_eq!(free_dynamic_country(&w), Some(3));
    w.countries.dynamic_original[2] = 0;
    tick_civil_wars(&mut w);
    assert_eq!(w.countries.dynamic_original[2], 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("reserve_dynamic_country = no"), 2);
    tick_civil_wars(&mut w);
    assert_eq!(w.countries.dynamic_original[2], NONE);
    assert_eq!(free_dynamic_country(&w), Some(2));
    assert!(!reserve_dynamic_country(&mut w, 0, true));
    assert!(dynamic_reservations_valid(&w));
}

#[test]
fn existing_tags_civil_war_and_subject_end_flags_are_independent() {
    let (mut w, _) = dynamic_world();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("declare_war_on = { target = POL type = civil_war }"), 0);
    assert!(w.wars.at_war(0, 1));
    assert!(in_civil_war(&w, 0));
    assert!(in_civil_war(&w, 1));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("declare_war_on = { target = POL type = civil_war }"), 0);
    assert_eq!(w.war.conflicts.civil_wars.len(), 1);
    w.wars.declare(0, 2);
    end_subject_script_wars(&mut w, CountryId(0), true, false);
    assert!(!w.wars.at_war(0, 2));
    assert!(w.wars.at_war(0, 1));
    assert!(in_civil_war(&w, 0));
    end_subject_script_wars(&mut w, CountryId(0), false, true);
    assert!(!w.wars.at_war(0, 1));
    assert!(!in_civil_war(&w, 0));
}

use aoww_core::testkit::contracts::sailing_route;
use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_core::testkit::script;
use aoww_sim_naval_air::air_hour_runtime::air_combat_interval;
use aoww_sim_naval_air::air_hour_runtime::air_hour_runtime_valid;

use aoww_core::testkit::evacuation::evacuate_into;

/// The totals a split must conserve.
#[derive(Debug, PartialEq)]
struct Totals {
    states: usize,
    divisions: usize,
    stockpiles: [i64; KINDS],
    manpower: i64,
    fuel: i64,
    trains: i64,
    convoys: i32,
}

fn totals(w: &World, tag: u16) -> Totals {
    Totals {
        states: (0..w.st.states.len()).filter(|&i| w.state_owner[i] == tag).count(),
        divisions: w.divisions.iter().filter(|d| d.owner == tag).count(),
        stockpiles: w.equipment.stockpiles[tag as usize],
        manpower: w.pools.manpower[tag as usize],
        fuel: w.pools.fuel[tag as usize],
        trains: w.equipment.train_stockpiles[tag as usize],
        convoys: w.pools.convoys[tag as usize],
    }
}

fn both_sides(w: &World, a: u16, b: u16) -> Totals {
    let (ta, tb) = (totals(w, a), totals(w, b));
    Totals {
        states: ta.states + tb.states,
        divisions: ta.divisions + tb.divisions,
        stockpiles: std::array::from_fn(|k| ta.stockpiles[k] + tb.stockpiles[k]),
        manpower: ta.manpower + tb.manpower,
        fuel: ta.fuel + tb.fuel,
        trains: ta.trains + tb.trains,
        convoys: ta.convoys + tb.convoys,
    }
}

fn save_path(name: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new("target/test_saves");
    let _ = std::fs::create_dir_all(dir);
    dir.join(format!("aoww_{name}_{}.aoww", std::process::id()))
}

#[test]
fn start_civil_war_splits_and_conserves() {
    let (mut w, data) = dynamic_world();
    let ger = data.tag("GER").unwrap();
    evacuate_into(&mut w, data.tag("D01").unwrap(), ger);
    evacuate_into(&mut w, data.tag("D02").unwrap(), ger);
    // Give the country stores so the split has something to divide.
    // Preserve the original nine stock quantities; v164's seven new slots default to zero.
    w.equipment.stockpiles[ger as usize] = equipment_families::kit_from_first_nine([11, 12, 13, 14, 15, 16, 17, 18, 19]);
    w.pools.manpower[ger as usize] = 1_000_000;
    w.pools.fuel[ger as usize] = 5_000;
    w.equipment.train_stockpiles[ger as usize] = 20;
    w.pools.convoys[ger as usize] = 30;
    w.politics.political_power[ger as usize] = 500;
    let before = totals(&w, ger);
    assert!(before.states >= 4 && before.divisions >= 1, "the fixture is worth splitting: {before:?}");

    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("start_civil_war = { ideology = communism size = 0.5 }"), ger);

    assert_eq!(w.war.conflicts.civil_wars.len(), 1, "the war started");
    let war = w.war.conflicts.civil_wars[0];
    assert_eq!(war.parent, ger);
    assert_eq!(w.st.tags[war.revolter as usize], "D01", "the first free dynamic tag is borrowed");
    assert!(w.alive[war.revolter as usize]);
    assert_eq!(w.countries.dynamic_original[war.revolter as usize], ger, "it stands for the country it split from");
    assert!(w.wars.at_war(ger, war.revolter), "the two are at war");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_civil_war = yes"), war.revolter), Some(true));

    // The states split by `size`; every state that moved was GER's and the
    // revolter works them in full.
    let after = both_sides(&w, ger, war.revolter);
    assert_eq!((after.states, after.divisions), (before.states, before.divisions), "states and divisions are conserved");
    let r_states: Vec<usize> = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == war.revolter).collect();
    assert!(!r_states.is_empty() && r_states.len() < before.states, "part of the country went: {} of {}", r_states.len(), before.states);
    assert!(
        r_states.iter().all(|&i| aoww_core::sim::world_map_state::state_has_core(&w, CountryId(war.revolter), i)),
        "the revolter works its states in full"
    );

    // Stocks, people and shipping divide; nothing is created.
    assert_eq!(after.stockpiles, before.stockpiles, "equipment is conserved");
    assert_eq!((after.manpower, after.fuel, after.trains, after.convoys), (before.manpower, before.fuel, before.trains, before.convoys));
    assert_eq!(w.politics.political_power[ger as usize] + w.politics.political_power[war.revolter as usize], 500);
    // The ideology: the revolter takes its group.
    assert_eq!(w.politics.ideology[war.revolter as usize], aoww_core::country_ai::Ideology::Communism);
}

#[test]
fn a_states_list_selects_exactly_those_states() {
    let (mut w, data) = dynamic_world();
    let ger = data.tag("GER").unwrap();
    evacuate_into(&mut w, data.tag("D01").unwrap(), ger);
    let owned: Vec<usize> = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == ger).collect();
    let chosen = w.st.states[owned[1]].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("start_civil_war = {{ ideology = fascism states = {{ {chosen} }} }}")),
        ger,
    );
    assert_eq!(w.war.conflicts.civil_wars.len(), 1);
    let revolter = w.war.conflicts.civil_wars[0].revolter;
    let moved: Vec<u32> = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == revolter).map(|i| w.st.states[i].id).collect();
    assert_eq!(moved, vec![chosen], "only the named state went");
}

#[test]
fn a_refused_start_changes_nothing() {
    // No free dynamic tag: both are alive in the fixture.
    let (mut w, data) = dynamic_world();
    let ger = data.tag("GER").unwrap();
    let before = totals(&w, ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("start_civil_war = { ideology = communism size = 0.5 }"), ger);
    assert!(w.war.conflicts.civil_wars.is_empty(), "no dynamic tag was free");
    assert_eq!(totals(&w, ger), before, "and nothing was touched");
    assert!(w.countries.dynamic_original.iter().all(|&o| o == NONE));

    // Already in a civil war: a second one cannot start.
    evacuate_into(&mut w, data.tag("D01").unwrap(), ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("start_civil_war = { ideology = communism size = 0.5 }"), ger);
    assert_eq!(w.war.conflicts.civil_wars.len(), 1);
    let revolter = w.war.conflicts.civil_wars[0].revolter;
    let snapshot = both_sides(&w, ger, revolter);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("start_civil_war = { ideology = fascism size = 0.5 }"), ger);
    assert_eq!(w.war.conflicts.civil_wars.len(), 1, "the second start is refused");
    assert_eq!(both_sides(&w, ger, revolter), snapshot, "nothing moved");
    assert_eq!(w.countries.dynamic_original.iter().filter(|&&o| o != NONE).count(), 1, "no second tag was borrowed");
}

#[test]
fn civil_war_triggers_answer_from_the_state() {
    let (mut w, data) = dynamic_world();
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    evacuate_into(&mut w, data.tag("D01").unwrap(), ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("start_civil_war = { ideology = communism size = 0.5 }"), ger);
    let r = w.war.conflicts.civil_wars[0].revolter;

    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_civil_war = yes"), r), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_civil_war = yes"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_civil_war = yes"), pol), Some(false));
    // The dynamic country counts as the country it stands for.
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("original_tag = GER"), r), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("tag = GER"), r), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("original_tag = GER"), ger), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("original_tag = POL"), r), Some(false));
    // `any_country_with_original_tag` finds the revolter, not just GER itself.
    let probe = "any_country_with_original_tag = { original_tag_to_check = GER has_civil_war = yes NOT = { tag = GER } }";
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(probe), pol), Some(true));
    // Civil war targets count as participants on both sides.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_civil_war_target = POL"), ger);
    assert!(in_civil_war(&w, pol));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_civil_war = yes"), pol), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_civil_war_target = POL"), ger);
    assert!(!in_civil_war(&w, pol));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_civil_war = yes"), pol), Some(false));
}

#[test]
fn annexing_the_revolter_hands_everything_back() {
    let (mut w, data) = dynamic_world();
    let ger = data.tag("GER").unwrap();
    evacuate_into(&mut w, data.tag("D01").unwrap(), ger);
    w.equipment.stockpiles[ger as usize] = [100; KINDS];
    w.pools.manpower[ger as usize] = 900_000;
    w.pools.fuel[ger as usize] = 2_000;
    let before = totals(&w, ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("start_civil_war = { ideology = communism size = 0.5 }"), ger);
    let r = w.war.conflicts.civil_wars[0].revolter;
    assert_eq!(both_sides(&w, ger, r).divisions, before.divisions, "the split conserved the army");
    let r_states: Vec<usize> = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == r).collect();

    // The parent wins by annexation.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("annex_country = { target = D01 }"), ger);
    assert!(!w.alive[r as usize]);
    for i in r_states {
        assert_eq!(w.state_owner[i], ger, "the land is back");
    }
    let after = totals(&w, ger);
    assert_eq!(after.divisions, before.divisions, "the army came back as its own, not disbanded");
    assert!(w.divisions.iter().all(|d| d.strength > 0), "no division was zeroed");
    assert_eq!(after.stockpiles, before.stockpiles, "its equipment came back");
    assert_eq!((after.manpower, after.fuel), (before.manpower, before.fuel));

    // The daily step returns the dynamic tag and forgets the war.
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(w.war.conflicts.civil_wars.is_empty(), "the ended war leaves the list");
    assert_eq!(w.countries.dynamic_original[r as usize], NONE, "the dynamic country was given back");
    assert!(w.countries.dynamic_original.iter().all(|&o| o == NONE));
}

#[test]
fn civil_war_inherited_new_template_has_live_and_loaded_combat_cache() {
    let (mut w, data) = dynamic_world();
    let parent = data.tag("GER").unwrap();
    evacuate_into(&mut w, data.tag("D01").unwrap(), parent);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("start_civil_war = { ideology = communism size = 0.5 army_ratio = 0 }"),
        parent,
    );
    let rebel = w.war.conflicts.civil_wars[0].revolter;
    let old_count = w.training_state.templates[parent as usize].len();
    let rebel_count = w.training_state.templates[rebel as usize].len();
    w.experience.army_experience[rebel as usize] = 50_000;
    let mut new_template = DivisionTemplate::standard_infantry();
    new_template.name = "Rebel-only infantry".into();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::CreateTemplate { owner: CountryId(rebel), template: new_template }),
    );
    assert_eq!(w.training_state.templates[rebel as usize].len(), rebel_count + 1);
    let __cap = w.capital[rebel as usize].raw();
    let division = aoww_core::testkit::equipment::new_division(&mut w, CountryId(rebel), __cap, DivisionKind::Infantry, rebel_count as u8);
    let id = division.id;
    w.divisions.push(division);

    assert!(inherit_civil_war_loser(&mut w, parent, rebel));
    assert_eq!(w.training_state.templates[parent as usize].len(), old_count + 1);
    assert_eq!(w.divisions.iter().find(|d| d.id == id).unwrap().template_id as usize, old_count);
    assert_eq!(
        w.countries.template_combat[parent as usize].len(),
        w.training_state.templates[parent as usize].len(),
        "the newly inherited template must be usable before a save/load boundary"
    );
    let mut rebuilt = w.clone();
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut rebuilt, CountryId(parent));
    assert_eq!(w.countries.template_combat[parent as usize], rebuilt.countries.template_combat[parent as usize]);
    let path = save_path("inherited_template_cache");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = dynamic_world();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(w.countries.template_combat[parent as usize], loaded.countries.template_combat[parent as usize]);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

#[test]
fn a_collapsed_revolter_is_inherited_through_the_ai_path() {
    let (mut w, data) = dynamic_world();
    let ger = data.tag("GER").unwrap();
    evacuate_into(&mut w, data.tag("D01").unwrap(), ger);
    w.equipment.stockpiles[ger as usize] = [50; KINDS];
    w.pools.manpower[ger as usize] = 400_000;
    let before = totals(&w, ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("start_civil_war = { ideology = communism size = 0.5 }"), ger);
    let r = w.war.conflicts.civil_wars[0].revolter;

    // The parent overruns the revolter: every province it held changes hands.
    // `check_capitulations` is what `country_ai` (and so `step_day`) runs; it
    // is called directly here so no combat runs between the setup and the
    // assertion.
    for p in 0..w.controller.len() {
        if w.controller[p] == r {
            w.controller[p] = aoww_types::CountryId(ger);
        }
    }
    check_capitulations(&mut w);
    assert!(!w.alive[r as usize], "the revolter capitulated");
    let after = totals(&w, ger);
    assert_eq!(after.divisions, before.divisions, "the AI path inherits the army too");
    assert!(w.divisions.iter().all(|d| d.strength > 0), "nobody was zeroed");
    assert_eq!(after.stockpiles, before.stockpiles, "the stores came home as its own");
    assert_eq!(after.manpower, before.manpower);
    // The daily tick that follows forgets the war and frees the tag.
    tick_civil_wars(&mut w);
    assert!(w.war.conflicts.civil_wars.is_empty());
    assert_eq!(w.countries.dynamic_original[r as usize], NONE);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn civil_war_named_stock_and_captured_models_split_and_return_without_new_ids() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
    let parent = data.tag("GER").unwrap();
    let rebel = free_dynamic_country(&w).expect("native dynamic country slot");
    let p = parent as usize;
    let mut ids = Vec::new();
    for name in ["Civil model A", "Civil model B"] {
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!(
                "create_equipment_variant = {{ name = \"{name}\" type = light_tank_chassis_1 allow_without_tech = yes modules = {{ main_armament_slot = tank_small_cannon }} }}"
            )),
            parent,
        );
        ids.push(w.equipment.equipment_designs[p].last().unwrap().id);
    }
    let [a, b] = [ids[0], ids[1]];
    w.equipment.named_inventory.stock[p] = Default::default();
    w.equipment.named_inventory.captured[p] = Default::default();
    w.equipment.stockpiles[p][3] = 0;
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(parent),
        CountryId(parent),
        "light_tank_chassis_1",
        "Civil model A",
        4,
    )
    .unwrap();
    aoww_core::sim::equipment_inventory::change_named_stock(
        &mut w,
        CountryId(parent),
        CountryId(parent),
        "light_tank_chassis_1",
        "Civil model B",
        2,
    )
    .unwrap();
    let (taken, issued) = draw_equipment_named(&mut w, p, 3, 1, false);
    assert_eq!(taken, 1);
    assert_eq!(issued.count(a), 1);
    w.equipment.stockpiles[p][3] += 2; // Seven unissued tanks: five named and two anonymous.
    w.equipment.captured[p][3] = 3;
    w.equipment.named_inventory.captured[p].0.extend([(a, 2), (b, 1)]);
    let __cap = w.capital[p].raw();
    let division = aoww_core::testkit::equipment::new_division(&mut w, CountryId(parent), __cap, DivisionKind::Armor, 2);
    let division_id = division.id;
    w.divisions.push(division);
    let assigned_before = w.equipment.named_inventory.divisions.len();
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, division_id, FULL, issued);
    w.training_state.templates[p][0].foreign_equipment = true;
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));

    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("start_civil_war = { ideology = communism size = 0.5 army_ratio = 1 }"),
        parent,
    );
    assert_eq!(w.war.conflicts.civil_wars[0].revolter, rebel);
    let r = rebel as usize;
    assert_eq!((w.equipment.stockpiles[p][3], w.equipment.stockpiles[r][3]), (3, 4));
    assert_eq!((w.equipment.captured[p][3], w.equipment.captured[r][3]), (1, 2));
    assert_eq!((w.equipment.named_inventory.stock[p].count(a), w.equipment.named_inventory.stock[p].count(b)), (1, 1));
    assert_eq!((w.equipment.named_inventory.stock[r].count(a), w.equipment.named_inventory.stock[r].count(b)), (2, 1));
    assert_eq!((w.equipment.named_inventory.captured[p].count(a), w.equipment.named_inventory.captured[p].count(b)), (1, 0));
    assert_eq!((w.equipment.named_inventory.captured[r].count(a), w.equipment.named_inventory.captured[r].count(b)), (1, 1));
    assert_eq!(w.equipment.named_inventory.divisions[&division_id].lots.count(a), 1);
    assert_eq!(w.equipment.named_inventory.divisions.len(), assigned_before + 1, "division equipment keeps its global assignment ID");
    assert_eq!(w.divisions.iter().find(|d| d.id == division_id).unwrap().owner, rebel);
    assert!(w.training_state.templates[p][0].foreign_equipment && w.training_state.templates[r][0].foreign_equipment);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    assert_eq!(
        w.countries.template_combat[r].len(),
        w.training_state.templates[r].len(),
        "the new country's copied templates have combat cache before saving"
    );
    assert!(w.countries.template_combat[r].iter().any(Option::is_some));
    assert!(
        w.countries.line_costs[r].iter().flatten().any(|&cost| cost > 0),
        "native equipment gives the copied country's production cost cache a nonzero value"
    );
    let mut rebuilt = w.clone();
    refresh_line_costs_of(&mut rebuilt, rebel);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut rebuilt, CountryId(rebel));
    assert_eq!(w.countries.line_costs[r], rebuilt.countries.line_costs[r]);
    assert_eq!(w.countries.template_combat[r], rebuilt.countries.template_combat[r]);

    let path = save_path("civil_named_split");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut resumed = w.clone();
    resumed.equipment.named_inventory.stock[r] = Default::default();
    resumed.equipment.named_inventory.captured[r] = Default::default();
    aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
    assert_eq!(w.countries.line_costs[r], resumed.countries.line_costs[r]);
    assert_eq!(w.countries.template_combat[r], resumed.countries.template_combat[r]);
    let mut uninterrupted = w.clone();
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| {
        aoww_core::sim::world_day::step_day(&mut uninterrupted);
    });
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| {
        aoww_core::sim::world_day::step_day(&mut resumed);
    });
    assert_valid_civil_aviation(&uninterrupted, "native named split one-thread continuation");
    assert_valid_civil_aviation(&resumed, "native named split eight-thread continuation");
    assert_eq!(
        aoww_core::testkit::world_bytes(&uninterrupted),
        aoww_core::testkit::world_bytes(&resumed),
        "named split stock must continue identically after loading on a different thread count"
    );

    assert!(inherit_civil_war_loser(&mut w, parent, rebel));
    assert_eq!((w.equipment.stockpiles[p][3], w.equipment.captured[p][3]), (7, 3));
    assert_eq!((w.equipment.named_inventory.stock[p].count(a), w.equipment.named_inventory.stock[p].count(b)), (3, 2));
    assert_eq!((w.equipment.named_inventory.captured[p].count(a), w.equipment.named_inventory.captured[p].count(b)), (2, 1));
    assert!(w.equipment.named_inventory.stock[r].0.is_empty() && w.equipment.named_inventory.captured[r].0.is_empty());
    assert_eq!(w.equipment.named_inventory.divisions.len(), assigned_before + 1);
    assert_eq!(w.equipment.named_inventory.divisions[&division_id].lots.count(a), 1);
    assert_eq!(w.divisions.iter().find(|d| d.id == division_id).unwrap().owner, parent);
    assert!(w.training_state.templates[p][0].foreign_equipment);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    let path = save_path("civil_named_inherit");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.equipment.named_inventory.stock[p] = Default::default();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

#[test]
fn civil_war_state_survives_a_save() {
    let (mut w, data) = dynamic_world();
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    evacuate_into(&mut w, data.tag("D01").unwrap(), ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("start_civil_war = { ideology = communism size = 0.5 }"), ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_civil_war_target = POL"), ger);
    assert_eq!(w.war.conflicts.civil_war_targets, vec![(ger.min(pol), ger.max(pol))], "the target pair was recorded");
    aoww_core::sim::world_day::step_day(&mut w);
    assert_valid_civil_aviation(&w, "synthetic civil-war daily continuation");
    let path = save_path("civil_war");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = dynamic_world();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(loaded.war.conflicts.civil_wars, w.war.conflicts.civil_wars, "the running wars come back");
    assert_eq!(loaded.war.conflicts.civil_war_targets, w.war.conflicts.civil_war_targets);
    assert_eq!(loaded.countries.dynamic_original, w.countries.dynamic_original);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w), "the whole world comes back");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn start_civil_war_from_the_real_1936_data() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let before_states = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == ger).count();
    let before_divisions = w.divisions.iter().filter(|d| d.owner == ger).count();
    let before_manpower = w.pools.manpower[ger as usize];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("start_civil_war = { ideology = communism size = 0.25 }"), ger);
    assert_eq!(w.war.conflicts.civil_wars.len(), 1, "the real Germany can split");
    let r = w.war.conflicts.civil_wars[0].revolter;
    let tag = w.st.tags[r as usize].to_owned();
    assert!(tag.starts_with('D') && tag.len() == 3, "the revolter is a dynamic tag: {tag}");
    assert_eq!(w.countries.dynamic_original[r as usize], ger);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("original_tag = GER"), r), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_civil_war = yes"), ger), Some(true));
    let states = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == r).count();
    assert!(states > 0 && states < before_states, "part of Germany went: {states} of {before_states}");
    let divisions = w.divisions.iter().filter(|d| d.owner == r).count();
    assert_eq!(divisions + w.divisions.iter().filter(|d| d.owner == ger).count(), before_divisions, "the army is conserved");
    assert_eq!(w.pools.manpower[ger as usize] + w.pools.manpower[r as usize], before_manpower, "the manpower is conserved");
    assert!(w.wars.at_war(ger, r));

    // A save made mid-war comes back with the war.
    let path = save_path("civil_war_real");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let Some((mut loaded, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(loaded.war.conflicts.civil_wars, w.war.conflicts.civil_wars);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
}

#[test]
fn create_dynamic_country_makes_a_country_that_stands_for_its_original() {
    let (mut w, data) = dynamic_world();
    let ger = data.tag("GER").unwrap();
    evacuate_into(&mut w, data.tag("D01").unwrap(), ger);
    // The effect runs its child block on the new country.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_dynamic_country = { original_tag = GER add_political_power = 50 }"),
        ger,
    );
    let created =
        (0..w.st.n_countries as u16).find(|&c| w.countries.dynamic_original[c as usize] == ger).expect("a dynamic country was made");
    assert!(w.alive[created as usize]);
    assert_eq!(w.politics.political_power[created as usize], 5_000, "the child effects ran on it (PP is stored in hundredths)");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("original_tag = GER"), created), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("tag = GER"), created), Some(false));

    // With no free tag left (D02 still owns its band), the effect does nothing.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_dynamic_country = { original_tag = GER add_political_power = 10 }"),
        ger,
    );
    let borrowed = (0..w.st.n_countries as u16).filter(|&c| w.countries.dynamic_original[c as usize] != NONE).count();
    assert_eq!(borrowed, 1, "only the first dynamic country exists");
}

#[test]
fn dynamic_tag_reuse_across_ger_and_pol_clears_all_country_domains() {
    let (mut w, data) = dynamic_world();
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let d = data.tag("D01").unwrap();
    let i = d as usize;
    evacuate_into(&mut w, d, ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_dynamic_country = { original_tag = GER }"), ger);
    assert_eq!(w.countries.dynamic_original[i], ger);
    w.buildings.offsite_buildings[i] = [19, 23, 29];
    w.script_vars.flags[i].insert("old_ger_flag".into());
    w.script_vars.country_vars[i].insert("old_ger_var".into(), 123.0);
    w.focus.manual[i] = true;
    w.production.build_manual[i] = true;
    w.training_state.recruit_manual[i] = true;
    w.commerce.trade.trade_manual[i] = true;
    w.research.tech_manual[i] = true;
    w.production.production_manual[i] = true;
    w.experience.command_power[i] = 999;
    w.experience.army_experience[i] = 888;
    w.occupation.garrison_manpower[i] = 777;
    aoww_core::testkit::scenarios::set_state_core(&mut w, 0, CountryId(d), true);
    w.state_grid.state_claims[0].push(d);
    w.diplomacy.military_access.push((pol, d));
    w.script_vars.event_targets.push((0, "old_country".into(), d as u32));
    w.diplomacy.guarantees[pol as usize].push(d);
    w.diplomacy.subjects.overlord[pol as usize] = Some(d);
    aoww_core::sim::operative_recruitment::create_operative_leader(
        &mut w,
        CountryId(d),
        &script("name = RetiredCandidate bypass_recruitment = no"),
    )
    .unwrap();
    aoww_core::sim::operative_recruitment::create_operative_leader(
        &mut w,
        CountryId(pol),
        &script("name = SurvivingCandidate bypass_recruitment = no"),
    )
    .unwrap();
    let recruitment_before = w.intel.recruitment.snapshot();
    let ships_before = (w.naval.runtime.next_ship_id(), w.naval.runtime.next_fleet_id());
    let pol_mp = w.pools.manpower[pol as usize];
    let pol_stock = w.equipment.stockpiles[pol as usize];
    w.training_state.training[pol as usize].push(Training {
        template_id: 0,
        started: true,
        colonial_from: Some(d),
        subject_manpower: 1000,
        equipment: [3; KINDS],
        ..Default::default()
    });
    let mp = w.training_state.templates[pol as usize][0].manpower_cost_from(&w.st.unit_data);
    let path = save_path("dynamic_first_borrow");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut first, _) = dynamic_world();
    aoww_core::sim::save_state::load_from(&mut first, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&first));
    // Retire while the invested foreign training unit remains in progress.
    w.alive[i] = false;
    tick_civil_wars(&mut w);
    assert_eq!(w.countries.dynamic_original[i], NONE);
    let recruits = w.intel.recruitment.snapshot();
    assert_eq!(recruits.pool.next_candidate_id, recruitment_before.pool.next_candidate_id);
    assert_eq!(recruits.next_operative_id, recruitment_before.next_operative_id);
    assert!(recruits.pool.entries.iter().all(|entry| entry.country != d));
    assert_eq!(recruits.pool.entries.iter().filter(|entry| entry.country == pol).count(), 1);
    assert_eq!((w.naval.runtime.next_ship_id(), w.naval.runtime.next_fleet_id()), ships_before);
    assert_eq!(w.buildings.offsite_buildings[i], [0; 3]);
    assert!(!w.state_grid.state_cores.iter().any(|xs| xs.contains(&d)));
    assert!(!w.state_grid.state_claims.iter().any(|xs| xs.contains(&d)));
    assert!(!w.diplomacy.military_access.iter().any(|&(a, b)| a == d || b == d));
    assert!(w.script_vars.event_targets.iter().all(|&(kind, _, owner)| kind != 0 || owner != d as u32));
    assert!(w.diplomacy.guarantees[pol as usize].is_empty());
    assert_eq!(w.diplomacy.subjects.overlord[pol as usize], None);
    let training = &w.training_state.training[pol as usize][0];
    assert_eq!(training.colonial_from, None);
    assert_eq!(training.subject_manpower, 0);
    assert_eq!(training.equipment, [3; KINDS]);
    assert_eq!(w.pools.manpower[pol as usize], pol_mp);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_dynamic_country = { original_tag = POL }"), pol);
    assert_eq!(w.countries.dynamic_original[i], pol);
    assert!(w.script_vars.flags[i].is_empty() && w.script_vars.country_vars[i].is_empty());
    assert_eq!(w.buildings.offsite_buildings[i], [0; 3]);
    assert_eq!((w.experience.army_experience[i], w.experience.command_power[i], w.occupation.garrison_manpower[i]), (0, 0, 0));
    assert!(
        !w.focus.manual[i]
            && !w.production.build_manual[i]
            && !w.training_state.recruit_manual[i]
            && !w.commerce.trade.trade_manual[i]
            && !w.research.tech_manual[i]
            && !w.production.production_manual[i]
    );
    let d_mp = w.pools.manpower[i];
    cancel_training_at(&mut w, pol as usize, 0);
    assert!(w.training_state.training[pol as usize].is_empty());
    assert_eq!(w.pools.manpower[i], d_mp, "old colonial manpower cannot reach new POL-derived D01");
    assert_eq!(w.pools.manpower[pol as usize], pol_mp + mp);
    assert_eq!(w.equipment.stockpiles[pol as usize], pol_stock.map(|q| q + 3));
    let path = save_path("dynamic_reuse");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = dynamic_world();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    for (threads, world) in [(1, &mut w), (8, &mut loaded)] {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            for _ in 0..3 {
                aoww_core::sim::world_day::step_day(world);
            }
        });
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
}

#[test]
fn civil_war_preserves_active_sea_paths_and_reserves_their_hulls() {
    let data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL", "D01", "D02"], 2, 2);
    let mut w = aoww_core::sim::new_world(std::sync::Arc::new(aoww_core::testkit::grid_map(12, 7, 1)), &data, WarMode::None, 1.0);
    let ger = data.tag("GER").unwrap();
    let rebel = data.tag("D01").unwrap();
    evacuate_into(&mut w, rebel, ger);
    evacuate_into(&mut w, data.tag("D02").unwrap(), ger);
    let coasts: Vec<_> =
        (0..w.controller.len()).filter(|&p| w.controller[p] == ger && w.st.map.defs[p].coastal).map(|p| p as u32).collect();
    let from = coasts[0];
    let target = coasts[coasts.len() - 1];
    let ids: Vec<_> = w
        .divisions
        .iter_mut()
        .filter(|d| d.owner == ger)
        .take(2)
        .map(|d| {
            d.loc = from;
            d.strength = FULL;
            d.org = FULL;
            d.id
        })
        .collect();
    assert_eq!(ids.len(), 2);
    w.pools.convoys[ger as usize] = 100;
    for &id in &ids {
        let s = Sailing { division: id, owner: ger, target, arrive_day: 100, convoys: 40 };
        w.naval.sailing_routes.insert(id, sailing_route(&w, &s).unwrap());
        w.logistics.transit.sailings.push(s);
    }
    let paths = w.naval.sailing_routes.clone();
    let effect = script("start_civil_war = { ideology = democratic size = 0.5 army_ratio = 1 navy_ratio = 0 }");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &effect, ger);
    assert!(w.alive[rebel as usize]);
    assert_eq!(w.pools.convoys[ger as usize] + w.pools.convoys[rebel as usize], 100);
    for s in &w.logistics.transit.sailings {
        assert_eq!(s.owner, w.divisions.iter().find(|d| d.id == s.division).unwrap().owner);
        assert_eq!(s.arrive_day, 100);
    }
    assert!(w.logistics.transit.sailings.iter().all(|s| s.owner == rebel));
    assert_eq!(w.pools.convoys[rebel as usize], 80);
    assert_eq!(w.naval.sailing_routes, paths);
    assert!(
        aoww_core::sim::naval_invasion::free_convoys(&w, CountryId(ger)) >= 0
            && aoww_core::sim::naval_invasion::free_convoys(&w, CountryId(rebel)) >= 0
    );
    let path = aoww_core::testkit::TempSave::new("civil-sea");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
}
