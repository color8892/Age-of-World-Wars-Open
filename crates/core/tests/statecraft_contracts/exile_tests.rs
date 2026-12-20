//! Governments in exile: scripts, triggers, daily legitimacy, reinstatement and saves.
use aoww_core::sim::Division;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::KINDS;
use aoww_core::sim::World;
use aoww_core::sim::exile::EquipExileError;
use aoww_core::sim::exile::ReinstateExileError;
use aoww_core::testkit::scenarios::cleanup_and_recruit;
use aoww_core::testkit::scenarios::deployment_capital;
use aoww_core::testkit::scenarios::economy_raw;
use aoww_core::testkit::scenarios::exile_deployment_training_cap;
use aoww_core::testkit::scenarios::exile_equipment_gap;
use aoww_core::testkit::scenarios::gie_host_factories;
use aoww_core::testkit::scenarios::grant_exile_army_leader;
use aoww_core::testkit::scenarios::leader_level;
use aoww_core::testkit::scenarios::record_peace_capture;
use aoww_core::testkit::scenarios::settle_peace_combat_credit;
use aoww_sim_politics::exile::ai_infantry_cost;
use aoww_sim_politics::exile::exile_manpower_gain;
use aoww_sim_politics::exile::gie_starting_legitimacy;
use aoww_world::province_has_core;
use std::sync::Arc;

use aoww_core::testkit::script;

const GER: u16 = 0;
const POL: u16 = 1;

#[test]
fn exile_native_experience_rules_reach_actual_new_units_and_keep_nationality() {
    let mut w = exiled_world(80);
    let df = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    df.gie_exile_troops_deploy_training_max_level = 1;
    df.gie_exile_air_start_experience = 3;
    df.min_division_deployment_training = 0.5;
    let p = w.capital[GER as usize];
    let exile = aoww_core::testkit::equipment::new_division(&mut w, CountryId(POL), p.raw(), DivisionKind::Infantry, 0);
    let normal = aoww_core::testkit::equipment::new_division(&mut w, CountryId(GER), p.raw(), DivisionKind::Infantry, 0);
    assert_eq!(exile.owner, POL);
    assert!(exile.exp < normal.exp);
    assert_eq!(exile.exp, exile_deployment_training_cap(&w, CountryId(POL)));
    let wing = new_wing(&mut w, CountryId(POL), 0, AirWingType::Fighter, 10);
    w.air.wings.push(wing);
    assert_eq!(wing.owner, POL);
    assert_eq!(aoww_core::sim::air_training::air_wing_level(&w, wing.id), 3);
    let host = new_wing(&mut w, CountryId(GER), 0, AirWingType::Fighter, 10);
    w.air.wings.push(host);
    assert_eq!(aoww_core::sim::air_training::air_wing_level(&w, host.id), 0, "ordinary host wing does not impersonate exile nationality");
}

fn exiled_world(legitimacy: u32) -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("become_exiled_in = {{ target = GER legitimacy = {legitimacy} }}")),
        POL,
    );
    w
}

fn check(w: &World, text: &str, c: u16) -> Option<bool> {
    aoww_core::script::conditions::trigger(w, &script(text), c)
}

use aoww_core::testkit::encode_world as encode;

use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::FULL;
use aoww_core::sim::WarContribution;
use aoww_core::sim::WarMode;
use aoww_core::sim::peace;
use aoww_core::testkit::decode_world as decode;
use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::new_wing;

#[test]
fn scripts_exile_a_government_and_the_triggers_see_it() {
    let (w0, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(check(&w0, "is_government_in_exile = yes", POL), Some(false));
    assert_eq!(check(&w0, "has_legitimacy < 1", POL), Some(true), "no exile, no legitimacy");
    let mut w = exiled_world(35);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, POL), Some(GER));
    assert_eq!(aoww_core::sim::exile::legitimacy(&w, POL), 35.0);
    assert_eq!(check(&w, "is_government_in_exile = yes", POL), Some(true));
    assert_eq!(check(&w, "is_government_in_exile = no", GER), Some(true));
    assert_eq!(check(&w, "has_legitimacy > 30", POL), Some(true));
    assert_eq!(check(&w, "has_legitimacy > 40", POL), Some(false));
    assert_eq!(check(&w, "is_exile_host = yes", GER), Some(true));
    assert_eq!(check(&w, "is_hosting_exile = POL", GER), Some(true));
    assert_eq!(check(&w, "is_hosting_exile = GER", POL), Some(false));
    // Legitimacy stays within 0..GIE_MAX_LEGITIMACY.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_legitimacy = 80"), POL);
    assert_eq!(aoww_core::sim::exile::legitimacy(&w, POL), 100.0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_legitimacy = -150"), POL);
    assert_eq!(aoww_core::sim::exile::legitimacy(&w, POL), 0.0);
    // Refused: the host itself, an exile as host, legitimacy for a country not in exile.
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("become_exiled_in = { target = POL legitimacy = 50 }"), GER);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_legitimacy = 10"), GER);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("become_exiled_in = { target = POL }"), POL);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("end_exile = yes"), POL);
    assert_eq!((aoww_core::sim::exile::exile_host(&w, POL), aoww_core::sim::exile::legitimacy(&w, POL)), (None, 0.0));
    assert_eq!(check(&w, "is_exile_host = yes", GER), Some(false));
}

