//! The trigger and effect keywords of `conditions_extra.rs` and `effects_extra.rs`, against the
//! installed game's states, characters and focus trees. See docs/scripting.md.
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::world_autonomy::is_in_faction;
use aoww_core::testkit::diplomacy::set_subject_autonomy;
use aoww_core::testkit::steps::autonomy_rank;
use aoww_core::testkit::steps::is_faction_leader;

use aoww_core::testkit::script;

fn world() -> Option<(World, &'static aoww_core::game_data::GameData)> {
    aoww_core::testkit::real_world(WarMode::None)
}

fn check(w: &World, text: &str, c: u16) -> Option<bool> {
    aoww_core::script::conditions::trigger(w, &script(text), c)
}

fn state(w: &World, id: u32) -> usize {
    aoww_core::script::state_by_id(w, id).unwrap()
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_state_claim_is_added_and_removed_by_the_claimant_and_kept_sorted_without_duplicates() {
    let Some((mut w, data)) = world() else { return };
    let (ger, pol, sov) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("SOV").unwrap());
    let i = state(&w, 4);
    let before = w.state_grid.state_claims[i].clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("4 = { add_claim_by = SOV add_claim_by = POL add_claim_by = SOV }"),
        ger,
    );
    let mut expected = before.clone();
    expected.extend([sov, pol]);
    expected.sort_unstable();
    expected.dedup();
    assert_eq!(w.state_grid.state_claims[i], expected);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("4 = { remove_claim_by = POL remove_claim_by = ROOT }"), pol);
    assert!(
        !w.state_grid.state_claims[i].contains(&pol) && w.state_grid.state_claims[i].contains(&sov),
        "ROOT is Poland here: removed once"
    );
    // Outside a state scope it is refused and changes nothing.
    let claims = w.state_grid.state_claims.clone();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_claim_by = POL"), ger);
    assert_eq!(w.state_grid.state_claims, claims);
}

#[test]
fn compliance_and_resistance_move_in_percentage_points_within_zero_and_a_hundred() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let i = state(&w, 4);
    w.occupation.state_compliance[i] = 1_000;
    w.occupation.state_resistance[i] = 300;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("4 = { add_compliance = 25 add_resistance = -5 }"), ger);
    assert_eq!(
        (w.occupation.state_compliance[i], w.occupation.state_resistance[i]),
        (3_500, 0),
        "+25 points; -5 points from 3 clamps at 0"
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("4 = { set_compliance = 70 set_resistance = 12.5 }"), ger);
    assert_eq!((w.occupation.state_compliance[i], w.occupation.state_resistance[i]), (7_000, 1_250));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("4 = { add_compliance = 500 add_resistance = -500 }"), ger);
    assert_eq!((w.occupation.state_compliance[i], w.occupation.state_resistance[i]), (10_000, 0));
    assert_eq!(check(&w, "4 = { has_resistance = yes }", ger), Some(false));
    w.occupation.state_resistance[i] = 1;
    assert_eq!(check(&w, "4 = { has_resistance = yes }", ger), Some(true));
    assert_eq!(check(&w, "4 = { has_resistance = no }", ger), Some(false));
}

#[test]
fn white_peace_ends_the_war_with_a_truce_and_does_nothing_at_peace() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("white_peace = POL"), ger);
    assert!(w.diplomacy.truces.is_empty(), "at peace there is nothing to end");
    w.wars.declare(ger, pol);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("white_peace = POL"), ger);
    assert!(!w.wars.at_war(ger, pol));
    assert_eq!(w.diplomacy.truces.len(), 1);
    assert_eq!(w.diplomacy.truces[0].2, w.day + 180);
}

