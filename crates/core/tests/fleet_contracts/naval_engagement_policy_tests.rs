use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_combat::CombatShip;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::NavalMission;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::advance_naval_organisation;
use aoww_core::testkit::scenarios::apply_naval_organisation_damage;
use aoww_core::testkit::scenarios::named_naval_combat_hour;
use aoww_core::testkit::scenarios::naval_engagement_will;
use aoww_core::testkit::scenarios::naval_retreat_hour;
use aoww_core::testkit::scenarios::naval_ship_escaped_battle;
use aoww_core::testkit::scenarios::naval_ship_fleet;
use aoww_core::testkit::scenarios::naval_submarine_escape_trigger;
use aoww_core::testkit::scenarios::reconcile_naval_organization;
use aoww_core::testkit::scenarios::set_fleet_aggression;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_sim_naval_air::naval_navigation::naval_order_zone;
use std::collections::BTreeSet;
use std::sync::Arc;

fn fixture() -> (World, ShipId, ShipId, u32, u32) {
    let (mut world, screen, submarine) = aoww_core::testkit::observation::navy();
    world.session.human_country = Some(0);
    let classes = world.naval.runtime.active_ships().map(|s| s.class.clone()).collect::<Vec<_>>();
    for class in classes {
        Arc::make_mut(&mut Arc::make_mut(&mut world.st).naval_catalog)
            .classes
            .insert(class.clone(), aoww_core::naval_ship_catalog::ShipClass { name: class, max_organisation: 35.0, ..Default::default() });
    }

    let screen = ShipId(screen);
    let submarine = ShipId(submarine);
    let a = naval_ship_fleet(&world, screen).unwrap().id;
    let b = naval_ship_fleet(&world, submarine).unwrap().id;
    (world, screen, submarine, a, b)
}

fn combat(w: &World, ship: ShipId) -> CombatShip {
    let instance = w.naval.runtime.ship(ship).unwrap();
    CombatShip::from_design(
        instance,
        &w.st.naval_catalog,
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(w, instance).unwrap(),
    )
}

#[test]
fn naval_engagement_policy_checks_ownership_and_persists_exact_selection() {
    let (mut w, _, _, fleet, _) = fixture();
    let before = aoww_core::testkit::world_bytes(&w);
    for (owner, id, level) in [(1, fleet, 4), (0, fleet, 5), (0, u32::MAX, 2)] {
        assert!(set_fleet_aggression(&mut w, CountryId(owner), id, level).is_err());
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    }
    assert_eq!(aoww_core::sim::naval_engagement_policy::fleet_aggression(&w, fleet), Some(2));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetAggression { owner: CountryId(0), fleet_id: fleet, level: 4 })],
    );
    assert_eq!(aoww_core::sim::naval_engagement_policy::fleet_aggression(&w, fleet), Some(4));
    let path = aoww_core::testkit::TempSave::new("engagement-policy");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.naval.fleet_aggression.clear();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&restored));
    advance_naval_organisation(&mut w, 24);
    advance_naval_organisation(&mut restored, 24);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&restored));
    w.naval.fleet_registry.fleets.retain(|f| f.id != fleet);
    w.naval.fleets.remove(&fleet);
    reconcile_naval_organization(&mut w);
    assert!(!w.naval.fleet_aggression.contains_key(&fleet));
}

#[test]
fn naval_engagement_policy_changes_real_side_willingness_and_accepts_all_levels() {
    let (mut w, ship, enemy, fleet, _) = fixture();
    let mut a = combat(&w, ship);
    let mut b = combat(&w, enemy);
    a.role = ShipRole::Screen;
    b.role = ShipRole::Screen;
    a.stats.lg_attack = 10.0;
    b.stats.lg_attack = 100.0;
    let sides = [vec![a], vec![b]];
    set_fleet_aggression(&mut w, CountryId(0), fleet, 0).unwrap();
    assert!(!naval_engagement_will(&w, &sides)[0].0);
    set_fleet_aggression(&mut w, CountryId(0), fleet, 4).unwrap();
    assert!(naval_engagement_will(&w, &sides)[0].0);
    for level in 0..=4 {
        set_fleet_aggression(&mut w, CountryId(0), fleet, level).unwrap();
    }
}

