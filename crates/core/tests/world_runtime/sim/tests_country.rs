//! `sim` tests: country. Shared helpers live in `tests.rs`.
use super::world;
use crate::sim::Agency;
use crate::sim::AutonomyChangeError;
use crate::sim::Command;
use crate::sim::ConscriptionLaw;
use crate::sim::CountryId;
use crate::sim::DivisionKind;
use crate::sim::FULL;
use crate::sim::MANPOWER_PER_DIVISION;
use crate::sim::NO_SLOT;
use crate::sim::Operative;
use crate::sim::PeaceAction;
use crate::sim::RunningOperation;
use crate::sim::WarMode;
use crate::sim::World;
use crate::sim::decision_state;
use crate::sim::diplo;
use crate::sim::kit_from_basic;
use crate::sim::world_autonomy::is_in_faction;
use crate::sim::world_autonomy::is_puppet_of;
use aoww_core::script::contract::state_recruitment_modifier;
use aoww_core::script::test_runtime::release_country;
use aoww_core::sim::test_runtime::apply_scorched_earth;
use aoww_core::sim::test_runtime::move_one;
use aoww_core::sim::test_runtime::move_one_with_passage;
use aoww_core::sim::test_runtime::occupation_threshold_modifier;
use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_core::testkit::diplomacy::declare_war_with_type;
use aoww_core::testkit::scenarios::cleanup_and_recruit;
use aoww_core::testkit::scenarios::record_peace_capture;
use aoww_core::testkit::scenarios::run_build_queue;
#[cfg(test)]
use aoww_core::testkit::steps::country_ai;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::expire_decisions;
use aoww_core::testkit::steps::finish_justifications;
use aoww_sim_land::combat::side::edge_length;
use aoww_sim_politics::peace::PEACE_DAYS;
use std::sync::Arc;

#[test]
fn ai_and_player_share_conscription_war_support_gates_and_exact_payment() {
    use ConscriptionLaw::AllAdultsServe;
    use ConscriptionLaw::ExtensiveConscription;
    use ConscriptionLaw::LimitedConscription;
    use ConscriptionLaw::ScrapingTheBarrel;
    use ConscriptionLaw::ServiceByRequirement;
    let data = crate::testkit::grid_data(12, 3, &["AAA", "BBB"], 0, 0);
    let mut base = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0);
    base.alive.fill(true);
    base.session.human_country = Some(1);
    base.statecraft.world_tension.tension = 400;
    base.pools.manpower.fill(0);
    base.focus.manual.fill(true);
    Arc::make_mut(&mut Arc::make_mut(&mut base.st).defines).conscription_upgrade_cost_pp = 12345;
    for (current, at_war, support, pp, accepted) in [
        (LimitedConscription, false, 199, 12345, false),
        (LimitedConscription, false, 200, 12345, true),
        (LimitedConscription, true, 0, 12345, true),
        (ExtensiveConscription, false, 1000, 12345, false),
        (ExtensiveConscription, true, 599, 12345, false),
        (ExtensiveConscription, true, 600, 12344, false),
        (ExtensiveConscription, true, 600, 12345, true),
        (ServiceByRequirement, false, 1000, 12345, false),
        (ServiceByRequirement, true, 699, 12345, false),
        (ServiceByRequirement, true, 700, 12345, true),
        (AllAdultsServe, false, 1000, 12345, false),
        (AllAdultsServe, true, 849, 12345, false),
        (AllAdultsServe, true, 850, 12345, true),
    ] {
        let mut w = base.clone();
        if at_war {
            w.wars.declare(0, 1);
        }
        w.pools.conscription_law.fill(current);
        w.politics.war_support.fill(support);
        w.politics.political_power.fill(pp);
        let law = current.next().unwrap();
        country_ai(&mut w);
        assert_eq!((w.pools.conscription_law[1], w.politics.political_power[1]), (current, pp), "human");
        let result =
            aoww_core::sim::test_runtime::apply_country(&mut w, &crate::sim::CountryCommand::Conscription { owner: CountryId(1), law });
        assert_eq!(result.is_ok(), accepted, "{law:?}: {result:?}");
        if let Err(reason) = result {
            let expected = if pp < 12345 {
                "123.45"
            } else if !at_war && current != LimitedConscription {
                "at war"
            } else {
                "war support"
            };
            assert!(reason.to_string().contains(expected), "{reason}");
        }
        let expected = if accepted { (law, pp - 12345) } else { (current, pp) };
        for c in 0..2 {
            assert_eq!((w.pools.conscription_law[c], w.politics.political_power[c]), expected, "{current:?}/{at_war}/{support}/{pp}/{c}");
        }
    }
    assert!(ScrapingTheBarrel.next().is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn player_event_rejects_invalid_choice_and_accepts_visible_choice() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let event = *w.st.events.index.get("germany.4").unwrap();
    w.event_queue.player_events[ger as usize].push_back((event, ger));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(ger), option: u16::MAX })],
    );
    assert_eq!(w.event_queue.player_events[ger as usize].front(), Some(&(event, ger)));
    assert!(!w.event_queue.events.iter().any(|e| matches!(e, crate::country_ai::Event::EventAnswered { .. })));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(ger), option: 0 })],
    );
    assert!(w.event_queue.player_events[ger as usize].is_empty());
    assert!(w.event_queue.events.iter().any(|e| matches!(e, crate::country_ai::Event::EventAnswered { country, event: answered, option: 0, .. } if *country == ger && *answered == event)));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn every_state_limits_need_their_flags() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let fra = data.tag("FRA").unwrap();
    let mil = |w: &World| (0..w.st.states.len()).filter(|&i| w.state_owner[i] == fra).map(|i| w.buildings.state_mil[i]).sum::<i32>();
    let before = mil(&w);
    let script = |s: &str| crate::pdx::Script::from_block(&crate::pdx::parse(s).0, &Default::default());
    let build = script(
        "every_owned_state = { limit = { has_state_flag = target } add_building_construction = { type = arms_factory level = 2 instant_build = yes } }",
    );
    crate::script::effect_dispatch::run_effects(&mut w, &build, fra);
    assert_eq!(mil(&w), before, "no state has the flag yet");
    crate::script::effect_dispatch::run_effects(&mut w, &script("random_owned_state = { set_state_flag = target }"), fra);
    crate::script::effect_dispatch::run_effects(&mut w, &build, fra);
    assert_eq!(mil(&w), before + 2, "only the flagged state builds");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_follows_research() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    for tag in ["GER", "FRA", "ENG", "SOV", "ITA", "JAP", "USA", "POL", "CHI"] {
        let c = data.tag(tag).unwrap() as usize;
        println!("{tag}: {:?}", w.countries.template_combat[c]);
    }
    let before = w.countries.template_combat[ger as usize][0].unwrap();
    let tech = w.st.tech.index("advanced_infantry_weapons").unwrap();
    w.research.researched[ger as usize][tech as usize] = true;
    aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, ger);
    let after = w.countries.template_combat[ger as usize][0].unwrap();
    assert!(after.attack > before.attack, "{before:?} -> {after:?}");
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn player_focus_completes_and_builds_factories() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    // Germany is the player: the AI must not spend its political power (with the integrated Man
    // the Guns, Germany's AI would take the targeted HOL_demand_increased_dutch_trade_with_germany).
    w.session.human_country = Some(ger);
    let tree = &w.st.focus.trees[w.st.focus_tree[ger as usize].unwrap()];
    // A root focus that builds factories.
    let (f, focus) = tree
        .focuses
        .iter()
        .enumerate()
        .find(|&(i, f)| {
            crate::sim::world_technology::focus_available(&w, CountryId(ger), i as u16)
                && f.effects.iter().any(|e| matches!(e, crate::focus::Effect::Factories { .. }))
        })
        .or_else(|| {
            tree.focuses.iter().enumerate().find(|&(i, _)| crate::sim::world_technology::focus_available(&w, CountryId(ger), i as u16))
        })
        .unwrap();
    let days = focus.days;
    let builds = focus.effects.iter().any(|e| matches!(e, crate::focus::Effect::Factories { .. }));
    let factories = |w: &World| -> i32 {
        (0..w.st.states.len()).filter(|&i| w.state_owner[i] == ger).map(|i| w.buildings.state_civ[i] + w.buildings.state_mil[i]).sum()
    };
    let before = factories(&w);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::StartFocus { owner: CountryId(ger), focus: f as u16 })],
    );
    assert_eq!(w.focus.current[ger as usize].map(|c| c.0), Some(f as u16));
    for _ in 0..days + 1 {
        crate::sim::world_day::step_day(&mut w);
    }
    assert!(w.focus.done[ger as usize][f], "focus not completed after {days} days");
    // The player picks the next one: the AI does not.
    assert!(w.focus.current[ger as usize].is_none());
    assert!(w.politics.political_power[ger as usize] >= 200 * days as i32);
    if builds {
        assert!(factories(&w) > before, "factory reward not applied");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn player_guarantee_faction_exit_and_call_are_guarded() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let (ger, ita, pol, eng, can) =
        (data.tag("GER").unwrap(), data.tag("ITA").unwrap(), data.tag("POL").unwrap(), data.tag("ENG").unwrap(), data.tag("CAN").unwrap());
    w.politics.political_power[ger as usize] = 2_499;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::SetGuarantee { owner: CountryId(ger), target: pol, enabled: true })],
    );
    assert!(!w.diplomacy.guarantees[ger as usize].contains(&pol));
    w.politics.political_power[ger as usize] = 2_500;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::SetGuarantee { owner: CountryId(ger), target: pol, enabled: true })],
    );
    assert!(w.diplomacy.guarantees[ger as usize].contains(&pol));
    assert_eq!(w.politics.political_power[ger as usize], 0);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::SetGuarantee { owner: CountryId(ger), target: pol, enabled: false })],
    );
    assert!(!w.diplomacy.guarantees[ger as usize].contains(&pol));

    assert!(crate::sim::world_autonomy::same_faction(&w, eng, can));
    let members: Vec<_> =
        w.diplomacy.factions.leader.iter().enumerate().filter_map(|(c, leader)| (*leader == Some(eng)).then_some(c)).collect();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::LeaveFaction { owner: CountryId(eng) })],
    );
    assert!(!is_in_faction(&w, eng));
    assert!(!is_in_faction(&w, can), "the faction leader leaving dissolves its faction");
    assert!(members.iter().all(|&c| w.diplomacy.factions.leader[c].is_none()), "every former member leaves the dissolved faction");

    w.diplomacy.factions.leader[ger as usize] = Some(ger);
    w.diplomacy.factions.leader[ita as usize] = Some(ger);
    w.wars.declare(ger, pol);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::CallAlly {
            owner: CountryId(ger),
            ally: CountryId(ita),
            enemy: CountryId(pol),
        })],
    );
    assert!(w.wars.at_war(ita, pol));
    let events = w.event_queue.events.len();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::CallAlly {
            owner: CountryId(ger),
            ally: CountryId(ita),
            enemy: CountryId(pol),
        })],
    );
    assert_eq!(w.event_queue.events.len(), events, "duplicate call has no effect");
}

