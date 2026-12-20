//! Native literal binary technology lifecycles on bounded synthetic geography.
//! These witnesses cover specific installed-source branches, not arbitrary levels.
use super::CountryId;
use super::Division;
use super::DivisionKind;
use super::DivisionTemplate;
use super::EquipmentType;
use super::FULL;
use super::Landing;
use super::NO_HOP;
use super::TemplateCombat;
use super::WarMode;
use super::WeatherCondition;
use super::World;
use crate::game_data::GameData;
use crate::pdx::Block;
use crate::pdx::Script;
use aoww_core::sim::test_runtime::division_combat;
use aoww_core::testkit::scenarios::tick_ideas;
use aoww_core::testkit::steps::set_sub_doctrine;
use aoww_sim_land::combat;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use crate::testkit::strict_script as script;
use aoww_core::testkit::scenarios::set_grand_doctrine;

fn fixture() -> (World, GameData) {
    let (_, native) = crate::testkit::real_world(WarMode::None).expect("native catalogs REQUIRED");
    let mut data = crate::testkit::grid_data(12, 2, &["GER", "AST", "ITA", "NOR"], 0, 0);
    data.tech = native.tech.clone();
    data.doctrine_data = native.doctrine_data.clone();
    data.equipment = native.equipment.clone();
    data.unit_data = native.unit_data.clone();
    data.idea_data = native.idea_data.clone();
    data.decision_data = native.decision_data.clone();
    data.defines = native.defines.clone();
    data.installed_dlcs = native.installed_dlcs.clone();
    data.installed_dlcs.insert("No Step Back".into());
    for h in &mut data.history {
        h.technologies = vec!["infantry_weapons".into()];
    }
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 3, 1)), &data, WarMode::None, 1.0);
    w.research.tech_manual.fill(true);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    // Isolate the infantry recipient of the native +.03 attack/+.05 movement;
    // mixed artillery/support weights would dilute the terrain-source oracle.
    w.training_state.templates[1][0] = DivisionTemplate { infantry_battalions: 9, ..Default::default() };
    aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, 1);
    (w, data)
}

fn find_block<'a, 'b>(tree: &'b Block<'a>, key: &str) -> Option<&'b Block<'a>> {
    for item in &tree.items {
        if item.key == Some(key) {
            return item.value.as_block();
        }
        if let Some(found) = item.value.as_block().and_then(|b| find_block(b, key)) {
            return Some(found);
        }
    }
    None
}

fn native_block(path: &str, key: &str, child: Option<&str>) -> Script {
    let root = crate::testkit::game_dir().expect("native directory REQUIRED");
    let text = crate::pdx::read_text(&root.join(path)).unwrap();
    let (tree, warnings) = crate::pdx::parse(&text);
    assert!(warnings.is_empty(), "{path}: {warnings:?}");
    let block = find_block(&tree, key).unwrap_or_else(|| panic!("native {key} REQUIRED"));
    let block = child.map_or(block, |child| block.get_block(child).expect("native effect child REQUIRED"));
    Script::from_block(block, &Default::default())
}

fn has(w: &World, owner: u16, tech: &str) -> bool {
    crate::script::conditions::trigger(w, &script(&format!("has_tech = {tech}")), owner).expect("native technology identity must be known")
}

fn roundtrip(w: &World, data: &GameData) -> World {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path =
        std::env::temp_dir().join(format!("aoww-native-tech-levels-{}-{}.aoww", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let bytes = crate::testkit::world_bytes(w);
    let saved = w.clone();
    crate::sim::save_state::save_to(&saved, &path).unwrap();
    // Restore into a fresh world rather than inheriting any unsaved runtime
    // state from the source, with identical native catalogs and fixture map.
    let mut loaded = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 3, 1)), data, WarMode::None, 1.0);
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(w));
    assert_eq!(crate::testkit::world_bytes(&loaded), bytes);
    loaded
}