#[test]
fn legitimacy_moves_daily_and_a_liberated_exile_is_reinstated() {
    // Poland still holds all its land: liberated, so legitimacy falls 1.5 a day and the
    // government returns at 0.
    let mut w = exiled_world(3);
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(aoww_core::sim::exile::legitimacy(&w, POL), 1.5);
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, POL), None, "reinstated at 0");

    // Without land: only the modifiers move it; gains are scaled by legitimacy_gain_factor.
    let mut w = exiled_world(10);
    for i in 0..w.st.states.len() {
        if w.state_owner[i] == POL {
            w.state_owner[i] = aoww_types::CountryId(GER);
        }
    }
    w.countries.country_mods[POL as usize].legitimacy_daily = 0.5;
    w.countries.country_mods[POL as usize].legitimacy_gain_factor = 0.2;
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert!((aoww_core::sim::exile::legitimacy(&w, POL) - 10.6).abs() < 1e-9, "{}", aoww_core::sim::exile::legitimacy(&w, POL));
    w.countries.country_mods[POL as usize].legitimacy_daily = -1.0;
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert!(
        (aoww_core::sim::exile::legitimacy(&w, POL) - 9.6).abs() < 1e-9,
        "losses are not scaled: {}",
        aoww_core::sim::exile::legitimacy(&w, POL)
    );
    assert_eq!(aoww_core::sim::exile::exile_host(&w, POL), Some(GER), "not liberated, still in exile");
    // The host falls: the exile ends.
    w.alive[GER as usize] = false;
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, POL), None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_exile_decisions_become_decidable() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    assert_eq!((w.st.defines.gie_max_legitimacy, w.st.defines.gie_liberated_daily_legitimacy), (100.0, -1.5));
    let (nor, eng) = (data.tag("NOR").unwrap(), data.tag("ENG").unwrap());
    // NOR.txt: `become_exiled_in = { target = ENG legitimacy = 100 }`.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("become_exiled_in = { target = ENG legitimacy = 100 }"), nor);
    assert_eq!((aoww_core::sim::exile::exile_host(&w, nor), aoww_core::sim::exile::legitimacy(&w, nor)), (Some(eng), 100.0));
    // Every decision whose `available` asks for legitimacy is now decidable for Norway or not
    // blocked by an unknown legitimacy check.
    let gated: Vec<_> =
        w.st.decision_data
            .decisions
            .iter()
            .filter_map(|d| d.available.clone().filter(|s| s.items.iter().any(|i| i.key.as_deref() == Some("has_legitimacy"))))
            .collect();
    assert!(!gated.is_empty(), "exile decisions gated by legitimacy");
    for s in &gated {
        let only_legitimacy =
            aoww_core::pdx::Script { items: s.items.iter().filter(|i| i.key.as_deref() == Some("has_legitimacy")).cloned().collect() };
        assert!(aoww_core::script::conditions::trigger(&w, &only_legitimacy, nor).is_some());
    }
    // Norway holds its land at the start, so it counts as liberated and loses 1.5 a day.
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(aoww_core::sim::exile::legitimacy(&w, nor), 98.5);
}

// Capitulation into exile: GER fights FRA, ENG and USA; the three share ENG's faction.
const TAGS4: [&str; 4] = ["GER", "FRA", "ENG", "USA"];
const FRA: u16 = 1;
const ENG: u16 = 2;
const USA: u16 = 3;

fn war_world() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &TAGS4, 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    for c in [FRA, ENG, USA] {
        w.diplomacy.factions.leader[c as usize] = Some(ENG);
        declare_war(&mut w, CountryId(GER), CountryId(c));
    }
    w
}

/// Germany takes control of everything France holds, so France collapses.
fn overrun_france(w: &mut World) {
    for c in w.controller.iter_mut() {
        if *c == FRA {
            *c = aoww_types::CountryId(GER);
        }
    }
}

/// Runs the daily exile tick until the escaping divisions' transfer is over.
fn arrive(w: &mut World) {
    let until = w.people.exile.escapes.iter().map(|e| e.arrives).max().unwrap_or(w.day);
    while w.day < until {
        w.day += 1;
        aoww_core::testkit::scenarios::tick_exiles(w);
    }
}

fn add_divisions(w: &mut World, owner: u16, n: usize) {
    let loc = w.capital[owner as usize];
    for _ in 0..n {
        let d = aoww_core::testkit::equipment::new_division(w, CountryId(owner), loc.raw(), DivisionKind::Infantry, 0);
        w.divisions.push(d);
    }
}

#[test]
fn a_capitulating_faction_member_goes_into_exile_with_its_faction_leader() {
    let mut w = war_world();
    w.day = 700;
    w.war.war_since[FRA as usize] = 0; // 100 weeks of war: legitimacy 100 (no contribution recorded)
    let fra_states: Vec<usize> = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == FRA).collect();
    w.divisions.retain(|d| d.owner != FRA);
    add_divisions(&mut w, FRA, 20);
    w.equipment.stockpiles[FRA as usize][0] = 1000;
    let ger_captured = w.equipment.captured[GER as usize][0];
    overrun_france(&mut w);
    check_capitulations(&mut w);
    assert!(w.alive[FRA as usize], "France survives as a government in exile");
    assert_eq!((aoww_core::sim::exile::exile_host(&w, FRA), aoww_core::sim::exile::legitimacy(&w, FRA)), (Some(ENG), 100.0));
    assert!(w.wars.at_war(FRA, GER), "the exile stays in the war");
    assert!(
        fra_states.iter().all(|&i| w.state_owner[i] == FRA && aoww_core::sim::world_map_state::state_holder(&w, i) == GER),
        "occupied, not annexed"
    );
    assert_eq!(w.capital[FRA as usize], u32::MAX);
    // 10% of the stockpile stays; the rest goes to Germany's captured pool.
    assert_eq!(w.equipment.stockpiles[FRA as usize][0], 100);
    assert!(w.equipment.captured[GER as usize][0] >= ger_captured + 900);
    // 10% of 20 divisions escape to London; the others are destroyed.
    assert!(w.divisions.iter().all(|d| d.owner != FRA || d.strength == 0), "the escapees are on their way");
    assert_eq!(w.people.exile.escapes.len(), 2);
    arrive(&mut w);
    let alive: Vec<_> = w.divisions.iter().filter(|d| d.owner == FRA && d.strength > 0).collect();
    assert_eq!(alive.len(), 2);
    assert!(alive.iter().all(|d| d.loc == w.capital[ENG as usize]));
    // The next check leaves the exile alone.
    check_capitulations(&mut w);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, FRA), Some(ENG));
}

#[test]
fn starting_legitimacy_follows_contribution_and_war_length() {
    let mut w = war_world();
    w.day = 70;
    w.war.war_since[FRA as usize] = 0;
    assert_eq!(gie_starting_legitimacy(&w, FRA, &[GER]), 10.0, "ten weeks, no contribution");
    // France earned a quarter of its side's contribution against Germany: +12.5.
    w.war.war_contribution = vec![
        WarContribution { actor: FRA, enemy: GER, score: 1.0 },
        WarContribution { actor: ENG, enemy: GER, score: 3.0 },
        WarContribution { actor: GER, enemy: FRA, score: 9.0 },
    ];
    assert!((gie_starting_legitimacy(&w, FRA, &[GER]) - 22.5).abs() < 1e-9);
    // Below GIE_CAPITULATE_MIN_LEGIT_FOR_TRANSFER nothing is kept and nobody escapes.
    let mut w = war_world();
    w.day = 14; // two weeks: legitimacy 2
    w.war.war_since[FRA as usize] = 0;
    w.equipment.stockpiles[FRA as usize][0] = 1000;
    add_divisions(&mut w, FRA, 20);
    overrun_france(&mut w);
    check_capitulations(&mut w);
    assert_eq!((aoww_core::sim::exile::exile_host(&w, FRA), aoww_core::sim::exile::legitimacy(&w, FRA)), (Some(ENG), 2.0));
    assert_eq!(w.equipment.stockpiles[FRA as usize][0], 0);
    assert!(w.divisions.iter().all(|d| d.owner != FRA || d.strength == 0));
}

