//! Province demand and equipment-only attrition, including live hourly exposure.
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NONE;
use aoww_core::sim::Sailing;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::apply_province_attrition;
use aoww_core::testkit::scenarios::plan_province_attrition;
use aoww_core::testkit::scenarios::province_modifier_values;
use aoww_sim_land::combat;
use aoww_sim_land::support_companies::support_of;
use std::sync::Arc;

fn world() -> World {
    let tags = ["GER", "FRA", "ENG", "USA"];
    let data = aoww_core::testkit::grid_data(24, 6, &tags, 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let st = Arc::get_mut(&mut w.st).unwrap();
    let intel = Arc::make_mut(&mut st.intel_data);
    intel.static_modifiers.insert("test_province_demand".into(), vec![("supply_consumption_factor".into(), 0.5)]);
    intel.static_modifiers.insert("test_province_discount".into(), vec![("supply_consumption_factor".into(), -0.25)]);
    intel.static_modifiers.insert("test_province_free".into(), vec![("supply_consumption_factor".into(), -2.0)]);
    intel.static_modifiers.insert("test_province_attrition".into(), vec![("attrition".into(), 0.5)]);
    let mut div = w.divisions.iter().find(|d| d.owner == 0).copied().unwrap();
    div.loc = w.capital[0].raw();
    div.strength = FULL;
    div.org = FULL;
    div.next = NO_HOP;
    div.order = NO_HOP;
    div.front = aoww_types::CountryId(NONE);
    div.manual = true;
    w.divisions = vec![div];
    w.supply.fill(100_000);
    w.logistics.supply_ratio.fill(1000);
    w.combat.incoming.fill(0);
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w
}

#[test]
fn land_province_consumption_changes_live_demand_and_stacks() {
    let mut w = world();
    let d = w.divisions[0];
    let loc = d.loc as usize;
    aoww_core::testkit::scenarios::supply(&mut w);
    let plain = w.logistics.supply_demand[loc];
    assert!(plain > 0);
    aoww_core::testkit::scenarios::change_province_modifier(&mut w, d.loc, "test_province_demand", true);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.supply_demand[loc], (plain as f64 * 1.5).round() as i32);
    aoww_core::testkit::scenarios::change_province_modifier(&mut w, d.loc, "test_province_discount", true);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.supply_demand[loc], (plain as f64 * 1.25).round() as i32);
    aoww_core::testkit::scenarios::change_province_modifier(&mut w, d.loc, "test_province_free", true);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.supply_demand[loc], 0);
    assert_eq!(w.logistics.supply_ratio[loc], 1000);
    assert!(!aoww_core::testkit::scenarios::change_province_modifier(&mut w, u32::MAX, "test_province_demand", true));
    assert!(!aoww_core::testkit::scenarios::change_province_modifier(&mut w, d.loc, "unknown", true));
}

#[test]
fn land_province_consumption_is_local_and_applies_to_foreign_divisions() {
    let mut w = world();
    let own = w.divisions[0];
    let mut foreign = own;
    foreign.id += 1000;
    foreign.owner = aoww_types::CountryId(1);
    let plain = combat::supply_need(&w.countries.template_combat, &foreign);
    aoww_core::testkit::scenarios::change_province_modifier(&mut w, own.loc, "test_province_demand", true);
    let values = province_modifier_values(&w, "supply_consumption_factor");
    assert_eq!(
        combat::supply_need_with_province_modifier(&w.countries.template_combat, &foreign, &values),
        (plain as f64 * 1.5).round() as i32
    );
    foreign.loc = w.capital[1].raw();
    assert_eq!(combat::supply_need_with_province_modifier(&w.countries.template_combat, &foreign, &values), plain);
}

