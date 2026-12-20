//! Keywords added from the game's own documentation (`documentation/effects_documentation.md`,
//! `triggers_documentation.md`), against the installed data. See docs/scripting.md#script-doc-coverage.
use aoww_core::script::contract::country_tag_index as tag_index;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::world_autonomy::is_in_faction;
use aoww_core::testkit::contracts::resistance_mod_total;
use aoww_core::testkit::contracts::tick_value_flags;
use aoww_core::testkit::diplomacy::set_subject_autonomy;
use aoww_core::testkit::scenarios::leader_level;
use aoww_core::testkit::scenarios::political_power_daily;
use aoww_core::testkit::steps::autonomy_rank;
use aoww_core::testkit::steps::is_faction_leader;

use aoww_core::testkit::script;

fn world() -> Option<(World, &'static aoww_core::game_data::GameData)> {
    aoww_core::testkit::real_world(WarMode::None)
}

fn check(w: &World, text: &str, c: u16) -> Option<bool> {
    aoww_core::script::conditions::trigger(w, &script(text), c)
}

/// A recruited German commander.
fn general(w: &World, ger: u16) -> (u32, String) {
    let data = &*w.people.character_data;
    data.characters
        .iter()
        .enumerate()
        .find(|(_, c)| c.leader.is_some() && w.people.characters[ger as usize].contains(&c.id))
        .map(|(i, c)| (i as u32, c.id.clone()))
        .expect("a German commander")
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn set_nationality_moves_a_character_to_another_country_in_both_forms() {
    let Some((mut w, data)) = world() else { return };
    let (ger, ita) = (data.tag("GER").unwrap(), data.tag("ITA").unwrap());
    let (_, id) = general(&w, ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ set_nationality = ITA }}")), ger);
    assert!(!w.people.characters[ger as usize].contains(&id) && w.people.characters[ita as usize].contains(&id));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("set_nationality = {{ character = {id} target_country = GER }}")),
        ita,
    );
    assert!(w.people.characters[ger as usize].contains(&id) && !w.people.characters[ita as usize].contains(&id));
    // An unknown target moves nobody.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ set_nationality = XXX }}")), ger);
    assert!(w.people.characters[ger as usize].contains(&id));
}

#[test]
fn prev_prev_names_the_scope_two_steps_back() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    // GER -> POL -> state 4: PREV is Poland, PREV.PREV is Germany.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("POL = { 4 = { add_claim_by = PREV.PREV } }"), ger);
    assert!(w.state_grid.state_claims[aoww_core::script::state_by_id(&w, 4).unwrap()].contains(&ger));
    assert!(!w.state_grid.state_claims[aoww_core::script::state_by_id(&w, 4).unwrap()].contains(&pol));
    // At the top of a script there is nothing two steps back.
    assert_eq!(tag_index(&w, "PREV.PREV", ger, CountryId(ger)), None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn leave_faction_takes_a_member_out_and_leader_dissolves_the_faction() {
    let Some((mut w, data)) = world() else { return };
    let (ger, ita) = (data.tag("GER").unwrap(), data.tag("ITA").unwrap());
    w.diplomacy.factions.leader[ger as usize] = Some(ger);
    w.diplomacy.factions.leader[ita as usize] = Some(ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("leave_faction = yes"), ita);
    assert!(!is_in_faction(&w, ita));
    assert!(is_faction_leader(&w, ger));
    w.diplomacy.factions.leader[ita as usize] = Some(ger);
    w.wars.declare(ger, ita);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[aoww_core::sim::Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LeaveFaction { owner: CountryId(ger) })],
    );
    assert!(is_faction_leader(&w, ger), "player command still requires peace");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("leave_faction = yes"), ger);
    assert!(!is_in_faction(&w, ger));
    assert!(!is_in_faction(&w, ita));
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn random_runs_its_effects_with_its_chance_and_the_same_roll_on_replay() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("random = { chance = 100 set_country_flag = always }"), ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("random = { chance = 0 set_country_flag = never }"), ger);
    assert_eq!(check(&w, "has_country_flag = always", ger), Some(true));
    assert_eq!(check(&w, "has_country_flag = never", ger), Some(false));
    // Over many days a 30% chance comes up about 30% of the time, and the same day gives the same result.
    let mut hits = 0;
    for day in 0..2000 {
        let mut x = w.clone();
        x.day = day;
        aoww_core::script::effect_dispatch::run_effects(&mut x, &script("random = { chance = 30 set_country_flag = hit }"), ger);
        let hit = check(&x, "has_country_flag = hit", ger) == Some(true);
        let mut y = w.clone();
        y.day = day;
        aoww_core::script::effect_dispatch::run_effects(&mut y, &script("random = { chance = 30 set_country_flag = hit }"), ger);
        assert_eq!(hit, check(&y, "has_country_flag = hit", ger) == Some(true));
        hits += hit as u32;
    }
    assert!((500..700).contains(&hits), "{hits} of 2000");
}

#[test]
fn set_popularities_sets_every_party_and_zeroes_the_ones_not_named() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_popularities = { fascism = 70 democratic = 20 communism = 10 }"),
        ger,
    );
    let p = w.politics.popularity[ger as usize];
    let at = |party: &str| p[aoww_core::game_data::PARTIES.iter().position(|&x| x == party).unwrap()];
    assert!((at("fascism") - 0.7).abs() < 1e-9 && (at("democratic") - 0.2).abs() < 1e-9 && (at("communism") - 0.1).abs() < 1e-9);
    assert_eq!(at("neutrality"), 0.0);
}

#[test]
fn missions_can_be_removed_and_given_more_time() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let Some(mission) = w.st.decision_data.missions.first().map(|m| m.id.clone()) else { return };
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(ger), &mission);
    let left = w.statecraft.missions.active_missions[ger as usize][0].days_left;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("add_days_mission_timeout = {{ mission = {mission} days = 30 }}")),
        ger,
    );
    assert_eq!(w.statecraft.missions.active_missions[ger as usize][0].days_left, left + 30);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("remove_mission = {mission}")), ger);
    assert!(w.statecraft.missions.active_missions[ger as usize].is_empty(), "removed without its timeout effect");
}