#[test]
fn hosts_are_faction_partners_still_fighting() {
    // The faction leader first; without it, the partner with the most contribution.
    let mut w = war_world();
    assert_eq!(aoww_core::testkit::scenarios::gie_host_for(&w, FRA, &[GER]), Some(ENG));
    w.wars.end(GER, ENG);
    w.war.war_contribution = vec![WarContribution { actor: USA, enemy: GER, score: 5.0 }];
    assert_eq!(aoww_core::testkit::scenarios::gie_host_for(&w, FRA, &[GER]), Some(USA), "the leader no longer fights Germany");
    // Outside a faction, a guarantor fighting the same enemy hosts before other co-belligerents.
    let mut w = war_world();
    w.diplomacy.factions.leader[FRA as usize] = None;
    w.war.war_contribution = vec![WarContribution { actor: ENG, enemy: GER, score: 5.0 }];
    assert_eq!(aoww_core::testkit::scenarios::gie_host_for(&w, FRA, &[GER]), Some(ENG), "the co-belligerent with the most contribution");
    w.diplomacy.guarantees[USA as usize].push(FRA);
    assert_eq!(aoww_core::testkit::scenarios::gie_host_for(&w, FRA, &[GER]), Some(USA), "a guarantor outranks contribution");
    w.diplomacy.factions.leader[FRA as usize] = Some(ENG);
    assert_eq!(aoww_core::testkit::scenarios::gie_host_for(&w, FRA, &[GER]), Some(ENG), "the faction outranks a guarantor");
    // France's own subject never hosts it.
    let mut w = war_world();
    w.diplomacy.factions.leader[FRA as usize] = None;
    w.diplomacy.subjects.overlord[ENG as usize] = Some(FRA);
    w.wars.end(GER, USA);
    assert_eq!(aoww_core::testkit::scenarios::gie_host_for(&w, FRA, &[GER]), None);
    // A plain co-belligerent must fight the main occupier, not just another of the enemies.
    let mut w = war_world();
    w.diplomacy.factions.leader[FRA as usize] = None;
    w.wars.end(GER, ENG);
    w.wars.end(GER, USA);
    declare_war(&mut w, CountryId(ENG), CountryId(USA)); // ENG fights USA; USA becomes France's enemy too
    declare_war(&mut w, CountryId(USA), CountryId(FRA));
    overrun_france(&mut w); // but Germany holds France
    assert_eq!(aoww_core::testkit::scenarios::gie_host_for(&w, FRA, &[GER, USA]), None, "Britain fights only a minor enemy");
    // Nobody else fighting Germany: the old annexation applies.
    let mut w = war_world();
    w.diplomacy.factions.leader[FRA as usize] = None;
    w.wars.end(GER, ENG);
    w.wars.end(GER, USA);
    let fra_states: Vec<usize> = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == FRA).collect();
    overrun_france(&mut w);
    check_capitulations(&mut w);
    assert!(!w.alive[FRA as usize], "annexed");
    assert_eq!(aoww_core::sim::exile::exile_host(&w, FRA), None);
    assert!(fra_states.iter().all(|&i| w.state_owner[i] == GER));
}

#[test]
fn an_exile_moves_on_when_its_host_falls_and_is_annexed_without_one() {
    let mut w = war_world();
    overrun_france(&mut w);
    check_capitulations(&mut w);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, FRA), Some(ENG));
    // Britain falls; America, still fighting in the faction, takes France in.
    w.alive[ENG as usize] = false;
    w.wars.end_all(ENG);
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, FRA), Some(USA));
    // America falls too: no host is left, so France leaves exile and the next check annexes it.
    w.alive[USA as usize] = false;
    w.wars.end_all(USA);
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, FRA), None);
    check_capitulations(&mut w);
    assert!(!w.alive[FRA as usize]);
}

fn real_france_exile_world() -> Option<(World, u16, u16, Vec<u32>)> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let d = &w.st.defines;
    assert_eq!(
        (
            d.gie_legitimacy_per_contribution,
            d.gie_legitimacy_per_war_week,
            d.gie_stockpile_transfer_max,
            d.gie_stockpile_transfer_min_legitimacy,
            d.gie_escaping_divisions_ratio
        ),
        (0.5, 1.0, 0.1, 5.0, 0.1)
    );
    let (ger, fra, eng) = (data.tag("GER").unwrap(), data.tag("FRA").unwrap(), data.tag("ENG").unwrap());
    w.diplomacy.factions.leader[fra as usize] = Some(eng);
    w.diplomacy.factions.leader[eng as usize] = Some(eng);
    declare_war(&mut w, CountryId(ger), CountryId(fra));
    declare_war(&mut w, CountryId(ger), CountryId(eng));
    w.day = 420;
    w.war.war_since[fra as usize] = 0; // 60 weeks
    let fra_states: Vec<usize> = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == fra).collect();
    let fielded = w.divisions.iter().filter(|x| x.owner == fra && x.strength > 0).count();
    for c in w.controller.iter_mut() {
        if *c == fra {
            *c = aoww_types::CountryId(ger);
        }
    }
    check_capitulations(&mut w);
    assert_eq!((aoww_core::sim::exile::exile_host(&w, fra), aoww_core::sim::exile::legitimacy(&w, fra)), (Some(eng), 60.0));
    assert!(w.alive[fra as usize] && w.wars.at_war(fra, ger));
    assert!(fra_states.iter().all(|&i| w.state_owner[i] == fra), "France keeps legal ownership");
    let escaped = (fielded as f64 * 0.1 * 0.6).floor() as usize;
    assert_eq!(w.people.exile.escapes.len(), escaped, "GIE_ESCAPING_DIVISIONS_AMOUNT_RATIO x legitimacy");
    assert!(w.people.exile.escapes.iter().all(|e| e.arrives == 420 + 30), "GIE_ESCAPING_DIVISIONS_TRANSFER_DAYS");
    let ids: Vec<u32> = w.people.exile.escapes.iter().map(|e| e.division.id).collect();
    Some((w, fra, eng, ids))
}

