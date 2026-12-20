//! Deferred physical equipment-value and actual-opponent contribution fixtures.
use aoww_core::sim::CountryId;
use aoww_core::testkit::scenarios::settle_land_equipment_credit;
use std::sync::Arc;

use aoww_core::sim::DivisionKind;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::WarMode;
use aoww_core::sim::Wars;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::equipment_inventory;
use aoww_core::sim::equipment_readiness;
use aoww_core::sim::peace;
use aoww_core::sim::volunteers;
use aoww_sim_politics::peace_equipment::LandEquipmentHourLoss;

fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(24, 3, &["AAA", "BBB", "CCC"], 2, 4);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 3, 0)), &data, WarMode::None, 1.0);
    w.divisions.clear();
    w.wars.declare(0, 1);
    w.wars.declare(2, 1);
    let __cap = w.capital[1].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), __cap, DivisionKind::Infantry, 0);
    let id = d.id;
    w.divisions.push(d);
    let mut lots = equipment_inventory::EquipmentLots::default();
    for (model, count, cost) in [(1, 10, 200), (2, 20, 600)] {
        w.equipment.equipment_designs[1].push(equipment_designs::EquipmentDesign {
            id: model,
            kind: Some(EquipmentType::InfantryWeapons),
            ready: true,
            plan: aoww_core::equipment::DesignPlan {
                equipment: "infantry_equipment_1".into(),
                ic_cost: cost,
                complete: true,
                ..Default::default()
            },
            ..Default::default()
        });
        lots.0.insert(model, count);
    }
    w.equipment.next_design_id = 3;
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
    let mut missing = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &w.divisions[0]);
    missing[0] -= 30;
    w.equipment.equipment_deficits.insert(id, equipment_readiness::EquipmentDeficit { division: id, strength: FULL, missing });
    w
}
fn hit(actor: u16, hour: u32, fraction: f64) -> peace::PeaceCombatCredit {
    peace::PeaceCombatCredit { hour, attacker: actor, defender: 1, victim: 0, hp: 1000.0, strength_fraction: fraction }
}
fn lost(hour: u32) -> LandEquipmentHourLoss {
    LandEquipmentHourLoss { victim: 0, hour, before: FULL, after: FULL / 2 }
}
fn score(w: &World, actor: u16) -> f64 {
    w.war.war_contribution.iter().filter(|r| r.actor == actor && r.enemy == 1).map(|r| r.score).sum()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}

#[test]
fn actual_volunteer_physical_equipment_loss_credits_receiver_war_without_sender_declaration() {
    let mut w = fixture();
    w.wars = Wars::new(w.st.n_countries);
    w.wars.declare(0, 2);
    let id = w.divisions[0].id;
    w.army_command.volunteer_deployments.push(volunteers::VolunteerDeployment {
        sender: 1,
        receiver: 2,
        phase: 1,
        ids: vec![id],
        ..Default::default()
    });
    let credit = peace::PeaceCombatCredit { defender: 2, ..hit(0, 5, 0.5) };
    settle_land_equipment_credit(&mut w, &[credit], vec![lost(5)]);
    let received = w.war.war_contribution.iter().filter(|r| r.actor == 0 && r.enemy == 2).map(|r| r.score).sum::<f64>();
    close(received, 70.0 * 0.08);
    assert_eq!(score(&w, 0), 0.0);
    assert!(!w.wars.at_war(0, 1));
    assert_eq!(w.divisions[0].owner, 1);
}

#[test]
fn peace_equipment_uses_destroyed_issued_models_and_frozen_cost_not_stock_or_template_ic() {
    let mut w = fixture();
    w.equipment.stockpiles[1][0] = 1_000_000;
    settle_land_equipment_credit(&mut w, &[hit(0, 5, 0.5)], vec![lost(5)]);
    close(score(&w, 0), 70.0 * 0.08); // five 2-IC pieces and ten 6-IC pieces.
    assert_eq!(
        w.equipment.named_inventory.divisions[&w.divisions[0].id].lots.0[&1], 10,
        "credit does not perform physical loss a second time"
    );
    assert_eq!(w.equipment.stockpiles[1][0], 1_000_000, "national stock did not fight");
}

