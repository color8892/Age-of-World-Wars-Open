use super::*;

#[test]
fn sorted_pairs_go_in_once_and_out_once() {
    let mut rows = vec![(1, 2)];
    assert!(toggle_sorted(&mut rows, (0, 3), true));
    assert!(!toggle_sorted(&mut rows, (0, 3), true));
    assert!(toggle_sorted(&mut rows, (1, 2), false));
    assert!(!toggle_sorted(&mut rows, (1, 2), false));
    assert!(toggle_sorted(&mut rows, (2, 0), true));
    assert_eq!(rows, vec![(0, 3), (2, 0)]);
}

#[test]
fn war_contribution_adds_to_its_row_and_cuts_to_zero() {
    let mut war = WarState::default();
    war.add_war_contribution(1, 2, 3.0);
    war.add_war_contribution(1, 2, 0.5);
    war.add_war_contribution(1, 4, 1.0);
    war.add_war_contribution(3, 2, 2.0);
    war.cut_war_contribution(1, &[2, 4], 2.0);
    let rows: Vec<_> = war.war_contribution.iter().map(|r| (r.actor, r.enemy, r.score)).collect();
    assert_eq!(rows, vec![(1, 2, 1.5), (1, 4, 0.0), (3, 2, 2.0)]);
}

#[test]
fn first_war_contribution_cut_leaves_a_repeated_row() {
    let mut war = WarState {
        war_contribution: vec![
            WarContribution { actor: 1, enemy: 2, score: 3.0 },
            WarContribution { actor: 1, enemy: 2, score: 3.0 },
            WarContribution { actor: 1, enemy: 4, score: 1.0 },
        ],
        ..Default::default()
    };
    war.cut_first_war_contribution(1, 2, 5.0);
    war.cut_first_war_contribution(1, 9, 1.0);
    let rows: Vec<_> = war.war_contribution.iter().map(|r| r.score).collect();
    assert_eq!(rows, vec![0.0, 3.0, 1.0]);
}

#[test]
fn weekly_tallies_saturate_and_skip_missing_countries() {
    let mut tally = vec![i64::MAX - 1, 5];
    add_saturating(&mut tally, 0, 3);
    add_saturating(&mut tally, 1, 2);
    add_saturating(&mut tally, 2, 1);
    assert_eq!(tally, vec![i64::MAX, 7]);
}

#[test]
fn bombing_decay_cuts_every_row_in_order_and_drops_the_spent_ones() {
    let mut rows = vec![
        WarContribution { actor: 1, enemy: 2, score: 2.0 },
        WarContribution { actor: 3, enemy: 4, score: 0.5 },
        WarContribution { actor: 5, enemy: 6, score: 1.0 },
    ];
    let cuts = decay_rows(&mut rows, |r| r.score.min(0.5));
    assert_eq!(cuts, vec![(1, 2, 0.5), (3, 4, 0.5), (5, 6, 0.5)]);
    assert_eq!(rows.iter().map(|r| (r.actor, r.score)).collect::<Vec<_>>(), vec![(1, 1.5), (5, 0.5)]);
}

#[test]
fn missile_origins_merge_draw_and_leave_the_stock_count() {
    let mut s = StrategicWeaponsState { missile_stock: vec![Default::default(); 2], ..Default::default() };
    let lot = MissileOriginLot { chain: vec![0], count: 3 };
    s.add_missile_origins(CountryId(1), 7, Vec::new());
    assert!(s.missile_lend_lease_origins.is_empty());
    s.add_missile_origins(CountryId(1), 7, vec![lot.clone()]);
    s.add_missile_origins(CountryId(1), 5, vec![lot.clone()]);
    assert_eq!(s.missile_lend_lease_origins.iter().map(|p| p.model).collect::<Vec<_>>(), vec![5, 7]);
    let drawn = s.draw_missile_origins(CountryId(1), 7, 3, 3);
    assert_eq!(drawn.iter().map(|l| l.count).sum::<u32>(), 3);
    assert_eq!(s.missile_lend_lease_origins.iter().map(|p| p.model).collect::<Vec<_>>(), vec![5]);
    assert!(s.draw_missile_origins(CountryId(0), 7, 1, 1).is_empty());
    s.take_missile_stock(CountryId(1), 7, 5, 2);
    assert_eq!(s.missile_stock.get(1).and_then(|m| m.get(&7)), Some(&3));
    s.take_missile_stock(CountryId(1), 7, 3, 3);
    assert!(s.missile_stock.get(1).is_some_and(|m| m.is_empty()));
}