/// Make recruitment a funded component check, independent of the host's wartime economy.
fn fund_one_exile_infantry_division(w: &mut World, exile: u16, host: u16) {
    let (_, manpower) = ai_infantry_cost(w, exile as usize);
    w.people.exile.veteran_manpower[exile as usize] = w.people.exile.veteran_manpower[exile as usize].max(manpower);
    let gap = exile_equipment_gap(w, exile);
    let (reserve, _) = ai_infantry_cost(w, host as usize);
    for k in 0..KINDS {
        w.equipment.stockpiles[host as usize][k] = w.equipment.stockpiles[host as usize][k].max(gap[k] + reserve[k]);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn real_france_exile_recruitment_requires_veterans_and_host_equipment() {
    let Some((mut w, fra, eng, ids)) = real_france_exile_world() else { return };
    let (f, h) = (fra as usize, eng as usize);
    let (kit, manpower) = ai_infantry_cost(&w, f);
    let (reserve, _) = ai_infantry_cost(&w, h);
    let daily = exile_manpower_gain(&w, fra);
    eprintln!(
        "French exile: veteran pool={}, daily gain={daily}, infantry manpower={manpower}, kit={kit:?}, French stock={:?}, British stock={:?}",
        w.people.exile.veteran_manpower[f], w.equipment.stockpiles[f], w.equipment.stockpiles[h]
    );
    assert!(manpower > 0 && daily > 0 && kit.iter().any(|&n| n > 0));
    assert_eq!(w.people.exile.veteran_manpower[f], 0);
    // Give the exile an ordinary reserve large enough for a division, so the next step shows that
    // ordinary manpower, unlike veterans, cannot fund an exile division.
    w.pools.manpower[f] = w.pools.manpower[f].max(manpower);
    let ordinary = w.pools.manpower[f];
    cleanup_and_recruit(&mut w);
    assert!(!w.divisions.iter().any(|d| d.owner == fra), "ordinary manpower cannot fund an exile division");
    assert_eq!(w.pools.manpower[f], ordinary);

    // Keep the real starting inventories and model policies for a funded positive case.
    // Clearing named equipment in the controlled shortage cases below must not hide a bug.
    let mut native = w.clone();
    fund_one_exile_infantry_division(&mut native, fra, eng);
    aoww_core::testkit::scenarios::tick_exiles(&mut native);
    let veterans = native.people.exile.veteran_manpower[f];
    cleanup_and_recruit(&mut native);
    let raised: Vec<_> = native.divisions.iter().filter(|d| d.owner == fra && d.strength > 0).collect();
    assert_eq!(raised.len(), 1, "native inventories also support funded exile recruitment");
    assert_eq!((raised[0].kind, raised[0].loc), (DivisionKind::Infantry, native.capital[h].raw()));
    assert!(!ids.contains(&raised[0].id));
    assert_eq!(native.people.exile.veteran_manpower[f], veterans - manpower);
    assert_eq!(native.pools.manpower[f], ordinary);
    assert_eq!(native.day, 420);
    drop(native);

    // Empty exile stores and a host with only its protected reserve cannot equip a recruit.
    w.equipment.stockpiles[f] = [0; KINDS];
    w.equipment.named_inventory.stock[f] = Default::default();
    w.equipment.stockpiles[h] = reserve;
    w.equipment.named_inventory.stock[h] = Default::default();
    w.people.exile.veteran_manpower[f] = manpower;
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(w.equipment.stockpiles[f], [0; KINDS]);
    assert_eq!(w.equipment.stockpiles[h], reserve);
    let veterans = w.people.exile.veteran_manpower[f];
    cleanup_and_recruit(&mut w);
    assert!(!w.divisions.iter().any(|d| d.owner == fra), "veterans still need equipment");
    assert_eq!(w.people.exile.veteran_manpower[f], veterans);

    fund_one_exile_infantry_division(&mut w, fra, eng);
    let host_stock = w.equipment.stockpiles[h];
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(w.equipment.stockpiles[f], kit, "the host sends the native French infantry kit");
    assert_eq!(w.equipment.stockpiles[h], std::array::from_fn(|k| host_stock[k] - kit[k]));
    let veterans = w.people.exile.veteran_manpower[f];
    cleanup_and_recruit(&mut w);
    let raised: Vec<_> = w.divisions.iter().filter(|d| d.owner == fra && d.strength > 0).collect();
    assert_eq!(raised.len(), 1);
    assert_eq!((raised[0].kind, raised[0].loc), (DivisionKind::Infantry, w.capital[h].raw()));
    assert!(!ids.contains(&raised[0].id), "a new recruit, not an arriving escapee");
    assert!(raised[0].exp <= exile_deployment_training_cap(&w, CountryId(fra)));
    assert_eq!(w.people.exile.veteran_manpower[f], veterans - manpower);
    assert_eq!(w.pools.manpower[f], ordinary);
    assert_eq!(w.equipment.stockpiles[f], [0; KINDS]);
    assert_eq!(w.day, 420, "component checks do not advance the full simulation");
    assert_eq!(w.people.exile.escapes.len(), ids.len(), "escapees still wait for their transfer date");
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn real_france_capitulates_into_exile_in_britain_and_the_world_runs_on() {
    let Some((mut w, fra, eng, ids)) = real_france_exile_world() else { return };
    // The escapees land in Britain on their transfer date; afterwards the host's war may use
    // them up, so landing is checked on the day the transfer completes, not sixty days later.
    let mut landed_on = None;
    for _ in 0..60 {
        aoww_core::sim::world_day::step_day(&mut w);
        if landed_on.is_none() && w.people.exile.escapes.is_empty() {
            assert!(ids.iter().all(|id| w.divisions.iter().any(|d| d.id == *id && d.owner == fra)), "the escapees landed");
            landed_on = Some(w.day);
        }
    }
    assert_eq!(landed_on, Some(420 + 31), "GIE_ESCAPING_DIVISIONS_TRANSFER_DAYS, landed the day after arrival is due");
    assert!(w.people.exile.escapes.is_empty());
    // Survival and transfers above use the unmodified wartime economy. Recruitment needs
    // veterans and spare host equipment; sixty elapsed days alone guarantee neither.
    let before = w.divisions.iter().filter(|d| d.owner == fra && d.strength > 0).count();
    eprintln!(
        "Unfunded France after sixty days: divisions={before}, escapees={}, veterans={}, French stock={:?}, British stock={:?}, equipment gap={:?}",
        ids.len(),
        w.people.exile.veteran_manpower[fra as usize],
        w.equipment.stockpiles[fra as usize],
        w.equipment.stockpiles[eng as usize],
        exile_equipment_gap(&w, fra)
    );
    fund_one_exile_infantry_division(&mut w, fra, eng);
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    cleanup_and_recruit(&mut w);
    let fielded = w.divisions.iter().filter(|d| d.owner == fra && d.strength > 0).count();
    assert_eq!(fielded, before + 1, "Britain equips a new French division when funded");
    assert!(w.alive[fra as usize]);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, fra), Some(eng), "still occupied, still in exile in London");
}

#[test]
fn exile_manpower_is_cut_on_capitulation_then_grows_from_occupied_states_up_to_a_cap() {
    let mut w = war_world();
    w.pools.manpower[FRA as usize] = 50_000;
    overrun_france(&mut w);
    check_capitulations(&mut w);
    assert_eq!(aoww_core::sim::exile::legitimacy(&w, FRA), 0.0, "no war weeks or contribution");
    assert_eq!(w.pools.manpower[FRA as usize], 5_000, "COUNTRY_MANPOWER_CAPITULATED_FREE_POOL_FACTOR");
    assert_eq!(w.pools.convoys[FRA as usize], 10, "nothing kept at legitimacy 0, plus GIE_CONVOY_ON_CREATION");
    // Daily: people / 1000 x 0.01 for each occupied core state.
    let people: i64 = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == FRA).map(|i| w.st.states[i].manpower).sum();
    let core_gain = w.st.defines.gie_manpower_core_gain as f64;
    let daily = (people as f64 / 1000.0 * core_gain).floor() as i64;
    assert!(daily > 0);
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(w.pools.manpower[FRA as usize], 5_000, "ordinary capitulated manpower remains separate");
    assert_eq!(w.people.exile.veteran_manpower[FRA as usize], daily);
    assert_eq!(w.people.exile.manpower_gained[FRA as usize], daily);
    // Past half the cap (0.5% of those people) the gain falls; it never passes the cap.
    let max = people as f64 * 0.5 / 100.0;
    w.people.exile.manpower_gained[FRA as usize] = (max * 0.75) as i64;
    let before = w.people.exile.veteran_manpower[FRA as usize];
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    let reduced = w.people.exile.veteran_manpower[FRA as usize] - before;
    let penalty = w.st.defines.gie_manpower_penalty_max as f64 * 0.5;
    assert_eq!(reduced, (people as f64 / 1000.0 * core_gain * (1.0 - penalty)).floor() as i64);
    w.people.exile.manpower_gained[FRA as usize] = max as i64;
    let before = w.people.exile.veteran_manpower[FRA as usize];
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert!(w.people.exile.veteran_manpower[FRA as usize] - before <= 1, "capped");
    // Moving to a new host keeps a tenth.
    w.pools.manpower[FRA as usize] = 10_000;
    w.alive[ENG as usize] = false;
    w.wars.end_all(ENG);
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, FRA), Some(USA));
    assert!((1_000..1_000 + daily + 1).contains(&w.pools.manpower[FRA as usize]), "{}", w.pools.manpower[FRA as usize]);
}