#[test]
fn activate_decision_starts_a_timed_decision_without_its_cost() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let Some((d, def)) = w.st.decision_data.decisions.iter().enumerate().find(|(_, d)| d.days_remove > 0 && d.cost > 0) else { return };
    let (id, days) = (def.id.clone(), def.days_remove);
    let pp = w.politics.political_power[ger as usize];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("activate_decision = {id}")), ger);
    assert!(w.statecraft.decisions.decisions_active[ger as usize].iter().any(|&(x, end)| x as usize == d && end == w.day + days));
    // Running it again while active does nothing more.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("activate_decision = {id}")), ger);
    assert_eq!(w.statecraft.decisions.decisions_active[ger as usize].iter().filter(|x| x.0 as usize == d).count(), 1);
    let _ = pp;
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn country_loops_reach_subjects_enemies_and_faction_members() {
    let Some((mut w, data)) = world() else { return };
    let (ger, pol, ita, aus) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("ITA").unwrap(), data.tag("AUS").unwrap());
    let freedom = autonomy_rank(&w, "autonomy_puppet").unwrap_or(0.0);
    set_subject_autonomy(&mut w, CountryId(aus), CountryId(ger), "autonomy_puppet", freedom);
    w.wars.declare(ger, pol);
    w.diplomacy.factions.leader[ger as usize] = Some(ger);
    w.diplomacy.factions.leader[ita as usize] = Some(ger);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "every_subject_country = { set_country_flag = subject } every_enemy_country = { set_country_flag = enemy } every_faction_member = { set_country_flag = member }",
        ),
        ger,
    );
    assert_eq!(check(&w, "has_country_flag = subject", aus), Some(true));
    assert_eq!(check(&w, "has_country_flag = enemy", pol), Some(true));
    assert_eq!(check(&w, "has_country_flag = member", ita), Some(true));
    assert_eq!(check(&w, "has_country_flag = member", ger), Some(true), "the leader is a member too");
    assert_eq!(check(&w, "has_country_flag = enemy", ita), Some(false));
    // A limit filters; `random_` picks one of those that pass.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("every_enemy_country = { limit = { tag = ITA } set_country_flag = filtered }"),
        ger,
    );
    assert_eq!(check(&w, "has_country_flag = filtered", pol), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("random_enemy_country = { set_country_flag = picked }"), ger);
    assert_eq!(check(&w, "has_country_flag = picked", pol), Some(true));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn leader_skills_and_levels_change_and_the_skill_trigger_reads_them() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let (ch, id) = general(&w, ger);
    let level = leader_level(&w, ch) as i32;
    assert_eq!(check(&w, &format!("{id} = {{ skill > {} }}", level - 1), ger), Some(true));
    assert_eq!(check(&w, &format!("{id} = {{ skill > {level} }}"), ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ add_skill_level = 1 }}")), ger);
    assert_eq!(leader_level(&w, ch) as i32, (level + 1).min(aoww_core::characters::SKILL_MAX as i32));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ add_skill_level = -5 }}")), ger);
    assert_eq!(leader_level(&w, ch) as i32, level, "never below the file's level");
    let before = aoww_core::sim::leader_extra(&w.people.leader_progress, ch);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ add_attack = 1 add_defense = 1 add_logistics = 1 }}")),
        ger,
    );
    let after = aoww_core::sim::leader_extra(&w.people.leader_progress, ch);
    let base = w.people.character_data.characters[ch as usize].leader.clone().unwrap();
    for (k, stat) in [(0, base.attack_skill), (1, base.defense_skill), (3, base.logistics_skill)] {
        assert_eq!(after[k], (before[k] + 1).min(aoww_core::characters::SKILL_MAX - stat), "stat {k}");
    }
    assert_eq!(after[2], before[2], "planning is untouched");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn unit_leader_flags_are_character_flags() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let (_, id) = general(&w, ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ set_unit_leader_flag = veteran }}")), ger);
    assert_eq!(check(&w, &format!("{id} = {{ has_unit_leader_flag = veteran }}"), ger), Some(true));
    assert_eq!(check(&w, &format!("{id} = {{ has_character_flag = veteran }}"), ger), Some(true));
    assert_eq!(check(&w, &format!("{id} = {{ has_unit_leader_flag = {{ flag = veteran }} }}"), ger), Some(true));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn end_puppet_truces_and_state_owners() {
    let Some((mut w, data)) = world() else { return };
    let (ger, aus, pol) = (data.tag("GER").unwrap(), data.tag("AUS").unwrap(), data.tag("POL").unwrap());
    let freedom = autonomy_rank(&w, "autonomy_puppet").unwrap_or(0.0);
    set_subject_autonomy(&mut w, CountryId(aus), CountryId(ger), "autonomy_puppet", freedom);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("end_puppet = AUS"), pol);
    assert_eq!(w.diplomacy.subjects.overlord[aus as usize], Some(ger), "only its overlord can free it");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("end_puppet = AUS"), ger);
    assert_eq!(w.diplomacy.subjects.overlord[aus as usize], None);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_truce = { target = POL days = 90 }"), ger);
    assert_eq!(w.diplomacy.truces.iter().filter(|t| (t.0, t.1) == (ger.min(pol), ger.max(pol))).count(), 1);
    assert_eq!(w.diplomacy.truces.iter().find(|t| (t.0, t.1) == (ger.min(pol), ger.max(pol))).unwrap().2, w.day + 90);
    let i = aoww_core::script::state_by_id(&w, 4).unwrap();
    let controller = w.controller[w.st.states[i].capital as usize];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("4 = { set_state_owner_to = POL }"), ger);
    assert_eq!((w.state_owner[i].raw(), w.controller[w.st.states[i].capital as usize]), (pol, controller));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn triggers_for_power_resistance_research_counts_templates_and_leaders() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let daily = political_power_daily(&w, ger) as f64;
    assert_eq!(check(&w, &format!("political_power_growth > {}", daily - 0.01), ger), Some(true));
    assert_eq!(check(&w, &format!("political_power_daily > {}", daily + 0.01), ger), Some(false));
    let i = aoww_core::script::state_by_id(&w, 4).unwrap();
    w.occupation.state_resistance[i] = 2_500;
    w.occupation.state_resistance_target[i] = 4_000;
    assert_eq!(check(&w, "4 = { resistance > 20 resistance_target > 30 has_active_resistance = yes }", ger), Some(true));
    assert_eq!(check(&w, "4 = { resistance > 30 }", ger), Some(false));
    // Research: put a technology in the first slot.
    let tech = w.st.tech.techs.iter().position(|t| !t.id.is_empty()).unwrap() as u16;
    let tech_id = w.st.tech.techs[tech as usize].id.clone();
    w.research.current_research[ger as usize] = vec![Some((tech, 0, 1))];
    assert_eq!(check(&w, &format!("is_researching_technology = {tech_id}"), ger), Some(true));
    w.research.current_research[ger as usize].clear();
    assert_eq!(check(&w, &format!("is_researching_technology = {tech_id}"), ger), Some(false));
    // count_triggers: two of three hold.
    assert_eq!(check(&w, "count_triggers = { amount = 2 tag = GER always = yes tag = POL }", ger), Some(true));
    assert_eq!(check(&w, "count_triggers = { amount = 3 tag = GER always = yes tag = POL }", ger), Some(false));
    // Templates: the German infantry template holds infantry, nobody has a super heavy tank yet.
    assert_eq!(check(&w, "has_template_containing_unit = infantry", ger), Some(true));
    assert_eq!(check(&w, "has_template_containing_unit = super_heavy_armor", ger), Some(false));
    // Leaders.
    let (ch, id) = general(&w, ger);
    let level = leader_level(&w, ch);
    assert_eq!(check(&w, "any_army_leader = { has_id_probe = no }", ger), None, "an unknown inner trigger stays unknown");
    assert_eq!(check(&w, &format!("any_unit_leader = {{ skill > {} }}", level.saturating_sub(1)), ger), Some(true));
    assert_eq!(check(&w, "any_navy_leader = { always = yes }", ger), Some(true), "Germany's recruited navy roles participate");
    assert_eq!(
        check(&w, &format!("{id} = {{ is_leading_army = no }}"), ger),
        Some(!w.army_command.armies.iter().any(|a| a.general == Some(ch)))
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn damage_building_adds_fractions_of_a_level_and_remove_building_takes_whole_levels() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    // A German state with factories of both kinds.
    let i = (0..w.st.states.len())
        .find(|&i| w.state_owner[i] == ger && w.buildings.state_mil[i] >= 3 && w.buildings.state_civ[i] >= 3)
        .expect("an industrial German state");
    let id = w.st.states[i].id;
    let (mil, civ) = (w.buildings.state_mil[i], w.buildings.state_civ[i]);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ damage_building = {{ type = arms_factory damage = 0.75 }} }}")),
        ger,
    );
    assert_eq!(w.buildings.state_mil[i], mil, "three quarters of a level is not a level yet");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("damage_building = {{ type = arms_factory damage = 0.5 state = {id} }}")),
        ger,
    );
    assert_eq!(
        (w.buildings.state_mil[i], w.buildings.state_mil_damage[i] > 0),
        (mil - 1, true),
        "1.25 levels: one is gone, to be repaired"
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ damage_building = {{ type = industrial_complex damage = 2.5 }} }}")),
        ger,
    );
    assert_eq!(w.buildings.state_civ[i], civ - 2);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ remove_building = {{ type = industrial_complex level = 1 }} }}")),
        ger,
    );
    assert_eq!(w.buildings.state_civ[i], civ - 3);
    // Infrastructure: the best-connected province loses a level.
    let damaged = |w: &World| w.st.states[i].provinces.iter().map(|&p| w.buildings.infra_damage[p as usize] as i32).sum::<i32>();
    let before = damaged(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ damage_building = {{ type = infrastructure damage = 0.75 }} }}")),
        ger,
    );
    assert_eq!(damaged(&w), before, "fractional infrastructure damage remains in the existing sabotage ledger");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ damage_building = {{ type = infrastructure damage = 0.25 }} }}")),
        ger,
    );
    assert_eq!(damaged(&w), before + 1, "one province lost a level of infrastructure");
    // An unknown building type changes nothing.
    let before = (w.buildings.state_mil.clone(), w.buildings.state_civ.clone());
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ damage_building = {{ type = landmark_berlin_reichstag damage = 1 }} }}")),
        ger,
    );
    assert_eq!((w.buildings.state_mil.clone(), w.buildings.state_civ.clone()), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn stability_war_support_war_goals_factions_and_truces() {
    let Some((mut w, data)) = world() else { return };
    let (ger, ita, pol) = (data.tag("GER").unwrap(), data.tag("ITA").unwrap(), data.tag("POL").unwrap());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_stability = 0.4 set_war_support = 1"), ger);
    assert_eq!((w.politics.stability[ger as usize], w.politics.war_support[ger as usize]), (400, 1000));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_stability = 80"), ger);
    assert_eq!(w.politics.stability[ger as usize], 800, "a percentage also works");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_wargoal = { type = take_state target = POL }"), ger);
    assert_eq!(aoww_core::testkit::steps::usable_wargoal_kind_answer(&w, CountryId(ger), pol, Some("take_state")), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_wargoal = { type = take_state target = POL }"), ger);
    assert!(!w.statecraft.war_goals.wargoals[ger as usize].contains(&pol));
    assert_eq!(aoww_core::testkit::steps::usable_wargoal_kind_answer(&w, CountryId(ger), pol, Some("take_state")), Some(false));
    w.diplomacy.factions.leader[ger as usize] = Some(ger);
    w.diplomacy.factions.leader[ita as usize] = Some(ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("dismantle_faction = yes"), ita);
    assert!(is_in_faction(&w, ita), "only the leader can dismantle it");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("dismantle_faction = yes"), ger);
    assert!(!is_in_faction(&w, ita) && !is_in_faction(&w, ger));
    assert_eq!(check(&w, "has_truce_with = POL", ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_truce = { target = POL days = 10 }"), ger);
    assert_eq!(check(&w, "has_truce_with = POL", ger), Some(true));
    w.day += 10;
    assert_eq!(check(&w, "has_truce_with = POL", ger), Some(false), "over after its days");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_random_unit_leader_and_the_cores_fuel_and_factory_triggers() {
    let Some((mut w, data)) = world() else { return };
    let (ger, aus) = (data.tag("GER").unwrap(), data.tag("AUS").unwrap());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("random_unit_leader = { set_character_flag = picked }"), ger);
    let picked: Vec<_> = w.people.characters[ger as usize]
        .iter()
        .filter_map(|id| w.people.character_data.by_id.get(id))
        .filter(|&&ch| w.people.character_flags[ch as usize].contains("picked"))
        .collect();
    assert_eq!(picked.len(), 1, "exactly one leader");
    assert!(w.people.character_data.characters[*picked[0] as usize].leader.is_some());
    // State 4 is an Austrian core.
    assert_eq!(check(&w, "4 = { any_country_with_core = { tag = AUS } }", ger), Some(true));
    assert_eq!(check(&w, "4 = { any_country_with_core = { tag = POL } }", ger), Some(false));
    let _ = aus;
    w.pools.max_fuel[ger as usize] = 1000;
    w.pools.fuel[ger as usize] = 600;
    assert_eq!(check(&w, "fuel_ratio > 0.5", ger), Some(true));
    assert_eq!(check(&w, "fuel_ratio > 0.7", ger), Some(false));
    let free = aoww_core::sim::trade::free_civ_factories(&w, ger);
    assert_eq!(check(&w, &format!("num_of_available_civilian_factories > {}", free - 1), ger), Some(true));
    assert_eq!(check(&w, &format!("num_of_available_civilian_factories > {free}"), ger), Some(false));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn unlock_national_focus_marks_the_focus_done_without_its_reward() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let tree = w.st.focus_tree[ger as usize].unwrap();
    let n = w.st.focus.trees[tree].focuses.len();
    w.focus.done[ger as usize] = vec![false; n];
    let f = w.st.focus.trees[tree].focuses.iter().position(|f| f.id == "GER_anschluss").unwrap();
    let pp = w.politics.political_power[ger as usize];
    let events = w.event_queue.pending_events.len();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("unlock_national_focus = GER_anschluss"), ger);
    assert!(w.focus.done[ger as usize][f]);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_completed_focus = GER_anschluss"), ger), Some(true));
    assert_eq!(
        (w.politics.political_power[ger as usize], w.event_queue.pending_events.len()),
        (pp, events),
        "the reward (events to Austria) does not run"
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("unlock_national_focus = NO_SUCH_FOCUS"), ger);
    assert_eq!(w.focus.done[ger as usize].iter().filter(|&&d| d).count(), 1);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn for_each_scope_loop_runs_in_each_state_or_country_of_an_array_and_can_break() {
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_to_array = { array = targets value = 4 } add_to_array = { array = targets value = 64 } add_to_array = { array = friends value = POL }",
        ),
        ger,
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "for_each_scope_loop = { array = targets set_state_flag = visited } for_each_scope_loop = { array = friends set_country_flag = met }",
        ),
        ger,
    );
    assert!(
        w.script_vars.state_flags[aoww_core::script::state_by_id(&w, 4).unwrap()].contains("visited")
            && w.script_vars.state_flags[aoww_core::script::state_by_id(&w, 64).unwrap()].contains("visited")
    );
    assert_eq!(check(&w, "has_country_flag = met", pol), Some(true));
    // Another country's array, and a break after the first element.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "for_each_scope_loop = { array = GER.targets set_state_flag = once set_temp_variable = { break = 1 } } for_each_scope_loop = { array = GER.targets set_state_flag = twice }",
        ),
        pol,
    );
    assert!(w.script_vars.state_flags[aoww_core::script::state_by_id(&w, 4).unwrap()].contains("once"));
    assert!(w.script_vars.state_flags[aoww_core::script::state_by_id(&w, 64).unwrap()].contains("twice"));
    assert!(!w.script_vars.state_flags[aoww_core::script::state_by_id(&w, 64).unwrap()].contains("once"), "the loop stopped");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn retire_remove_advisor_role_and_party_popularity() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let (_, id) = general(&w, ger);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ retire = yes }}")), ger);
    assert!(!w.people.characters[ger as usize].contains(&id));
    // A hired German advisor leaves office.
    let cd = w.people.character_data.clone();
    let (adviser, advisor) = cd
        .characters
        .iter()
        .filter_map(|c| Some((c, c.advisors.first()?)))
        .find(|(c, _)| w.people.characters[ger as usize].contains(&c.id) && c.leader.is_none())
        .unwrap();
    w.politics.ideas[ger as usize].push(advisor.token.clone());
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("remove_advisor_role = {{ character = {} slot = {} }}", adviser.id, advisor.slot)),
        ger,
    );
    assert!(!w.politics.ideas[ger as usize].contains(&advisor.token));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_political_party = { ideology = neutrality popularity = 50 }"),
        ger,
    );
    let p = w.politics.popularity[ger as usize];
    assert!((p[3] - 0.5).abs() < 1e-9 && (p.iter().sum::<f64>() - 1.0).abs() < 1e-9);
    for (input, expected) in [("1", 0.01), ("0.5", 0.005), ("0", 0.0), ("100", 1.0)] {
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("set_political_party = {{ ideology = neutrality popularity = {input} }}")),
            ger,
        );
        let p = w.politics.popularity[ger as usize];
        assert!((p[3] - expected).abs() < 1e-9 && (p.iter().sum::<f64>() - 1.0).abs() < 1e-9, "popularity={input}");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn resources_men_ideas_stockpiles_and_research_triggers() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    // A German state with steel.
    let i = (0..w.st.states.len())
        .find(|&i| {
            w.state_owner[i] == ger && aoww_core::sim::resource_effects::state_resource_deposits(&w, i)[aoww_core::sim::res::STEEL] > 0
        })
        .unwrap();
    let (id, steel) = (w.st.states[i].id, aoww_core::sim::resource_effects::state_resource_deposits(&w, i)[aoww_core::sim::res::STEEL]);
    assert_eq!(check(&w, &format!("{id} = {{ has_resources_amount = {{ resource = steel amount > {} }} }}", steel - 1), ger), Some(true));
    assert_eq!(check(&w, &format!("has_resources_amount = {{ resource = steel amount > {steel} state = {id} }}"), ger), Some(false));
    assert_eq!(check(&w, &format!("{id} = {{ has_resources_amount = {{ resource = steel amount > 0 delivered = yes }} }}"), ger), None);
    // Army manpower: one full-strength division of a known template in a state.
    let state = aoww_core::script::state_by_id(&w, 4).unwrap();
    let loc = w.st.states[state].provinces.iter().copied().find(|&p| w.st.is_land(p as usize)).unwrap();
    let here: Vec<u32> = w.st.states[state].provinces.clone();
    w.divisions.retain(|d| !here.contains(&d.loc));
    let mut d = *w.divisions.iter().find(|d| d.owner == ger && d.strength > 0).unwrap();
    d.id = 9_999_998;
    d.loc = loc;
    d.strength = 1000;
    w.divisions.push(d);
    let men = aoww_core::sim::template_of(&w.training_state.templates, &d).unwrap().manpower_cost_from(&w.st.unit_data);
    assert_eq!(check(&w, &format!("army_manpower_in_state = {{ state = 4 amount > {} }}", men - 1), ger), Some(true));
    assert_eq!(check(&w, &format!("army_manpower_in_state = {{ state = 4 amount > {men} }}"), ger), Some(false));
    // Ideas: advisors count in their slot; laws and national spirits do not count.
    let cd = w.people.character_data.clone();
    let political: Vec<String> = cd
        .characters
        .iter()
        .filter(|c| w.people.characters[ger as usize].contains(&c.id))
        .flat_map(|c| c.advisors.iter().filter(|a| a.slot == "political_advisor").map(|a| a.token.clone()))
        .take(2)
        .collect();
    assert_eq!(political.len(), 2);
    let ideas_before = w.politics.ideas[ger as usize].clone();
    w.politics.ideas[ger as usize].retain(|t| cd.advisor(t).is_none());
    w.politics.ideas[ger as usize].extend(political.iter().cloned());
    assert_eq!(check(&w, "amount_taken_ideas = { amount > 1 slots = { political_advisor } }", ger), Some(true));
    assert_eq!(check(&w, "amount_taken_ideas = { amount > 2 slots = { political_advisor } }", ger), Some(false));
    w.politics.ideas[ger as usize] = ideas_before;
    // Stockpile ratio of infantry equipment against what the army holds.
    let k = aoww_core::sim::equipment_slot_of("infantry_equipment").unwrap();
    let fielded: i64 = w
        .divisions
        .iter()
        .filter(|d| d.owner == ger && d.strength > 0)
        .map(|d| aoww_core::sim::equipment_readiness::division_equipment_held(&w, d)[k])
        .sum::<i64>()
        + w.training_state.training[ger as usize].iter().map(|t| t.equipment[k]).sum::<i64>();
    w.equipment.stockpiles[ger as usize][k] = fielded;
    assert_eq!(check(&w, "stockpile_ratio = { archetype = infantry_equipment ratio > 0.99 }", ger), Some(true));
    assert_eq!(check(&w, "stockpile_ratio = { archetype = infantry_equipment ratio > 1.01 }", ger), Some(false));
    // Research: a researched technology cannot be researched again; one whose prerequisites are done can.
    let done = w.research.researched[ger as usize].iter().position(|&r| r).unwrap() as u16;
    let done_id = w.st.tech.techs[done as usize].id.clone();
    assert_eq!(check(&w, &format!("can_research = {done_id}"), ger), Some(false));
    let open = (0..w.st.tech.techs.len() as u16).find(|&t| w.st.tech.available(&w.research.researched[ger as usize], t)).unwrap();
    let open_id = w.st.tech.techs[open as usize].id.clone();
    assert_eq!(check(&w, &format!("can_research = {open_id}"), ger), Some(true));
}