#[test]
fn accepted_military_access_allows_march_without_conquest() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((w, data)) = world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let (home, foreign) = (0..w.controller.len())
        .filter(|&p| w.controller[p] == ger)
        .find_map(|p| {
            w.st.map.neighbors(p).iter().copied().find(|&q| w.controller[q as usize] == pol && w.st.land[q as usize]).map(|q| (p as u32, q))
        })
        .unwrap();
    let mut division = *w.divisions.iter().find(|d| d.owner == ger).unwrap();
    division.loc = home;
    division.next = foreign;
    division.manual = true;
    division.order_slot = NO_SLOT;
    division.org = FULL;
    division.progress_m = edge_length(&w.st, home, foreign).saturating_sub(1);
    let incoming = vec![0; w.controller.len()];
    let mut blocked = division;
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming,
        &w.logistics.supply_ratio,
        &w.combat.field,
        &[],
        &w.logistics.rail_connected,
        &w.wars,
        &w.pools.fighters,
        &w.pools.fuel,
        &w.state_grid.weather,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut blocked,
    );
    assert_eq!(blocked.loc, home);

    let mut w = w;
    w.diplomacy.military_access.push((pol, ger));
    let passage = crate::diplomacy::passage_table(&w);
    move_one_with_passage(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming,
        &w.logistics.supply_ratio,
        &w.combat.field,
        &[],
        &w.logistics.rail_connected,
        &w.wars,
        &w.pools.fighters,
        &w.pools.fuel,
        &w.state_grid.weather,
        &w.training_state.templates,
        &passage,
        (0, 0),
        false,
        &mut division,
    );
    assert_eq!(division.loc, foreign);
    assert_eq!(w.controller[foreign as usize], pol);
    let strength = division.strength;
    move_one_with_passage(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming,
        &w.logistics.supply_ratio,
        &w.combat.field,
        &[],
        &w.logistics.rail_connected,
        &w.wars,
        &w.pools.fighters,
        &w.pools.fuel,
        &w.state_grid.weather,
        &w.training_state.templates,
        &passage,
        (0, 0),
        false,
        &mut division,
    );
    assert_eq!(division.loc, foreign);
    assert_eq!(division.strength, strength);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn puppets_factions_and_call_to_arms_work() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let eng = data.tag("ENG").unwrap();
    let raj = data.tag("RAJ").unwrap();
    let can = data.tag("CAN").unwrap();
    let sov = data.tag("SOV").unwrap();
    let mon = data.tag("MON").unwrap();
    let ger = data.tag("GER").unwrap();

    // 1. RAJ is a puppet of ENG
    assert!(crate::sim::world_autonomy::is_puppet(&w, raj), "RAJ should be a puppet");
    assert!(is_puppet_of(&w, raj, eng), "RAJ should be a puppet of ENG");
    assert_eq!(crate::sim::world_autonomy::master(&w, raj), Some(eng));

    // 2. Factions: ENG and CAN are in Allies; SOV and MON are in Comintern
    assert!(is_in_faction(&w, eng));
    assert!(is_in_faction(&w, can));
    assert!(crate::sim::world_autonomy::same_faction(&w, eng, can));
    assert!(crate::sim::world_autonomy::same_faction(&w, eng, raj));
    assert!(crate::sim::world_autonomy::is_ally(&w, eng, raj));
    assert!(crate::sim::world_autonomy::is_ally(&w, eng, can));
    assert!(crate::sim::world_autonomy::same_faction(&w, sov, mon));
    assert!(!crate::sim::world_autonomy::same_faction(&w, eng, ger));

    // 3. When GER declares war on ENG, Allies (CAN, etc.) and puppets (RAJ) join against GER
    declare_war(&mut w, CountryId(ger), CountryId(eng));
    assert!(w.wars.at_war(ger, eng));
    assert!(w.wars.at_war(ger, can), "CAN should join war alongside ENG");
    assert!(w.wars.at_war(ger, raj), "RAJ should join war alongside ENG");
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn research_progression_and_starting_tech_work() {
    let _profile = crate::testkit::profile_test("sim::tests::research_progression_and_starting_tech_work");
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();

    // 1. GER has 4 starting research slots
    assert_eq!(w.research.research_slots[ger as usize], 4, "GER should have 4 research slots");

    // 2. GER has starting technologies from history
    let starting_tech_count = w.research.researched[ger as usize].iter().filter(|&&r| r).count();
    assert!(starting_tech_count > 10, "GER should start with known technologies, found {}", starting_tech_count);

    // 3. AI automatically fills empty research slots
    let initial_active_slots = w.research.current_research[ger as usize].iter().flatten().count();
    assert_eq!(initial_active_slots, 0, "No research underway on day 0 before first step");

    // Step one day: AI fills research slots
    crate::sim::world_day::step_day(&mut w);
    let active_slots = w.research.current_research[ger as usize].iter().flatten().count();
    assert_eq!(active_slots, 4, "All 4 research slots should be active after step_day");

    // 4. Run for 200 days: at least one research project should complete and fire Event::Tech
    let mut tech_events = Vec::new();
    for _ in 0..200 {
        crate::sim::world_day::step_day(&mut w);
        for e in w.event_queue.events.drain(..) {
            if let crate::country_ai::Event::Tech { country, tech, day } = e
                && country == ger
            {
                tech_events.push((tech, day));
            }
        }
        // Up to 200 days, but the claim is met by the first completed technology.
        if !tech_events.is_empty() {
            break;
        }
    }
    assert!(!tech_events.is_empty(), "GER should have completed at least one tech in 200 days");
    let new_tech_count = w.research.researched[ger as usize].iter().filter(|&&r| r).count();
    assert!(new_tech_count > starting_tech_count, "GER should have more researched techs now");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn coalition_capitulation_partitioning_works() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let ita = data.tag("ITA").unwrap();
    let fra = data.tag("FRA").unwrap();

    // 1. Declare war: GER and ITA vs FRA
    declare_war(&mut w, CountryId(ger), CountryId(fra));
    declare_war(&mut w, CountryId(ita), CountryId(fra));
    assert!(w.wars.at_war(ger, fra));
    assert!(w.wars.at_war(ita, fra));

    // 2. Set up partial occupations:
    // GER and ITA occupy ~80% of France's territory (including capital), leaving ~20% uncaptured
    let cap = w.capital[fra as usize];
    for p in 0..w.controller.len() {
        if w.st.orig_owner[p] == fra {
            if p as u32 == cap || p % 5 == 0 || p % 5 == 1 {
                w.controller[p] = aoww_types::CountryId(ger);
            } else if p % 5 == 2 || p % 5 == 3 {
                w.controller[p] = aoww_types::CountryId(ita);
            }
            // p % 5 == 4 remains held by FRA (20% uncaptured territory to partition)
        }
    }

    let ita_held_count = (0..w.controller.len()).filter(|&p| w.controller[p] == ita).count();

    // Give FRA some equipment stockpile
    w.equipment.stockpiles[fra as usize][0] = 100_000;
    // The winners take it as captured (foreign) equipment, not as their
    // own production (see `World::draw_equipment`).
    let ger_stock_before = w.equipment.captured[ger as usize][0];
    let ita_stock_before = w.equipment.captured[ita as usize][0];

    // 3. Trigger capitulation
    check_capitulations(&mut w);

    // 4. Verify capitulation results
    assert!(!w.alive[fra as usize], "France should have capitulated");
    assert_eq!(w.wars.enemies(fra).count(), 0, "Wars against France should be ended");
    assert_eq!(w.equipment.stockpiles[fra as usize][0], 0, "Stockpile should be distributed");
    assert!(w.equipment.captured[ger as usize][0] > ger_stock_before, "GER should receive stockpile share as captured equipment");
    assert!(w.equipment.captured[ita as usize][0] > ita_stock_before, "ITA should receive stockpile share as captured equipment");
    // ITA retains all provinces it had occupied, plus any partitioned to it
    let ita_held_after = (0..w.controller.len()).filter(|&p| w.controller[p] == ita).count();
    assert!(ita_held_after >= ita_held_count, "ITA should retain or increase its held provinces");
    // No provinces left under defeated FRA
    assert!(!(0..w.controller.len()).any(|p| w.controller[p] == fra));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_player_holds_a_peace_conference_for_a_collapsed_country() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let fra = data.tag("FRA").unwrap();
    w.war.peace_conference = true;
    w.session.human_country = Some(ger);
    // Isolate this conference from historical guarantees, faction calls and
    // subject protection; those introduce additional war relations/provenance.
    w.diplomacy.factions.leader.fill(None);
    w.diplomacy.guarantees.iter_mut().for_each(|rows| rows.clear());
    w.diplomacy.subjects.overlord[ger as usize] = None;
    w.diplomacy.subjects.overlord[fra as usize] = None;
    for master in &mut w.diplomacy.subjects.overlord {
        if *master == Some(ger) || *master == Some(fra) {
            *master = None;
        }
    }
    declare_war_with_type(&mut w, CountryId(ger), CountryId(fra), Some("take_state"));
    assert_eq!(
        aoww_core::testkit::steps::has_war_with_wargoal_origin(&w, CountryId(fra), ger, Some("independence_wargoal")),
        Some(false),
        "a typed isolated declaration proves the absent reverse independence cause; untyped war stays Unknown"
    );
    // Germany holds France's capital and 80% of its land; the rest is still French.
    let cap = w.capital[fra as usize];
    for p in 0..w.controller.len() {
        if w.st.orig_owner[p] == fra && (p as u32 == cap || p % 5 != 4) {
            w.controller[p] = aoww_types::CountryId(ger);
            record_peace_capture(&mut w, ger, fra, p as u32);
        }
    }
    check_capitulations(&mut w);
    assert!(w.alive[fra as usize], "France waits for the conference instead of being annexed");
    assert_eq!(w.war.peace_pending.len(), 1);
    assert_eq!(w.war.peace_pending[0].winner, ger);
    let takeable = aoww_core::sim::peace::peace_takeable(&w, fra);
    assert!(!takeable.is_empty(), "Germany holds French states it could take");
    assert!(takeable.iter().all(|&i| w.state_owner[i] == fra), "all defeated states are negotiable, including unoccupied states");
    // Take one state, then close the conference.
    let pick = takeable
        .into_iter()
        .find(|&i| {
            aoww_core::sim::peace::peace_validate_command(
                &w,
                &Command::Peace(crate::sim::PeaceCommand::PeaceDemand {
                    owner: CountryId(ger),
                    defeated: fra,
                    state: i as u32,
                    recipient: ger,
                    action: PeaceAction::Take,
                }),
            )
            .is_ok()
        })
        .unwrap();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Peace(crate::sim::PeaceCommand::PeaceTake { owner: CountryId(ger), defeated: fra, states: vec![pick as u32] })],
    );
    assert_eq!(w.state_owner[pick], fra, "a queued demand does not transfer ownership");
    // Another country cannot decide for Germany.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Peace(crate::sim::PeaceCommand::PeaceDone { owner: CountryId(fra), defeated: fra })],
    );
    check_capitulations(&mut w);
    assert!(w.alive[fra as usize], "only the winner closes the conference");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Peace(crate::sim::PeaceCommand::PeaceSubmit { owner: CountryId(ger), defeated: fra })],
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Peace(crate::sim::PeaceCommand::PeaceDone { owner: CountryId(ger), defeated: fra })],
    );
    check_capitulations(&mut w);
    assert!(!w.wars.at_war(ger, fra), "closing it completes the treaty");
    assert!(w.war.peace_pending.is_empty());
    assert_eq!(w.state_owner[pick], ger);
    // Left alone, a conference ends by itself after PEACE_DAYS.
    let (mut w2, _) = world(WarMode::None).unwrap();
    w2.war.peace_conference = true;
    w2.session.human_country = Some(ger);
    // Isolate this conference from historical guarantees, faction calls and
    // subject protection; those introduce additional war relations/provenance.
    w2.diplomacy.factions.leader.fill(None);
    w2.diplomacy.guarantees.iter_mut().for_each(|rows| rows.clear());
    w2.diplomacy.subjects.overlord[ger as usize] = None;
    w2.diplomacy.subjects.overlord[fra as usize] = None;
    for master in &mut w2.diplomacy.subjects.overlord {
        if *master == Some(ger) || *master == Some(fra) {
            *master = None;
        }
    }
    declare_war_with_type(&mut w2, CountryId(ger), CountryId(fra), Some("take_state"));
    for p in 0..w2.controller.len() {
        if w2.st.orig_owner[p] == fra && (p as u32 == w2.capital[fra as usize] || p % 5 != 4) {
            w2.controller[p] = aoww_types::CountryId(ger);
            record_peace_capture(&mut w2, ger, fra, p as u32);
        }
    }
    check_capitulations(&mut w2);
    assert!(w2.alive[fra as usize]);
    w2.day += PEACE_DAYS;
    check_capitulations(&mut w2);
    assert!(!w2.wars.at_war(ger, fra), "unattended, it settles after {PEACE_DAYS} days");
    // Off by default: the immediate annexation is unchanged.
    let (mut w3, _) = world(WarMode::None).unwrap();
    w3.session.human_country = Some(ger);
    declare_war(&mut w3, CountryId(ger), CountryId(fra));
    for p in 0..w3.controller.len() {
        if w3.st.orig_owner[p] == fra && (p as u32 == w3.capital[fra as usize] || p % 5 != 4) {
            w3.controller[p] = aoww_types::CountryId(ger);
        }
    }
    check_capitulations(&mut w3);
    assert!(!w3.alive[fra as usize]);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn conscription_laws_and_national_manpower_work() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let eng = data.tag("ENG").unwrap();
    let usa = data.tag("USA").unwrap();

    // 1. Initial laws and reserve manpower
    assert_eq!(w.pools.conscription_law[ger as usize], ConscriptionLaw::LimitedConscription);
    assert_eq!(w.pools.conscription_law[eng as usize], ConscriptionLaw::VolunteerOnly);
    assert_eq!(w.pools.conscription_law[usa as usize], ConscriptionLaw::DisarmedNation);

    assert!(w.pools.manpower[ger as usize] > 400_000, "GER should have >400k initial reserve manpower");
    // Independent v219 initial ledger oracle: native core/holder, law, defines,
    // and the literal native compliance coefficient (not the production report).
    let c = eng as usize;
    let base = w.st.defines.local_manpower_accessible_non_core_factor.expect("native non-core access define");
    let cap = w.st.defines.max_non_core_manpower_factor.expect("native non-core access cap");
    assert!((base - 0.02).abs() < 1e-6);
    assert!((cap - 1.0).abs() < 1e-6);
    let mut initial_claims = 0i128;
    let mut noncore_states = 0usize;
    for (i, state) in w.st.states.iter().enumerate() {
        if crate::sim::world_map_state::state_holder(&w, i) != eng {
            continue;
        }
        assert_eq!(w.state_grid.state_recruitment[i].direct_non_core, 0);
        assert_eq!(state_recruitment_modifier(&w, CountryId(eng), i), Some(0.0));
        assert_eq!(occupation_threshold_modifier(&w, i, "recruitable_population"), 0.0);
        assert_eq!(occupation_threshold_modifier(&w, i, "recruitable_population_factor"), 0.0);
        let access = if crate::sim::world_map_state::state_has_core(&w, CountryId(eng), i) {
            1.0
        } else {
            noncore_states += 1;
            (base + f64::from(0.18_f32) * f64::from(w.occupation.state_compliance[i]) / 10_000.0).clamp(0.0, cap)
        };
        let rate = (w.pools.conscription_law[c].recruitable_ratio() * access * 1_000_000.0).round() as i128;
        let bare = i128::from(state.manpower.max(0)) * rate;
        // The opening grant is the state's full target, country modifiers included, and never
        // more than the bare law-and-access share when the modifiers only lower it.
        let expected = crate::sim::state_recruitment::state_recruitment_report(&w, eng, i)
            .expect("ENG state report")
            .map_or(0, |report| i128::from(report.target_micro));
        assert!(expected <= bare, "ENG state {} opening target {expected} above the bare share {bare}", state.id);
        assert_eq!(
            w.state_grid.state_recruitment[i].claims.get(&eng).copied().unwrap_or(0) as i128,
            expected,
            "ENG initial state {}",
            state.id
        );
        initial_claims += expected;
    }
    assert!(noncore_states > 0, "native ENG requires colonial non-core witness");
    let all_claims: i128 = w.state_grid.state_recruitment.iter().map(|book| i128::from(book.claims.get(&eng).copied().unwrap_or(0))).sum();
    assert_eq!(all_claims, initial_claims);
    let fielded = w.divisions.iter().filter(|d| d.owner == eng).count() as i128 * i128::from(MANPOWER_PER_DIVISION) * 1_000_000;
    let expected_free = (initial_claims - fielded).max(50_000_000_000);
    assert_eq!(
        i128::from(w.pools.manpower[c]) * 1_000_000 + i128::from(w.countries.trickle_carry[c]),
        expected_free,
        "ENG initial free pool including fraction"
    );
    assert!(w.pools.manpower[usa as usize] >= 50_000, "USA should have at least minimum buffer manpower");

    // 2. Enact higher conscription law via Command
    w.politics.political_power[ger as usize] = 20_000;
    let mp_before = w.pools.manpower[ger as usize];

    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::Conscription {
            owner: CountryId(ger),
            law: ConscriptionLaw::ExtensiveConscription,
        })],
    );

    // 150 PP deducted
    assert_eq!(w.politics.political_power[ger as usize], 50_00);
    assert_eq!(w.pools.conscription_law[ger as usize], ConscriptionLaw::ExtensiveConscription);
    // A paid law changes the target immediately, but creates no same-day people.
    assert_eq!(w.pools.manpower[ger as usize], mp_before);
    w.day += 1;
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert!(w.pools.manpower[ger as usize] > mp_before, "elapsed day mobilizes actual national manpower");
    assert!(w.pools.manpower[ger as usize] < mp_before + 1_500_000, "daily rate cannot instantly release the whole law quota");
    let once = crate::sim::world_day::checksum(&w);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&w), once);
    for _ in 0..10_000 {
        let pending = (0..w.st.states.len()).filter(|&s| crate::sim::world_map_state::state_holder(&w, s) == ger).any(|s| {
            let r = crate::sim::state_recruitment::state_recruitment_report(&w, ger, s).unwrap().unwrap();
            r.mobilized_micro < r.target_micro
        });
        if !pending {
            break;
        }
        w.day += 1;
        aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    }
    assert!(
        (0..w.st.states.len()).filter(|&s| crate::sim::world_map_state::state_holder(&w, s) == ger).all(|s| {
            let r = crate::sim::state_recruitment::state_recruitment_report(&w, ger, s).unwrap().unwrap();
            r.mobilized_micro == r.target_micro
        }),
        "elapsed daily budgets must eventually fund the lawful quota"
    );
    assert!(w.pools.manpower[ger as usize] > mp_before + 1_500_000, "Extensive conscription eventually mobilizes millions of men");

    // 3. Reinforcement drains manpower
    let div_id = w.divisions.iter().find(|d| d.owner == ger).unwrap().id;
    let d = w.divisions.iter_mut().find(|d| d.id == div_id).unwrap();
    d.strength = 500; // missing 500 strength = 5,000 men
    w.equipment.stockpiles[ger as usize][0] = 100_000;
    let mp_stock = w.pools.manpower[ger as usize];

    cleanup_and_recruit(&mut w);

    let d_after = w.divisions.iter().find(|d| d.id == div_id).unwrap();
    assert!(d_after.strength > 500, "Division in supply should reinforce");
    assert!(w.pools.manpower[ger as usize] < mp_stock, "Reinforcement should consume manpower from national pool");

    // 4. Zero manpower blocks reinforcement
    w.pools.manpower[ger as usize] = 0;
    let d = w.divisions.iter_mut().find(|d| d.id == div_id).unwrap();
    d.strength = 600;
    cleanup_and_recruit(&mut w);
    let d_after = w.divisions.iter().find(|d| d.id == div_id).unwrap();
    assert_eq!(d_after.strength, 600, "Division cannot reinforce when national manpower pool is empty");

    // 5. Script effects: add_manpower and set_conscription_law
    let script_code = "add_manpower = 50000 set_conscription_law = service_by_requirement";
    let script = crate::pdx::Script::from_block(&crate::pdx::parse(script_code).0, &Default::default());
    crate::script::effect_dispatch::run_effects(&mut w, &script, ger);
    assert_eq!(w.pools.conscription_law[ger as usize], ConscriptionLaw::ServiceByRequirement);
    assert!(w.pools.manpower[ger as usize] >= 50_000, "add_manpower effect should grant manpower");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_player_picks_research() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let available = (0..w.st.tech.techs.len() as u16).find(|&t| w.st.tech.available(&w.research.researched[c], t)).unwrap();
    let locked = (0..w.st.tech.techs.len() as u16)
        .find(|&t| !w.research.researched[c][t as usize] && !w.st.tech.available(&w.research.researched[c], t))
        .unwrap();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::Research { owner: CountryId(ger), slot: 0, tech: locked })],
    );
    assert_ne!(w.research.current_research[c].first().copied().flatten().map(|r| r.0), Some(locked), "a locked technology is refused");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::Research { owner: CountryId(ger), slot: 0, tech: available })],
    );
    assert_eq!(w.research.current_research[c][0].map(|r| r.0), Some(available));
    assert!(w.research.tech_manual[c], "the AI stops picking research");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::CancelResearch { owner: CountryId(ger), slot: 0 })],
    );
    assert_eq!(w.research.current_research[c][0], None);
}

