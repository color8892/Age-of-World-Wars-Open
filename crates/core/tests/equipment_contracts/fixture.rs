//! Data-free land-equipment fixture shared by the equipment rule tests.
//!
//! The generic synthetic world has no equipment catalog and no unit definitions, so the
//! rules in `equipment_*.rs` are otherwise only reachable with installed game data. This
//! fixture loads a tiny catalog (rifles and a light tank chassis), gives the sub-units
//! `infantry` and `light_armor` explicit equipment needs, and grants named models.
use aoww_core::sim::CountryId;
use aoww_core::sim::equipment_designs::EquipmentDesign;
use aoww_core::sim::equipment_designs::grant_equipment_design;
use aoww_core::sim::{DivisionKind, DivisionTemplate, KINDS, WarMode, World};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Rifles needed by one `infantry` battalion.
pub(crate) const INF_NEED: i64 = 100;
/// Tanks needed by one `light_armor` battalion.
pub(crate) const TANK_NEED: i64 = 50;

pub(crate) struct Fixture {
    pub w: World,
    /// Country that owns every granted model and template (GER).
    pub c: u16,
    /// Three rifle models, `Rifle A`..`Rifle C`.
    pub rifles: [u32; 3],
    /// Two light tank models.
    pub tanks: [u32; 2],
    /// Index of a template of two infantry battalions (200 rifles).
    pub inf: u8,
    /// Index of a template of one light armour battalion (50 tanks).
    pub armor: u8,
}

pub(crate) fn fixture() -> Fixture {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let root = temp.join(format!("aoww-equipment-fixture-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(
        root.join("models.txt"),
        r#"equipments = {
            infantry_equipment = { is_archetype = yes build_cost_ic = 0.5 resources = { steel = 1 } }
            infantry_equipment_1 = { archetype = infantry_equipment year = 1936 soft_attack = 4 defense = 10 }
            infantry_equipment_2 = { archetype = infantry_equipment year = 1939 soft_attack = 10 defense = 20 }
            light_tank_chassis = { is_archetype = yes type = armor build_cost_ic = 1.0 reliability = 0.5 resources = { steel = 2 } }
            light_tank_chassis_1 = { archetype = light_tank_chassis year = 1936 armor_value = 10 ap_attack = 20 maximum_speed = 5 }
            light_tank_chassis_2 = { archetype = light_tank_chassis year = 1939 armor_value = 30 ap_attack = 40 maximum_speed = 20 hard_attack = 4 soft_attack = 7 }
        }"#,
    )
    .unwrap();
    data.equipment = aoww_core::equipment::load(&root).unwrap();
    assert!(!data.equipment.is_empty());
    assert_eq!(root.canonicalize().unwrap().parent(), Some(temp.as_path()));
    let _ = std::fs::remove_dir_all(&root);
    let unit = |name: &str, family: &str, need: i64, manpower: i32| aoww_core::units_data::SubUnit {
        name: name.into(),
        manpower,
        need: [(family.to_owned(), need as i32)].into(),
        ..Default::default()
    };
    for (name, family, need, manpower) in
        [("infantry", "infantry_equipment", INF_NEED, 1000), ("light_armor", "light_tank_chassis", TANK_NEED, 500)]
    {
        data.unit_data.sub_units.insert(name.into(), unit(name, family, need, manpower));
    }
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    let c = 0u16;
    let grant = |w: &mut World, equipment: &str, name: &str| {
        let plan = w.st.equipment.resolve_design(equipment, None, &BTreeMap::new(), &BTreeMap::new()).unwrap();
        let id = grant_equipment_design(
            w,
            CountryId(c),
            EquipmentDesign { name: name.into(), plan, allow_without_tech: true, ..Default::default() },
            &BTreeMap::new(),
            &BTreeMap::new(),
            0,
        )
        .unwrap();
        assert!(
            aoww_core::sim::equipment_designs::equipment_design(w, aoww_types::CountryId(c), id).unwrap().plan.complete,
            "{name} must be a complete design"
        );
        id
    };
    let rifles = ["Rifle A", "Rifle B", "Rifle C"].map(|n| grant(&mut w, "infantry_equipment_1", n));
    let tanks = ["Tank A", "Tank B"].map(|n| grant(&mut w, "light_tank_chassis_1", n));
    let templates = &mut w.training_state.templates[c as usize];
    let mut next_id = templates.iter().map(|t| t.id).max().map_or(1, |m| m + 1);
    let mut add = |name: &str, infantry: u8, tanks: u8| {
        templates.push(DivisionTemplate {
            id: next_id,
            name: name.into(),
            kind: if tanks > 0 { DivisionKind::Armor } else { DivisionKind::Infantry },
            infantry_battalions: infantry,
            tank_battalions: tanks,
            ..Default::default()
        });
        next_id += 1;
        aoww_types::cast::to_u8(templates.len() - 1)
    };
    let inf = add("Fixture infantry", 2, 0);
    let armor = add("Fixture armor", 0, 1);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, CountryId(c));
    // Start from empty national stocks so every count in a test is its own.
    w.equipment.stockpiles[c as usize] = [0; KINDS];
    w.equipment.captured[c as usize] = [0; KINDS];
    w.equipment.named_inventory.stock[c as usize].0.clear();
    w.equipment.named_inventory.captured[c as usize].0.clear();
    Fixture { w, c, rifles, tanks, inf, armor }
}