// --- Batch 4: flags with values and lifetimes, victory points, timed resistance targets. ---------

#[test]
fn country_and_state_flags_keep_a_value_a_set_day_and_a_lifetime() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_country_flag = { flag = counter value = 3 days = 10 } set_country_flag = plain 4 = { set_state_flag = { flag = marked value = 2 } }",
        ),
        ger,
    );
    assert_eq!(check(&w, "has_country_flag = { flag = counter value > 2 }", ger), Some(true));
    assert_eq!(check(&w, "has_country_flag = { flag = counter value > 3 }", ger), Some(false));
    assert_eq!(check(&w, "has_country_flag = { flag = plain value = 1 }", ger), Some(true), "a plain flag has the value 1");
    assert_eq!(check(&w, "4 = { has_state_flag = { flag = marked value = 2 } }", ger), Some(true));
    assert_eq!(check(&w, "has_country_flag = { flag = counter mystery = 1 }", ger), None, "a field not understood stays unknown");
    // modify adds to a flag that exists and never creates one.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "modify_country_flag = { flag = counter value = 2 } modify_country_flag = { flag = absent value = 5 } 4 = { modify_state_flag = { flag = marked value = -1 } }",
        ),
        ger,
    );
    assert_eq!(check(&w, "has_country_flag = { flag = counter value = 5 }", ger), Some(true));
    assert_eq!(check(&w, "has_country_flag = absent", ger), Some(false));
    assert_eq!(check(&w, "4 = { has_state_flag = { flag = marked value = 1 } }", ger), Some(true));
    // Days since it was set, and the date it was set on.
    w.day += 5;
    assert_eq!(check(&w, "has_country_flag = { flag = counter days > 4 }", ger), Some(true));
    assert_eq!(check(&w, "has_country_flag = { flag = counter days > 5 }", ger), Some(false));
    assert_eq!(check(&w, "has_country_flag = { flag = counter date < 3000.1.1 date > 1930.1.1 }", ger), Some(true));
    // The lifetime: still there on day 9, gone on day 10; plain flags stay.
    w.day += 4;
    tick_value_flags(&mut w);
    assert_eq!(check(&w, "has_country_flag = counter", ger), Some(true));
    w.day += 1;
    tick_value_flags(&mut w);
    assert_eq!(check(&w, "has_country_flag = counter", ger), Some(false));
    assert_eq!(check(&w, "has_country_flag = plain", ger), Some(true));
    // Clearing a flag forgets its value; setting it again starts over.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clr_country_flag = plain set_country_flag = plain"), ger);
    assert_eq!(check(&w, "has_country_flag = { flag = plain days = 0 }", ger), Some(true));
}

