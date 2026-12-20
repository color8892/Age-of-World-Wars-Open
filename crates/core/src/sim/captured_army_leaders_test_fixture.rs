//! Real recruited identities and explicit rescue targets shared by test-support.
use crate::sim::captured_army_leaders::capture_army_leader;
use crate::sim::raids::RaidUnit;
use crate::sim::{DivisionKind, WarMode, World};
use std::sync::Arc;

pub fn leaders_world() -> World {
    use crate::characters::{Character, Leader};
    let mut data = crate::testkit::grid_data(24, 6, &["GER", "FRA", "ENG", "USA"], 2, 2);
    for (index, (owner, skill, attack, defense, rank)) in
        [(0, 2, 1, 1, "corps_commander"), (0, 5, 5, 3, "corps_commander"), (0, 8, 8, 8, "field_marshal"), (1, 3, 1, 2, "corps_commander")]
            .into_iter()
            .enumerate()
    {
        let id = format!("test_border_general_{index}");
        data.characters.by_id.insert(id.clone(), index as u32);
        data.characters.characters.push(Character {
            id: id.clone(),
            leader: Some(Leader { rank: rank.into(), skill, attack_skill: attack, defense_skill: defense, ..Default::default() }),
            ..Default::default()
        });
        data.history[owner].recruited_characters.push(id);
    }
    crate::sim::new_world(Arc::new(crate::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0)
}

pub fn captured_army_leader_test_world() -> (World, RaidUnit, u32, u32, u64, u64) {
    let mut w = leaders_world();
    let province = w.capital[1];
    let a = capture_army_leader(&mut w, 0, 1, Some(province.raw())).unwrap();
    let b = capture_army_leader(&mut w, 1, 1, Some(province.raw())).unwrap();
    let category = "land_rescue = { intel_source = army }";
    let raid = "rescue = { category = land_rescue command_power = 10 days_to_prepare = 2 target_type = { captured_army_leader = yes }
        visible = { has_any_captured_general = yes } show_target = { is_leader_visible = var:target_leader var:target_leader = { tag = ROOT } }
        starting_point = { building_types = { air_base } } unit_requirements = { battalion_types = { infantry = { min = 1 } } } arrow = { type = land }
        success_factors = { success = { base = 1 } critical = { base = 0 } disaster = { base = 0 } }
        success_levels = { success = { victim_effects = { var:target_leader = { release_from_captivity = yes } } } } }";
    Arc::make_mut(&mut w.st).raids = Arc::new(crate::raids::RaidData::from_texts(&[category], &[raid]).unwrap());
    let source =
        crate::sim::raids::setup::air_base_location(&w, crate::sim::world_map_state::state_of_province(&w, w.capital[0].raw()).unwrap())
            .unwrap()
            .province;
    let division = w.divisions.iter_mut().find(|d| d.owner == 0 && d.kind == DivisionKind::Infantry).unwrap();
    division.loc = source;
    let unit = RaidUnit { kind: RaidUnit::DIVISION, id: division.id };
    w.experience.command_power[0] = crate::sim::world_country::command_power_cap(&w, 0);
    (w, unit, source, province.raw(), a, b)
}