#[test]
fn naval_engagement_readiness_uses_both_hull_and_org_and_selected_priority() {
    let (mut w, ship, _, fleet, _) = fixture();
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), fleet, 2, true).unwrap();
    assert!(aoww_core::sim::naval_engagement_policy::fleet_combat_readiness(&w, fleet).is_ok());
    let mut hull = w.clone();
    let max = hull.naval.runtime.ship(ship).unwrap().hp_max;
    hull.naval.runtime.apply_combat_outcomes(&[(ship, max * 0.6)], 0).unwrap();
    assert!(aoww_core::sim::naval_engagement_policy::fleet_combat_readiness(&hull, fleet).is_err());
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut hull, CountryId(0), fleet, 1, true).unwrap();
    assert!(aoww_core::sim::naval_engagement_policy::fleet_combat_readiness(&hull, fleet).is_ok());
    apply_naval_organisation_damage(&mut w, &[(ship.0, max * 0.6)], 1, false);
    assert!(aoww_core::sim::naval_engagement_policy::fleet_combat_readiness(&w, fleet).is_err());
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), fleet, 0, false).unwrap();
    assert!(aoww_core::sim::naval_engagement_policy::fleet_combat_readiness(&w, fleet).is_ok());
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), fleet, 3, false).unwrap();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission = NavalMission::ConvoyEscort;
    assert!(
        aoww_core::sim::naval_engagement_policy::fleet_combat_readiness(&w, fleet).is_ok(),
        "repair admission is for patrol/strike forces"
    );
}

#[test]
fn naval_engagement_actual_contact_respects_policy_readiness_and_preserves_defence() {
    let mut w = aoww_core::testkit::fleet::hourly_navy();
    w.session.human_country = Some(0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).classes.insert(
        "clock_screen".into(),
        aoww_core::naval_ship_catalog::ShipClass { name: "clock_screen".into(), max_organisation: 35.0, ..Default::default() },
    );

    let a = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap().id;
    let b = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().id;
    set_fleet_aggression(&mut w, CountryId(0), a, 0).unwrap();
    set_fleet_aggression(&mut w, CountryId(1), b, 0).unwrap();
    assert!(named_naval_combat_hour(&mut w, 24).is_empty());
    assert!(w.naval.engagements.is_empty(), "do-not-engage cannot initiate a fresh contact");
    let own = w.naval.runtime.active_ships().find(|s| s.owner == 0).unwrap().id;
    let enemy = w.naval.runtime.active_ships().find(|s| s.owner == 1).unwrap().id;
    set_fleet_aggression(&mut w, CountryId(0), a, 4).unwrap();
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), a, 2, false).unwrap();
    // Below 70% combat admission, but above the distinct 65% automatic
    // return-to-port threshold: this task force must stay physically at sea.
    w.naval.runtime.apply_combat_outcomes(&[(own, 675.0)], 1).unwrap();
    assert!(aoww_core::sim::naval_engagement_policy::fleet_combat_readiness(&w, a).is_err());
    tick_naval_search(&mut w, 25);
    assert!(named_naval_combat_hour(&mut w, 25).is_empty(), "the unready patrol cannot initiate");
    assert!(!w.naval.repair_returns.contains_key(&own.0));
    assert_eq!(naval_ship_fleet(&w, own).unwrap().id, a);
    set_fleet_aggression(&mut w, CountryId(1), b, 4).unwrap();
    tick_naval_search(&mut w, 26);
    assert!(named_naval_combat_hour(&mut w, 26).contains(&0), "an enemy may still attack the unready patrol");
    assert!(w.naval.engagements[&0].participants.iter().any(|p| p.contains(&own.0)));
    set_fleet_aggression(&mut w, CountryId(0), a, 0).unwrap();
    set_fleet_aggression(&mut w, CountryId(1), b, 0).unwrap();
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(1), b, 3, false).unwrap();
    w.naval.runtime.apply_combat_outcomes(&[(enemy, 600.0)], 1).unwrap();
    tick_naval_search(&mut w, 27);
    assert!(named_naval_combat_hour(&mut w, 27).contains(&0), "existing participants defend or withdraw instead of vanishing");
}

