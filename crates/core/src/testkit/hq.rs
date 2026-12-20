use crate::sim::{ArmyAbilityScope, DivisionTemplate, World};
use std::sync::Arc;
fn equipment_fixture() -> crate::equipment::EquipmentData {
    static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let root = std::env::temp_dir().join(format!(
        "aoww-hq-equipment-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("equipment.txt"),"equipments = { infantry_equipment = { is_archetype = yes soft_attack = 6 defense = 8 breakthrough = 2 reliability = 0.9 build_cost_ic = 0.5 } support_equipment = { is_archetype = yes build_cost_ic = 4 } motorized_equipment = { is_archetype = yes build_cost_ic = 2.5 } light_tank_equipment = { is_archetype = yes build_cost_ic = 5 } artillery_equipment = { is_archetype = yes soft_attack = 20 build_cost_ic = 3 } }").unwrap();
    let equipment = crate::equipment::load(&root).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    equipment
}
pub fn fixture() -> (World, ArmyAbilityScope, u8, u32) {
    let (mut w, scope, _, id) = crate::testkit::army_ability_world();
    let st = Arc::make_mut(&mut w.st);
    st.installed_dlcs.insert("Thunder at Our Gates".into());
    st.equipment = Arc::new(equipment_fixture());
    Arc::make_mut(&mut st.unit_data).sub_units.insert(
        "hq_infantry".into(),
        crate::units_data::SubUnit {
            name: "hq_infantry".into(),
            group: "infantry".into(),
            active: Some(false),
            manpower: 1000,
            allow_in_army_hq: Some(true),
            allow_in_non_army_hq: Some(false),
            need: [("infantry_equipment".into(), 100)].into(),
            ..Default::default()
        },
    );
    let mut t = DivisionTemplate { is_army_hq: true, name: "Real HQ".into(), ..Default::default() };
    t.set_layout_cells(&[(0, 0, "hq_infantry"), (0, 1, "hq_infantry")], &w.st.unit_data).unwrap();
    let tid = w.training_state.templates[0].len() as u8;
    w.training_state.templates[0].push(t);
    w.pools.manpower[0] = 10000;
    w.equipment.stockpiles[0][0] = 10000;
    (w, scope, tid, id)
}
