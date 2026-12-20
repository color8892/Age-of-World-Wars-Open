use crate::query::economy_ui::{logistics_equipment, production_panel, production_selection_commands};
use crate::view::economy_ui::{Choice, ProductionCategory};
use aoww_commands::Command;
use aoww_core::sim::EquipmentType;
use aoww_types::CountryId;
use aoww_world::World;
fn effects(w: &mut World, owner: u16, text: &str) {
    let (block, warnings) = aoww_core::pdx::parse(text);
    assert!(warnings.is_empty());
    aoww_core::script::effect_dispatch::run_effects(w, &aoww_core::pdx::Script::from_block(&block, &Default::default()), owner);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_production_projection_rewards_weekly_output_and_atomic_default_retool() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else {
        return;
    };
    let owner = data.tag("GER").unwrap();
    let c = owner as usize;
    w.production.production_lines[c].clear();
    w.research.researched[c].fill(false);
    w.research.researched[c][w.st.tech.index("armored_car2").unwrap() as usize] = true;
    // This fixture explicitly removes historical technology; keep existing
    // designs' derived readiness consistent before byte-level assertions.
    let readiness: Vec<_> = w.equipment.equipment_designs[c]
        .iter()
        .map(|d| {
            d.allow_without_tech
                || aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(owner), &d.plan.equipment)
        })
        .collect();
    for (d, ready) in w.equipment.equipment_designs[c].iter_mut().zip(readiness) {
        if !d.retired {
            d.ready = ready;
        }
    }
    effects(
        &mut w,
        owner,
        "add_equipment_bonus = { bonus = { armored_car_equipment = { build_cost_ic = -0.2 } motorbike_equipment = { build_cost_ic = -0.1 } } }",
    );
    let before = aoww_core::testkit::world_bytes(&w);
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &w);
    let panel = production_panel(&aoww::query::RULES, &w, &snap, owner, Some(ProductionCategory::Armor), None);
    let shown = panel.picker.iter().find(|p| p.choice == Choice::Default(EquipmentType::ArmoredCar)).unwrap().cost;
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "projection cannot freeze or consume a design");
    let count = w.equipment.equipment_designs[c].len();
    let next = w.equipment.next_design_id;
    let add = production_selection_commands(
        &aoww::query::RULES,
        &w,
        owner,
        Some(ProductionCategory::Armor),
        None,
        Choice::Default(EquipmentType::ArmoredCar),
    )
    .unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &add);
    assert_eq!(w.equipment.equipment_designs[c].len(), count + 1);
    assert_eq!(w.equipment.next_design_id, next + 1);
    let line_id = w.production.production_lines[c][0].id;
    let first = w.production.production_lines[c][0].design_id;
    let d = aoww_sim_economy::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), first).unwrap();
    assert_eq!(shown, d.effective_ic_cost());
    assert!(shown < d.plan.ic_cost, "real script reward changes the displayed default cost");
    let raw = d.plan.ic_cost;
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &w);
    let panel = production_panel(&aoww::query::RULES, &w, &snap, owner, Some(ProductionCategory::Armor), Some(line_id));
    assert_eq!(panel.picker.iter().find(|p| p.choice == Choice::Model(first)).unwrap().cost, shown);
    assert_ne!(shown, raw);
    let invalid_before = aoww_core::testkit::world_bytes(&w);
    assert!(
        production_selection_commands(
            &aoww::query::RULES,
            &w,
            owner,
            Some(ProductionCategory::Infantry),
            Some(line_id),
            Choice::Default(EquipmentType::Motorbike)
        )
        .is_err()
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_commands::EconomyCommand::SetProductionLine {
            owner: CountryId(owner),
            line_id,
            equipment_type: EquipmentType::Motorbike,
            factories: 1,
        })],
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), invalid_before, "locked cross-kind retool cannot mutate line or IDs");
    let tech = w.st.tech.techs.iter().position(|t| t.enables.iter().any(|id| id == "motorbike_equipment_1")).unwrap();
    w.research.researched[c][tech] = true;
    let count = w.equipment.equipment_designs[c].len();
    let next = w.equipment.next_design_id;
    let commands = production_selection_commands(
        &aoww::query::RULES,
        &w,
        owner,
        Some(ProductionCategory::Infantry),
        Some(line_id),
        Choice::Default(EquipmentType::Motorbike),
    )
    .unwrap();
    assert!(matches!(
        commands.as_slice(),
        [Command::Economy(aoww_commands::EconomyCommand::SetProductionLine { equipment_type: EquipmentType::Motorbike, .. })]
    ));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &commands);
    assert_eq!(w.equipment.equipment_designs[c].len(), count + 1);
    assert_eq!(w.equipment.next_design_id, next + 1, "cross-kind default freezes only the chosen kind");
    assert_ne!(w.production.production_lines[c][0].design_id, first);
    let count = w.equipment.equipment_designs[c].len();
    let next = w.equipment.next_design_id;
    let commands = production_selection_commands(
        &aoww::query::RULES,
        &w,
        owner,
        Some(ProductionCategory::Infantry),
        Some(line_id),
        Choice::Default(EquipmentType::Motorbike),
    )
    .unwrap();
    assert!(matches!(commands.as_slice(), [Command::Economy(aoww_commands::EconomyCommand::SetProductionDesign { design_id: 0, .. })]));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &commands);
    assert_eq!(w.equipment.equipment_designs[c].len(), count + 1);
    assert_eq!(w.equipment.next_design_id, next + 1, "same-kind explicit default still freezes a fresh model");
    let actual = w.production.production_lines[c][0].design_id;
    w.production.production_lines[c][0].factories = 1;
    w.production.production_lines[c][0].efficiency = 800;
    let cost = aoww_sim_economy::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), actual).unwrap().effective_ic_cost();
    let before = aoww_core::testkit::world_bytes(&w);
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &w);
    let weekly = logistics_equipment(&snap, owner, 13, EquipmentType::Motorbike).produced_weekly;
    let expected = 7.0
        * aoww_core::sim::EQUIPMENT_PER_FACTORY_DAY as f64
        * (1.0
            + w.research.tech_factory_output[c]
            + w.countries.country_mods[c].factory_output
            + w.countries.country_mods[c].factory_powered_output) as f64
        * 0.8
        / cost as f64;
    assert!((weekly - expected).abs() < 1e-4);
    assert!(weekly > 0.0);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "snapshot and logistics output are read-only");
    // A fully funded unfinished piece verifies named output without changing
    // private state efficiency or widening the production API for this test.
    w.commerce.trade.res_shortage[c] = [0.0; aoww_core::sim::res::N];
    w.production.production_lines[c][0].progress = cost;
    w.production.production_lines[c][0].remaining = Some(1);
    let held = w.equipment.named_inventory.stock[c].count(actual);
    aoww_core::sim::world_day::step_day(&mut w);
    assert_eq!(
        w.equipment.named_inventory.stock[c].count(actual),
        held + 1,
        "the projected discounted model is physically produced into its own named ledger"
    );
    w.production.production_lines[c][0].design_id = 0;
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &w);
    assert_eq!(
        logistics_equipment(&snap, owner, 13, EquipmentType::Motorbike).produced_weekly,
        0.0,
        "anonymous native stock is never assigned a guessed model cost"
    );
}