#[test]
fn exiles_recruit_at_the_host_capital_once_legitimate_and_hosts_gain_factories() {
    let mut w = war_world();
    overrun_france(&mut w);
    check_capitulations(&mut w);
    let host_capital = w.capital[ENG as usize].raw();
    w.politics.legitimacy[FRA as usize] = 24_00;
    assert_eq!(deployment_capital(&w, FRA), None, "below GIE_EXILE_TROOP_RECRUITMENT_LEGITIMACY");
    w.politics.legitimacy[FRA as usize] = 25_00;
    assert_eq!(deployment_capital(&w, FRA), Some(host_capital));
    assert_eq!(deployment_capital(&w, ENG), Some(host_capital), "the host deploys at home");
    // Factories: GIE_HOST_MIC/CIC_FROM_LEGITIMACY_MAX x legitimacy, rounded down.
    w.politics.legitimacy[FRA as usize] = 0;
    let base = economy_raw(&w)[ENG as usize];
    let available = aoww_core::sim::cmd_economy::military_factory_counts(&w)[ENG as usize];
    w.politics.legitimacy[FRA as usize] = 70_00;
    assert_eq!(gie_host_factories(&w)[ENG as usize], (3, 3));
    let hosted = economy_raw(&w)[ENG as usize];
    assert_eq!((hosted.0 - base.0, hosted.1 - base.1), (3, 3));
    assert_eq!(aoww_core::sim::cmd_economy::military_factory_counts(&w)[ENG as usize], available + 3);
}

#[test]
fn legitimacy_hardens_occupation_and_a_capitulated_exile_has_capitulated() {
    let mut w = war_world();
    overrun_france(&mut w);
    check_capitulations(&mut w);
    assert_eq!(check(&w, "has_capitulated = yes", FRA), Some(true));
    assert_eq!(check(&w, "has_capitulated = yes", ENG), Some(false));
    let state = (0..w.st.states.len()).find(|&i| w.state_owner[i] == FRA).unwrap();
    // The first tick after control changes resets the state; targets follow from the next.
    aoww_core::sim::occupation::tick_occupation(&mut w);
    let target_at = |legitimacy: i32| {
        let mut x = w.clone();
        x.politics.legitimacy[FRA as usize] = legitimacy;
        aoww_core::sim::occupation::tick_occupation(&mut x);
        (x.occupation.state_resistance_target[state] as i32, x.occupation.state_compliance[state] as i32)
    };
    let (low, low_compliance) = target_at(0);
    let (high, high_compliance) = target_at(10_000);
    // RESISTANCE_TARGET_MODIFIER_OCCUPIED_IS_EXILE from 2 to 20 points.
    assert!((high - low - 18_00).abs() <= 5, "{low} -> {high}");
    assert!(high_compliance <= low_compliance, "legitimacy decays compliance");
    // A script exile that keeps its land has not capitulated.
    let mut s = war_world();
    aoww_core::script::effect_dispatch::run_effects(&mut s, &script("become_exiled_in = { target = ENG legitimacy = 50 }"), FRA);
    assert_eq!(check(&s, "has_capitulated = yes", FRA), Some(false));
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn real_poland_with_a_british_guarantee_goes_into_exile_in_london() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!(
        (d.gie_capitulated_manpower_kept, d.gie_transfer_manpower_kept, d.gie_manpower_core_gain, d.gie_manpower_non_core_gain),
        (0.1, 0.1, 0.01, 0.005)
    );
    assert_eq!(
        (d.gie_manpower_max_factor, d.gie_manpower_penalty_start, d.gie_manpower_penalty_max, d.gie_troop_recruitment_legitimacy),
        (0.5, 0.5, 0.95, 25.0)
    );
    assert_eq!((d.gie_host_civ_max, d.gie_host_mil_max, d.gie_convoys_on_creation), (5.0, 5.0, 10));
    assert_eq!((d.resistance_target_exile_min, d.resistance_target_exile_max, d.compliance_decay_exile_legitimacy), (2.0, 20.0, -0.015));
    assert_eq!((d.gie_escaping_xp_boost, d.gie_escaping_equipment_ratio, d.gie_warscore_legitimacy), (0.4, 0.2, 1.0));
    assert_eq!((d.gie_attack_vs_occupier, d.gie_defense_vs_occupier, d.gie_attack_on_core, d.gie_defense_on_core), (0.1, 0.1, 0.1, 0.1));
    let (ger, pol, eng) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("ENG").unwrap());
    assert_ne!(
        w.diplomacy.factions.leader[pol as usize],
        w.diplomacy.factions.leader[eng as usize].or(Some(eng)),
        "Poland is outside Britain's faction"
    );
    if !w.diplomacy.guarantees[eng as usize].contains(&pol) {
        w.diplomacy.guarantees[eng as usize].push(pol);
    }
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    declare_war(&mut w, CountryId(ger), CountryId(eng));
    for c in w.controller.iter_mut() {
        if *c == pol {
            *c = aoww_types::CountryId(ger);
        }
    }
    check_capitulations(&mut w);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, pol), Some(eng));
    assert!(w.alive[pol as usize]);
    for _ in 0..30 {
        aoww_core::sim::world_day::step_day(&mut w);
    }
    assert!(w.people.exile.veteran_manpower[pol as usize] > 0, "exile veteran manpower from occupied Poland");
}

