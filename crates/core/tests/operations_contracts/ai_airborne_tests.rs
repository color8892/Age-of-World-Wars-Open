use aoww_core::save::Bin;
use aoww_core::sim::ArmyCommand;
use aoww_core::sim::CountryId;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NONE;
use aoww_core::sim::World;

use aoww_core::sim::FULL;
use aoww_core::sim::KINDS;
use aoww_core::sim::test_planners::ai_airborne_operation_targets;
use aoww_core::sim::test_planners::ai_airborne_strategy;
use aoww_core::sim::test_planners::prune_ai_airborne;
use aoww_core::sim::test_planners::state_ai_airborne;
use aoww_core::sim::test_planners::train_queued_divisions;
use aoww_core::testkit::contracts::apply_army;
use aoww_core::testkit::scenarios::advance_air_invasion_preparation;
use aoww_core::testkit::scenarios::advance_airborne_flights;
use aoww_core::testkit::scenarios::plan_orders;

use std::sync::Arc;

fn fixture() -> (World, u32, u32, u32) {
    let (mut w, _, _, division) = aoww_core::testkit::army_ability_world();
    let armies = w.army_command.armies.iter().map(|a| (a.owner, a.id)).collect::<Vec<_>>();
    for (owner, army_id) in armies {
        apply_army(&mut w, &ArmyCommand::DeleteArmy { owner: CountryId(owner), army_id }).unwrap();
    }
    w.session.human_country = Some(1);
    w.focus.manual.fill(false);
    w.production.build_manual.fill(false);
    w.production.production_manual.fill(false);
    w.training_state.recruit_manual.fill(false);
    w.research.tech_manual.fill(false);
    w.wars.declare(0, 1);
    w.supply.fill(10_000);
    w.equipment.stockpiles.fill([10_000; KINDS]);
    w.pools.manpower.fill(100_000);
    w.experience.army_experience.fill(50_000);
    let base = aoww_core::sim::raids::setup::air_base_location(&w, 0).unwrap().province;
    let target = (0..w.controller.len()).find(|&p| w.st.is_land(p) && w.controller[p] == 1).unwrap() as u32;
    {
        let st = Arc::make_mut(&mut w.st);
        st.vp.fill(0);
        st.vp[target as usize] = 20;
        let unit = Arc::make_mut(&mut st.unit_data).sub_units.get_mut("paratrooper").unwrap();
        unit.special_forces = true;
        unit.training_time = 2;
        Arc::make_mut(&mut st.defines).air_invasion_prepare_days = 2;
    }
    let template = w.divisions.iter().find(|d| d.id == division).unwrap().template_id as usize;
    w.training_state.templates[0][template].id = w.training_state.next_template_id;
    w.training_state.next_template_id += 1;
    let d = w.divisions.iter_mut().find(|d| d.id == division).unwrap();
    d.manual = false;
    d.army = NONE;
    d.order = NO_HOP;
    d.strength = FULL;
    d.org = FULL;
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(0));
    (w, division, base, target)
}

fn ready_plan(w: &mut World, division: u32, base: u32) -> u32 {
    ai_airborne_strategy(w);
    let d = w.divisions.iter_mut().find(|d| d.id == division).unwrap();
    d.loc = base;
    d.next = NO_HOP;
    d.progress_m = 0;
    ai_airborne_strategy(w);
    let plan = w.army_command.ai_airborne_operations[&0].plan.unwrap();
    assert!(w.air.airborne_runtime.flights.is_empty());
    w.day = 2;
    advance_air_invasion_preparation(w, 48);
    assert_eq!(aoww_core::sim::paradrop::air_invasion_plan_days_left(w, w.air.invasions.iter().find(|p| p.id == plan).unwrap()), 0);
    plan
}

#[test]
fn ai_strategy_airborne_stages_at_a_real_airport_and_prepares_without_teleporting() {
    let (mut w, id, base, target) = fixture();
    let original = w.divisions.iter().find(|d| d.id == id).unwrap().loc;
    ai_airborne_strategy(&mut w);
    assert_eq!(ai_airborne_operation_targets(&w, CountryId(0)), vec![target]);
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(d.loc, original);
    assert_eq!(d.order, base);
    assert!(d.manual);
    assert!(w.air.invasions.is_empty());
    assert!(w.air.airborne_runtime.flights.is_empty());
    let d = w.divisions.iter_mut().find(|d| d.id == id).unwrap();
    d.loc = base;
    d.next = NO_HOP;
    plan_orders(&mut w);
    assert_eq!(w.divisions.iter().find(|d| d.id == id).unwrap().order, NO_HOP, "ordinary arrival clears the completed marching order");
    ai_airborne_strategy(&mut w);
    assert_eq!(w.air.invasions.len(), 1);
    assert!(aoww_core::sim::paradrop::air_invasion_plan_days_left(&w, &w.air.invasions[0]) > 0);
    assert!(w.air.airborne_runtime.flights.is_empty());
}

