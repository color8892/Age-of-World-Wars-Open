//! Shared combat fixtures for isolated integration targets.
use crate::sim::equipment_inventory::EquipmentLots;
use crate::sim::{CountryId, DivProfile, DivisionKind, DivisionTemplate, TemplateCombat, WarMode, World};

pub fn setup() -> Option<(World, u16, u32, u32)> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let owner = data.tag("GER").unwrap();
    let parsed = crate::pdx::parse(
        r#"create_equipment_variant = {
        name = "Combat test tank" type = light_tank_chassis_1 allow_without_tech = yes
        modules = { main_armament_slot = tank_close_support_gun special_type_slot_1 = armor_skirts }
    }"#,
    )
    .0;
    crate::script::effect_dispatch::run_effects(&mut w, &aoww_script::Script::from_block(&parsed, &Default::default()), owner);
    let design = w.equipment.equipment_designs[owner as usize].last().unwrap();
    assert!(design.plan.complete);
    let model = design.id;
    w.training_state.templates[owner as usize][2] =
        DivisionTemplate { id: 2, name: "Combat fixture".into(), kind: DivisionKind::Armor, tank_battalions: 4, ..Default::default() };
    crate::sim::test_runtime::refresh_template_combat_of(&mut w, owner);
    let __cap = w.capital[owner as usize].raw();
    let d = crate::testkit::equipment::new_division(&mut w, CountryId(owner), __cap, DivisionKind::Armor, 2);
    let id = d.id;
    w.divisions.push(d);
    Some((w, owner, model, id))
}
pub fn issue(w: &mut World, owner: CountryId, model: u32, id: u32, fraction: i64) {
    let need = w.training_state.templates[owner.index()][2].equipment_costs_from(&w.st.unit_data)[3];
    let strength = w.divisions.iter().find(|d| d.id == id).unwrap().strength;
    let mut lots = EquipmentLots::default();
    lots.0.insert(model, need * fraction / 4);
    w.equipment.named_inventory.divisions.remove(&id);
    crate::sim::equipment_inventory::assign_named_equipment(w, id, strength, lots);
}
pub fn seed_land_damage_template_combat(w: &mut World) {
    let profile = DivProfile::fallback(DivisionKind::Infantry);
    let combat = TemplateCombat {
        profile,
        attack: 100,
        defense: 100,
        armor: profile.armor as u8,
        piercing: profile.piercing as u8,
        anti_air_attack: 0.0,
        terrain_attack: [0; 8],
        terrain_defense: [0; 8],
        terrain_movement: [0.0; 8],
        amphibious_attack: 0.0,
        amphibious_defense: 0.0,
        special: Default::default(),
        support: crate::units_data::SupportStats::default(),
        morale: 1.0,
        entrenchment: 0.0,
        speed_factor: 1.0,
        initiative: 0.0,
        suppression: 0.0,
        reliability: 1.0,
        is_special_forces: false,
        is_marine: false,
    };
    for country in [0, 1] {
        w.countries.template_combat[country][0] = Some(combat);
    }
}
