//! Actual border combat, supply/planning hooks and persisted battlefield/tactics.
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::FULL;
use aoww_core::sim::LAND_TERRAINS;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::World;
use aoww_core::sim::template_combat_with_mods;
use aoww_core::testkit::border::battlefield_province;
use aoww_core::testkit::border::leaders_world;
use aoww_core::testkit::border::script;
use aoww_core::testkit::border::start_scored;
use aoww_core::testkit::border::states;
use aoww_core::testkit::scenarios::border_war_participant_ids;
use aoww_core::testkit::scenarios::border_war_power_in;
use aoww_core::testkit::scenarios::border_war_traits;
use aoww_core::testkit::scenarios::division_upkeep;
use aoww_core::testkit::scenarios::division_upkeep_with_border_skip;
use aoww_sim_land::combat;
use aoww_world::state::border_war::BorderInjuredUnit;
use std::collections::HashMap;
use std::sync::Arc;

fn fixture() -> World {
    let mut w = leaders_world();
    start_scored(&mut w, "base = 1");
    w.divisions.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w
}

fn add(w: &mut World, owner: u16, p: u32) -> u32 {
    let mut d = aoww_core::testkit::equipment::new_division(w, CountryId(owner), p, DivisionKind::Infantry, 0);
    d.org = FULL;
    d.strength = FULL;
    d.exp = 0;
    d.planning = 0;
    d.supply_lack = 0;
    d.next = NO_HOP;
    d.progress_m = 0;
    let id = d.id;
    w.divisions.push(d);
    id
}

fn pair(w: &mut World) -> (u32, u32) {
    let (a, d) = states(w);
    let ap = battlefield_province(w, a);
    let dp = battlefield_province(w, d);
    (add(w, 0, ap), add(w, 1, dp))
}

fn neutral_leaders(w: &mut World) {
    w.war.conflicts.border_wars[0].attacker.leader = None;
    w.war.conflicts.border_wars[0].defender.leader = None;
}

fn terrain(w: &mut World, p: u32, name: &str, defense: i32) {
    let st = Arc::make_mut(&mut w.st);
    st.prov_terrain[p as usize] = LAND_TERRAINS.iter().position(|&t| t == name).unwrap() as u8;
    st.terrain_defense[p as usize] = defense;
    Arc::get_mut(&mut st.map).expect("fixture owns the map").defs[p as usize].terrain = name.into();
}

#[test]
fn border_battlefield_count_limits_actual_combat_and_rewards() {
    let mut w = fixture();
    neutral_leaders(&mut w);
    assert_eq!(w.war.conflicts.border_wars[0].attacker.battle_provinces.len(), 1);
    assert_eq!(w.war.conflicts.border_wars[0].defender.battle_provinces.len(), 1);
    let (attacker, _) = pair(&mut w);
    let state = w.war.conflicts.border_wars[0].attacker.state as usize;
    let outside =
        *w.st.states[state].provinces.iter().find(|p| !w.war.conflicts.border_wars[0].attacker.battle_provinces.contains(p)).unwrap();
    let reserve = add(&mut w, 0, outside);
    let mut without = w.clone();
    without.divisions.retain(|d| d.id != reserve);
    aoww_core::testkit::scenarios::tick_border_wars(&mut w);
    aoww_core::testkit::scenarios::tick_border_wars(&mut without);
    assert_eq!(
        w.war.conflicts.border_wars[0].balance, without.war.conflicts.border_wars[0].balance,
        "whole-state reinforcements outside the actual battlefield have no power"
    );
    assert!(w.divisions.iter().find(|d| d.id == attacker).unwrap().exp > 0);
    assert_eq!(w.divisions.iter().find(|d| d.id == reserve).unwrap().exp, 0);
    let mut front = without.clone();
    front.army_command.front_line = vec![attacker];
    // The cloned first day is already settled. Exercise changed frontage on
    // the next real summary day, preserving v165's same-hour idempotency.
    front.day += 1;
    aoww_core::testkit::scenarios::tick_border_wars(&mut front);
    assert_eq!(front.war.conflicts.border_wars[0].attacker.empty_days, 1, "a regular front cannot also fill border frontage");
}