#[test]
fn naval_engagement_fresh_contact_excludes_unready_allies_but_keeps_enemy_defenders() {
    let mut w = aoww_core::testkit::fleet::hourly_navy();
    w.session.human_country = Some(0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).classes.insert(
        "clock_screen".into(),
        aoww_core::naval_ship_catalog::ShipClass { name: "clock_screen".into(), max_organisation: 35.0, ..Default::default() },
    );
    let ready = w.naval.runtime.active_ships().find(|s| s.owner == 0).unwrap().clone();
    let enemy = w.naval.runtime.active_ships().find(|s| s.owner == 1).unwrap().clone();
    let ready_fleet = naval_ship_fleet(&w, ready.id).unwrap().id;
    let enemy_fleet = naval_ship_fleet(&w, enemy.id).unwrap().id;
    let port = ready.home_port.unwrap();
    let unready = w
        .naval
        .runtime
        .register(aoww_core::naval_ship_runtime::ShipDraft {
            owner: 0,
            class: "clock_screen".into(),
            role: ShipRole::Screen,
            hull: "clock_hull".into(),
            name: "Unready ally".into(),
            home_port: Some(port),
            hp: 675.0,
            hp_max: 1000.0,
            variant: None,
            fleet: None,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.pools.ships[0] += 1;
    let unready_fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[unready.0]).unwrap();
    let fleet = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == unready_fleet).unwrap();
    fleet.target_zone = Some(0);
    fleet.mission = NavalMission::Patrol;
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 24);
    advance_naval_navigation(&mut w, 24);
    advance_naval_navigation(&mut w, 48);
    w.day = 2;
    assert!(
        w.naval.fleet_registry.fleets.iter().all(|f| naval_order_zone(&w, f) == Some(0)),
        "all three physical task forces arrive before contact"
    );
    aoww_core::sim::naval_repair_return::set_fleet_repair_policy(&mut w, CountryId(0), unready_fleet, 2, false).unwrap();
    assert!(aoww_core::sim::naval_engagement_policy::fleet_combat_readiness(&w, ready_fleet).is_ok());
    assert!(aoww_core::sim::naval_engagement_policy::fleet_combat_readiness(&w, unready_fleet).is_err());
    set_fleet_aggression(&mut w, CountryId(0), ready_fleet, 4).unwrap();
    set_fleet_aggression(&mut w, CountryId(0), unready_fleet, 4).unwrap();
    set_fleet_aggression(&mut w, CountryId(1), enemy_fleet, 0).unwrap();
    tick_naval_search(&mut w, 48);
    let mut enemy_attacks = w.clone();
    assert!(named_naval_combat_hour(&mut w, 48).contains(&0));
    let participants = &w.naval.engagements[&0].participants;
    assert!(participants.iter().any(|side| side.contains(&ready.id.0)));
    assert!(participants.iter().any(|side| side.contains(&enemy.id.0)));
    assert!(!participants.iter().any(|side| side.contains(&unready.0)), "a ready ally cannot pull an unready patrol into its own attack");
    assert!(!w.naval.repair_returns.contains_key(&unready.0));
    assert_eq!(naval_ship_fleet(&w, unready).unwrap().id, unready_fleet);

    set_fleet_aggression(&mut enemy_attacks, CountryId(0), ready_fleet, 0).unwrap();
    set_fleet_aggression(&mut enemy_attacks, CountryId(0), unready_fleet, 0).unwrap();
    set_fleet_aggression(&mut enemy_attacks, CountryId(1), enemy_fleet, 4).unwrap();
    assert!(named_naval_combat_hour(&mut enemy_attacks, 48).contains(&0));
    assert!(
        enemy_attacks.naval.engagements[&0].participants.iter().any(|side| side.contains(&unready.0)),
        "the same unready patrol can defend against an enemy-initiated attack"
    );
    assert!(!enemy_attacks.naval.repair_returns.contains_key(&unready.0));
    assert_eq!(naval_ship_fleet(&enemy_attacks, unready).unwrap().id, unready_fleet);
}