#[test]
fn military_access_goes_from_the_scoped_country_to_the_target() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("give_military_access = POL give_military_access = POL"), ger);
    assert_eq!(w.diplomacy.military_access.iter().filter(|&&p| p == (ger, pol)).count(), 1);
    assert_eq!(check(&w, "has_military_access_to = GER", pol), Some(true), "Poland may enter Germany");
    assert_eq!(check(&w, "has_military_access_to = POL", ger), Some(false));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_member_can_be_removed_from_a_faction_but_not_its_leader() {
    let Some((mut w, data)) = world() else { return };
    let (ger, ita, aus) = (data.tag("GER").unwrap(), data.tag("ITA").unwrap(), data.tag("AUS").unwrap());
    w.diplomacy.factions.leader[ger as usize] = Some(ger);
    w.diplomacy.factions.leader[ita as usize] = Some(ger);
    assert_eq!(check(&w, "num_faction_members = 2", ger), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_from_faction = AUS"), ger);
    assert!(is_in_faction(&w, ita), "Austria was not in it: nothing changes");
    let _ = aus;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_from_faction = ITA"), ger);
    assert!(!is_in_faction(&w, ita) && is_faction_leader(&w, ger));
    assert_eq!(check(&w, "num_faction_members > 0", ger), Some(true), "the leader still has its faction");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_from_faction = GER"), ger);
    assert!(is_faction_leader(&w, ger), "the leader cannot be removed this way");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_leader_role_can_be_removed_and_leader_traits_swapped() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let entry = w.people.leader_roster[ger as usize].first().cloned().expect("Germany has a leader");
    let (character, group) = (entry.leader.character.clone(), entry.group.clone());
    let own_trait = entry.leader.traits.first().cloned();
    if let Some(own) = &own_trait {
        let before = aoww_core::sim::world_day::checksum(&w);
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("swap_country_leader_traits = {{ remove = {own} add = popular_figurehead }}")),
            ger,
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "the character-role effect is not a country-scope alias");
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("swap_ruler_traits = {{ remove = {own} add = popular_figurehead }}")),
            ger,
        );
        let current = w.people.country_leaders[ger as usize].clone().unwrap();
        assert!(current.traits.iter().any(|t| t == "popular_figurehead") && !current.traits.iter().any(|t| t == own));
    }
    let roles = w.people.leader_roster[ger as usize].len();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("remove_country_leader_role = {{ character = {character} ideology = {group} }}")),
        ger,
    );
    assert!(w.people.leader_roster[ger as usize].len() < roles, "the role is gone");
    assert!(!w.people.leader_roster[ger as usize].iter().any(|e| e.leader.character == character && e.group == group));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn set_capital_takes_the_states_capital_province() {
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_capital = { state = 4 }"), pol);
    assert_eq!(w.capital[pol as usize], w.st.states[state(&w, 4)].capital);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_capital = 64"), ger);
    assert_eq!(w.capital[ger as usize], w.st.states[state(&w, 64)].capital);
    let before = w.capital[ger as usize];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_capital = { state = 99999 }"), ger);
    assert_eq!(w.capital[ger as usize], before, "an unknown state changes nothing");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_focus_can_be_uncompleted_with_or_without_the_focuses_that_depend_on_it() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let tree = w.st.focus_tree[ger as usize].unwrap();
    w.focus.done[ger as usize] = vec![false; w.st.focus.trees[tree].focuses.len()];
    let index = |id: &str| w.st.focus.trees[tree].focuses.iter().position(|f| f.id == id).unwrap();
    let (parent, child) = (index("GER_anschluss"), index("GER_demand_sudetenland"));
    w.focus.done[ger as usize][parent] = true;
    w.focus.done[ger as usize][child] = true;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("uncomplete_national_focus = { focus = GER_anschluss }"), ger);
    assert!(!w.focus.done[ger as usize][parent] && w.focus.done[ger as usize][child], "only the focus itself");
    w.focus.done[ger as usize][parent] = true;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("uncomplete_national_focus = { focus = GER_anschluss uncomplete_children = yes }"),
        ger,
    );
    assert!(!w.focus.done[ger as usize][parent] && !w.focus.done[ger as usize][child], "and the one that needs it");
    assert_eq!(check(&w, "has_focus_tree = no_such_tree", ger), Some(false));
    let id = w.st.focus.trees[tree].id.clone();
    assert_eq!(check(&w, &format!("has_focus_tree = {id}"), ger), Some(true));
}

#[test]
fn a_state_can_be_given_to_another_controller_while_its_owner_stays() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let i = state(&w, 4);
    let owner = w.state_owner[i];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("4 = { set_state_controller_to = POL }"), ger);
    assert_eq!(w.state_owner[i], owner);
    for &p in &w.st.states[i].provinces {
        if w.st.is_land(p as usize) {
            assert_eq!(w.controller[p as usize], pol, "province {p}");
        }
    }
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("4 = { set_state_controller = ROOT }"), ger);
    assert_eq!(w.controller[w.st.states[i].capital as usize], ger);
}