#[test]
fn border_terrain_and_dig_in_zero_remove_modifiers_in_actual_tick() {
    let mut w = fixture();
    neutral_leaders(&mut w);
    let (_, defender) = pair(&mut w);
    let p = w.divisions.iter().find(|d| d.id == defender).unwrap().loc;
    terrain(&mut w, p, "mountain", 160);
    w.divisions.iter_mut().find(|d| d.id == defender).unwrap().entrenchment = 50;
    let mut neutral = w.clone();
    neutral.war.conflicts.border_wars[0].attacker.terrain = 0;
    neutral.war.conflicts.border_wars[0].defender.dig_in = 0;
    aoww_core::testkit::scenarios::tick_border_wars(&mut w);
    aoww_core::testkit::scenarios::tick_border_wars(&mut neutral);
    assert!(w.war.conflicts.border_wars[0].balance < neutral.war.conflicts.border_wars[0].balance);
    assert_eq!(neutral.war.conflicts.border_wars[0].balance, 0, "factor zero retains normal base power, rather than erasing the side");
    assert!(w.divisions.iter().find(|d| d.owner == 0).unwrap().org < FULL);
    assert_eq!(neutral.divisions.iter().find(|d| d.owner == 0).unwrap().org, FULL);
}

#[test]
fn border_planning_and_logistics_use_real_upkeep_and_supply() {
    let mut w = fixture();
    w.war.conflicts.border_wars[0].defender.leader = None;
    aoww_core::testkit::scenarios::add_leader_skill(&mut w, 0, 2, 5);
    aoww_core::testkit::scenarios::add_leader_skill(&mut w, 0, 3, 8);
    let state = w.war.conflicts.border_wars[0].attacker.state as usize;
    let p = battlefield_province(&w, state);
    let id = add(&mut w, 0, p);
    let outside = *w.st.states[state].provinces.iter().find(|&&q| q != p).unwrap();
    let spare = add(&mut w, 0, outside);
    let baseline = combat::supply_need(&w.countries.template_combat, &w.divisions[0]);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.supply_demand[p as usize], (baseline as f64 * 0.8).round() as i32);
    assert_eq!(w.logistics.supply_demand[outside as usize], baseline);
    let skip = border_war_participant_ids(&w);
    assert!(skip.contains(&id) && !skip.contains(&spare));
    aoww_core::testkit::scenarios::tick_border_wars(&mut w);
    let planning = w.divisions[0].planning;
    assert!(planning > 0, "stationary border assignment prepares with the selected planning skill");
    division_upkeep_with_border_skip(&mut w, &skip);
    assert_eq!(w.divisions[0].planning, planning, "ordinary upkeep cannot immediately decay the new border preparation");
    assert!(w.divisions[0].entrenchment > 0, "normal entrenchment preparation still runs once");
    for _ in 0..50 {
        aoww_core::testkit::scenarios::tick_border_wars(&mut w);
        if w.war.conflicts.border_wars.is_empty() {
            break;
        }
    }
    // A fresh fight consumes the actual preparation and respects central skip.
    let mut combat_world = fixture();
    aoww_core::testkit::scenarios::add_leader_skill(&mut combat_world, 0, 2, 5);
    let (aid, _) = pair(&mut combat_world);
    combat_world.divisions.iter_mut().find(|d| d.id == aid).unwrap().planning = 200;
    let skip = border_war_participant_ids(&combat_world);
    aoww_core::testkit::scenarios::tick_border_wars(&mut combat_world);
    let after = combat_world.divisions.iter().find(|d| d.id == aid).unwrap().planning;
    let decay = (combat_world.st.defines.planning_decay as f64 * 1000.0).round() as i16;
    assert_eq!(after, 200 - decay);
    division_upkeep_with_border_skip(&mut combat_world, &skip);
    assert_eq!(combat_world.divisions.iter().find(|d| d.id == aid).unwrap().planning, after);
}