#[test]
fn naval_engagement_submarine_threat_counts_only_live_depth_charge_platforms() {
    let (mut w, screen, sub, _, fleet) = fixture();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission = NavalMission::ConvoyRaiding;
    let own = vec![combat(&w, sub)];
    let mut enemy = vec![combat(&w, screen)];
    // These are explicit fresh sensor reports, not omniscient enemy-side inputs.
    aoww_core::testkit::scenarios::seed_for_test(&mut w, 1, 0, 24, aoww_navy::naval_search::ContactQuality::Exact, &enemy);
    set_fleet_aggression(&mut w, CountryId(1), fleet, 1).unwrap();
    assert!(naval_submarine_escape_trigger(&w, sub, &own, &enemy));
    set_fleet_aggression(&mut w, CountryId(1), fleet, 4).unwrap();
    assert!(!naval_submarine_escape_trigger(&w, sub, &own, &enemy));
    set_fleet_aggression(&mut w, CountryId(1), fleet, 0).unwrap();
    enemy[0].stats.sub_attack = 0.0;
    aoww_core::testkit::scenarios::seed_for_test(&mut w, 1, 0, 25, aoww_navy::naval_search::ContactQuality::Exact, &enemy);
    assert!(!naval_submarine_escape_trigger(&w, sub, &own, &enemy));
    enemy[0].stats.sub_attack = 1.0;
    enemy[0].hp = 0.0;
    aoww_core::testkit::scenarios::seed_for_test(&mut w, 1, 0, 26, aoww_navy::naval_search::ContactQuality::Exact, &enemy);
    assert!(!naval_submarine_escape_trigger(&w, sub, &own, &enemy));
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission = NavalMission::Patrol;
    enemy[0].hp = 1000.0;
    assert!(!naval_submarine_escape_trigger(&w, sub, &own, &enemy));
}

#[test]
fn naval_engagement_submarine_ratio_reaches_the_actual_hourly_retreat_clock() {
    let (mut w, screen, sub, _, fleet) = fixture();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission = NavalMission::ConvoyRaiding;
    set_fleet_aggression(&mut w, CountryId(1), fleet, 1).unwrap();
    let mut submarine = combat(&w, sub);
    submarine.stats.torpedo_attack = 1000.0;
    let mut hunter = combat(&w, screen);
    hunter.stats.lg_attack = 0.0;
    hunter.stats.hg_attack = 0.0;
    hunter.stats.torpedo_attack = 0.0;
    hunter.stats.sub_attack = 1.0;
    let sides = [vec![submarine], vec![hunter]];
    aoww_core::testkit::scenarios::seed_for_test(&mut w, 1, 0, 24, aoww_navy::naval_search::ContactQuality::Exact, &sides[1]);
    assert!(!naval_engagement_will(&w, &sides)[0].1, "the ratio, rather than outmatching, triggers this retreat");
    let rules = &mut Arc::make_mut(&mut w.st).defines;
    let rules = Arc::make_mut(rules);
    rules.naval_condition.retreat_chance = 1.0;
    rules.naval_condition.escape_sub = 24.0;
    rules.naval_condition.escape_hidden_sub = 24.0;
    let empty = BTreeSet::new();
    assert!(naval_retreat_hour(&mut w, 31, 0, 24, &sides, [&empty, &empty]).is_empty());
    assert!(naval_retreat_hour(&mut w, 32, 0, 24, &sides, [&empty, &empty]).contains(&sub));
    assert!(naval_ship_escaped_battle(&w, sub.0, 0, 24));
}