#[test]
fn the_player_justifies_and_declares_war() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let c = ger as usize;
    w.politics.political_power[c] = 0;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::Justify { owner: CountryId(ger), target: pol })],
    );
    assert!(w.statecraft.war_goals.justifying[c].is_none(), "not without political power");
    w.politics.political_power[c] = 10_000;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::DeclareWar { owner: CountryId(ger), target: pol })],
    );
    assert!(!w.wars.at_war(ger, pol), "not without a war goal");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::Justify { owner: CountryId(ger), target: pol })],
    );
    assert!(crate::country_ai::diplomacy_war::diplo_status(&w, CountryId(ger), pol) & diplo::JUSTIFYING != 0);
    let ready = w.statecraft.war_goals.justifying[c].unwrap().1;
    w.day = ready;
    finish_justifications(&mut w);
    assert!(crate::country_ai::diplomacy_war::diplo_status(&w, CountryId(ger), pol) & diplo::CAN_DECLARE != 0);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::DeclareWar { owner: CountryId(ger), target: pol })],
    );
    assert!(w.wars.at_war(ger, pol));
}

#[test]
fn releasing_a_country_returns_its_core_states_and_revives_it() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    // Germany swallowed Poland.
    let poland: Vec<usize> = (0..w.st.states.len()).filter(|&i| w.state_owner[i] == pol).collect();
    assert!(!poland.is_empty());
    for &i in &poland {
        w.state_owner[i] = aoww_types::CountryId(ger);
        for &p in &w.st.states[i].provinces.clone() {
            if w.st.is_land(p as usize) {
                w.controller[p as usize] = aoww_types::CountryId(ger);
            }
        }
    }
    w.alive[pol as usize] = false;
    w.capital[pol as usize] = aoww_types::ProvinceId(u32::MAX);
    assert!(!release_country(&mut w, CountryId(pol), ger, false), "a country cannot release another's cores it does not hold");
    assert!(release_country(&mut w, CountryId(ger), pol, true));
    assert!(w.alive[pol as usize], "Poland is back");
    assert!(poland.iter().all(|&i| w.state_owner[i] == pol), "with its core states");
    assert_eq!(w.diplomacy.subjects.overlord[pol as usize], Some(ger), "as Germany's puppet");
    let cap = w.capital[pol as usize];
    assert!(cap != u32::MAX && w.controller[cap.index()] == pol, "with a capital it holds");
    assert!(!release_country(&mut w, CountryId(ger), pol, false), "nothing is left to release");
    // The command routes to the same code, and releasing as independent needs no overlord.
    let (mut w2, _) = world(WarMode::None).unwrap();
    let i = poland[0];
    w2.state_owner[i] = aoww_types::CountryId(ger);
    crate::testkit::assert_statecraft_matches_preview(
        &w2,
        &Command::Diplomacy(crate::sim::DiplomacyCommand::ReleaseCountry { owner: CountryId(ger), target: pol, puppet: false }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w2,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::ReleaseCountry { owner: CountryId(ger), target: pol, puppet: false })],
    );
    assert_eq!(w2.state_owner[i], pol);
    assert_eq!(w2.diplomacy.subjects.overlord[pol as usize], None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_blown_operation_does_nothing_and_loses_its_operatives() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let capture = crate::pdx::Script::from_block(&crate::pdx::parse("capture_operative = { captured_by = FROM }").0, &Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_operative_detected_during_operation".into(),
        crate::on_actions::OnActionDef {
            effects: vec![capture],
            events: Vec::new(),
            state_events: Vec::new(),
            leader_events: Vec::new(),
            random_events: Vec::new(),
        },
    );
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let intel = std::sync::Arc::clone(&w.st.intel_data);
    let boost = intel.operation_index["operation_boost_resistance"];
    let risk = intel.operations[boost].risk_chance as f64;
    assert!(risk > 0.0, "the data gives the operation a risk");
    let key = |day: u32| {
        aoww_core::sim::world_intelligence::operation_roll(
            day,
            aoww_core::sim::world_intelligence::OperationRoll::Risk,
            boost as u16,
            pol,
            CountryId(ger),
        )
    };
    let blown_day = (0..2000).find(|&d| key(d) < risk).expect("some day rolls a failure");
    let safe_day = (0..2000).find(|&d| key(d) >= risk).expect("some day rolls a success");
    let run = |w: &mut World, day: u32| {
        w.day = day;
        w.people.agency[ger as usize] = Some(Agency {
            created: true,
            operatives: vec![
                Operative { slot: 0, days_left: 0, ready: true, ..Default::default() },
                Operative { slot: 1, days_left: 0, ready: true, ..Default::default() },
                Operative { slot: 2, days_left: 0, ready: true, ..Default::default() },
            ],
            networks: vec![(pol, 100)],
            operations: vec![RunningOperation { def: boost as u16, target: pol, days_left: 1, operatives: vec![0, 1] }],
            ..Default::default()
        });
        aoww_core::testkit::steps::tick_intel(w);
        let a = w.people.agency[ger as usize].as_ref().unwrap();
        (a.operations.len(), a.operatives.iter().map(|o| o.slot).collect::<Vec<_>>())
    };
    assert_eq!(run(&mut w, blown_day), (0, vec![0, 1, 2]), "a blown operation ends; its operatives are still ours");
    let caught: Vec<Option<u16>> = w.people.agency[ger as usize].as_ref().unwrap().operatives.iter().map(|o| o.captured).collect();
    assert_eq!(caught, vec![Some(pol), Some(pol), None], "but the two on it are held by the target");
    // Poland occupies a German state: it resists, and the operation stirs it further.
    let state = (0..w.st.states.len()).find(|&i| w.st.orig_owner[w.st.states[i].capital as usize] == ger).unwrap();
    let capital = w.st.states[state].capital as usize;
    w.controller[capital] = aoww_types::CountryId(pol);
    crate::sim::occupation::tick_occupation(&mut w);
    w.occupation.state_resistance[state] = 500;
    w.occupation.state_resistance_boost[state] = 0;
    assert_eq!(run(&mut w, safe_day), (0, vec![0, 1, 2]), "a clean one ends and keeps its operatives");
    assert!(
        [1000, 3000].contains(&w.occupation.state_resistance_boost[state]),
        "and boosts the state's resistance target by 10 points (30 on the extra roll)"
    );
    let before = w.occupation.state_resistance_target[state];
    crate::sim::occupation::tick_occupation(&mut w);
    assert!(
        w.occupation.state_resistance_target[state] > before || w.occupation.state_resistance_target[state] == 10_000,
        "the boost survives the daily target recomputation"
    );
    assert!([1000, 3000].contains(&w.occupation.state_resistance_boost[state]));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_player_takes_decisions() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let dd = w.st.decision_data.clone();
    assert!(dd.decisions.len() > 100, "{} decisions loaded", dd.decisions.len());
    w.politics.political_power[c] = 100_000;
    let shown: Vec<(u16, u8, u32)> = (0..dd.decisions.len() as u16)
        .filter_map(|d| crate::sim::world_decisions::decision_state(&w, CountryId(ger), d).map(|(s, x)| (d, s, x)))
        .collect();
    for &(d, s, _) in &shown {
        eprintln!("{} {} {}", dd.categories[dd.decisions[d as usize].category as usize].id, dd.decisions[d as usize].id, s);
    }
    let (d, _, _) =
        *shown.iter().find(|x| x.1 == decision_state::READY && dd.decisions[x.0 as usize].cost > 0).expect("a decision to take");
    let def = &dd.decisions[d as usize];
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::TakeDecision { owner: CountryId(ger), decision: d }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::TakeDecision { owner: CountryId(ger), decision: d })],
    );
    assert_eq!(w.politics.political_power[c], 100_000 - def.cost * 100);
    let after = crate::sim::world_decisions::decision_state(&w, CountryId(ger), d);
    assert!(after.is_none_or(|(s, _)| s != decision_state::READY || def.days_re_enable == 0 && def.days_remove == 0), "{after:?}");
    if def.days_remove > 0 {
        w.day += def.days_remove;
        expire_decisions(&mut w);
        assert!(w.statecraft.decisions.decisions_active[c].is_empty());
    }
}