#[test]
fn ai_strategy_airborne_respects_human_control_and_never_claims_manual_divisions() {
    let (mut w, id, _, _) = fixture();
    w.session.human_country = Some(0);
    aoww_core::assert_world_unchanged!(w, {
        ai_airborne_strategy(&mut w);
    });
    w.session.human_country = Some(1);
    let d = w.divisions.iter_mut().find(|d| d.id == id).unwrap();
    d.manual = true;
    d.order = 3;
    w.equipment.stockpiles[0] = [0; KINDS];
    ai_airborne_strategy(&mut w);
    assert!(w.army_command.ai_airborne_operations.is_empty());
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert!(d.manual);
    assert_eq!(d.order, 3);
}

#[test]
fn ai_strategy_airborne_recruits_by_paid_template_and_the_actual_training_queue() {
    let (mut w, id, base, _) = fixture();
    let template = w.divisions[0].template_id as usize;
    w.divisions.retain(|d| d.id != id);
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w.training_state.templates[0].remove(template);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(0));
    let before = (w.pools.manpower[0], w.equipment.stockpiles[0], w.experience.army_experience[0]);
    let count = w.training_state.templates[0].len();
    ai_airborne_strategy(&mut w);
    assert_eq!(w.training_state.templates[0].len(), count + 1);
    assert!(w.experience.army_experience[0] < before.2);
    assert_eq!(w.training_state.training[0].len(), 1);
    assert!(!w.training_state.recruit_manual[0]);
    assert!(w.divisions.is_empty());
    assert_eq!(
        (w.pools.manpower[0], w.equipment.stockpiles[0]),
        (before.0, before.1),
        "the training phase owns manpower and equipment delivery"
    );
    let st = w.st.clone();
    let mut spare = vec![10_000; w.controller.len()];
    train_queued_divisions(&mut w, &st, &mut spare);
    assert!(w.divisions.is_empty());
    assert!(w.pools.manpower[0] < before.0);
    assert!(w.equipment.stockpiles[0][0] < before.1[0]);
    w.day = 1;
    train_queued_divisions(&mut w, &st, &mut spare);
    assert_eq!(w.divisions.len(), 1);
    assert!(w.training_state.training[0].is_empty());
    assert!(w.training_state.templates[0][w.divisions[0].template_id as usize].can_paradrop(&w.st.unit_data));
    assert_eq!(w.divisions[0].org, FULL / 2, "normal deployment starts at half organisation");
    ai_airborne_strategy(&mut w);
    assert!(w.army_command.ai_airborne_operations[&0].staged.is_empty(), "fresh recruits must recover before being assigned");
    w.logistics.supply_ratio.fill(FULL as u16);
    let mut recovered = w.divisions[0];
    let template_combat = w.countries.template_combat[0][recovered.template_id as usize];
    for hour in 24..48 {
        aoww_core::testkit::scenarios::move_one_with_airborne_modifiers(
            &w.st,
            &w.buildings.infra_eff,
            &w.controller,
            &w.supply,
            &w.combat.incoming,
            &w.logistics.supply_ratio,
            &w.combat.field,
            &w.combat.order_fields,
            &w.logistics.rail_connected,
            &w.wars,
            &w.pools.fighters,
            &w.pools.fuel,
            &w.state_grid.weather,
            &w.training_state.templates,
            &[],
            (0, 0),
            false,
            &mut recovered,
            template_combat,
            &[],
            &[],
            hour,
        );
    }
    assert!(recovered.org >= 700, "normal supplied hourly organisation recovery makes the recruit ready");
    w.divisions[0] = recovered;
    w.day = 2;
    ai_airborne_strategy(&mut w);
    assert_eq!(w.army_command.ai_airborne_operations[&0].staged.len(), 1);
    assert_eq!(w.divisions[0].order, base);
}

#[test]
fn ai_strategy_airborne_locked_or_unfunded_templates_do_not_spend_or_spawn() {
    for failure in 0..5 {
        let (mut w, id, _, _) = fixture();
        let template = w.divisions[0].template_id as usize;
        w.divisions.retain(|d| d.id != id);
        w.equipment.named_inventory.divisions.clear();
        w.equipment.equipment_deficits.clear();
        w.training_state.templates[0].remove(template);
        aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(0));
        match failure {
            0 => w.experience.army_experience[0] = 0,
            1 => w.pools.manpower[0] = 0,
            2 => w.equipment.stockpiles[0] = [0; KINDS],
            3 => Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).sub_units.get_mut("paratrooper").unwrap().active = Some(false),
            _ => Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).special_forces_cap_min = 0.0,
        }
        let before = aoww_core::testkit::world_bytes(&w);
        ai_airborne_strategy(&mut w);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "failure {failure}");
        assert!(w.training_state.training[0].is_empty());
        assert!(w.divisions.is_empty());
    }
}