fn issue_native_infantry(w: &mut World, owner: u16) -> u32 {
    use super::equipment_inventory::EquipmentLots;
    crate::script::effect_dispatch::run_effects(
        w,
        &script("create_equipment_variant = { name = NativeTerrainInfantry type = infantry_equipment_0 }"),
        owner,
    );
    let model = w.equipment.equipment_designs[owner as usize].iter().find(|d| d.name == "NativeTerrainInfantry").unwrap().id;
    let need = w.training_state.templates[owner as usize][0].equipment_costs_from(&w.st.unit_data)[0];
    assert!(need > 0);
    // Controlled deployment fixture transfers the same native stock into a
    // live division; it does not fabricate a second physical equipment pool.
    crate::sim::equipment_inventory::change_named_stock(
        w,
        CountryId(owner),
        CountryId(owner),
        "infantry_equipment_0",
        "NativeTerrainInfantry",
        need,
    )
    .unwrap();
    crate::sim::equipment_inventory::change_named_stock(
        w,
        CountryId(owner),
        CountryId(owner),
        "infantry_equipment_0",
        "NativeTerrainInfantry",
        -need,
    )
    .unwrap();
    let d = aoww_core::testkit::equipment::new_division(w, CountryId(owner), w.capital[owner as usize].raw(), DivisionKind::Infantry, 0);
    let id = d.id;
    let strength = d.strength;
    w.divisions.push(d);
    let mut lots = EquipmentLots::default();
    lots.0.insert(model, need);
    crate::sim::equipment_inventory::assign_named_equipment(w, id, strength, lots);
    id
}

fn issued_combat(w: &World, owner: u16, division: u32) -> TemplateCombat {
    let mut probe = w.clone();
    probe.countries.template_combat[owner as usize][0] = None;
    // Clearing the fallback forces the actual issued-model recomputation path.
    division_combat(&probe, probe.divisions.iter().find(|d| d.id == division).unwrap())
        .expect("issued native model must recompute combat without the cached fallback")
}