#[test]
fn expired_truce_does_not_delay_a_war_goal() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.day = 121;
    aoww_sim_politics::peace::lifecycle::add_truce(&mut w, ger, pol, 120);
    w.statecraft.war_goals.wargoals[ger as usize].push(pol);
    w.focus.manual[ger as usize] = false;
    country_ai(&mut w);
    assert!(w.wars.at_war(ger, pol));
}

#[test]
fn autonomy_change_checks_overlord_script_score_cost_and_sanctuary() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.diplomacy.subjects.overlord[pol as usize] = Some(ger);
    w.diplomacy.subjects.autonomy_state[pol as usize] = "autonomy_puppet".to_owned();
    w.diplomacy.subjects.autonomy_freedom[pol as usize] = 5_000;
    w.politics.political_power[ger as usize] = 10_000;

    let script = |text: &str| {
        let (block, _) = crate::pdx::parse(text);
        crate::pdx::Script::from_block(&block, &Default::default())
    };
    let next = w.st.autonomy_states.iter().position(|level| level.id == "autonomy_reichsprotectorate").unwrap();
    let current = w.st.autonomy_states.iter().position(|level| level.id == "autonomy_puppet").unwrap();
    let st = std::sync::Arc::get_mut(&mut w.st).expect("test world owns its static data");
    st.autonomy_states[next].allowed = Some(script("always = no"));
    st.autonomy_states[next].can_take_level = Some(script("always = yes"));
    st.autonomy_states[current].can_lose_level = Some(script("always = no"));

    assert_eq!(
        crate::sim::world_autonomy::check_subject_autonomy_change(&w, CountryId(ger), CountryId(pol), true),
        Err(AutonomyChangeError::ScriptCondition),
        "the target tier's allowed block is enforced",
    );
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.autonomy_states[next].allowed = None;
    st.autonomy_states[next].can_take_level = Some(script("OVERLORD = { tag = POL }"));
    assert_eq!(
        crate::sim::world_autonomy::check_subject_autonomy_change(&w, CountryId(ger), CountryId(pol), true),
        Err(AutonomyChangeError::ScriptCondition),
        "the target tier's take-level conditions use the actual overlord",
    );
    assert_eq!(
        crate::sim::world_autonomy::check_subject_autonomy_change(&w, CountryId(ger), CountryId(pol), false),
        Err(AutonomyChangeError::ScriptCondition),
        "the current tier's lose-level conditions block demotion",
    );

    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.autonomy_states[next].can_take_level = Some(script("OVERLORD = { tag = GER }"));
    w.diplomacy.subjects.autonomy_freedom[pol as usize] = 4_000;
    assert_eq!(
        crate::sim::world_autonomy::check_subject_autonomy_change(&w, CountryId(ger), CountryId(pol), true),
        Err(AutonomyChangeError::FreedomScore)
    );
    w.diplomacy.subjects.autonomy_freedom[pol as usize] = 5_000;
    w.politics.political_power[ger as usize] = 0;
    assert_eq!(
        crate::sim::world_autonomy::check_subject_autonomy_change(&w, CountryId(ger), CountryId(pol), true),
        Err(AutonomyChangeError::PoliticalPower { required: 5_000, available: 0 }),
    );
    w.politics.political_power[ger as usize] = 10_000;
    let checked = crate::sim::world_autonomy::check_subject_autonomy_change(&w, CountryId(ger), CountryId(pol), true).unwrap();
    assert_eq!(checked, ("autonomy_reichsprotectorate".to_owned(), 5_000));
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(crate::sim::DiplomacyCommand::ChangeSubjectAutonomy {
            owner: CountryId(ger),
            subject: CountryId(pol),
            increase: true,
        }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::ChangeSubjectAutonomy {
            owner: CountryId(ger),
            subject: CountryId(pol),
            increase: true,
        })],
    );
    assert_eq!(w.diplomacy.subjects.autonomy_state[pol as usize], "autonomy_reichsprotectorate");
    assert_eq!(w.politics.political_power[ger as usize], 5_000);
    assert_eq!(w.diplomacy.subjects.autonomy_level_changed_day[pol as usize], w.day);

    // Within the score window for the next level, the sanctuary is the
    // remaining blocker; once it expires, the same command is eligible.
    w.diplomacy.subjects.autonomy_freedom[pol as usize] = 5_990;
    assert_eq!(
        crate::sim::world_autonomy::check_subject_autonomy_change(&w, CountryId(ger), CountryId(pol), true),
        Err(AutonomyChangeError::Cooldown(30))
    );
    w.day += 30;
    assert_eq!(
        crate::sim::world_autonomy::check_subject_autonomy_change(&w, CountryId(ger), CountryId(pol), true).unwrap(),
        ("autonomy_colony".to_owned(), 5_000)
    );
}