#[test]
fn the_rule_trigger_follows_the_rules_in_force() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    assert_eq!(check(&w, "has_rule = can_join_factions", ger), Some(true), "no restriction by default");
    assert_eq!(check(&w, "has_rule = can_not_declare_war", ger), Some(false));
    assert_eq!(check(&w, "has_rule = no_such_rule", ger), None, "not a modelled rule");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_rule = { can_join_factions = no can_not_declare_war = yes }"),
        ger,
    );
    assert_eq!(check(&w, "has_rule = can_join_factions", ger), Some(false));
    assert_eq!(check(&w, "has_rule = can_not_declare_war", ger), Some(true));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn counts_of_divisions_technologies_factories_and_subjects() {
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let divisions = w.divisions.iter().filter(|d| d.owner == ger && d.strength > 0).count();
    assert_eq!(check(&w, &format!("num_divisions = {divisions}"), ger), Some(true));
    assert_eq!(check(&w, &format!("num_divisions > {divisions}"), ger), Some(false));
    let techs = w.research.researched[ger as usize].iter().filter(|&&r| r).count();
    assert_eq!(check(&w, &format!("num_researched_technologies > {}", techs - 1), ger), Some(true));
    assert_eq!(check(&w, &format!("num_researched_technologies > {techs}"), ger), Some(false));
    let docks: i64 = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == ger).map(|i| w.buildings.state_dock[i] as i64).sum();
    assert_eq!(check(&w, &format!("num_of_naval_factories = {docks}"), ger), Some(true));
    // A division of Germany's in a Polish state.
    let target = state(&w, 4);
    let loc = w.st.states[target].provinces.iter().copied().find(|&p| w.st.is_land(p as usize)).unwrap();
    let before = check(&w, "divisions_in_state = { size > 0 state = 4 }", ger);
    let mut d = *w.divisions.iter().find(|d| d.owner == ger && d.strength > 0).unwrap();
    d.id = 9_999_999;
    d.loc = loc;
    w.divisions.push(d);
    assert_eq!(check(&w, "divisions_in_state = { size > 0 state = 4 }", ger), Some(true));
    assert_eq!(
        before,
        Some(w.divisions.iter().any(|d| d.owner == ger
            && d.strength > 0
            && d.id != w.divisions.last().unwrap().id
            && w.st.states[target].provinces.contains(&d.loc)))
    );
    assert_eq!(check(&w, "divisions_in_state = { size > 5 state = 4 }", ger), Some(false));
    // Subjects: Poland as Germany's puppet.
    assert_eq!(check(&w, "any_subject_country = { tag = POL }", ger), Some(false));
    assert_eq!(check(&w, "all_subject_country = { tag = POL }", ger), Some(true), "no subjects: all of none");
    let freedom = autonomy_rank(&w, "autonomy_puppet").unwrap_or(0.0);
    set_subject_autonomy(&mut w, CountryId(pol), CountryId(ger), "autonomy_puppet", freedom);
    assert_eq!(check(&w, "any_subject_country = { tag = POL }", ger), Some(true));
    assert_eq!(check(&w, "all_subject_country = { tag = POL }", ger), Some(true));
    assert_eq!(check(&w, "any_subject_country = { tag = FRA }", ger), Some(false));
    assert_eq!(check(&w, "all_subject_country = { tag = FRA }", ger), Some(false));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn island_states_touch_no_land_of_another_state() {
    let Some((w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let islands: Vec<usize> = (0..w.st.states.len())
        .filter(|&i| check(&w, &format!("{} = {{ is_island_state = yes }}", w.st.states[i].id), ger) == Some(true))
        .collect();
    assert!(!islands.is_empty(), "the map has island states");
    assert!(islands.len() < w.st.states.len() / 2, "and most states are not");
    let mainland = state(&w, 4);
    assert!(!islands.contains(&mainland), "Lower Austria is not an island");
    assert_eq!(check(&w, "4 = { is_island_state = no }", ger), Some(true));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn what_a_character_is_follows_its_roles_and_whether_it_is_hired() {
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let cd = w.people.character_data.clone();
    let general =
        cd.characters.iter().find(|c| c.leader.is_some() && w.people.characters[ger as usize].contains(&c.id)).expect("a German general");
    assert_eq!(check(&w, &format!("{} = {{ is_army_leader = yes }}", general.id), ger), Some(true));
    assert!(general.navy_leader.is_none(), "this native general has no admiral office");
    assert_eq!(
        check(&w, &format!("{} = {{ is_navy_leader = yes }}", general.id), ger),
        Some(false),
        "an army-only general is not an admiral"
    );
    let (adviser, advisor) = cd
        .characters
        .iter()
        .filter_map(|c| Some((c, c.advisors.first()?)))
        .find(|(c, _)| w.people.characters[ger as usize].contains(&c.id) && c.leader.is_none())
        .expect("a German advisor");
    assert_eq!(check(&w, &format!("{} = {{ is_advisor = yes }}", adviser.id), ger), Some(true));
    assert_eq!(check(&w, &format!("{} = {{ is_army_leader = yes }}", adviser.id), ger), Some(false));
    w.politics.ideas[ger as usize].retain(|i| *i != advisor.token);
    assert_eq!(check(&w, &format!("{} = {{ is_hired_as_advisor = yes }}", adviser.id), ger), Some(false));
    w.politics.ideas[ger as usize].push(advisor.token.clone());
    assert_eq!(check(&w, &format!("{} = {{ is_hired_as_advisor = yes }}", adviser.id), ger), Some(true));
}

#[test]
fn presentation_only_effects_change_nothing() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world() else { return };
    let ger = data.tag("GER").unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "play_song = \"rising_tension\" show_effect_tooltip = x set_state_name = \"x\" set_province_name = { id = 1 name = \"x\" } show_modifiers = { }",
        ),
        ger,
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn an_event_target_names_a_scope_for_later_blocks_values_and_conditions() {
    let Some((mut w, data)) = world() else { return };
    let (ger, pol, ita) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("ITA").unwrap());
    assert_eq!(check(&w, "has_event_target = victim", ger), Some(false));
    // Saved in Poland's scope, from Germany's script.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("POL = { save_event_target_as = victim } 4 = { save_event_target_as = province }"),
        ger,
    );
    assert_eq!(check(&w, "has_event_target = victim", ger), Some(true));
    // As a block: effects and conditions run in the saved scope.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("event_target:victim = { set_country_flag = hit } event_target:province = { set_state_flag = tagged }"),
        ger,
    );
    assert_eq!(check(&w, "has_country_flag = hit", pol), Some(true));
    assert_eq!(check(&w, "has_country_flag = hit", ger), Some(false));
    assert!(w.script_vars.state_flags[state(&w, 4)].contains("tagged"));
    assert_eq!(check(&w, "event_target:victim = { has_country_flag = hit }", ger), Some(true));
    assert_eq!(check(&w, "event_target:victim = { has_country_flag = missed }", ger), Some(false));
    // As a value where a country is expected.
    w.wars.declare(ger, pol);
    assert_eq!(check(&w, "has_war_with = event_target:victim", ger), Some(true));
    assert_eq!(check(&w, "has_war_with = event_target:province", ger), Some(false), "a state stands for its owner (Austria: no war)");
    let owner = w.state_owner[state(&w, 4)];
    w.wars.declare(ger, owner.raw());
    assert_eq!(check(&w, "has_war_with = event_target:province", ger), Some(true));
    w.wars.end(ger, owner.raw());
    // Saving under a name again replaces it; a name nobody saved is no scope.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("ITA = { save_event_target_as = victim }"), ger);
    assert_eq!(check(&w, "has_war_with = event_target:victim", ger), Some(false));
    assert_eq!(w.script_vars.event_targets.iter().filter(|t| t.1 == "victim").count(), 1);
    assert_eq!(check(&w, "event_target:nobody = { always = yes }", ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("event_target:nobody = { set_country_flag = lost }"), ger);
    assert_eq!(check(&w, "has_country_flag = lost", ger), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clear_global_event_target = victim"), ger);
    assert_eq!(check(&w, "has_event_target = victim", ger), Some(false));
    let _ = ita;
}