fn tactic_fixture() -> World {
    let mut w = fixture();
    neutral_leaders(&mut w);
    w.war.conflicts.border_wars[0].combat_width = 40;
    let catalog = aoww_core::land_tactics_catalog::TacticCatalog::parse(
        r#"
        tactic_border_attack = { is_attacker = yes active = no trigger = { is_attacker = yes phase = no }
            base = { factor = 1 } combat_width = 0.5 attacker = 0.5 }
        tactic_border_defend = { is_attacker = no active = yes trigger = { is_attacker = no phase = no }
            base = { factor = 1 } }
        tactic_unknown_attack = { is_attacker = yes active = yes trigger = { unsupported_border_trigger = yes }
            base = { factor = 1000000 } attacker = 100 }
    "#,
    );
    assert_eq!(catalog.tactics.len(), 3, "fixture uses original tactic_* IDs accepted by the real catalog parser");
    assert!(catalog.get("tactic_border_attack").is_some());
    assert!(catalog.unknown_root_keys.is_empty());
    Arc::make_mut(&mut w.st).land_tactics = Arc::new(catalog);
    let (a, d) = states(&w);
    let ap = battlefield_province(&w, a);
    let dp = battlefield_province(&w, d);
    for _ in 0..4 {
        add(&mut w, 0, ap);
        add(&mut w, 1, dp);
    }
    w
}

#[test]
fn border_tactics_unlocks_width_and_damage_reach_actual_combat() {
    let mut locked = tactic_fixture();
    let mut unlocked = locked.clone();
    unlocked.combat.tactics.enabled_tactics[0].insert("tactic_border_attack".into());
    let predicted = border_war_participant_ids(&unlocked);
    let locked_predicted = border_war_participant_ids(&locked);
    assert!(predicted.len() > locked_predicted.len(), "actual tactics widen the committed forces before the central skip snapshot");
    aoww_core::testkit::scenarios::tick_border_wars(&mut locked);
    aoww_core::testkit::scenarios::tick_border_wars(&mut unlocked);
    let actual = |w: &World| w.divisions.iter().filter(|d| d.exp > 0).map(|d| d.id).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(actual(&unlocked), predicted, "the central snapshot contains exactly the forces actually committed by tick");
    assert_eq!(actual(&locked), locked_predicted);
    assert!(unlocked.war.conflicts.border_wars[0].balance > locked.war.conflicts.border_wars[0].balance);
    let state = unlocked.war.conflicts.border_wars[0].tactics.as_ref().unwrap();
    assert_eq!(state.attacker_tactic.as_deref(), Some("tactic_border_attack"));
    assert_eq!(state.rounds, 2, "native 12-hour reselection runs twice in a summary day");
    // v165's first actual resolution is hour 1, then 13; the next is 25.
    // See docs/land.md's persistent hourly engagement contract.
    assert_eq!(state.next_reselect_hour, 25);
    let locked_state = locked.war.conflicts.border_wars[0].tactics.as_ref().unwrap();
    assert_eq!(locked_state.attacker_tactic, None, "locked and Unknown candidates remain unavailable");
    assert_eq!(locked_state.rounds, 2, "a missing eligible tactic still respects the native reselection clock");
    assert_eq!(locked_state.next_reselect_hour, 25);
    assert!(unlocked.divisions.iter().filter(|d| d.exp > 0).count() > locked.divisions.iter().filter(|d| d.exp > 0).count());
    // The first actual hourly fight retains damage below one organisation
    // point. Preserve the physical loss witness after the next real day,
    // alongside the first-day width, XP and native tactic-clock assertions.
    assert!(unlocked.war.conflicts.border_wars[0].org_damage_carry[1] > 0);
    locked.day += 1;
    unlocked.day += 1;
    aoww_core::testkit::scenarios::tick_border_wars(&mut locked);
    aoww_core::testkit::scenarios::tick_border_wars(&mut unlocked);
    assert!(unlocked.divisions.iter().filter(|d| d.owner == 1).any(|d| d.org < FULL));
}