#[test]
fn autonomy_change_can_break_free_at_the_vanilla_cost() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.diplomacy.subjects.overlord[pol as usize] = Some(ger);
    w.diplomacy.subjects.autonomy_state[pol as usize] = "autonomy_dominion".to_owned();
    w.diplomacy.subjects.autonomy_freedom[pol as usize] = 10_000;
    w.politics.political_power[ger as usize] = 30_000;
    assert_eq!(
        crate::sim::world_autonomy::check_subject_autonomy_change(&w, CountryId(ger), CountryId(pol), true).unwrap(),
        ("autonomy_free".to_owned(), 30_000)
    );
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(crate::sim::DiplomacyCommand::ChangeSubjectAutonomy {
            owner: CountryId(ger),
            subject: CountryId(pol),
            increase: true,
        }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::ChangeSubjectAutonomy {
            owner: CountryId(ger),
            subject: CountryId(pol),
            increase: true,
        })],
    );
    assert_eq!(w.diplomacy.subjects.autonomy_state[pol as usize], "autonomy_free");
    assert_eq!(w.diplomacy.subjects.overlord[pol as usize], None);
    assert_eq!(w.politics.political_power[ger as usize], 0);
}

#[test]
fn master_builds_in_subject_territory_and_costs_autonomy() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.diplomacy.subjects.overlord[pol as usize] = Some(ger);
    w.diplomacy.subjects.autonomy_state[pol as usize] = "autonomy_puppet".to_owned();
    w.diplomacy.subjects.autonomy_freedom[pol as usize] = 5_000;
    let state = w.state_owner.iter().position(|&owner| owner == pol).unwrap() as u32;
    // The synthetic tiers carry no vanilla flags: set them as the game does.
    let st = std::sync::Arc::get_mut(&mut w.st).expect("test world owns its static data");
    for (id, allowed) in [("autonomy_puppet", true), ("autonomy_dominion", false)] {
        st.autonomy_states.iter_mut().find(|t| t.id == id).unwrap().can_master_build_for_us = allowed;
    }

    assert!(
        crate::country_ai::queueable_levels(&w, ger, state, 0, crate::country_ai::BuildingKind::CivilFactory) > 0,
        "the master may build in its puppet's state"
    );
    w.diplomacy.subjects.autonomy_state[pol as usize] = "autonomy_dominion".to_owned();
    assert_eq!(
        crate::country_ai::queueable_levels(&w, ger, state, 0, crate::country_ai::BuildingKind::CivilFactory),
        0,
        "the master may not build in a dominion"
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state,
            province: 0,
            kind: crate::country_ai::BuildingKind::CivilFactory,
            count: 1,
        })],
    );
    assert!(w.production.build_queue[ger as usize].is_empty(), "the dominion gate blocks queueing");
    w.diplomacy.subjects.autonomy_state[pol as usize] = "autonomy_puppet".to_owned();

    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state,
            province: 0,
            kind: crate::country_ai::BuildingKind::CivilFactory,
            count: 1,
        })],
    );
    assert_eq!(w.production.build_queue[ger as usize].len(), 1);
    let (freedom0, remainder0) =
        (w.diplomacy.subjects.autonomy_freedom[pol as usize], w.diplomacy.subjects.autonomy_freedom_remainder[pol as usize]);
    let civ = crate::sim::trade::economy(&w)[ger as usize].1;
    run_build_queue(&mut w, ger, civ);
    let points = w.production.build_queue[ger as usize][0].progress;
    assert!(points > 0, "the master's factories work on the puppet's project");
    // The puppet loses MASTER_BUILD_AUTONOMY_FACTOR (-0.7) score points per
    // 100 invested construction points, on the 5000-point scale: -70,000
    // sub-unit millionths per 5 points.
    assert_eq!(
        w.diplomacy.subjects.autonomy_freedom_remainder[pol as usize],
        remainder0 - 70_000 * (points / 5) as i32,
        "the autonomy cost follows the invested construction points"
    );
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[pol as usize], freedom0, "a sub-freedom-point day stays in the remainder");

    // The finished level rises in the subject's state, not the master's.
    let cost = w.production.build_queue[ger as usize][0].cost();
    w.production.build_queue[ger as usize][0].progress = cost - 1;
    let civs0 = w.buildings.state_civ[state as usize];
    run_build_queue(&mut w, ger, civ);
    assert!(w.production.build_queue[ger as usize].is_empty(), "the finished project leaves the master's queue");
    assert_eq!(w.buildings.state_civ[state as usize], civs0 + 1, "the puppet's state got its factory");
    assert_eq!(w.state_owner[state as usize], pol);

    // Small daily losses accumulate on the subject's freedom.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(ger),
            state,
            province: 0,
            kind: crate::country_ai::BuildingKind::CivilFactory,
            count: 1,
        })],
    );
    let cost = w.production.build_queue[ger as usize][0].cost();
    let alloc = crate::country_ai::build_allocation(&w, ger, civ)[0].max(1);
    for _ in 0..8 {
        // Keep the project unfinished: each day invests `alloc` factories.
        w.production.build_queue[ger as usize][0].progress = cost - alloc * 5 - 1;
        run_build_queue(&mut w, ger, civ);
    }
    assert!(w.diplomacy.subjects.autonomy_freedom[pol as usize] < freedom0, "the accumulated autonomy cost lowered freedom");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_player_changes_a_law() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let c = ger as usize;
    let groups = aoww_core::sim::world_country::law_options(&w, CountryId(ger));
    let (_, economy) = groups.iter().find(|(g, _)| g == "economy").expect("economy laws");
    let target = economy.iter().find(|(l, _, _)| !w.politics.ideas[c].contains(l)).unwrap().0.clone();
    w.politics.political_power[c] = 0;
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetLaw { owner: CountryId(ger), idea: target.clone() }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetLaw { owner: CountryId(ger), idea: target.clone() })],
    );
    assert!(!w.politics.ideas[c].contains(&target), "refused without political power");
    let cost = w.st.idea_data.ideas[&target].cost * 100;
    w.politics.political_power[c] = cost + 5;
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::SetLaw { owner: CountryId(ger), idea: target.clone() }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetLaw { owner: CountryId(ger), idea: target.clone() })],
    );
    assert!(w.politics.ideas[c].contains(&target));
    assert_eq!(w.politics.political_power[c], 5);
    let economy_laws =
        w.politics.ideas[c].iter().filter(|i| w.st.idea_data.ideas.get(*i).is_some_and(|d| d.law && d.category == "economy")).count();
    assert_eq!(economy_laws, 1, "the old law is replaced");
}

