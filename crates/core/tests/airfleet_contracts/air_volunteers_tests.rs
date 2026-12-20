use aoww_core::sim::AirNavyCommand;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::air_volunteer_limits;
use aoww_core::testkit::scenarios::apply_air_navy;
use aoww_core::testkit::scenarios::recall_air_volunteers;
use aoww_core::testkit::scenarios::send_air_volunteers;
use aoww_core::testkit::scenarios::tick_air_volunteers;

fn lender_world() -> (World, u32) {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.wars.declare(1, 2);
    w.statecraft.world_tension.tension = 1000;
    for s in 0..w.st.states.len() {
        if aoww_core::sim::world_map_state::state_holder(&w, s) == 1 {
            w.buildings.state_air_base[s] = 5;
        }
    }
    let id = w.air.wings.iter().map(|w| w.id).max().unwrap_or(0) + 1;
    w.air.wings.push(AirWing { id, owner: 0, base_state: 0, wing_type: AirWingType::Fighter, count: 20, ..Default::default() });
    w.air.wings.push(AirWing { id: id + 1, owner: 0, base_state: 0, wing_type: AirWingType::Fighter, count: 80, ..Default::default() });
    w.pools.fighters[0] += 100;
    (w, id)
}

#[test]
fn a_lent_wing_flies_for_the_borrower_and_comes_home_with_peace() {
    let (mut w, wing) = lender_world();
    let rules = w.st.volunteer_rules.clone();
    let ideology = w.politics.ideology[0] as usize;
    if aoww_core::sim::rules::country_rule(&w, 0, "can_send_volunteers").unwrap_or(rules.ideology_allow[ideology]) {
        send_air_volunteers(&mut w, CountryId(0), CountryId(1), wing).unwrap();
        let lent = w.air.wings.iter().find(|x| x.id == wing).unwrap();
        assert_eq!(lent.owner, 1, "the borrower flies it");
        assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, lent.base_state as usize), 1, "it lands on the borrower's base");
        assert_eq!(aoww_core::sim::air_volunteers::air_volunteer_rows(&w, CountryId(0)).len(), 1);
        assert!(
            send_air_volunteers(&mut w, CountryId(0), CountryId(1), wing + 1).is_err(),
            "one wing by default and at most a fifth of the planes"
        );
        w.wars.end(1, 2);
        tick_air_volunteers(&mut w);
        assert_eq!(w.air.wings.iter().find(|x| x.id == wing).unwrap().owner, 0, "peace sends it home");
        assert!(aoww_core::sim::air_volunteers::air_volunteer_rows(&w, CountryId(0)).is_empty());
    }
}

#[test]
fn air_volunteers_need_peace_for_the_lender_and_the_cap_adds_wings() {
    let (mut w, wing) = lender_world();
    w.wars.declare(0, 3);
    assert!(
        aoww_core::sim::air_volunteers::can_send_air_volunteers(&w, CountryId(0), CountryId(1), wing).is_err(),
        "a country at war cannot lend"
    );
    w.wars.end(0, 3);
    assert_eq!(air_volunteer_limits(&w, CountryId(0)).0, 1);
    w.countries.country_mods[0].air_volunteer_cap = 2.0;
    assert_eq!(air_volunteer_limits(&w, CountryId(0)).0, 3, "air_volunteer_cap adds wings");
    assert!(aoww_core::modifiers::CountryMods::supports("air_volunteer_cap"));
}

#[test]
fn borrower_cannot_disband_or_split_lent_wing_and_recall_never_strands_wing() {
    let (mut w, wing) = lender_world();
    let rules = w.st.volunteer_rules.clone();
    let ideology = w.politics.ideology[0] as usize;
    if !aoww_core::sim::rules::country_rule(&w, 0, "can_send_volunteers").unwrap_or(rules.ideology_allow[ideology]) {
        return;
    }
    send_air_volunteers(&mut w, CountryId(0), CountryId(1), wing).unwrap();
    let disband = apply_air_navy(&mut w, &AirNavyCommand::DisbandAirWing { owner: CountryId(1), wing_id: wing });
    assert!(disband.is_err(), "borrower must not disband a lent wing");
    let split = apply_air_navy(
        &mut w,
        &AirNavyCommand::SplitAirWing { owner: CountryId(1), wing_id: wing, batches: vec![(Some(0), 10)], name: None },
    );
    assert!(split.is_err(), "borrower must not split a lent wing");
    let embark = apply_air_navy(&mut w, &AirNavyCommand::EmbarkAirWing { owner: CountryId(1), wing_id: wing, ship: 1 });
    assert!(embark.is_err(), "borrower must not embark a lent wing");

    // Remove all air bases from sender; recall must still move the wing off receiver's territory.
    for s in 0..w.st.states.len() {
        if aoww_core::sim::world_map_state::state_holder(&w, s) == 0 {
            w.buildings.state_air_base[s] = 0;
        }
    }
    recall_air_volunteers(&mut w, CountryId(0), wing).unwrap();
    let returned = w.air.wings.iter().find(|x| x.id == wing).unwrap();
    assert_eq!(returned.owner, 0);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, returned.base_state as usize), 0);
}