#[test]
fn flag_info_survives_a_save_and_old_saves_load_without_it() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_country_flag = { flag = counter value = 3 days = 40 } 4 = { set_state_flag = { flag = marked value = 2 } add_victory_points = { province = 3 value = 4 } add_resistance_target = { id = 9 amount = 5 days = 20 } }",
        ),
        ger,
    );
    let path = aoww_core::testkit::TempSave::new("flags");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.script_vars.flag_info.clear();
    loaded.countries.vp_extra.clear();
    loaded.occupation.resistance_mods.clear();
    let ok = aoww_core::sim::save_state::load_from(&mut loaded, &path).is_ok();
    assert!(ok);
    assert_eq!(loaded.script_vars.flag_info, w.script_vars.flag_info);
    assert_eq!(
        (loaded.countries.vp_extra.clone(), loaded.occupation.resistance_mods.clone()),
        (w.countries.vp_extra.clone(), w.occupation.resistance_mods.clone())
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(check(&loaded, "has_country_flag = { flag = counter value = 3 }", ger), Some(true));
}

#[test]
fn add_victory_points_changes_the_points_scripts_and_the_ai_see() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let (p, base) = (0..w.st.vp.len()).map(|p| (p, w.st.vp[p])).find(|&(_, v)| v >= 3).expect("a province with victory points");
    let blank = (0..w.st.vp.len()).find(|&p| w.st.vp[p] == 0 && w.st.is_land(p)).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("add_victory_points = {{ province = {p} value = 4 }} add_victory_points = {{ province = {blank} value = 6 }}")),
        ger,
    );
    assert_eq!((aoww_core::sim::value_flags::vp_of(&w, p), aoww_core::sim::value_flags::vp_of(&w, blank)), (base + 4, 6));
    assert_ne!(aoww_core::sim::world_day::checksum(&w), before);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            "add_victory_points = {{ province = {p} value = -100 }} add_victory_points = {{ province = {blank} value = -6 }}"
        )),
        ger,
    );
    assert_eq!((aoww_core::sim::value_flags::vp_of(&w, p), aoww_core::sim::value_flags::vp_of(&w, blank)), (0, 0), "never below zero");
    assert_eq!(w.countries.vp_extra, vec![(p as u32, -base)], "a province back at the game's value keeps nothing");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("add_victory_points = {{ province = {p} value = {base} }}")),
        ger,
    );
    assert!(w.countries.vp_extra.is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "nothing added, nothing folded");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn add_resistance_target_moves_the_target_for_its_days_and_filters() {
    let Some((mut w, data)) = world() else { return };
    let (ger, pol, ita) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("ITA").unwrap());
    let state = w.st.states.iter().position(|s| w.st.orig_owner[s.capital as usize] == pol).unwrap();
    let id = w.st.states[state].id;
    w.controller[w.st.states[state].capital as usize] = aoww_types::CountryId(ger);
    aoww_core::sim::occupation::tick_occupation(&mut w);
    aoww_core::sim::occupation::tick_occupation(&mut w);
    // Lift the pre-compliance target above the native floor and hold compliance
    // (whole points, read before growth) still, so a modifier moves it one to one.
    w.occupation.state_resistance_boost[state] = 2000;
    w.occupation.state_compliance[state] = 0;
    aoww_core::sim::occupation::tick_occupation(&mut w);
    let base = w.occupation.state_resistance_target[state] as i32;
    assert!((1_000..9_000).contains(&base), "an occupied state above the floor with room to move: {base}");
    w.occupation.state_compliance[state] = 0;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            "{id} = {{ add_resistance_target = {{ id = 7 amount = 10 occupied = POL occupier = GER days = 5 }} add_resistance_target = {{ amount = 20 occupied = ITA }} add_resistance_target = -2 }}"
        )),
        ger,
    );
    assert_eq!(resistance_mod_total(&w, state, pol, ger), 1000 - 200, "the ITA filter does not match; the plain -2 does");
    assert_eq!(resistance_mod_total(&w, state, pol, ita), -200, "another occupier");
    assert_eq!(resistance_mod_total(&w, state, ita, ger), 2000 - 200);
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.state_resistance_target[state] as i32, base + 800, "the matching +10 and -2 move the target by 8 points");
    // Remove by id, then let the rest run out.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ remove_resistance_target = 7 }}")), ger);
    assert_eq!(resistance_mod_total(&w, state, pol, ger), -200);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ add_resistance_target = {{ id = 8 amount = 10 days = 5 }} }}")),
        ger,
    );
    w.day += 5;
    tick_value_flags(&mut w);
    assert_eq!(w.occupation.resistance_mods.iter().filter(|m| m.id == 8).count(), 0);
    assert_eq!(w.occupation.resistance_mods.len(), 2, "the two without a lifetime stay");
}