fn march_progress(w: &World, division: u32, combat: TemplateCombat, target_terrain: u8) -> i32 {
    let mut st = (*w.st).clone();
    st.prov_terrain[1] = 0;
    st.prov_terrain[2] = target_terrain;
    st.terrain_speed[2] = 50;
    Arc::make_mut(&mut st.map).adj_len_m.fill(200_000);
    let mut d = *w.divisions.iter().find(|d| d.id == division).unwrap();
    d.loc = 1;
    d.next = 2;
    d.manual = true;
    d.progress_m = 0;
    let n = w.controller.len();
    aoww_core::sim::test_runtime::move_one_with_combat(
        &st,
        &vec![4; n],
        &vec![d.owner; n],
        &vec![1000; n],
        &vec![0; n],
        &vec![1000; n],
        &vec![0; n],
        &[],
        &vec![0; n],
        &w.wars,
        &[],
        &vec![1_000_000; w.st.n_countries],
        &vec![WeatherCondition::Clear; n],
        &w.training_state.templates,
        &[],
        (0, 0),
        false,
        &mut d,
        Some(combat),
    );
    assert_eq!(d.loc, 1, "one actual movement window remains en route");
    d.progress_m
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native debug technology effects")]
fn native_debug_binary_clear_and_add_change_actual_unit_bonus_and_external_save() {
    let (mut w, data) = fixture();
    let tech = "improved_infantry_weapons";
    let add = native_block("common/scripted_effects/zz_debug_effects.txt", "d_add_tech", None);
    let clear = native_block("common/scripted_effects/zz_debug_effects.txt", "d_clear_tech", None);
    let base = w.countries.template_combat[0][0].unwrap();
    assert!(!has(&w, 0, tech));
    crate::script::effect_dispatch::run_effects(&mut w, &add, 0);
    assert!(has(&w, 0, tech));
    let boosted = w.countries.template_combat[0][0].unwrap();
    assert!(
        boosted.profile.soft_attack > base.profile.soft_attack,
        "native enabled infantry model must reach the existing template consumer"
    );
    crate::testkit::assert_world_unchanged!(w, crate::script::effect_dispatch::run_effects(&mut w, &add, 0));
    let mut loaded = roundtrip(&w, &data);
    for state in [&mut w, &mut loaded] {
        crate::script::effect_dispatch::run_effects(state, &clear, 0);
    }
    assert!(!has(&w, 0, tech));
    assert_eq!(w.countries.template_combat[0][0], Some(base));
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    roundtrip(&w, &data);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native Australian training decision")]
fn native_australian_specialization_true_triggers_swap_both_directions_and_unit_terrain_consumers() {
    let (mut w, data) = fixture();
    let owner = 1;
    let division = issue_native_infantry(&mut w, owner);
    let equipment_before = w.equipment.named_inventory.divisions[&division].lots.clone();
    let effect = native_block("common/decisions/AST.txt", "AST_switch_combat_specialization", Some("complete_effect"));
    let base = w.countries.template_combat[owner as usize][0].unwrap();
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { jungle_training_tech = 1 }"), owner);
    assert!(has(&w, owner, "jungle_training_tech"));
    assert!(!has(&w, owner, "desert_training_tech"));
    let jungle = w.countries.template_combat[owner as usize][0].unwrap();
    assert!((jungle.terrain_movement[5] - base.terrain_movement[5] - 0.05).abs() < 0.00001);
    assert!(jungle.terrain_attack[5] > base.terrain_attack[5]);
    assert_eq!(issued_combat(&w, owner, division).terrain_movement, jungle.terrain_movement);
    assert!(march_progress(&w, division, jungle, 5) > march_progress(&w, division, base, 5));
    assert_eq!(march_progress(&w, division, jungle, 6), march_progress(&w, division, base, 6));
    crate::script::effect_dispatch::run_effects(&mut w, &effect, owner); // Native has_tech branch selects jungle -> desert.
    assert!(!has(&w, owner, "jungle_training_tech"));
    assert!(has(&w, owner, "desert_training_tech"));
    let desert = w.countries.template_combat[owner as usize][0].unwrap();
    assert_eq!(desert.terrain_movement[5], base.terrain_movement[5]);
    assert!((desert.terrain_movement[6] - base.terrain_movement[6] - 0.05).abs() < 0.00001);
    assert!(desert.terrain_attack[6] > base.terrain_attack[6]);
    assert_eq!(issued_combat(&w, owner, division).terrain_attack, desert.terrain_attack);
    assert_eq!(issued_combat(&w, owner, division).terrain_movement, desert.terrain_movement);
    assert_eq!(march_progress(&w, division, desert, 5), march_progress(&w, division, base, 5));
    assert!(march_progress(&w, division, desert, 6) > march_progress(&w, division, base, 6));
    let mut loaded = roundtrip(&w, &data);
    for state in [&mut w, &mut loaded] {
        crate::script::effect_dispatch::run_effects(state, &effect, owner);
    }
    assert!(has(&w, owner, "jungle_training_tech"));
    assert!(!has(&w, owner, "desert_training_tech"));
    assert_eq!(w.countries.template_combat[owner as usize][0], Some(jungle));
    assert_eq!(w.equipment.named_inventory.divisions[&division].lots, equipment_before);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    roundtrip(&w, &data);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native Italian idea on_remove")]
fn native_italian_idea_removal_executes_hidden_binary_technology_clear_once() {
    let (mut w, data) = fixture();
    let owner = 2;
    let mut militia = DivisionTemplate::default();
    militia.set_layout_cells(&[(0, 0, "militia")], &w.st.unit_data).unwrap();
    w.training_state.templates[2][0] = militia;
    aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, owner);
    let baseline = w.countries.template_combat[2][0].unwrap();
    assert!(w.st.idea_data.ideas.get("ITA_grande_rivolta_rurale_ns").unwrap().on_remove.is_some());
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_technology = { mountain_warfare_militias_tech = 1 } add_ideas = ITA_grande_rivolta_rurale_ns"),
        owner,
    );
    assert!(has(&w, owner, "mountain_warfare_militias_tech"));
    assert!(w.politics.ideas[2].iter().any(|i| i == "ITA_grande_rivolta_rurale_ns"));
    let boosted = w.countries.template_combat[2][0].unwrap();
    for terrain in [2, 3] {
        assert!((boosted.terrain_movement[terrain] - baseline.terrain_movement[terrain] - 0.1).abs() < 0.00001);
        assert!(boosted.terrain_attack[terrain] > baseline.terrain_attack[terrain]);
    }
    let mut loaded = roundtrip(&w, &data);
    let remove = script("remove_ideas = ITA_grande_rivolta_rurale_ns");
    for state in [&mut w, &mut loaded] {
        crate::script::effect_dispatch::run_effects(state, &remove, owner);
    }
    assert!(!has(&w, owner, "mountain_warfare_militias_tech"));
    assert!(!w.politics.ideas[2].iter().any(|i| i == "ITA_grande_rivolta_rurale_ns"));
    assert_eq!(w.countries.template_combat[2][0].unwrap().terrain_movement, baseline.terrain_movement);
    assert_eq!(w.countries.template_combat[2][0].unwrap().terrain_attack, baseline.terrain_attack);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    crate::testkit::assert_world_unchanged!(w, crate::script::effect_dispatch::run_effects(&mut w, &remove, owner));
    roundtrip(&w, &data);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native NSB Rikstanken effect and modules")]
fn native_norwegian_rikstanken_temporary_technology_revokes_but_native_exception_and_physical_stock_survive() {
    let (mut w, data) = fixture();
    let owner = 3;
    let effect = native_block("common/scripted_effects/NOR_scripted_effects.txt", "NOR_rikstanken_creation_effect", None);
    assert!(!has(&w, owner, "basic_light_tank_chassis"));
    // Observe the native first hidden block's temporary grant separately,
    // then compare its exact remaining AST with the ordinary whole-body call.
    let mut staged = w.clone();
    assert_eq!(effect.items[0].key.as_deref(), Some("hidden_effect"));
    crate::script::effect_dispatch::run_effects(&mut staged, &Script { items: vec![effect.items[0].clone()] }, owner);
    assert!(has(&staged, owner, "basic_light_tank_chassis"));
    assert!(staged.script_vars.flags[3].contains("NOR_added_basic_tank_tech"));
    crate::script::effect_dispatch::run_effects(&mut staged, &Script { items: effect.items[1..].to_vec() }, owner);
    let stock = w.equipment.stockpiles[3][EquipmentType::Tanks.stock_slot().unwrap()];
    crate::script::effect_dispatch::run_effects(&mut w, &effect, owner);
    assert_eq!(crate::testkit::world_bytes(&staged), crate::testkit::world_bytes(&w));
    assert!(!has(&w, owner, "basic_light_tank_chassis"), "native temporary chassis grant is removed at the tail");
    assert!(has(&w, owner, "gwtank_chassis"));
    assert!(has(&w, owner, "NOR_rikstanken_tech"));
    assert!(!w.script_vars.flags[3].contains("NOR_added_basic_tank_tech"));
    let designs: Vec<_> = w.equipment.equipment_designs[3].iter().filter(|d| d.name == "Landsverk 'Rikstanken' L-120").collect();
    assert_eq!(designs.len(), 1);
    let design = designs[0];
    let id = design.id;
    assert_eq!(design.plan.equipment, "light_tank_chassis_1");
    assert!(design.allow_without_tech && design.ready);
    for (slot, module) in [
        ("main_armament_slot", "tank_heavy_machine_gun"),
        ("turret_type_slot", "NOR_rikstanken_turret"),
        ("suspension_type_slot", "tank_bogie_suspension"),
        ("armor_type_slot", "NOR_tank_rikstanken_armor"),
        ("engine_type_slot", "tank_gasoline_engine"),
    ] {
        assert_eq!(design.plan.modules.get(slot).map(String::as_str), Some(module));
    }
    assert_eq!(w.equipment.named_inventory.stock[3].count(id), 1);
    assert_eq!(w.equipment.stockpiles[3][EquipmentType::Tanks.stock_slot().unwrap()], stock + 1);
    assert_eq!(crate::sim::equipment_designs::design_production_kind(&w, aoww_types::CountryId(owner), id).unwrap(), EquipmentType::Tanks);
    assert!(crate::sim::equipment_inventory::named_inventory_valid(&w));
    let loaded = roundtrip(&w, &data);
    assert!(!has(&loaded, owner, "basic_light_tank_chassis"));
    assert_eq!(loaded.equipment.named_inventory.stock[3].count(id), 1);
    assert!(crate::sim::equipment_designs::equipment_design(&loaded, aoww_types::CountryId(owner), id).unwrap().allow_without_tech);
    assert_eq!(
        crate::sim::equipment_designs::design_production_kind(&loaded, aoww_types::CountryId(owner), id).unwrap(),
        EquipmentType::Tanks
    );
    // Only this native NSB branch is witnessed. The effect is an intentional
    // reward and may add another tank when invoked twice; it is not idempotent.
}

// Damage from the real hourly battle path. Unit inputs here are the issued
// division's recomputed stats, rather than a manually populated query result.
fn special_battle_damage(w: &World, owner: u16, issued: u32, tc: TemplateCombat, fort: u8) -> (i32, i32) {
    let source = *w.divisions.iter().find(|d| d.id == issued).unwrap();
    let enemy = if owner == 0 { 1 } else { 0 };
    let mut divs = Vec::new();
    for i in 0..6 {
        divs.push(Division {
            id: 100 + i,
            owner: aoww_types::CountryId(owner),
            loc: 1,
            next: 2,
            manual: true,
            strength: FULL,
            org: FULL,
            template_id: 0,
            ..source
        });
    }
    divs.push(Division {
        id: 200,
        owner: aoww_types::CountryId(enemy),
        loc: 2,
        next: NO_HOP,
        strength: FULL,
        org: FULL,
        template_id: 0,
        ..source
    });
    let n = w.controller.len();
    let mut controller = vec![aoww_types::CountryId(owner); n];
    controller[2] = aoww_types::CountryId(enemy);
    let (mut start, mut list, mut fill) = (vec![0; n + 1], vec![0; divs.len()], vec![0; n + 1]);
    combat::index_divisions(&divs, &mut start, &mut list, &mut fill);
    let mut forts = vec![0; n];
    forts[2] = fort;
    let zeros = vec![0u8; n];
    let weather = vec![WeatherCondition::Clear; n];
    let prov_def = vec![0; n];
    let cas = vec![0; w.st.n_countries];
    let mut wars = w.wars.clone();
    wars.declare(owner, enemy);
    let view = combat::View {
        st: &w.st,
        wars: &wars,
        controller: &controller,
        prov_def: &prov_def,
        soft_attack: &[],
        defense: &[],
        cas: &cas,
        weather: &weather,
        land_forts: &forts,
        coastal_forts: &zeros,
        prov_entrench: &zeros,
        zone_air_superiority: &[],
        air_wings: &[],
    };
    let mut cache = w.countries.template_combat.clone();
    cache[owner as usize][0] = Some(tc);
    let (mut org, mut strength) = (vec![0; divs.len()], vec![0; divs.len()]);
    let named = HashMap::new();
    let bt = combat::BattleView {
        targeted_combat: &[],
        extras: Default::default(),
        peace_credit: None,
        intel_credit: None,
        active_ciphers: &[],
        paradrops: &[],
        day: 1,
        landings: &[],
        hour: 24,
        divisions: &divs,
        div_start: &start,
        div_list: &list,
        tc: &cache,
        named_combat: &named,
        orders: &[],
        dmg_org: aoww_core::testkit::atomic_slices::atomic_i32(&mut org),
        dmg_str: aoww_core::testkit::atomic_slices::atomic_i32(&mut strength),
        reserve: None,
    };
    let _ = aoww_core::sim::test_runtime::battle_one(&view, &bt, 2, 0);
    (org[6].abs(), strength[6].abs())
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native river boat and engineer technologies")]
fn native_special_terrain_technologies_reach_issued_stats_march_and_hourly_damage_then_revoke() {
    let (mut w, data) = fixture();
    let owner = 1;
    w.training_state.templates[1][0].engineer = true;
    aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, owner);
    let division = issue_native_infantry(&mut w, owner);
    let base = issued_combat(&w, owner, division);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_technology = { ToA_river_boats_tech = 1 tech_engineers2 = 1 }"),
        owner,
    );
    let boosted = issued_combat(&w, owner, division);
    assert!((boosted.special.river_attack - base.special.river_attack - 0.1).abs() < 1e-6);
    assert!((boosted.special.river_defense - base.special.river_defense - 0.05).abs() < 1e-6);
    assert!((boosted.special.river_movement - base.special.river_movement - 0.1).abs() < 1e-6);
    assert!((boosted.special.fort_attack - base.special.fort_attack - 0.1).abs() < 1e-6);
    assert!((boosted.special.fort_defense - base.special.fort_defense - 0.1).abs() < 1e-6);
    assert_eq!(
        (boosted.terrain_attack, boosted.terrain_defense, boosted.terrain_movement),
        (base.terrain_attack, base.terrain_defense, base.terrain_movement)
    );
    assert_eq!(march_progress(&w, division, boosted, 0), march_progress(&w, division, base, 0));
    assert_eq!(special_battle_damage(&w, owner, division, boosted, 0), special_battle_damage(&w, owner, division, base, 0));
    let plain_fort = special_battle_damage(&w, owner, division, base, 5);
    let boosted_fort = special_battle_damage(&w, owner, division, boosted, 5);
    assert!(boosted_fort.0 > plain_fort.0 || boosted_fort.1 > plain_fort.1, "{boosted_fort:?} / {plain_fort:?}");
    let mut river = w.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut river.st).map).set_river_edges(vec![(1, 2, 3)]);
    assert!(march_progress(&river, division, boosted, 0) > march_progress(&river, division, base, 0));
    let plain_river = special_battle_damage(&river, owner, division, base, 0);
    let boosted_river = special_battle_damage(&river, owner, division, boosted, 0);
    assert!(boosted_river.0 > plain_river.0 || boosted_river.1 > plain_river.1, "{boosted_river:?} / {plain_river:?}");
    let mut resumed = roundtrip(&w, &data);
    let clear = script("set_technology = { ToA_river_boats_tech = 0 tech_engineers2 = 0 }");
    crate::script::effect_dispatch::run_effects(&mut w, &clear, owner);
    crate::script::effect_dispatch::run_effects(&mut resumed, &clear, owner);
    assert_eq!(issued_combat(&w, owner, division).special, base.special);
    assert_eq!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&resumed));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native marines_2 doctrine")]