#[test]
fn ai_strategy_airborne_actual_takeoff_retains_transport_fuel_and_route_guards() {
    for failure in 0..3 {
        let (mut w, id, base, _) = fixture();
        ready_plan(&mut w, id, base);
        match failure {
            0 => w.pools.fuel[0] = 0,
            1 => {
                w.air.wings[0].count = 1;
                w.pools.transports[0] = 1;
            }
            _ => Arc::make_mut(&mut w.st).prov_air_zone.fill(u16::MAX),
        }
        let before = (w.pools.fuel[0], w.experience.command_power[0]);
        ai_airborne_strategy(&mut w);
        assert!(w.air.airborne_runtime.flights.is_empty(), "failure {failure}");
        assert_eq!((w.pools.fuel[0], w.experience.command_power[0]), before);
        assert_eq!(w.air.invasions.len(), 1);
        w.pools.fuel[0] = 100_000;
        w.air.wings[0].count = 200;
        w.pools.transports[0] = 300;
        Arc::make_mut(&mut w.st).prov_air_zone.fill(0);
        ai_airborne_strategy(&mut w);
        assert_eq!(w.air.airborne_runtime.flights.len(), 1, "failure {failure}");
        assert!(w.pools.fuel[0] < 100_000);
        assert!(w.air.invasions.is_empty());
    }
}

#[test]
fn ai_strategy_airborne_cancel_and_expiry_release_only_owned_unchanged_staging() {
    let (mut w, id, _, _) = fixture();
    ai_airborne_strategy(&mut w);
    w.wars.end(0, 1);
    ai_airborne_strategy(&mut w);
    assert!(w.army_command.ai_airborne_operations.is_empty());
    assert!(!w.divisions.iter().find(|d| d.id == id).unwrap().manual);
    let (mut w, id, _, _) = fixture();
    ai_airborne_strategy(&mut w);
    let d = w.divisions.iter_mut().find(|d| d.id == id).unwrap();
    d.order = 3;
    w.day = w.army_command.ai_airborne_operations[&0].expires_day + 1;
    ai_airborne_strategy(&mut w);
    assert!(w.army_command.ai_airborne_operations.is_empty());
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert!(d.manual);
    assert_eq!(d.order, 3);
}

#[test]
fn ai_strategy_airborne_checkpoint_continuation_and_hourly_flights_match_thread_counts() {
    let (mut w, id, base, target) = fixture();
    ready_plan(&mut w, id, base);
    let path = aoww_core::testkit::TempSave::new("ai-airborne");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
    let run = |mut candidate: World, threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            ai_airborne_strategy(&mut candidate);
            assert_eq!(candidate.air.airborne_runtime.flights.len(), 1);
            for hour in 48..=96 {
                advance_airborne_flights(&mut candidate, hour);
            }
            candidate.day = 4;
            ai_airborne_strategy(&mut candidate);
            candidate
        })
    };
    let one = run(w, 1);
    let many = run(loaded, 24);
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&many));
    let d = one.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(d.loc, target);
    assert!(!d.manual);
    assert!(one.army_command.ai_airborne_operations.is_empty());
}

#[test]
fn ai_strategy_airborne_save_refuses_invalid_base_and_human_takeover_preserves_orders() {
    let (mut w, id, _, _) = fixture();
    ai_airborne_strategy(&mut w);
    let mut bad = w.clone();
    bad.army_command.ai_airborne_operations.get_mut(&0).unwrap().staged[0].base = u32::MAX;
    let mut bin = Bin::writer();
    state_ai_airborne(&mut bad, &mut bin);
    assert!(bin.is_err());
    w.session.human_country = Some(0);
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    let before = (d.loc, d.next, d.order, d.manual, d.army);
    prune_ai_airborne(&mut w);
    assert!(w.army_command.ai_airborne_operations.is_empty());
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!((d.loc, d.next, d.order, d.manual, d.army), before);
}

#[test]
fn ai_with_paratroopers_and_transports_raises_one_paratrooper_division_in_peace() {
    let (mut w, id, _, _) = fixture();
    let template = w.divisions.iter().find(|d| d.id == id).unwrap().template_id as usize;
    w.divisions.retain(|d| d.id != id);
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w.training_state.templates[0].remove(template);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(0));
    w.wars = Default::default();
    w.air.wings.retain(|a| a.wing_type != aoww_core::sim::AirWingType::Transport);
    let min = i32::try_from(w.st.defines.paradrop_min_planes).unwrap();
    w.pools.transports[0] = min - 1;
    ai_airborne_strategy(&mut w);
    assert!(w.training_state.training[0].is_empty(), "too few transports for one operation");
    w.pools.transports[0] = min;
    ai_airborne_strategy(&mut w);
    assert_eq!(w.training_state.training[0].len(), 1);
    let queued = w.training_state.training[0][0].template_id as usize;
    assert!(w.training_state.templates[0][queued].can_paradrop(&w.st.unit_data));
    w.day = 5;
    ai_airborne_strategy(&mut w);
    assert_eq!(w.training_state.training[0].len(), 1, "one division, not one every five days");
}