impl Fixture {
    /// Add `n` named pieces of `model` to the national stock.
    pub fn stock(&mut self, model: u32, n: i64) {
        let d = aoww_core::sim::equipment_designs::equipment_design(&self.w, aoww_types::CountryId(self.c), model).unwrap().clone();
        aoww_core::sim::equipment_inventory::change_named_stock(
            &mut self.w,
            CountryId(self.c),
            CountryId(self.c),
            &d.plan.equipment,
            &d.name,
            n,
        )
        .unwrap();
    }
    /// A full-strength division of template `index` with no equipment issued.
    pub fn division(&mut self, index: u8) -> u32 {
        let kind = self.w.training_state.templates[self.c as usize][index as usize].kind;
        let loc = self.w.capital[self.c as usize].raw();
        let d = aoww_core::testkit::equipment::new_division(&mut self.w, CountryId(self.c), loc, kind, index);
        let id = d.id;
        self.w.divisions.push(d);
        id
    }
    /// A rifle model owned by POL (a foreign model for GER's templates).
    pub fn foreign_rifle(&mut self) -> u32 {
        let plan = self.w.st.equipment.resolve_design("infantry_equipment_1", None, &BTreeMap::new(), &BTreeMap::new()).unwrap();
        grant_equipment_design(
            &mut self.w,
            CountryId(1),
            EquipmentDesign { name: "Foreign rifle".into(), plan, allow_without_tech: true, ..Default::default() },
            &BTreeMap::new(),
            &BTreeMap::new(),
            0,
        )
        .unwrap()
    }
    /// A third template: one infantry battalion (100 rifles, 1000 men).
    pub fn small_inf(&mut self) -> u8 {
        let templates = &mut self.w.training_state.templates[self.c as usize];
        let id = templates.iter().map(|t| t.id).max().unwrap() + 1;
        templates.push(DivisionTemplate { id, name: "Small infantry".into(), infantry_battalions: 1, ..Default::default() });
        aoww_types::cast::to_u8(templates.len() - 1)
    }
    pub fn held(&self, id: u32) -> [i64; KINDS] {
        let d = self.w.divisions.iter().find(|d| d.id == id).unwrap();
        aoww_core::sim::equipment_readiness::division_equipment_held(&self.w, d)
    }
}

#[test]
fn the_fixture_is_consistent() {
    let f = fixture();
    let units = &f.w.st.unit_data;
    let t = &f.w.training_state.templates[f.c as usize];
    assert_eq!(t[f.inf as usize].equipment_costs_from(units)[0], 2 * INF_NEED);
    assert_eq!(t[f.armor as usize].equipment_costs_from(units)[3], TANK_NEED);
    assert!(aoww_core::sim::equipment_refit::model_fits(&f.w, &t[f.inf as usize], f.rifles[0], 0));
    assert!(!aoww_core::sim::equipment_refit::model_fits(&f.w, &t[f.inf as usize], f.tanks[0], 3));
    assert!(aoww_core::sim::equipment_refit::model_fits(&f.w, &t[f.armor as usize], f.tanks[0], 3));
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}