#[test]
fn a_host_going_into_exile_passes_its_exiles_on_at_once() {
    // Britain hosts France; then Britain itself goes into exile in America.
    let mut w = war_world();
    overrun_france(&mut w);
    check_capitulations(&mut w);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, FRA), Some(ENG));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("become_exiled_in = { target = USA legitimacy = 50 }"), ENG);
    assert_eq!(aoww_core::sim::exile::exile_host(&w, ENG), Some(USA));
    assert_eq!(aoww_core::sim::exile::exile_host(&w, FRA), Some(USA), "France moved with no exile hosting an exile");
    assert!(encode(&w).is_ok(), "the saved state stays valid");
}

#[test]
fn escaping_divisions_gain_experience_and_leave_most_of_their_equipment_behind() {
    let mut w = war_world();
    w.day = 700;
    w.war.war_since[FRA as usize] = 0; // legitimacy 100: a tenth of the divisions escape
    w.divisions.retain(|d| d.owner != FRA);
    add_divisions(&mut w, FRA, 10);
    w.equipment.stockpiles[FRA as usize] = [0; KINDS];
    let first = *w.divisions.iter().find(|d| d.owner == FRA).unwrap();
    let need = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &first);
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_held(&w, &first), need, "a new division is fully equipped");
    let captured = w.equipment.captured[GER as usize];
    overrun_france(&mut w);
    check_capitulations(&mut w);
    arrive(&mut w);
    let escaped: Vec<Division> = w.divisions.iter().filter(|d| d.owner == FRA && d.strength > 0).copied().collect();
    assert_eq!(escaped.len(), 1);
    let d = escaped[0];
    // GIE_ESCAPING_DIVISIONS_XP_BOOST and GIE_ESCAPING_DIVISIONS_EQUIPMENT_RATIO.
    let boost = (w.st.defines.gie_escaping_xp_boost as f64 * 10_000.0).round() as u16;
    assert_eq!(d.exp, (first.exp + boost).min(10_000));
    let ratio = w.st.defines.gie_escaping_equipment_ratio as f64;
    let kept: [i64; KINDS] = std::array::from_fn(|k| (need[k] as f64 * ratio).floor() as i64);
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_held(&w, &d), kept);
    // Germany captures the kit of the nine destroyed divisions and what the escapees left.
    for k in 0..KINDS {
        assert_eq!(w.equipment.captured[GER as usize][k] - captured[k], 9 * need[k] + need[k] - kept[k], "category {k}");
    }
}

#[test]
fn war_score_earned_by_an_exile_raises_its_legitimacy() {
    let mut w = war_world();
    overrun_france(&mut w);
    check_capitulations(&mut w);
    assert_eq!(aoww_core::sim::exile::legitimacy(&w, FRA), 0.0);
    // Damage dealt by French units: 100 hp x WAR_SCORE_LAND_DAMAGE_FACTOR (0.1) = 10 war score,
    // x GIE_WARSCORE_GAIN_LEGITIMACY_FACTOR (1).
    add_divisions(&mut w, GER, 1);
    let victim = w.divisions.iter().rposition(|d| d.owner == GER).unwrap();
    let mut losses = vec![0; w.divisions.len()];
    losses[victim] = FULL / 10;
    let credit = |attacker: u16, defender: u16| peace::PeaceCombatCredit {
        hour: 0,
        attacker,
        defender,
        victim: victim as u32,
        hp: 100.0,
        strength_fraction: 0.1,
    };
    settle_peace_combat_credit(&mut w, vec![credit(FRA, GER)], &losses);
    let factor = w.st.defines.gie_warscore_legitimacy as f64 * w.st.peace_rules.value("WAR_SCORE_LAND_DAMAGE_FACTOR");
    assert!((aoww_core::sim::exile::legitimacy(&w, FRA) - 100.0 * factor).abs() < 0.011, "{}", aoww_core::sim::exile::legitimacy(&w, FRA));
    // A country not in exile has no legitimacy to gain.
    settle_peace_combat_credit(&mut w, vec![credit(ENG, GER)], &losses);
    assert_eq!(aoww_core::sim::exile::legitimacy(&w, ENG), 0.0);
    // Taking a province counts too.
    let before = aoww_core::sim::exile::legitimacy(&w, FRA);
    let province = (0..w.controller.len())
        .find(|&p| {
            w.controller[p] == GER
                && aoww_core::sim::world_map_state::state_of_province(&w, p as u32).is_some_and(|s| w.state_owner[s] == GER)
        })
        .unwrap();
    record_peace_capture(&mut w, FRA, GER, province as u32);
    assert!(aoww_core::sim::exile::legitimacy(&w, FRA) > before);
}

#[test]
fn exile_divisions_fight_harder_on_their_cores_and_against_their_occupiers() {
    let mut w = war_world();
    overrun_france(&mut w);
    check_capitulations(&mut w);
    let exiles = aoww_core::sim::exile::exile_occupiers(&w);
    assert_eq!(exiles, vec![(FRA, vec![GER])], "Germany holds France's cores");
    let combat = aoww_sim_land::combat::CombatExtras {
        exiles: &exiles,
        state_cores: &w.state_grid.state_cores,
        province_defence: &[],
        country_mods: &w.countries.country_mods,
        ..Default::default()
    };
    let core = (0..w.controller.len()).find(|&p| province_has_core(&w, CountryId(FRA), p)).unwrap();
    let away = (0..w.controller.len())
        .find(|&p| aoww_core::sim::world_map_state::state_of_province(&w, p as u32).is_some() && !province_has_core(&w, CountryId(FRA), p))
        .unwrap();
    let d = &w.st.defines;
    let on_core = (1.0 + d.gie_attack_on_core, 1.0 + d.gie_defense_on_core);
    let both = (on_core.0 * (1.0 + d.gie_attack_vs_occupier), on_core.1 * (1.0 + d.gie_defense_vs_occupier));
    assert_eq!(combat.bonus(&w.st, CountryId(FRA), core, &[GER]), Some(both));
    assert_eq!(combat.bonus(&w.st, CountryId(FRA), core, &[USA]), Some(on_core), "not an occupier");
    assert_eq!(combat.bonus(&w.st, CountryId(FRA), away, &[GER]), Some((1.0 + d.gie_attack_vs_occupier, 1.0 + d.gie_defense_vs_occupier)));
    assert_eq!(combat.bonus(&w.st, CountryId(ENG), core, &[GER]), None, "only exiles");
    assert_eq!(aoww_sim_land::combat::CombatExtras::default().bonus(&w.st, CountryId(FRA), core, &[GER]), None);
}