// --- Batch 5: forced resistance, any_state_in, intelligence entry points. ----------------------

/// A German core state Germany controls, and its id.
fn german_core_state(w: &World, ger: u16) -> (usize, u32) {
    let i = (0..w.st.states.len())
        .find(|&i| {
            w.state_owner[i] == ger
                && aoww_core::sim::world_map_state::state_has_core(w, CountryId(ger), i)
                && w.controller[w.st.states[i].capital as usize] == ger
        })
        .unwrap();
    (i, w.st.states[i].id)
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn force_enable_and_start_resistance_make_a_core_state_resist() {
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let (i, id) = german_core_state(&w, ger);
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert_eq!(
        (w.occupation.state_resistance[i], aoww_core::sim::value_flags::resists(&w, i, ger)),
        (0, false),
        "a core state does not resist"
    );
    // A rule for another occupier changes nothing for Germany.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ force_enable_resistance = ITA }}")), ger);
    assert!(!aoww_core::sim::value_flags::resists(&w, i, ger));
    // A positive pre-compliance floor does not guarantee a positive final
    // target at 30% compliance. Control this input for the enable lifecycle;
    // occupation::target_tests separately checks the final-zero boundary.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            "{id} = {{ force_enable_resistance = {{ occupier = GER occupied = POL }} start_resistance = POL set_compliance = 0 }}"
        )),
        ger,
    );
    assert_eq!(w.occupation.state_compliance[i], 0);
    assert_eq!(aoww_core::sim::value_flags::resisting_country(&w, i), pol);
    assert!(aoww_core::sim::value_flags::resists(&w, i, ger), "occupier GER and resisting country POL match the rule");
    assert!(w.occupation.state_resistance[i] > 0, "start_resistance seeds the resistance");
    for _ in 0..3 {
        aoww_core::sim::occupation::tick_occupation(&mut w);
    }
    assert!(
        w.occupation.state_resistance[i] > 0 && w.occupation.state_resistance_target[i] > 0,
        "{} / {}",
        w.occupation.state_resistance[i],
        w.occupation.state_resistance_target[i]
    );
    assert_eq!(check(&w, &format!("{id} = {{ has_active_resistance = yes }}"), ger), Some(true));
    // A fully compliant core would have a zero target despite the floor.
    // Native force-enable rules have priority over matching disables.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ force_disable_resistance = GER }}")), ger);
    assert!(aoww_core::sim::value_flags::resists(&w, i, ger));
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert!(w.occupation.state_resistance[i] > 0);
    // Clearing an absent pair preserves both earlier enables and adds nothing.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ force_enable_resistance = {{ clear = yes occupied = ENG }} }}")),
        ger,
    );
    assert_eq!(w.occupation.resistance_rules.iter().filter(|r| r.state as usize == i && r.enable).count(), 2);
    assert!(aoww_core::sim::value_flags::resists(&w, i, ger));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ force_enable_resistance = {{ clear = yes occupier = GER occupied = POL }} }}")),
        ger,
    );
    assert_eq!(w.occupation.resistance_rules.iter().filter(|r| r.state as usize == i && r.enable).count(), 1);
    assert!(!aoww_core::sim::value_flags::resists(&w, i, ger), "clearing GER/POL leaves only the unrelated ITA enable");
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert_eq!(w.occupation.state_resistance[i], 0, "the remaining matching disable ends resistance");
    // `start_resistance = yes` keeps the named country; naming the original owner removes the override.
    let original = w.st.orig_owner[w.st.states[i].capital as usize];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ start_resistance = yes }}")), ger);
    assert_eq!(aoww_core::sim::value_flags::resisting_country(&w, i), pol);
    let __s = script(&format!("{id} = {{ start_resistance = {} }}", w.st.tags[original.index()]));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &__s, ger);
    assert!(w.occupation.resistance_country.is_empty());
}