#[test]
fn border_daily_path_is_identical_with_one_and_eight_threads() {
    let seed = tactic_fixture();
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut w = seed.clone();
            w.combat.tactics.enabled_tactics[0].insert("tactic_border_attack".into());
            // Real step_day supplies local demand, hourly service and border/upkeep hooks.
            for _ in 0..3 {
                aoww_core::sim::world_day::step_day(&mut w);
            }
            assert!(w.war.conflicts.border_wars[0].tactics.as_ref().unwrap().rounds >= 2);
            (aoww_core::sim::world_day::checksum(&w), aoww_core::testkit::world_bytes(&w))
        })
    };
    assert_eq!(run(1), run(8));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn border_real_traits_and_zero_factor_sources_reach_actual_tick() {
    let dir = aoww_core::testkit::game_dir().expect("real data required");
    let catalog = aoww_core::testkit::scenarios::load_border_war_traits(&dir).unwrap();
    assert_eq!(catalog.traits["desert_fox"].terrain["desert"].attack, 0.1);
    assert_eq!(catalog.traits["infantry_leader"].modifiers["army_infantry_defence_factor"], 0.13);
    assert!(catalog.traits["trickster"].modifiers.contains_key("recon_factor"));
    // Since v140 marshal traits are in the catalog, kept to the marshal's own command.
    assert!(
        catalog.traits.get("logistics_wizard").is_none_or(|t| t.modifiers.is_empty() && t.shared_modifiers.is_empty()),
        "a marshal-only trait must not grant a corps commander its modifier"
    );
    let prc = std::fs::read_to_string(dir.join("common/decisions/PRC.txt")).unwrap();
    assert!(prc.contains("dig_in_factor = 0") && prc.contains("terrain_factor = 0"));
    let planning = std::fs::read_to_string(dir.join("common/unit_leader/00_planning_skills.txt")).unwrap();
    let logistics = std::fs::read_to_string(dir.join("common/unit_leader/00_logistics_skills.txt")).unwrap();
    assert!(planning.contains("planning_speed = 0.05") && planning.contains("max_planning = 0.02"));
    assert!(logistics.contains("supply_consumption_factor = -0.025"));
    let mut w = fixture();
    let (_, defender) = pair(&mut w);
    let p = w.divisions.iter().find(|d| d.id == defender).unwrap().loc;
    terrain(&mut w, p, "desert", 130);
    Arc::make_mut(&mut w.st).border_war_traits = Arc::new(catalog);
    let mut plain = w.clone();
    assert!(aoww_core::testkit::steps::change_character_trait(&mut w, 0, "desert_fox", true, None, None));
    aoww_core::testkit::scenarios::tick_border_wars(&mut w);
    aoww_core::testkit::scenarios::tick_border_wars(&mut plain);
    assert!(
        w.war.conflicts.border_wars[0].balance > plain.war.conflicts.border_wars[0].balance,
        "the native nested terrain trait improves actual attack against desert"
    );
    w.day += 1;
    plain.day += 1;
    assert!(aoww_core::testkit::steps::change_character_trait(&mut w, 0, "desert_fox", false, None, None));
    assert!(!border_war_traits(&w, &w.war.conflicts.border_wars[0].attacker).contains(&"desert_fox".into()));
    // Personality planning traits (type=land) are loaded as well as earned corps traits.
    assert_eq!(w.st.border_war_traits.traits["trait_reckless"].modifiers["planning_speed"], 0.20);
    let mut defense = fixture();
    pair(&mut defense);
    Arc::make_mut(&mut defense.st).border_war_traits = w.st.border_war_traits.clone();
    let mut plain_defense = defense.clone();
    assert!(aoww_core::testkit::steps::change_character_trait(&mut defense, 3, "infantry_leader", true, None, None));
    aoww_core::testkit::scenarios::tick_border_wars(&mut defense);
    aoww_core::testkit::scenarios::tick_border_wars(&mut plain_defense);
    assert!(
        defense.war.conflicts.border_wars[0].balance < plain_defense.war.conflicts.border_wars[0].balance,
        "native infantry defence affects the selected defender's actual units"
    );
    let mut dig = fixture();
    let (id, _) = pair(&mut dig);
    Arc::make_mut(&mut dig.st).border_war_traits = w.st.border_war_traits.clone();
    let mut plain_dig = dig.clone();
    assert!(aoww_core::testkit::steps::change_character_trait(&mut dig, 0, "ambusher", true, None, None));
    for _ in 0..50 {
        division_upkeep(&mut dig);
        division_upkeep(&mut plain_dig);
        dig.day += 1;
        plain_dig.day += 1;
    }
    let dug = dig.divisions.iter().find(|d| d.id == id).unwrap().entrenchment;
    let plain_dug = plain_dig.divisions.iter().find(|d| d.id == id).unwrap().entrenchment;
    assert!(dug > plain_dug, "native max_dig_in reaches the real entrenchment ceiling instead of only a combat preview");
}

