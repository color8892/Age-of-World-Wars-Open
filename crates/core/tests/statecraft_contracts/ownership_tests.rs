//! A state's owner (in law: changed by peace, annexation and scripts) and its holder (the
//! controller of its capital, who works it) stay apart while a war goes on.
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::return_control;

use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_core::testkit::diplomacy::declare_war_with_type;
use aoww_core::testkit::script;

/// Germany occupies a Polish state with factories and keeps it for a few days.
fn occupied() -> Option<(World, u16, u16, usize)> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let i = (0..w.st.states.len())
        .filter(|&i| w.state_owner[i] == pol && w.buildings.state_civ[i] + w.buildings.state_mil[i] > 0)
        .max_by_key(|&i| (w.buildings.state_civ[i] + w.buildings.state_mil[i], std::cmp::Reverse(i)))
        .unwrap();
    // A real typed direct declaration supplies the native cost catalog's
    // directional goal context; no invented reverse annex cause is inserted.
    declare_war_with_type(&mut w, CountryId(ger), CountryId(pol), Some("take_state"));
    for &p in &w.st.states[i].provinces.clone() {
        w.controller[p as usize] = aoww_types::CountryId(ger);
    }
    for _ in 0..3 {
        aoww_core::testkit::scenarios::production(&mut w);
        aoww_core::sim::occupation::tick_occupation(&mut w);
    }
    Some((w, ger, pol, i))
}

#[test]
fn occupation_leaves_the_owner_and_moves_the_holder() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((w, ger, pol, i)) = occupied() else { return };
    assert_eq!(
        (w.state_owner[i].raw(), aoww_core::sim::world_map_state::state_holder(&w, i)),
        (pol, ger),
        "production used to make the occupier the owner"
    );
    let id = w.st.states[i].id;
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script(&format!("{id} = {{ is_owned_by = POL is_controlled_by = GER }}")), ger),
        Some(true)
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("owns_state = {id}")), ger), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("owns_state = {id}")), pol), Some(true));
}

#[test]
fn the_holder_works_the_factories_and_the_owner_loses_them() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((w, ger, pol, i)) = occupied() else { return };
    let mut freed = w.clone();
    for &p in &w.st.states[i].provinces {
        freed.controller[p as usize] = aoww_types::CountryId(pol);
    }
    let (occupied_ger, occupied_pol) = (
        aoww_core::testkit::scenarios::economy_for_imports(&w)[ger as usize],
        aoww_core::testkit::scenarios::economy_for_imports(&w)[pol as usize],
    );
    let (free_ger, free_pol) = (
        aoww_core::testkit::scenarios::economy_for_imports(&freed)[ger as usize],
        aoww_core::testkit::scenarios::economy_for_imports(&freed)[pol as usize],
    );
    assert!(occupied_pol.0 + occupied_pol.1 < free_pol.0 + free_pol.1, "Poland loses the occupied factories");
    assert!(occupied_ger.0 + occupied_ger.1 >= free_ger.0 + free_ger.1, "Germany works them (non-core, at a fraction)");
}

#[test]
fn a_peace_conference_offers_the_occupied_states() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, ger, pol, i)) = occupied() else { return };
    w.war.peace_pending.push(aoww_core::sim::PeacePending {
        defeated: pol,
        winner: ger,
        deadline: w.day + 30,
        defeated_countries: vec![pol],
        states: vec![i as u32],
        participants: vec![aoww_core::sim::PeaceParticipant { country: ger, allocation: 10000.0, granted: 10000.0, ..Default::default() }],
        ..Default::default()
    });
    assert!(aoww_core::sim::peace::peace_takeable(&w, pol).contains(&i), "owned by the defeated, held by the winner");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Peace(aoww_core::sim::PeaceCommand::PeaceTake { owner: CountryId(ger), defeated: pol, states: vec![i as u32] })],
    );
    assert_eq!(w.state_owner[i], pol, "queuing a demand does not transfer ownership");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Peace(aoww_core::sim::PeaceCommand::PeaceSubmit { owner: CountryId(ger), defeated: pol }),
            Command::Peace(aoww_core::sim::PeaceCommand::PeaceDone { owner: CountryId(ger), defeated: pol }),
        ],
    );
    check_capitulations(&mut w);
    assert_eq!(w.state_owner[i], ger, "the treaty transfers it");
}

#[test]
fn a_white_peace_returns_the_occupied_land_and_sends_the_troops_home() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, ger, pol, i)) = occupied() else { return };
    let p = w.st.states[i].capital;
    let template = *w.divisions.iter().find(|d| d.owner == ger).unwrap();
    let mut d = template;
    d.id = 990_001;
    d.loc = p;
    w.divisions.push(d);
    return_control(&mut w);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, i), ger, "still at war: nothing changes");
    aoww_core::testkit::diplomacy::make_white_peace(&mut w, ger, pol).unwrap();
    return_control(&mut w);
    assert!(w.st.states[i].provinces.iter().all(|&q| w.controller[q as usize] == pol), "status quo: Poland holds its state again");
    let d = w.divisions.iter().find(|d| d.id == 990_001).unwrap();
    assert_eq!(d.loc, w.capital[ger as usize], "the German division goes home");
}

#[test]
fn land_a_friend_holds_goes_back_to_its_owner() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let i = (0..w.st.states.len()).find(|&i| w.state_owner[i] == pol).unwrap();
    for &p in &w.st.states[i].provinces.clone() {
        w.controller[p as usize] = aoww_types::CountryId(ger);
    }
    assert!(!w.wars.at_war(ger, pol));
    aoww_core::sim::world_day::step_day(&mut w);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, i), pol, "a country at peace with the owner cannot keep its land");
}