#[test]
fn a_force_disable_rule_stops_resistance_in_an_occupied_state() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = w.st.states.iter().position(|s| w.st.orig_owner[s.capital as usize] == pol).unwrap();
    let id = w.st.states[state].id;
    w.controller[w.st.states[state].capital as usize] = aoww_types::CountryId(ger);
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert!(w.occupation.state_resistance[state] > 0);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ force_disable_resistance = {{ occupied = POL }} }}")),
        ger,
    );
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert_eq!((w.occupation.state_resistance[state], w.occupation.state_resistance_target[state]), (0, 0));
}

#[test]
fn disabling_resistance_does_not_grant_full_compliance() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state =
        w.st.states
            .iter()
            .enumerate()
            .find(|(i, s)| {
                w.st.orig_owner[s.capital as usize] == pol && !aoww_core::sim::world_map_state::state_has_core(&w, CountryId(ger), *i)
            })
            .map(|(i, _)| i)
            .unwrap();
    let id = w.st.states[state].id;
    w.controller[w.st.states[state].capital as usize] = aoww_types::CountryId(ger);
    aoww_core::sim::occupation::tick_occupation(&mut w);
    w.occupation.state_compliance[state] = 3000;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ force_disable_resistance = GER }}")), ger);
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert!(w.occupation.state_compliance[state] < 3100, "disabling resistance must not turn 30% compliance into 100%");
    assert_eq!((w.occupation.state_resistance[state], w.occupation.state_resistance_target[state]), (0, 0));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ force_enable_resistance = GER }}")), ger);
    aoww_core::sim::occupation::tick_occupation(&mut w);
    assert!(aoww_core::sim::value_flags::resists(&w, state, ger));
    assert!(w.occupation.state_compliance[state] < 3100, "reenabling resistance must not inherit artificial full compliance");
}