/// T05: a capitulating country's stockpile and its army's kit become the
/// winners' captured (foreign) equipment, not domestic stock.
#[test]
fn capitulation_hands_equipment_over_as_captured() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let (gc, pc) = (ger as usize, pol as usize);
    w.wars.declare(ger, pol);
    let stock: [i64; crate::sim::KINDS] = kit_from_basic([1_000, 100, 50, 25, 25]);
    w.equipment.stockpiles[pc] = stock;
    // One Polish division at half strength.
    let loc = w.divisions.iter().find(|d| d.owner == pol).map_or(0, |d| d.loc);
    w.divisions.retain(|d| d.owner != pol);
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(pol), loc, DivisionKind::Infantry, 0);
    d.strength = FULL / 2;
    w.divisions.push(d);
    let kit = w.training_state.templates[pc][0].equipment_costs_from(&w.st.unit_data);
    // Germany takes every Polish province; the country capitulates.
    for p in 0..w.controller.len() {
        if w.st.orig_owner[p] == pol {
            w.controller[p] = aoww_types::CountryId(ger);
        }
    }
    let before = w.equipment.captured[gc];
    check_capitulations(&mut w);
    assert!(!w.alive[pc], "Poland capitulates");
    let gained = |k: usize| w.equipment.captured[gc][k] - before[k];
    assert_eq!(gained(0), stock[0] + kit[0] / 2, "the stockpile and the army's kit are taken");
    assert_eq!(w.equipment.stockpiles[pc], [0; crate::sim::KINDS], "the loser's stock is gone, not duplicated");
    assert!(w.divisions.iter().filter(|x| x.owner == pol).all(|x| x.strength == 0), "its army is gone (the next cleanup reaps the wrecks)");
}