#[test]
fn border_malformed_numeric_effects_fail_before_creating_state() {
    for (side, root) in [
        ("num_provinces = 1.5", ""),
        ("num_provinces = -1", ""),
        ("num_provinces = 0", ""),
        ("num_provinces = missing_border_count", ""),
        ("num_provinces = 4294967296", ""),
        ("dig_in_factor = -1", ""),
        ("terrain_factor = -1", ""),
        ("terrain_factor = 1e100", ""),
        ("", "combat_width = -1"),
        ("", "combat_width = 2.5"),
        ("", "combat_width = missing_border_width"),
        ("", "minimum_duration_in_days = -1"),
        ("", "minimum_duration_in_days = 0.5"),
        ("", "minimum_duration_in_days = missing_border_duration"),
    ] {
        let mut w = leaders_world();
        let (a, d) = states(&w);
        let before = aoww_core::sim::world_day::checksum(&w);
        let s = script(&format!(
            "start_border_war = {{ {root} attacker = {{ state = {} {side} }} defender = {{ state = {} }} }}",
            w.st.states[a].id, w.st.states[d].id
        ));
        aoww_core::script::effect_dispatch::run_effects(&mut w, &s, 0);
        assert!(w.war.conflicts.border_wars.is_empty(), "{side} {root}");
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "{side} {root}");
    }
    let w = leaders_world();
    assert_eq!(
        aoww_core::testkit::scenarios::select_border_war_leader(&w, CountryId(0), Some(&script("base = missing_border_score")), 0),
        None
    );
    assert_eq!(
        aoww_core::testkit::scenarios::select_border_war_leader(
            &w,
            CountryId(0),
            Some(&script("base = 1 modifier = { always = yes factor = missing_border_score }")),
            0
        ),
        None
    );
    assert_eq!(
        aoww_core::testkit::scenarios::select_border_war_leader(
            &w,
            CountryId(0),
            Some(&script("base = 1e308 modifier = { always = yes factor = 1e308 }")),
            0
        ),
        None
    );
}

#[test]
fn border_zero_power_with_troops_is_not_an_empty_state() {
    let mut w = fixture();
    neutral_leaders(&mut w);
    let (id, _) = pair(&mut w);
    w.war.conflicts.border_wars[0].attacker.modifier = -1000;
    for _ in 0..w.st.defines.border_war_empty_days + 1 {
        aoww_core::testkit::scenarios::tick_border_wars(&mut w);
        w.day += 1;
    }
    assert_eq!(w.war.conflicts.border_wars.len(), 1, "real troops obey minimum duration instead of being defeated as an empty state");
    assert_eq!(w.war.conflicts.border_wars[0].attacker.empty_days, 0);
    assert!(w.war.conflicts.border_wars[0].balance < 0);
    assert!(
        w.divisions.iter().find(|d| d.id == id).unwrap().exp > 0,
        "being attacked is actual combat even when an offensive modifier removes power"
    );
    let mut both = fixture();
    neutral_leaders(&mut both);
    pair(&mut both);
    both.war.conflicts.border_wars[0].attacker.modifier = -1000;
    both.war.conflicts.border_wars[0].defender.modifier = -1000;
    aoww_core::testkit::scenarios::tick_border_wars(&mut both);
    assert_eq!(both.war.conflicts.border_wars[0].balance, 0, "two zero powers never divide by zero or manufacture an empty opponent");
    assert_eq!((both.war.conflicts.border_wars[0].attacker.empty_days, both.war.conflicts.border_wars[0].defender.empty_days), (0, 0));
}