#[test]
fn training_run_is_the_queue_slice_it_names() {
    let mut t = TrainingState {
        training: vec![vec![Training::default(); 3]],
        recruit_manual: vec![false],
        templates: vec![Vec::new()],
        next_template_id: 0,
    };
    if let Some(run) = t.training_run_mut(0, 1..3) {
        run.iter_mut().for_each(|e| e.priority = 2);
    }
    assert_eq!(t.training.first().map(|q| q.iter().map(|e| e.priority).collect::<Vec<_>>()), Some(vec![0, 2, 2]));
    assert!(t.training_run_mut(0, 2..4).is_none() && t.training_run_mut(1, 0..1).is_none());
}

#[test]
fn training_queue_edits_skip_missing_countries() {
    let mut t = TrainingState {
        training: vec![vec![Training::default(); 2]],
        recruit_manual: vec![false],
        templates: vec![Vec::new()],
        next_template_id: 7,
    };
    t.set_recruit_manual(0, true);
    t.set_recruit_manual(3, true);
    assert_eq!(t.recruit_manual, vec![true]);
    t.queue_training(0, Training { priority: 1, ..Training::default() }, 2);
    t.insert_training(0, 1, Training { priority: 2, ..Training::default() });
    t.queue_training(1, Training::default(), 4);
    t.insert_training(1, 0, Training::default());
    assert_eq!(t.training.iter().map(|q| q.iter().map(|e| e.priority).collect::<Vec<_>>()).collect::<Vec<_>>(), vec![vec![0, 2, 0, 1, 1]]);
    t.replace_training_queue(0, vec![Training::default()]);
    t.replace_training_queue(1, Vec::new());
    assert_eq!(t.training.first().map(Vec::len), Some(1));
}

#[test]
fn pushed_template_sets_the_next_id_even_without_a_list() {
    let mut t = TrainingState { training: Vec::new(), recruit_manual: Vec::new(), templates: vec![Vec::new()], next_template_id: 3 };
    assert_eq!(t.push_template(0, DivisionTemplate { id: 3, ..DivisionTemplate::default() }, 4), Some(0));
    assert_eq!(t.push_template(1, DivisionTemplate::default(), 5), None);
    assert_eq!(t.next_template_id, 5);
    assert_eq!(t.templates.first().map(|ts| ts.iter().map(|x| x.id).collect::<Vec<_>>()), Some(vec![3]));
}

#[test]
fn supply_disruption_saturates_and_train_losses_carry_the_fraction() {
    let mut l = LogisticsState { supply_disruption: vec![0, u32::MAX - 1], train_loss_carry: vec![900_000], ..Default::default() };
    l.add_supply_disruption(0, 5);
    l.add_supply_disruption(1, 5);
    l.add_supply_disruption(2, 5);
    assert_eq!(l.supply_disruption, vec![5, u32::MAX]);
    assert_eq!(l.carry_train_loss(0, 2_300_000), 3);
    assert_eq!(l.train_loss_carry, vec![200_000]);
    assert_eq!(l.carry_train_loss(1, 2_300_000), 2);
    assert_eq!(l.train_loss_carry, vec![200_000]);
}

#[test]
fn special_project_facilities_are_wrecked_by_province_and_repaired_once() {
    use aoww_country::special_projects::Facility;
    let facility =
        |province, specialization, damage| Facility { province, specialization, damage, repair_speed_modifier: 5, ..Facility::default() };
    let mut sp = SpecialProjectState {
        sp_facilities: vec![facility(7, 1, 0), facility(8, 1, 0), facility(7, 2, 0)],
        ..SpecialProjectState::default()
    };
    sp.wreck_facilities_at(7);
    assert_eq!(sp.sp_facilities.iter().map(|f| f.damage).collect::<Vec<_>>(), vec![1000, 0, 1000]);
    assert!(!sp.repair_damaged_facility(8, Some(1)), "an undamaged facility needs no repair");
    assert!(!sp.repair_damaged_facility(7, None), "no specialization matches nothing");
    assert!(sp.repair_damaged_facility(7, Some(2)));
    assert_eq!((sp.sp_facilities[2].damage, sp.sp_facilities[2].repair_speed_modifier), (0, 0));
    assert_eq!((sp.sp_facilities[0].damage, sp.sp_facilities[0].repair_speed_modifier), (1000, 5));
}

#[test]
fn supportive_bindings_stay_sorted_by_scientist_and_replace_in_place() {
    let bind = |scientist, facility| SupportScientist { scientist, facility, donor: 1, host: 2, project: 0 };
    let mut sp = SpecialProjectState::default();
    sp.bind_support_scientist(bind(5, 1));
    sp.bind_support_scientist(bind(2, 1));
    sp.bind_support_scientist(bind(5, 9));
    assert_eq!(sp.sp_support, vec![bind(2, 1), bind(5, 9)]);
    sp.unbind_support_scientist(2);
    assert_eq!(sp.sp_support, vec![bind(5, 9)]);
    sp.keep_support_bindings(Vec::new());
    assert!(sp.sp_support.is_empty());
}