#[test]
fn the_player_cancels_a_focus_and_orders_scorched_earth() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());

    // A focus in progress can be dropped; the player still picks foci.
    w.focus.manual[ger as usize] = false;
    w.focus.current[ger as usize] = Some((0, 3));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::CancelFocus { owner: CountryId(ger) })],
    );
    assert!(w.focus.current[ger as usize].is_none(), "the focus is dropped");
    assert!(!w.focus.manual[ger as usize], "cancelling does not take over the picker");

    // Scorched earth burns the state's industry once the enemy holds its capital.
    let state = (0..w.st.states.len()).find(|&s| w.state_owner[s] == ger).unwrap();
    let capital = w.st.states[state].capital as usize;
    let (civ, mil) = (4, 6);
    w.buildings.state_civ[state] = civ;
    w.buildings.state_mil[state] = mil;
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::ScorchedEarth { owner: CountryId(ger), state: state as u16 }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::ScorchedEarth { owner: CountryId(ger), state: state as u16 })],
    );
    assert!(w.state_grid.state_scorched[state], "the order is recorded");
    apply_scorched_earth(&mut w);
    assert_eq!((w.buildings.state_civ[state], w.buildings.state_mil[state]), (civ, mil), "still ours: nothing burns yet");
    w.controller[capital] = aoww_types::CountryId(pol);
    apply_scorched_earth(&mut w);
    assert_eq!((w.buildings.state_civ[state], w.buildings.state_mil[state]), (civ / 2, mil / 2), "the enemy inherits half the industry");
    assert!(!w.state_grid.state_scorched[state], "a state burns only once");
    apply_scorched_earth(&mut w);
    assert_eq!(w.buildings.state_civ[state], civ / 2, "and not again");

    // Only the owner may order it, and only in its own states.
    let own = (0..w.st.states.len()).find(|&s| w.state_owner[s] == ger).unwrap();
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::ScorchedEarth { owner: CountryId(pol), state: own as u16 }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::ScorchedEarth { owner: CountryId(pol), state: own as u16 })],
    );
    assert!(!w.state_grid.state_scorched[own], "not the owner's order to give");
}