#[test]
fn border_existing_country_tech_and_supply_modifiers_affect_actual_fight() {
    let mut base = fixture();
    neutral_leaders(&mut base);
    pair(&mut base);
    let mut bonus = base.clone();
    let mut shortage = base.clone();
    bonus.research.tech_soft_attack[0] = 0.25;
    bonus.countries.country_mods[0].army_attack = 0.25;
    shortage.divisions.iter_mut().find(|d| d.owner == 0).unwrap().supply_lack = 1000;
    aoww_core::testkit::scenarios::tick_border_wars(&mut base);
    aoww_core::testkit::scenarios::tick_border_wars(&mut bonus);
    aoww_core::testkit::scenarios::tick_border_wars(&mut shortage);
    assert_eq!(base.war.conflicts.border_wars[0].balance, 0);
    assert!(
        bonus.war.conflicts.border_wars[0].balance > base.war.conflicts.border_wars[0].balance,
        "ordinary tech/country attack factors also reach border combat"
    );
    assert!(
        shortage.war.conflicts.border_wars[0].balance < base.war.conflicts.border_wars[0].balance,
        "real supply shortage reduces both attacker attack and breakthrough effectiveness"
    );
    // v165 integrates damage over actual hours, retaining sub-integer points
    // (docs/land.md), rather than applying the final daily balance once
    // to the whole day's damage.
    // This small bonus first accumulates fractional damage; retain the original
    // physical org-loss assertion after the following real day crosses a point.
    assert!(
        bonus.war.conflicts.border_wars[0].org_damage_carry[1] > 0,
        "the first day's actual bonus fight records fractional defender damage"
    );
    assert_eq!(bonus.divisions.iter().find(|d| d.owner == 1).unwrap().org, FULL);
    base.day += 1;
    bonus.day += 1;
    shortage.day += 1;
    aoww_core::testkit::scenarios::tick_border_wars(&mut base);
    aoww_core::testkit::scenarios::tick_border_wars(&mut bonus);
    aoww_core::testkit::scenarios::tick_border_wars(&mut shortage);
    assert_eq!(base.war.conflicts.border_wars[0].balance, 0);
    assert!(bonus.war.conflicts.border_wars[0].balance > base.war.conflicts.border_wars[0].balance);
    assert!(shortage.war.conflicts.border_wars[0].balance < base.war.conflicts.border_wars[0].balance);
    assert!(bonus.divisions.iter().find(|d| d.owner == 1).unwrap().org < FULL);
    assert!(shortage.divisions.iter().find(|d| d.owner == 0).unwrap().org < FULL);
}