#[test]
fn land_province_attrition_ignores_invalid_exposure_and_sea_divisions() {
    let mut w = world();
    let d = w.divisions[0];
    let checksum = aoww_core::sim::world_day::checksum(&w);
    apply_province_attrition(&mut w, vec![(d.id, f64::NAN), (d.id, f64::INFINITY), (d.id, -1.0), (u32::MAX, 100.0)]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    w.logistics.transit.sailings.push(Sailing { division: d.id, owner: d.owner.raw(), target: d.loc, arrive_day: 10, convoys: 1 });
    apply_province_attrition(&mut w, vec![(d.id, 1000.0)]);
    assert!(w.equipment.equipment_deficits.is_empty(), "land attrition cannot charge equipment aboard transports");
}

#[test]
fn land_province_attrition_reaches_stationary_hourly_runtime_deterministically() {
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut w = world();
            let d = w.divisions[0];
            Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().defines).attrition_equipment_loss_chance = 0.1;
            aoww_core::testkit::scenarios::change_province_modifier(&mut w, d.loc, "test_province_attrition", true);
            aoww_core::testkit::steps::hours(&mut w);
            assert!(
                aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0]).iter().any(|&n| n > 0),
                "idle divisions still suffer province equipment attrition"
            );
            assert_eq!(w.divisions[0].strength, d.strength);
            (aoww_core::sim::world_day::checksum(&w), aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0]))
        })
    };
    assert_eq!(run(1), run(8));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn land_province_real_modifiers_and_named_reliability_destroy_actual_lots() {
    use aoww_logistics::lots::EquipmentLots;
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let owner = data.tag("GER").unwrap();
    assert_eq!(w.st.defines.attrition_equipment_loss_chance, 0.005);
    let get = |name: &str, key: &str| w.st.intel_data.static_modifiers[name].iter().find(|(k, _)| k == key).map(|(_, v)| *v);
    assert_eq!(get("weather_mud", "attrition"), Some(0.7));
    assert_eq!(get("weather_extreme_hot", "supply_consumption_factor"), Some(0.5));
    assert_eq!(get("flooded", "supply_consumption_factor"), None, "supply_factor is not a consumption modifier");
    let parsed = aoww_core::pdx::parse("create_equipment_variant = { name = \"Province attrition tank\" type = light_tank_chassis_1 allow_without_tech = yes modules = { main_armament_slot = tank_small_cannon } }").0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&parsed, &Default::default()), owner);
    let model = w.equipment.equipment_designs[owner as usize].last().unwrap().id;
    let __cap = w.capital[owner as usize].raw();
    let div = aoww_core::testkit::equipment::new_division(&mut w, CountryId(owner), __cap, DivisionKind::Armor, 2);
    let id = div.id;
    w.divisions = vec![div];
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    let count = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &div)[3];
    assert!(count > 0);
    let mut lots = EquipmentLots::default();
    lots.0.insert(model, count);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
    let reliability = aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().equipment_stat("reliability").unwrap()
        + support_of(&w, &div).reliability as f64;
    let expected = 24.0 * 0.005 * 0.7 * count as f64 * (1.0 - reliability.clamp(0.0, 1.0));
    let plan = plan_province_attrition(&w, &[(id, 24.0 * 0.7)]);
    let lost = plan.iter().filter(|l| l.2 == Some(model)).map(|l| l.3).sum::<i64>();
    assert!((lost as f64 - expected).abs() <= 1.0 && lost > 0, "{lost} vs {expected}");
    let before = w.divisions[0];
    let people = w.pools.manpower[owner as usize];
    apply_province_attrition(&mut w, vec![(id, 24.0 * 0.7)]);
    assert_eq!(w.equipment.named_inventory.divisions[&id].lots.count(model), count - lost);
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0])[3], lost);
    assert_eq!((w.divisions[0].strength, w.divisions[0].exp, w.pools.manpower[owner as usize]), (before.strength, before.exp, people));
    aoww_core::testkit::scenarios::change_province_modifier(&mut w, div.loc, "weather_extreme_hot", true);
    let plain = combat::supply_need(&w.countries.template_combat, &div);
    assert_eq!(
        combat::supply_need_with_province_modifier(
            &w.countries.template_combat,
            &div,
            &province_modifier_values(&w, "supply_consumption_factor")
        ),
        (plain as f64 * 1.5).round() as i32
    );
}
