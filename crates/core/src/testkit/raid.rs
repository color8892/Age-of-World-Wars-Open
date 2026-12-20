use crate::sim::raids::RaidUnit;
use crate::sim::{Arc, DivisionKind, WarMode, World};
pub const CATEGORY: &str = "test_category = { intel_source = army }";
pub const TYPE: &str = "test_raid = {
    category = test_category command_power = 10 days_to_prepare = 2 days_re_enable = 30
    target_type = { province = any } starting_point = { building_types = { air_base } }
    unit_requirements = { battalion_types = { infantry = { min = 1 } } }
    essential_equipment = { support_equipment = 10 }
    additional_equipment = { infantry_equipment = 20 }
    success_factors = { success = { base = 1 } critical = { base = 0 } disaster = { base = 0 } }
    success_levels = { success = {
        destroy_additional_equipment = 0.5
        actor_effects = { set_country_flag = raid_actor FROM = { set_country_flag = raid_victim }
            raid_damage_units = { damage = 0.25 ratio = yes } }
        victim_effects = { var:ROOT.victim_country = { add_political_power = 7 } }
    } }
}";
pub fn world() -> (World, RaidUnit, u32, u32) {
    let mut data = crate::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    data.raids = Arc::new(crate::raids::RaidData::from_texts(&[CATEGORY], &[TYPE]).unwrap());
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    let d = *w.divisions.iter().find(|d| d.owner == 0 && d.kind == DivisionKind::Infantry).unwrap();
    let base = crate::sim::raids::setup::air_base_location(&w, crate::sim::world_map_state::state_of_province(&w, d.loc).unwrap())
        .unwrap()
        .province;
    w.divisions.iter_mut().find(|x| x.id == d.id).unwrap().loc = base;
    w.equipment.stockpiles[0][0] = 100;
    w.equipment.stockpiles[0][1] = 100;
    w.experience.command_power[0] = crate::sim::world_country::command_power_cap(&w, 0);
    let target = w.capital[1];
    (w, RaidUnit { kind: RaidUnit::DIVISION, id: d.id }, base, target.raw())
}

/// Run the preparation phase without advancing the separate hourly travel clock.
pub fn prepare_raid(w: &mut World, id: u32) {
    let raid_type = w.war.conflicts.active_raids.iter().find(|r| r.id == id).unwrap().raid_type;
    for _ in 0..w.st.raids.types[raid_type as usize].days_to_prepare {
        crate::sim::raids::execution::tick_raids(w);
    }
}

/// Advance the actual frozen return path; do not teleport or disable reservations.
pub fn complete_return(w: &mut World, id: u32) {
    for _ in 0..1_000 {
        let Some(r) = w.war.conflicts.active_raids.iter().find(|r| r.id == id) else {
            return;
        };
        assert!(r.returning, "outbound arrival must settle before returning");
        assert!(!r.return_blocked, "fixture must provide a real return route/base");
        let hour = r.travel_hour.checked_add(r.remaining_hours.max(1) as u64).unwrap();
        w.day = hour.div_ceil(24) as u32;
        w.event_queue.script_military_hour = Some(hour);
        crate::sim::raids::execution::tick_raid_travel(w, hour);
    }
    panic!("return did not finish along its physical path");
}

pub fn coastal_raid() -> (World, RaidUnit, u32, u32) {
    let text = TYPE
        .replace("building_types = { air_base }", "building_types = { naval_base }")
        .replace("essential_equipment = { support_equipment = 10 }", "essential_equipment = { convoy = 40 support_equipment = 10 }")
        .replace("additional_equipment = { infantry_equipment = 20 }", "additional_equipment = { convoy = 60 infantry_equipment = 20 }");
    let mut data = crate::testkit::grid_data(12, 6, &["GER", "POL"], 1, 2);
    data.raids = Arc::new(crate::raids::RaidData::from_texts(&[CATEGORY], &[&text]).unwrap());
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 7, 1)), &data, WarMode::None, 1.0);
    let (source, target) = (61, 72);
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases[source as usize] = 1;
    Arc::make_mut(&mut st.defines).raid_unit_speed_multiplier = 1.0;
    Arc::make_mut(&mut st.raids).types[0].arrow = "naval".into();
    for p in 73..=84 {
        st.prov_sea_zone[p] = 0;
    }
    let d = w.divisions.iter_mut().find(|d| d.owner == 0 && d.kind == DivisionKind::Infantry).unwrap();
    d.loc = source;
    let unit = RaidUnit { kind: RaidUnit::DIVISION, id: d.id };
    w.pools.convoys[0] = 100;
    w.equipment.stockpiles[0][0] = 100;
    w.equipment.stockpiles[0][1] = 100;
    w.experience.command_power[0] = crate::sim::world_country::command_power_cap(&w, 0);
    (w, unit, source, target)
}