#[test]
fn peace_equipment_missing_equipment_and_noncombat_losses_create_no_score() {
    let mut empty = fixture();
    let id = empty.divisions[0].id;
    empty.equipment.named_inventory.divisions.clear();
    let missing = aoww_core::sim::equipment_readiness::division_equipment_required(&empty, &empty.divisions[0]);
    empty.equipment.equipment_deficits.get_mut(&id).unwrap().missing = missing;
    settle_land_equipment_credit(&mut empty, &[hit(0, 5, 0.5)], vec![lost(5)]);
    assert_eq!(score(&empty, 0), 0.0);
    let mut nuke = fixture();
    nuke.divisions[0].strength = FULL / 2;
    settle_land_equipment_credit(&mut nuke, &[], vec![lost(5)]);
    assert!(nuke.war.war_contribution.is_empty(), "nuclear/attrition loss has no actual land attacker receipt");
    settle_land_equipment_credit(&mut nuke, &[hit(0, 4, 0.5)], vec![lost(5)]);
    assert!(nuke.war.war_contribution.is_empty(), "another hour's hit cannot claim these pieces");
}

#[test]
fn peace_equipment_multiple_actual_opponents_share_overkill_once_in_stable_order() {
    let mut ordered = fixture();
    let mut reversed = ordered.clone();
    let credits = [hit(0, 5, 1.0), hit(2, 5, 2.0)];
    settle_land_equipment_credit(&mut ordered, &credits, vec![lost(5)]);
    settle_land_equipment_credit(&mut reversed, &[credits[1], credits[0]], vec![lost(5), lost(5)]);
    close(score(&ordered, 0), 70.0 * 0.08 / 3.0);
    close(score(&ordered, 2), 70.0 * 0.08 * 2.0 / 3.0);
    assert_eq!(aoww_core::sim::world_day::checksum(&ordered), aoww_core::sim::world_day::checksum(&reversed));
}

#[test]
fn peace_equipment_half_strength_and_deadline_batches_do_not_recharge_previous_losses() {
    let mut once = fixture();
    let mut split = once.clone();
    settle_land_equipment_credit(&mut once, &[hit(0, 6, 0.5)], vec![lost(6)]);
    settle_land_equipment_credit(
        &mut split,
        &[hit(0, 5, 0.25)],
        vec![LandEquipmentHourLoss { victim: 0, hour: 5, before: FULL, after: FULL * 3 / 4 }],
    );
    split.divisions[0].strength = FULL * 3 / 4;
    settle_land_equipment_credit(
        &mut split,
        &[hit(0, 6, 0.25)],
        vec![LandEquipmentHourLoss { victim: 0, hour: 6, before: FULL * 3 / 4, after: FULL / 2 }],
    );
    close(score(&once, 0), score(&split, 0));
    close(score(&split, 0), 70.0 * 0.08);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn peace_equipment_native_factor_and_issued_variant_cost_are_actual_data() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
    let (actor, victim) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.wars.declare(actor, victim);
    let tree =
        aoww_core::pdx::parse("create_equipment_variant = { name = \"Physical IC\" type = infantry_equipment_1 allow_without_tech = yes }")
            .0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&tree, &Default::default()), victim);
    let model = w.equipment.equipment_designs[victim as usize].last().unwrap().id;
    let cost = aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().effective_ic_cost();
    assert!(cost > 0);
    close(w.st.peace_rules.value("WAR_SCORE_LAND_IC_LOSS_FACTOR"), 0.08);
    let __cap = w.capital[victim as usize].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(victim), __cap, DivisionKind::Infantry, 0);
    let id = d.id;
    w.divisions.clear();
    w.divisions.push(d);
    w.equipment.named_inventory.divisions.clear();
    aoww_core::sim::equipment_inventory::assign_named_equipment(
        &mut w,
        id,
        FULL,
        equipment_inventory::EquipmentLots([(model, 20)].into_iter().collect(), Default::default(), Default::default()),
    );
    let mut missing = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &w.divisions[0]);
    missing[0] -= 20;
    w.equipment.equipment_deficits.insert(id, equipment_readiness::EquipmentDeficit { division: id, strength: FULL, missing });
    w.war.war_contribution.clear();
    settle_land_equipment_credit(
        &mut w,
        &[peace::PeaceCombatCredit { hour: 0, attacker: actor, defender: victim, victim: 0, hp: 100.0, strength_fraction: 0.5 }],
        vec![lost(0)],
    );
    close(w.war.war_contribution.iter().find(|r| r.actor == actor && r.enemy == victim).unwrap().score, 10.0 * cost as f64 / 100.0 * 0.08);
}