#[test]
fn a_host_reinstates_an_exile_once_it_is_no_longer_capitulated() {
    let mut w = war_world();
    overrun_france(&mut w);
    check_capitulations(&mut w);
    assert_eq!(aoww_core::sim::exile::check_reinstate_exile(&w, ENG, FRA), Err(ReinstateExileError::Capitulated));
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(aoww_core::sim::DiplomacyCommand::ReinstateExile { owner: CountryId(ENG), exile: CountryId(FRA) }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::ReinstateExile { owner: CountryId(ENG), exile: CountryId(FRA) })],
    );
    assert_eq!(aoww_core::sim::exile::exile_host(&w, FRA), Some(ENG), "a capitulated exile stays");
    // France retakes a state: its capital moves there and it is no longer capitulated.
    let state = (0..w.st.states.len()).find(|&i| w.state_owner[i] == FRA).unwrap();
    for &p in &w.st.states[state].provinces.clone() {
        w.controller[p as usize] = aoww_types::CountryId(FRA);
    }
    check_capitulations(&mut w);
    assert!(!aoww_core::sim::exile::exile_capitulated(&w, FRA));
    assert_eq!(aoww_core::sim::exile::check_reinstate_exile(&w, USA, FRA), Err(ReinstateExileError::NotHosted));
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(aoww_core::sim::DiplomacyCommand::ReinstateExile { owner: CountryId(USA), exile: CountryId(FRA) }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::ReinstateExile { owner: CountryId(USA), exile: CountryId(FRA) })],
    );
    assert_eq!(aoww_core::sim::exile::exile_host(&w, FRA), Some(ENG), "only the host reinstates");
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(aoww_core::sim::DiplomacyCommand::ReinstateExile { owner: CountryId(ENG), exile: CountryId(FRA) }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::ReinstateExile { owner: CountryId(ENG), exile: CountryId(FRA) })],
    );
    assert_eq!((aoww_core::sim::exile::exile_host(&w, FRA), aoww_core::sim::exile::legitimacy(&w, FRA)), (None, 0.0));
}

#[test]
fn exiled_army_leaders_come_at_each_legitimacy_level_and_are_saved() {
    let mut w = war_world();
    overrun_france(&mut w);
    check_capitulations(&mut w);
    let statics = w.st.character_data.characters.len();
    w.politics.legitimacy[FRA as usize] = 65_00;
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    // GIE_EXILE_ARMY_LEADER_LEGITIMACY_LEVELS 30 and 60 reached: two leaders, to the AI exile's host.
    assert_eq!(w.people.generated_leaders.len(), 2);
    assert_eq!(w.people.exile.leader_levels[FRA as usize], 0b011);
    assert_eq!(w.people.character_data.characters.len(), statics + 2);
    let leader = &w.people.character_data.characters[statics];
    let skill = w.st.defines.gie_army_leader_start_level;
    assert_eq!(leader.leader.as_ref().map(|l| (l.skill, l.attack_skill, l.rank.as_str())), Some((skill, skill, "corps_commander")));
    assert!(w.people.characters[ENG as usize].contains(&leader.id) && !w.people.characters[FRA as usize].contains(&leader.id));
    assert_eq!(leader_level(&w, statics as u32), skill);
    // The same levels are not granted twice; the next one is.
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(w.people.generated_leaders.len(), 2);
    w.politics.legitimacy[FRA as usize] = 95_00;
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(w.people.generated_leaders.len(), 3);
    let id = w.people.generated_leaders[2].id.clone();
    assert!(w.people.characters[ENG as usize].contains(&id));
    // A player's exile receives them itself (the last level granted again here).
    w.session.human_country = Some(FRA);
    w.people.exile.leader_levels[FRA as usize] = 0b011;
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert!(w.people.characters[FRA as usize].contains(&w.people.generated_leaders[3].id));
    // The host can put one in command of an army.
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(ENG), name: "Exiles".into() })],
    );
    let army = w.army_command.armies.iter().find(|a| a.owner == ENG && a.name == "Exiles").unwrap().id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::SetArmyGeneral {
            owner: CountryId(ENG),
            army_id: army,
            general: Some(statics as u32),
        })],
    );
    assert_eq!(w.army_command.armies.iter().find(|a| a.id == army).unwrap().general, Some(statics as u32));
    // Saved, then rebuilt into the characters on load.
    let bytes = encode(&w).unwrap();
    let mut loaded = war_world();
    decode(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.people.generated_leaders, w.people.generated_leaders);
    assert_eq!(loaded.people.character_data.characters.len(), statics + 4);
    assert_eq!(loaded.people.character_data.by_id.get(&id), w.people.character_data.by_id.get(&id));
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
}

#[test]
fn exiles_fly_from_their_hosts_air_bases_once_legitimate() {
    let mut w = war_world();
    overrun_france(&mut w);
    check_capitulations(&mut w);
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == ENG).unwrap();
    w.buildings.state_air_base[base] = 5;
    w.air.wings.retain(|x| x.owner != FRA);
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters[FRA as usize] = 100;
    let deploy = |w: &mut World| {
        let before = w.air.wings.len();
        let _ = aoww_core::sim::world_commands::apply_commands(
            w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::DeployAirWing {
                owner: CountryId(FRA),
                base_state: base as u16,
                wing_type: AirWingType::Fighter,
                count: 10,
            })],
        );
        w.air.wings.len() > before
    };
    w.politics.legitimacy[FRA as usize] = 49_00;
    assert!(!deploy(&mut w), "below GIE_EXILE_AIR_RECRUITMENT_LEGITIMACY");
    w.politics.legitimacy[FRA as usize] = 50_00;
    assert!(deploy(&mut w));
    // Another country flies from the host's base only as an ally at war with a common enemy.
    let allied_access = aoww_core::sim::world_autonomy::is_ally(&w, USA, ENG) && w.wars.enemies(USA).any(|enemy| w.wars.at_war(ENG, enemy));
    assert_eq!(is_air_base_of(&w, base, CountryId(USA)), allied_access, "the exile's host rule does not extend to others");
    // An AI exile's wing stranded on a lost base moves to the host's largest air base.
    let lost = (0..w.st.states.len()).find(|&s| w.state_owner[s] == FRA).unwrap();
    let wing = new_wing(&mut w, CountryId(FRA), lost as u16, AirWingType::Fighter, 5);
    let id = wing.id;
    w.air.wings.push(wing);
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(w.air.wings.iter().find(|x| x.id == id).unwrap().base_state as usize, base);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_exiled_army_leaders_take_polish_names() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!((d.gie_escape_transfer_days, d.gie_air_recruitment_legitimacy, d.gie_army_leader_start_level), (30, 50.0, 1));
    assert_eq!(d.gie_army_leader_levels, vec![30.0, 60.0, 90.0]);
    let (pol, eng) = (data.tag("POL").unwrap(), data.tag("ENG").unwrap());
    let (first, last) = w.people.character_data.names.get("POL").cloned().expect("common/names has Polish names");
    let index = grant_exile_army_leader(&mut w, pol, eng);
    let leader = &w.people.character_data.characters[index as usize];
    let (given, family) = leader.name.split_once(' ').unwrap();
    assert!(first.iter().any(|n| n == given) && last.iter().any(|n| n == family), "{}", leader.name);
    assert!(w.people.characters[eng as usize].contains(&leader.id));
}