#[test]
fn war_on_actions_fire_for_new_relations_and_peace_entries() {
    // Three countries: the second declaration needs a fresh third party.
    let data = crate::testkit::grid_data(12, 6, &["GER", "POL", "HUN"], 2, 2);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    {
        let st = Arc::make_mut(&mut w.st);
        let events = Arc::make_mut(&mut st.events);
        for id in ["war.added", "war.began"] {
            events.events.push(crate::events::EventDef {
                id: id.into(),
                news: false,
                state: false,
                leader: false,
                once_marker: String::new(),
                random_tag: None,
                trigger: None,
                mtth: None,
                triggered_only: true,
                fire_only_once: false,
                title: String::new(),
                desc: String::new(),
                picture: None,
                hidden: true,
                immediate: None,
                after: None,
                options: Vec::new(),
            });
        }
        events.insert("war.added".into(), 0);
        events.insert("war.began".into(), 1);
        let mut actions = Arc::make_mut(&mut st.on_actions).actions.clone();
        for (name, id) in [("on_war_relation_added", "war.added"), ("on_war", "war.began")] {
            let defaults = crate::on_actions::OnActionDef::default();
            let a = crate::on_actions::OnActionDef { events: vec![crate::pdx::ScriptValue::Scalar(id.into())], ..defaults };
            actions.insert(name.into(), a);
        }
        Arc::make_mut(&mut st.on_actions).actions = actions;
    }
    let added = |w: &World, r: u16, f: u16| {
        w.event_queue.pending_events.iter().filter(|&&(_, e, root, from)| e == 0 && root == r && from == f).count()
    };
    let began = |w: &World, r: u16| w.event_queue.pending_events.iter().filter(|&&(_, e, root, _)| e == 1 && root == r).count();
    declare_war(&mut w, CountryId(0), CountryId(1));
    assert_eq!(added(&w, 0, 1), 1, "on_war_relation_added: ROOT attacker, FROM defender");
    assert_eq!(began(&w, 0), 1, "on_war fires for the attacker entering war from peace");
    assert_eq!(began(&w, 1), 1, "on_war fires for the defender entering war from peace");
    declare_war(&mut w, CountryId(0), CountryId(2));
    assert_eq!(added(&w, 0, 2), 1);
    assert_eq!(began(&w, 0), 1, "an already warring country does not re-fire on_war");
    assert_eq!(began(&w, 2), 1, "on_war fires for the newly entered side");
}

#[test]
fn ai_factories_never_sit_on_category_lines_that_cannot_produce() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let idle = |w: &World| -> u32 {
        (0..w.st.n_countries)
            .filter(|&c| !w.production.production_manual[c])
            .flat_map(|c| w.production.production_lines[c].iter().map(move |l| (c, l)))
            .filter(|(c, l)| {
                l.design_id == 0
                    && l.factories > 0
                    && !crate::sim::equipment_designs::production_line_technology_ready(w, CountryId(*c as u16), l)
            })
            .map(|(_, l)| l.factories)
            .sum()
    };
    assert_eq!(idle(&w), 0, "no opening factories on a line that cannot produce");
    let ger = data.tag("GER").unwrap() as usize;
    let tanks: u32 = w.production.production_lines[ger]
        .iter()
        .filter(|l| l.design_id == 0 && l.equipment_type == crate::sim::EquipmentType::Tanks)
        .map(|l| l.factories)
        .sum();
    assert_eq!(tanks, 0, "a tank needs a named model, so the category line gets no factories");
    for _ in 0..31 {
        crate::sim::world_day::step_day(&mut w);
    }
    assert_eq!(idle(&w), 0, "nor after the monthly rebalance");
}

#[test]
fn the_historical_start_takes_its_wars_from_the_country_histories() {
    let Some((w, data)) = world(WarMode::Historical) else { return };
    let tag = |t: &str| data.tag(t).unwrap();
    assert!(w.wars.at_war(tag("ITA"), tag("ETH")), "Italy's 1936 history declares on Ethiopia");
    assert!(!w.wars.at_war(tag("GER"), tag("POL")), "no war list beyond the histories");
    assert!(!w.wars.at_war(tag("JAP"), tag("CHI")), "Japan's declaration sits in a 1939 dated block");
    assert!(w.war.war_log.iter().any(|r| r.a == tag("ITA") && r.b == tag("ETH")), "declared through the ordinary path");
}