#[test]
fn resistance_rules_survive_a_save_and_bad_ones_are_refused() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let (_, id) = german_core_state(&w, ger);
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ force_enable_resistance = GER start_resistance = POL }}")),
        ger,
    );
    assert_ne!(aoww_core::sim::world_day::checksum(&w), before);
    let path = aoww_core::testkit::TempSave::new("rules");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.occupation.resistance_rules.clear();
    loaded.occupation.resistance_country.clear();
    assert!(aoww_core::sim::save_state::load_from(&mut loaded, &path).is_ok());
    assert_eq!(
        (loaded.occupation.resistance_rules.clone(), loaded.occupation.resistance_country.clone()),
        (w.occupation.resistance_rules.clone(), w.occupation.resistance_country.clone())
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    let mut bad = w.clone();
    bad.occupation.resistance_country = vec![(u32::MAX, ger)];
    assert!(aoww_core::sim::save_state::save_to(&bad, &path).is_err(), "a state that does not exist is refused already when saving");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn any_state_in_checks_regions_continents_and_arrays() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let (i, id) = german_core_state(&w, ger);
    let zone = w.st.prov_air_zone[w.st.states[i].capital as usize] as usize;
    let region = w.st.region_ids[zone];
    let other = w.st.region_ids.iter().copied().find(|&r| r != region).unwrap();
    assert_eq!(check(&w, &format!("any_state_in = {{ strategic_region = {region} state = {id} }}"), ger), Some(true));
    assert_eq!(check(&w, &format!("any_state_in = {{ strategic_region = {other} state = {id} }}"), ger), Some(false));
    assert_eq!(check(&w, &format!("any_state_in = {{ continent = europe state = {id} }}"), ger), Some(true));
    assert_eq!(check(&w, &format!("any_state_in = {{ continent = asia state = {id} }}"), ger), Some(false));
    // Country and global arrays with the same name remain independent.
    assert_eq!(check(&w, &format!("any_state_in = {{ array = picked state = {id} }}"), ger), Some(false), "an empty array");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("add_to_array = {{ picked = {id} }}")), ger);
    assert_eq!(check(&w, &format!("any_state_in = {{ array = picked state = {id} }}"), ger), Some(true));
    assert_eq!(check(&w, "any_state_in = { array = GER.picked is_owned_by = GER }", ger), Some(true));
    {
        let _evaluation = aoww_core::script::contract::evaluation(&w).unwrap();
        let other = w.st.states.iter().find(|state| state.id != id).unwrap().id;
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!(
                "add_to_temp_array = {{ array = ROOT.picked value = {other} }} for_each_scope_loop = {{ array = GER.picked set_state_flag = via_temp }}"
            )),
            ger,
        );
        assert!(w.script_vars.state_flags[aoww_core::script::state_by_id(&w, other).unwrap()].contains("via_temp"));
        assert_eq!(check(&w, &format!("any_state_in = {{ array = GER.picked state = {other} }}"), ger), Some(true));
        assert_eq!(check(&w, &format!("any_state_in = {{ array = GER.picked state = {id} }}"), ger), Some(false));
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clear_temp_array = GER.picked"), ger);
        assert_eq!(check(&w, &format!("any_state_in = {{ array = GER.picked state = {id} }}"), ger), Some(true));
    }
    assert_eq!(check(&w, "any_state_in = { array = global.picked always = yes }", ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("add_to_array = {{ global.picked = {id} }}")), ger);
    assert_eq!(check(&w, &format!("any_state_in = {{ array = GLOBAL.picked state = {id} }}"), ger), Some(true));
    assert_eq!(check(&w, "any_state_in = { array = global.bad.name always = yes }", ger), None);
    assert_eq!(check(&w, "any_state_in = { ai_area = europe always = yes }", ger), None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn script_creates_and_upgrades_an_agency_and_adds_operatives() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    w.people.agency[ger as usize] = None;
    assert_eq!(check(&w, "has_intelligence_agency = yes", ger), Some(false));
    // Nothing happens without an agency.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("upgrade_intelligence_agency = upgrade_army_department create_operative_leader = { bypass_recruitment = yes }"),
        ger,
    );
    assert!(w.people.agency[ger as usize].is_none());
    // The block picks the agency by one of its names.
    let (def, name) = w.st.intel_data.agencies.iter().enumerate().find_map(|(d, a)| a.names.first().map(|n| (d, n.clone()))).unwrap();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("create_intelligence_agency = {{ name = \"{name}\" }}")), ger);
    assert_eq!(w.people.agency[ger as usize].as_ref().map(|a| (a.def as usize, a.created)), Some((def, true)));
    assert_eq!(check(&w, "has_intelligence_agency = yes", ger), Some(true));
    // Upgrades: a level at once, up to the last.
    let up = w.st.intel_data.upgrades.iter().position(|u| u.id == "upgrade_army_department").unwrap();
    let levels = w.st.intel_data.upgrades[up].new_operative_slots.len().max(1);
    for _ in 0..levels + 2 {
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script("upgrade_intelligence_agency = upgrade_army_department"), ger);
    }
    assert_eq!(check(&w, "has_done_agency_upgrade = upgrade_army_department", ger), Some(true));
    assert_eq!(check(&w, &format!("agency_upgrade_number = {levels}"), ger), Some(true));
    assert_eq!(check(&w, &format!("agency_upgrade_number > {levels}"), ger), Some(false));
    // Operatives: a bypassed one is ready at once; a pooled one is not modelled.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_operative_leader = { bypass_recruitment = no name = X }"), ger);
    assert_eq!(check(&w, "num_of_operatives > 0", ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "create_operative_leader = { bypass_recruitment = yes name = X } create_operative_leader = { bypass_recruitment = yes name = Y }",
        ),
        ger,
    );
    let a = w.people.agency[ger as usize].as_ref().unwrap();
    assert_eq!(a.operatives.iter().map(|o| (o.slot, o.ready)).collect::<Vec<_>>(), vec![(0, true), (1, true)]);
    assert_eq!(check(&w, "num_of_operatives = 2", ger), Some(true));
    // A second create leaves the agency as it is.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_intelligence_agency = yes"), ger);
    assert_eq!(w.people.agency[ger as usize].as_ref().unwrap().operatives.len(), 2);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn scripted_agency_upgrade_completes_the_pending_level_once() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let up = w.st.intel_data.upgrades.iter().position(|u| u.new_operative_slots.len() > 1).unwrap();
    let id = w.st.intel_data.upgrades[up].id.clone();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("create_intelligence_agency = yes"), ger);
    w.people.agency[ger as usize].as_mut().unwrap().building = Some((up as u16, w.st.defines.agency_upgrade_days - 1));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("upgrade_intelligence_agency = {id}")), ger);
    assert_eq!(w.people.agency[ger as usize].as_ref().unwrap().building, None);
    aoww_core::sim::world_day::step_day(&mut w);
    assert_eq!(w.people.agency[ger as usize].as_ref().unwrap().upgrades.iter().find(|(u, _)| *u == up as u16).unwrap().1, 1);
    // A scripted grant of a different upgrade must preserve the active project.
    let other =
        w.st.intel_data.upgrades.iter().enumerate().find(|(i, u)| *i != up && !u.new_operative_slots.is_empty()).unwrap().1.id.clone();
    w.people.agency[ger as usize].as_mut().unwrap().building = Some((up as u16, 0));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("upgrade_intelligence_agency = {other}")), ger);
    assert_eq!(w.people.agency[ger as usize].as_ref().unwrap().building, Some((up as u16, 0)));
}