#[test]
fn an_ai_host_equips_its_exile_which_raises_divisions_with_its_exile_manpower() {
    let mut w = war_world();
    overrun_france(&mut w);
    check_capitulations(&mut w);
    w.people.exile.escapes.clear();
    w.politics.legitimacy[FRA as usize] = 50_00;
    w.people.exile.veteran_manpower[FRA as usize] = 50_000;
    let ordinary_manpower = w.pools.manpower[FRA as usize];
    w.equipment.stockpiles[FRA as usize] = [0; KINDS];
    w.equipment.stockpiles[ENG as usize] = [1_000_000; KINDS];
    let (need, manpower) = ai_infantry_cost(&w, FRA as usize);
    assert!(need.iter().any(|&n| n > 0) && manpower > 0);
    // The host sends what one division of the exile's infantry template needs.
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(w.equipment.stockpiles[FRA as usize], need);
    assert!((0..KINDS).all(|k| w.equipment.stockpiles[ENG as usize][k] == 1_000_000 - need[k]));
    // The exile raises it at the host's capital from its exile manpower.
    let before = w.divisions.iter().filter(|d| d.owner == FRA && d.strength > 0).count();
    let pool = w.people.exile.veteran_manpower[FRA as usize];
    cleanup_and_recruit(&mut w);
    let raised: Vec<_> = w.divisions.iter().filter(|d| d.owner == FRA && d.strength > 0).collect();
    assert_eq!(raised.len(), before + 1);
    assert!(raised.iter().all(|d| d.loc == w.capital[ENG as usize]));
    assert_eq!(w.people.exile.veteran_manpower[FRA as usize], pool - manpower);
    assert_eq!(w.pools.manpower[FRA as usize], ordinary_manpower);
    // The host keeps one division of its own infantry template.
    let (reserve, _) = ai_infantry_cost(&w, ENG as usize);
    w.equipment.stockpiles[FRA as usize] = [0; KINDS];
    w.equipment.stockpiles[ENG as usize] = reserve;
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(w.equipment.stockpiles[FRA as usize], [0; KINDS]);
    // Nothing below GIE_EXILE_TROOP_RECRUITMENT_LEGITIMACY, without manpower, or from a player's host.
    w.equipment.stockpiles[ENG as usize] = [1_000_000; KINDS];
    w.politics.legitimacy[FRA as usize] = 24_00;
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(w.equipment.stockpiles[FRA as usize], [0; KINDS]);
    w.politics.legitimacy[FRA as usize] = 50_00;
    w.people.exile.veteran_manpower[FRA as usize] = 0;
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(w.equipment.stockpiles[FRA as usize], [0; KINDS]);
    w.people.exile.veteran_manpower[FRA as usize] = 50_000;
    w.session.human_country = Some(ENG);
    aoww_core::testkit::scenarios::tick_exiles(&mut w);
    assert_eq!(w.equipment.stockpiles[FRA as usize], [0; KINDS], "a player host decides itself");
    // ... with the Send equipment command.
    assert_eq!(aoww_core::sim::exile::check_equip_exile(&w, USA, FRA), Err(EquipExileError::NotHosted));
    assert_eq!(aoww_core::sim::exile::check_equip_exile(&w, ENG, FRA), Ok(()));
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(aoww_core::sim::DiplomacyCommand::EquipExile { owner: CountryId(ENG), exile: CountryId(FRA) }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::EquipExile { owner: CountryId(ENG), exile: CountryId(FRA) })],
    );
    assert_eq!(w.equipment.stockpiles[FRA as usize], need);
    assert_eq!(aoww_core::sim::exile::check_equip_exile(&w, ENG, FRA), Err(EquipExileError::NothingNeeded));
}

#[test]
fn exile_occupiers_match_a_province_scan_as_overlapping_cores_and_controllers_change() {
    let mut w = war_world();
    let reference = |w: &World| {
        (0..4u16)
            .filter(|&c| w.people.exile.hosts[c as usize].is_some() && w.alive[c as usize])
            .map(|c| {
                let mut owners: Vec<_> = w
                    .controller
                    .iter()
                    .enumerate()
                    .filter_map(|(p, &owner)| {
                        (owner != u16::MAX && owner != c && w.wars.at_war(c, owner.raw()) && province_has_core(w, CountryId(c), p))
                            .then_some(owner.raw())
                    })
                    .collect();
                owners.sort_unstable();
                owners.dedup();
                (c, owners)
            })
            .collect::<Vec<_>>()
    };
    let check = |w: &World| assert_eq!(aoww_core::sim::exile::exile_occupiers(w), reference(w));
    check(&w);
    w.people.exile.hosts[FRA as usize] = Some(ENG);
    w.people.exile.hosts[USA as usize] = Some(ENG);
    for row in &mut w.state_grid.state_cores {
        *row = vec![FRA, USA];
    }
    check(&w);
    w.wars.declare(FRA, USA);
    for (p, c) in w.controller.iter_mut().enumerate() {
        *c = CountryId([GER, FRA, ENG, USA, u16::MAX][p % 5]);
    }
    check(&w);
    assert_eq!(aoww_core::sim::exile::exile_occupiers(&w), vec![(FRA, vec![GER, USA]), (USA, vec![GER, FRA])]);
    w.alive[FRA as usize] = false;
    check(&w);
    w.state_grid.state_cores.iter_mut().for_each(Vec::clear);
    check(&w);
    assert_eq!(aoww_core::sim::exile::exile_occupiers(&w), vec![(USA, vec![])]);
}