#[test]
fn special_terrain_recipient_modifiers_reach_real_border_power_only_at_river_or_fort() {
    let mut w = fixture();
    neutral_leaders(&mut w);
    pair(&mut w);
    let ap = w.war.conflicts.border_wars[0].attacker.battle_provinces[0];
    let dp = w.war.conflicts.border_wars[0].defender.battle_provinces[0];
    let mut units = aoww_core::units_data::UnitData::default();
    units.sub_units.insert(
        "infantry".into(),
        aoww_core::units_data::SubUnit {
            name: "infantry".into(),
            max_strength: 25.0,
            max_organisation: 60.0,
            combat_width: 2.0,
            need: [("infantry_equipment".into(), 100)].into(),
            ..Default::default()
        },
    );
    let t = DivisionTemplate { infantry_battalions: 1, ..Default::default() };
    let stats = aoww_core::equipment::Stats { soft_attack: 20.0, defense: 20.0, breakthrough: 10.0, ..Default::default() };
    let base = template_combat_with_mods(&t, &stats, &units, |_| stats, &HashMap::new()).unwrap();
    let (tree, _) = aoww_core::pdx::parse("river = { attack = 0.1 defence = 0.05 } fort = { attack = 0.2 defence = 0.1 }");
    let mods = HashMap::from([("infantry".into(), aoww_core::units_data::parse_sub_unit_modifier(&tree).unwrap())]);
    let boosted = template_combat_with_mods(&t, &stats, &units, |_| stats, &mods).unwrap();
    let power = |w: &World, attacking: bool| {
        let war = &w.war.conflicts.border_wars[0];
        let (attack, actual_attackers) = border_war_power_in(w, &war.attacker, 80, true, &[dp], 1.0, &[]);
        if attacking { attack } else { border_war_power_in(w, &war.defender, 80, false, &[ap], 1.0, &actual_attackers).0 }
    };
    w.countries.template_combat[0][0] = Some(base);
    w.countries.template_combat[1][0] = Some(base);
    let plain = (power(&w, true), power(&w, false));
    w.countries.template_combat[0][0] = Some(boosted);
    w.countries.template_combat[1][0] = Some(boosted);
    assert_eq!((power(&w, true), power(&w, false)), plain);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).set_river_edges(vec![(ap.min(dp), ap.max(dp), 3)]);
    let boosted_river = (power(&w, true), power(&w, false));
    w.countries.template_combat[0][0] = Some(base);
    w.countries.template_combat[1][0] = Some(base);
    let plain_river = (power(&w, true), power(&w, false));
    assert!(boosted_river.0 > plain_river.0 && boosted_river.1 > plain_river.1);
    // Withdrawn injured enemies retain positive strength/org but cannot create
    // the crossing situation. The same exclusion applies to third countries.
    let attacker_id = w.divisions.iter().find(|d| d.owner == 0 && d.loc == ap).unwrap().id;
    w.war.conflicts.border_wars[0].attacker.injured.push(BorderInjuredUnit { division: attacker_id, withdrawn_hour: 0 });
    let no_crossing = power(&w, false);
    w.countries.template_combat[1][0] = Some(boosted);
    assert_eq!(power(&w, false), no_crossing, "injured enemy must not grant river defense");
    w.divisions.retain(|d| d.id != attacker_id);
    add(&mut w, 2, ap);
    w.war.conflicts.border_wars[0].attacker.injured.clear();
    w.countries.template_combat[1][0] = Some(base);
    let third_country = power(&w, false);
    w.countries.template_combat[1][0] = Some(boosted);
    assert_eq!(power(&w, false), third_country, "third-country troops on attacker battlefield are not this opposing side");
    // Restore a genuine eligible attacker for the fort and factor-zero checks.
    add(&mut w, 0, ap);
    w.countries.template_combat[0][0] = Some(base);
    w.countries.template_combat[1][0] = Some(base);

    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).set_river_edges(Vec::new());
    w.buildings.land_forts[dp as usize] = 5;
    let plain_fort = (power(&w, true), power(&w, false));
    w.countries.template_combat[0][0] = Some(boosted);
    w.countries.template_combat[1][0] = Some(boosted);
    let boosted_fort = (power(&w, true), power(&w, false));
    assert!(boosted_fort.0 > plain_fort.0 && boosted_fort.1 > plain_fort.1);
    w.war.conflicts.border_wars[0].attacker.terrain = 0;
    w.war.conflicts.border_wars[0].defender.terrain = 0;
    let off = (power(&w, true), power(&w, false));
    w.countries.template_combat[0][0] = Some(base);
    w.countries.template_combat[1][0] = Some(base);
    assert_eq!((power(&w, true), power(&w, false)), off);
}