fn buildings(provinces: usize, states: usize) -> BuildingState {
    BuildingState {
        infra_damage: vec![0; provinces],
        land_forts: vec![0; provinces],
        land_fort_damage: vec![0; provinces],
        coastal_forts: vec![0; provinces],
        state_air_base: vec![0; states],
        state_anti_air: vec![0; states],
        state_radar: vec![0; states],
        state_civ: vec![0; states],
        state_mil: vec![0; states],
        state_civ_damage: vec![0; states],
        state_mil_damage: vec![0; states],
        state_dock: vec![0; states],
        offsite_buildings: Vec::new(),
        state_refinery: vec![0; states],
        infra_bonus: vec![0; provinces],
        infra_eff: Vec::new(),
        supply_drop: Vec::new(),
        local_supply: Vec::new(),
        state_extra_slots: Vec::new(),
        catalog_buildings: Vec::new(),
        catalog_construction: Vec::new(),
        state_rocket_sites: vec![0; states],
        state_energy_infrastructure: vec![0; states],
        state_industrial_infrastructure: vec![0; states],
    }
}

#[test]
fn state_buildings_go_up_one_level_by_kind_and_air_bases_stop_at_ten() {
    let mut b = buildings(0, 2);
    for kind in [
        BuildingKind::EnergyInfrastructure,
        BuildingKind::IndustrialInfrastructure,
        BuildingKind::RocketSite,
        BuildingKind::AntiAir,
        BuildingKind::Radar,
        BuildingKind::CivilFactory,
        BuildingKind::MilitaryFactory,
        BuildingKind::Dockyard,
        BuildingKind::Refinery,
        BuildingKind::LandFort,
        BuildingKind::Infrastructure,
    ] {
        b.add_state_building(1, kind);
    }
    let levels =
        [&b.state_energy_infrastructure, &b.state_industrial_infrastructure, &b.state_rocket_sites, &b.state_anti_air, &b.state_radar];
    assert!(levels.iter().all(|v| v.as_slice() == [0, 1]));
    let counts = [&b.state_civ, &b.state_mil, &b.state_dock, &b.state_refinery];
    assert!(counts.iter().all(|v| v.as_slice() == [0, 1]));
    b.state_air_base[0] = 9;
    b.add_state_building(0, BuildingKind::AirBase);
    b.add_state_building(0, BuildingKind::AirBase);
    assert_eq!(b.state_air_base, vec![10, 0]);
    b.add_state_building(5, BuildingKind::CivilFactory);
    assert_eq!(b.state_civ, vec![0, 1], "a state past the end changes nothing");
}

#[test]
fn repairs_move_a_damaged_level_back_and_conversions_swap_factories() {
    let mut b = buildings(2, 1);
    b.state_civ_damage[0] = 2;
    b.state_mil_damage[0] = 1;
    b.repair_factory(0, false);
    b.repair_factory(0, true);
    assert_eq!((b.state_civ[0], b.state_civ_damage[0], b.state_mil[0], b.state_mil_damage[0]), (1, 1, 1, 0));
    b.convert_factory(0, true);
    assert_eq!((b.state_civ[0], b.state_mil[0]), (0, 2));
    b.convert_factory(0, false);
    assert_eq!((b.state_civ[0], b.state_mil[0]), (1, 1));
    b.land_fort_damage[1] = 1;
    b.repair_land_fort(1);
    b.add_fort_level(1, false);
    b.add_fort_level(0, true);
    assert_eq!((b.land_forts.clone(), b.land_fort_damage.clone(), b.coastal_forts.clone()), (vec![0, 2], vec![0, 0], vec![1, 0]));
    b.infra_damage[0] = 1;
    b.repair_infra_damage(0);
    b.raise_infra_bonus(1);
    assert_eq!((b.infra_damage.clone(), b.infra_bonus.clone()), (vec![0, 0], vec![0, 1]));
}