fn native_pioneer_three_axes_reach_issued_landing_progress_and_keep_integrated_work_on_revoke() {
    let (mut w, data) = fixture();
    let owner = 1;
    let track = w.st.doctrine_data.nodes["marines_2"].track.clone();
    let grand =
        w.st.doctrine_data
            .nodes
            .values()
            .filter(|n| !n.folder.is_empty() && n.tracks.contains(&track))
            .map(|n| n.id.clone())
            .min()
            .unwrap();
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { marines = 1 }"), owner);
    w.training_state.templates[1][0].set_extra_support_named("pioneer_support", true).unwrap();
    aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, owner);
    let division = issue_native_infantry(&mut w, owner);
    let base = issued_combat(&w, owner, division);
    set_grand_doctrine(&mut w, CountryId(owner), &grand);
    set_sub_doctrine(&mut w, CountryId(owner), &track, "marines_2", false).unwrap();
    let boosted = issued_combat(&w, owner, division);
    assert!((boosted.amphibious_attack - base.amphibious_attack - 0.15).abs() < 1e-6);
    assert!((boosted.amphibious_defense - base.amphibious_defense - 0.15).abs() < 1e-6);
    assert!((boosted.special.amphibious_movement - base.special.amphibious_movement - 0.15).abs() < 1e-6);
    let d = *w.divisions.iter().find(|d| d.id == division).unwrap();
    let boosted_mods = crate::sim::naval_invasion::naval_landing_modifiers(&w, &d);
    let mut plain = w.clone();
    set_sub_doctrine(&mut plain, CountryId(owner), &track, "marines_1", false).unwrap();
    assert_eq!(issued_combat(&plain, owner, division).special.amphibious_movement, base.special.amphibious_movement);
    let plain_mods = crate::sim::naval_invasion::naval_landing_modifiers(&plain, &d);
    let mut landing = Landing::new(division, 0, false);
    let before = landing.modifiers_with_unit(0, &w.st.defines, &plain_mods, base.amphibious_attack, base.amphibious_defense);
    let after = landing.modifiers_with_unit(0, &w.st.defines, &boosted_mods, boosted.amphibious_attack, boosted.amphibious_defense);
    assert!(after.0 > before.0 && after.1 > before.1);
    assert!(landing.progress_with_country(1, &w.st.defines, &boosted_mods) > landing.progress_with_country(1, &w.st.defines, &plain_mods));
    landing.advance_to(1, &w.st.defines, &boosted_mods);
    let earned = landing.clock.work;
    w.logistics.transit.landings = vec![landing];
    let mut resumed = roundtrip(&w, &data);
    for state in [&mut w, &mut resumed] {
        set_sub_doctrine(state, CountryId(owner), &track, "marines_1", false).unwrap();
        let mods = crate::sim::naval_invasion::naval_landing_modifiers(state, &d);
        state.logistics.transit.landings[0].advance_to(2, &state.st.defines, &mods);
        assert!(state.logistics.transit.landings[0].clock.work >= earned);
    }
    assert_eq!(w.logistics.transit.landings, resumed.logistics.transit.landings);
    assert_eq!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&resumed));
    // Negative source witness: parse a synthetic unit file, select that actual
    // support on the issued division, then use the real landing modifier path.
    // This deliberately tests the new source-to-clock connection, rather than
    // assigning a precomposed CountryMods stop value.
    let dir = std::env::temp_dir().join(format!("aoww-negative-landing-unit-{}-{}", std::process::id(), division));
    std::fs::create_dir_all(&dir).unwrap();
    for movement in [-0.5, -2.0] {
        let text = format!(
            "sub_units = {{ pioneer_support = {{ type = {{ support }} group = support max_strength = 1 max_organisation = 30 need = {{ infantry_equipment = 10 }} amphibious = {{ movement = {movement} }} }} }}"
        );
        std::fs::write(dir.join("negative_support.txt"), text).unwrap();
        let mut parsed = crate::units_data::load(&dir);
        let unit = parsed.sub_units.remove("pioneer_support").unwrap();
        assert!(unit.is_support);
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).sub_units.insert("pioneer_support".into(), unit);
        let effective = issued_combat(&w, owner, division);
        assert!((effective.special.amphibious_movement - movement).abs() < 1e-6);
        let live = *w.divisions.iter().find(|d| d.id == division).unwrap();
        let modifiers = crate::sim::naval_invasion::naval_landing_modifiers(&w, &live);
        let mut probe = Landing::new(division, 0, false);
        probe.advance_to(1, &w.st.defines, &modifiers);
        if movement > -1.0 {
            assert!(probe.clock.work > 0);
            let mut neutral = w.clone();
            neutral.training_state.templates[owner as usize][0].set_extra_support_named("pioneer_support", false).unwrap();
            aoww_core::sim::test_runtime::refresh_template_combat_of(&mut neutral, owner);
            let neutral_modifiers = crate::sim::naval_invasion::naval_landing_modifiers(&neutral, &live);
            assert!(
                probe.progress_with_country(1, &w.st.defines, &modifiers)
                    < Landing::new(division, 0, false).progress_with_country(1, &w.st.defines, &neutral_modifiers)
            );
        } else {
            assert_eq!(probe.clock.work, 0);
            let prior = w.logistics.transit.landings[0].clock.work;
            w.logistics.transit.landings[0].advance_to(u32::MAX, &w.st.defines, &modifiers);
            assert_eq!(
                w.logistics.transit.landings[0].clock.work, prior,
                "negative unit source stops new work without changing earned work or overflowing"
            );
        }
    }
    std::fs::remove_file(dir.join("negative_support.txt")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native river technology lifecycle")]
fn timed_idea_hooks_grant_and_expire_native_special_technology_without_stale_issued_bonus() {
    let (mut w, mut data) = fixture();
    let owner = 1;
    // The timer/idea is synthetic; the granted technology and its recipient
    // blocks are loaded from the installed native AST, rather than retyped stats.
    let idea = crate::ideas_data::IdeaDef {
        on_add: Some(script("set_technology = { ToA_river_boats_tech = 1 }")),
        on_remove: Some(script("set_technology = { ToA_river_boats_tech = 0 }")),
        ..Default::default()
    };
    data.idea_data.ideas.insert("special_terrain_timer".into(), idea.clone());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert("special_terrain_timer".into(), idea);
    let division = issue_native_infantry(&mut w, owner);
    let base = issued_combat(&w, owner, division);
    let foreign = w.countries.template_combat[0].clone();
    crate::script::effect_dispatch::run_effects(&mut w, &script("add_timed_idea = { idea = special_terrain_timer days = 1 }"), owner);
    let boosted = issued_combat(&w, owner, division);
    assert!((boosted.special.river_attack - base.special.river_attack - 0.1).abs() < 1e-6);
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { ToA_river_boats_tech = 1 }"), owner);
    assert_eq!(issued_combat(&w, owner, division).special, boosted.special);
    assert_eq!(w.countries.template_combat[0], foreign);
    let mut resumed = roundtrip(&w, &data);
    for state in [&mut w, &mut resumed] {
        state.day += 1;
        tick_ideas(state);
        assert!(!has(state, owner, "ToA_river_boats_tech"));
        assert_eq!(issued_combat(state, owner, division).special, base.special);
    }
    assert_eq!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&resumed));
}