#[test]
fn build_queue_is_taken_put_back_and_extended_in_order() {
    let project = |state| Project { state, ..Project::default() };
    let mut p = ProductionState {
        mio: crate::world_domain_state::MioState { mios: Vec::new(), mio_research_teams: Vec::new(), mio_research_work: Vec::new() },
        production_manual: vec![false; 2],
        build_queue: vec![vec![project(1), project(2)], Vec::new()],
        build_manual: vec![false; 2],
        production_lines: vec![Vec::new(); 2],
        next_line_id: 0,
    };
    let queue = p.take_build_queue(0);
    assert_eq!(queue, vec![project(1), project(2)]);
    assert!(p.build_queue[0].is_empty());
    assert!(p.take_build_queue(9).is_empty());
    p.set_build_queue(0, queue);
    assert!(p.push_build_project(0, project(3)));
    assert!(!p.push_build_project(9, project(4)));
    p.prepend_build_projects(0, vec![project(7), project(8)]);
    assert_eq!(p.build_queue[0], vec![project(7), project(8), project(1), project(2), project(3)]);
    p.prepend_build_projects(9, vec![project(5)]);
    p.set_build_manual(1, true);
    p.set_build_manual(9, true);
    assert_eq!(p.build_manual, vec![false, true]);
}

#[test]
fn airborne_plans_lose_divisions_and_are_dropped_by_id_and_owner() {
    use crate::state::paradrop::AirInvasion;
    let plan = |id, owner, divisions: &[u32]| AirInvasion { id, owner, divisions: divisions.to_vec(), ..Default::default() };
    let mut air = AirState { invasions: vec![plan(1, 2, &[10, 11]), plan(1, 3, &[10]), plan(2, 2, &[12])], ..Default::default() };
    assert_eq!(air.remove_air_invasion_divisions(1, 2, &[10]), Some(false));
    assert_eq!(air.remove_air_invasion_divisions(1, 2, &[11]), Some(true));
    assert_eq!(air.remove_air_invasion_divisions(3, 2, &[12]), None);
    assert_eq!(air.invasions.iter().map(|p| p.divisions.len()).collect::<Vec<_>>(), [0, 1, 1]);
    air.drop_air_invasion(1, 2);
    assert_eq!(air.invasions.iter().map(|p| (p.id, p.owner)).collect::<Vec<_>>(), [(1, 3), (2, 2)]);
}

#[test]
fn naval_invasion_plans_are_dropped_by_id() {
    use aoww_navy::naval_invasion::NavalInvasion;
    let plan = |id, owner| NavalInvasion { id, owner, ..Default::default() };
    let mut naval = NavalState { invasions: vec![plan(4, 1), plan(5, 1), plan(4, 2)], ..Default::default() };
    naval.drop_naval_invasion(4);
    assert_eq!(naval.invasions.iter().map(|p| (p.id, p.owner)).collect::<Vec<_>>(), [(5, 1)]);
}

#[test]
fn the_war_log_and_goal_origins_drop_only_the_pair_asked_for() {
    use crate::state::war_goal_origins::WarGoalOrigin;
    use aoww_country::ai::WarRecord;
    let origin = |owner, target| WarGoalOrigin { owner, target, kinds: Vec::new(), untyped: true, selections: Vec::new() };
    let mut war = WarState { war_goal_origins: vec![origin(1, 2), origin(2, 1), origin(1, 3)], ..Default::default() };
    war.forget_goal_origins_between(1, 2);
    assert_eq!(war.war_goal_origins.iter().map(|r| (r.owner, r.target)).collect::<Vec<_>>(), [(1, 3)]);
    war.log_war(WarRecord { a: 1, b: 2, since: 4, balance: 0 });
    war.log_war(WarRecord { a: 3, b: 2, since: 5, balance: 0 });
    war.retain_war_log(|r| r.a == 3);
    assert_eq!(war.war_log.iter().map(|r| (r.a, r.b, r.since)).collect::<Vec<_>>(), [(3, 2, 5)]);
}

#[test]
fn core_vectors_change_only_the_entries_they_have() {
    use crate::{AliveOwnerMethods, CapitalOwnerMethods, TerritoryOwnerMethods};
    use aoww_types::ProvinceId;
    let mut holders = vec![CountryId(1), CountryId(2)];
    holders.set_holder(1, CountryId(3));
    holders.set_holder(9, CountryId(3));
    assert_eq!(holders, vec![CountryId(1), CountryId(3)]);
    holders.reassign_holders(|i, owner| (owner == CountryId(1)).then_some(CountryId(i as u16 + 8)));
    assert_eq!(holders, vec![CountryId(8), CountryId(3)]);
    let mut alive = vec![true];
    alive.mark_dead(0);
    alive.mark_dead(1);
    assert_eq!(alive, vec![false]);
    let mut capital = vec![ProvinceId(4)];
    capital.seat_capital(0, ProvinceId(6));
    capital.seat_capital(1, ProvinceId(6));
    assert_eq!(capital, vec![ProvinceId(6)]);
}
