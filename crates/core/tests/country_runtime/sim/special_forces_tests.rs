//! Special forces and minor infantry battalions (C1).
//! Expected values are read off `common/units/infantry.txt` and the 1936 OOB files by hand.

use super::BASIC_KINDS;
use super::Command;
use super::CountryId;
use super::DivisionKind;
use super::DivisionTemplate;
use super::FULL;
use super::KINDS;
use super::LAND_TERRAINS;
use super::WarMode;
use super::World;
use super::kit_from_basic;
use super::template_from_oob_with_units;
use aoww_core::testkit::scenarios::refresh_template_combat;
use aoww_core::testkit::steps::declare_war;
use std::sync::Arc;

fn fixture() -> Option<(World, u16)> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let c = data.tag("GER").unwrap();
    w.research.researched[c as usize].fill(true);
    w.experience.army_experience[c as usize] = 50_000;
    w.equipment.stockpiles[c as usize] = kit_from_basic([1_000_000; BASIC_KINDS]);
    w.pools.manpower[c as usize] = 100_000_000;
    w.training_state.recruit_manual[c as usize] = true;
    Some((w, c))
}

fn set_define(w: &mut World, change: impl FnOnce(&mut crate::defines::Defines)) {
    let st = Arc::get_mut(&mut w.st).expect("the test world owns its static data");
    change(Arc::make_mut(&mut st.defines));
}

fn template_index(w: &World, c: u16, name: &str) -> usize {
    w.training_state.templates[c as usize].iter().position(|t| t.name == name).unwrap_or_else(|| panic!("template {name}"))
}

fn terrain(name: &str) -> usize {
    LAND_TERRAINS.iter().position(|&t| t == name).unwrap()
}

fn capacity_effect(w: &mut World, owner: u16, text: &str) {
    let script = crate::pdx::Script::from_block(&crate::pdx::parse(text).0, &Default::default());
    crate::script::effect_dispatch::run_effects(w, &script, owner);
}

#[test]
fn special_forces_country_capacity_channels_are_live_and_owner_specific() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        "sf_capacity".into(),
        crate::ideas_data::IdeaDef {
            modifiers: [("special_forces_cap".into(), 0.5), ("special_forces_min".into(), 4.0), ("special_forces_cap_flat".into(), 3.0)]
                .into(),
            ..Default::default()
        },
    );
    capacity_effect(&mut w, 0, "add_ideas=sf_capacity");
    assert_eq!(
        (
            crate::sim::special_forces::special_forces_cap_for(&w, CountryId(0), 1000),
            crate::sim::special_forces::special_forces_cap_for(&w, CountryId(0), 0)
        ),
        (78, 31)
    );
    assert_eq!(
        (
            crate::sim::special_forces::special_forces_cap_for(&w, CountryId(1), 1000),
            crate::sim::special_forces::special_forces_cap_for(&w, CountryId(1), 0)
        ),
        (50, 24)
    );
    capacity_effect(&mut w, 0, "remove_ideas=sf_capacity");
    assert_eq!(crate::sim::special_forces::special_forces_cap_for(&w, CountryId(0), 1000), 50);
    w.countries.country_mods[0].special_forces_cap = -2.0;
    w.countries.country_mods[0].special_forces_min = -100.0;
    w.countries.country_mods[0].special_forces_cap_flat = -100.0;
    assert_eq!(crate::sim::special_forces::special_forces_cap_for(&w, CountryId(0), 1000), 0, "negative channels cannot wrap the cap");
}

#[test]
fn special_forces_flat_spirit_changes_real_recruit_and_resize_admission_atomically() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.divisions.clear();
    w.training_state.training[0].clear();
    w.pools.manpower[0] = 1_000_000;
    w.equipment.stockpiles[0] = [1_000_000; KINDS];
    w.experience.army_experience[0] = 50_000;
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.defines).special_forces_cap_base = 0.0;
    Arc::make_mut(&mut st.defines).special_forces_cap_min = 0.0;
    Arc::make_mut(&mut st.unit_data).sub_units.insert(
        "marine".into(),
        crate::units_data::SubUnit {
            name: "marine".into(),
            special_forces: true,
            manpower: 1000,
            training_time: 120,
            max_strength: 20.0,
            max_organisation: 60.0,
            combat_width: 2.0,
            need: [("infantry_equipment".into(), 100)].into(),
            ..Default::default()
        },
    );
    Arc::make_mut(&mut st.idea_data).ideas.insert(
        "sf_flat".into(),
        crate::ideas_data::IdeaDef { modifiers: [("special_forces_cap_flat".into(), 2.0)].into(), ..Default::default() },
    );
    let mut template = DivisionTemplate { name: "One marine".into(), ..Default::default() };
    template.set_layout_cells(&[(0, 0, "marine")], &w.st.unit_data).unwrap();
    let previous = w.training_state.templates[0].len();
    aoww_core::testkit::scenarios::apply(&mut w, &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(0), template }));
    assert_eq!(w.training_state.templates[0].len(), previous + 1);
    let tid = previous as u8;
    let before = crate::testkit::world_bytes(&w);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(0), template: tid, count: 1 }),
    );
    assert_eq!(crate::testkit::world_bytes(&w), before, "zero capacity refuses without equipment/personnel debit");
    capacity_effect(&mut w, 0, "add_ideas=sf_flat");
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(0), template: tid, count: 2 }),
    );
    assert_eq!(w.training_state.training[0].len(), 2);
    assert_eq!(crate::sim::special_forces::special_forces_use(&w, CountryId(0)).0, 2);
    capacity_effect(&mut w, 0, "remove_ideas=sf_flat");
    let before = crate::testkit::world_bytes(&w);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::ResizeTrainingRun { owner: CountryId(0), index: 0, count: 3, increase: true }),
    );
    assert_eq!(crate::testkit::world_bytes(&w), before, "live lowered cap blocks growth of an existing run");
    assert!(
        crate::sim::special_forces::special_forces_change_allowed(&w, CountryId(0), -1, 0),
        "shrinking an over-cap army stays permitted"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_special_forces_research_and_flat_spirit_reach_the_country_cap() {
    let Some((mut w, c)) = fixture() else { return };
    w.politics.ideas[c as usize].clear();
    w.research.researched[c as usize].fill(false);
    let tech = w.st.tech.id_to_index["improved_special_forces"] as usize;
    assert_eq!(w.st.tech.techs[tech].country_modifiers.special_forces_cap, 0.10);
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, c);
    let base = crate::sim::special_forces::special_forces_cap_for(&w, CountryId(c), 1000);
    w.research.researched[c as usize][tech] = true;
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, c);
    assert_eq!(w.countries.country_mods[c as usize].special_forces_cap, 0.10);
    assert_eq!(crate::sim::special_forces::special_forces_cap_for(&w, CountryId(c), 1000), base + 5);
    let mut spirits: Vec<_> =
        w.st.idea_data
            .ideas
            .iter()
            .filter(|(_, idea)| idea.modifiers.get("special_forces_cap_flat") == Some(&24.0))
            .map(|(id, _)| id.clone())
            .collect();
    spirits.sort();
    let spirit = spirits.first().expect("native army spirit grants 24 flat battalions");
    capacity_effect(&mut w, c, &format!("add_ideas={spirit}"));
    assert_eq!(crate::sim::special_forces::special_forces_cap_for(&w, CountryId(c), 1000), base + 5 + 24);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn special_forces_unit_definitions_are_read_from_the_games_files() {
    let Some((w, _)) = fixture() else { return };
    let u = |name: &str| w.st.unit_data.get(name).unwrap_or_else(|| panic!("unit {name}"));
    // marine: 150 rifles, 120 days, 20 HP, 70 organisation, +30% breakthrough, attack in marsh/river/amphibious.
    let m = u("marine");
    assert!(m.special_forces && !m.can_be_parachuted);
    assert_eq!((m.manpower, m.training_time, m.max_strength, m.max_organisation), (1000, 120, 20.0, 70.0));
    assert_eq!((m.need["infantry_equipment"], m.stat_mult.breakthrough), (150, 0.3));
    assert_eq!((m.terrain_attack["marsh"], m.terrain_attack["river"], m.terrain_attack["amphibious"]), (0.3, 0.3, 0.5));
    assert!(u("marine_commando").can_exfiltrate_from_coast && !m.can_exfiltrate_from_coast);
    // mountaineers: hills +20% attack +5% defence, mountain +35% / +10%.
    let t = u("mountaineers");
    assert!(t.special_forces);
    assert_eq!(t.need["infantry_equipment"], 140);
    assert_eq!((t.terrain_attack["hills"], t.terrain_defence["hills"], t.terrain_movement["hills"]), (0.2, 0.05, 0.1));
    assert_eq!((t.terrain_attack["mountain"], t.terrain_defence["mountain"], t.terrain_movement["mountain"]), (0.35, 0.1, 0.2));
    // paratroopers: 130 rifles, 150 days, 22 HP, can be parachuted.
    let p = u("paratrooper");
    assert!(p.special_forces && p.can_be_parachuted);
    assert_eq!((p.training_time, p.max_strength, p.need["infantry_equipment"]), (150, 22.0, 130));
    // rangers: forest and jungle bonuses.
    let r = u("ranger_battalion");
    assert!(r.special_forces);
    assert_eq!((r.terrain_defence["forest"], r.terrain_defence["jungle"], r.terrain_attack["jungle"]), (0.1, 0.1, 0.2));
    // The minor infantry types are not special forces and differ from plain infantry as written.
    for name in ["bicycle_battalion", "irregular_infantry", "militia", "penal_battalion"] {
        assert!(!u(name).special_forces, "{name}");
    }
    let irr = u("irregular_infantry");
    assert_eq!((irr.training_time, irr.max_strength, irr.max_organisation, irr.need["infantry_equipment"]), (30, 30.0, 45.0, 80));
    assert_eq!((irr.stat_mult.soft_attack, irr.stat_mult.defense), (-0.05, -0.15));
    assert_eq!((irr.terrain_defence["desert"], irr.terrain_attack["desert"]), (0.10, 0.25));
    assert_eq!((u("penal_battalion").manpower, u("penal_battalion").need["infantry_equipment"]), (850, 85));
    assert!(!u("infantry").special_forces && u("infantry").terrain_defence.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn special_forces_oob_templates_keep_their_exact_battalions_and_positions() {
    let Some((w, c)) = fixture() else { return };
    let i = template_index(&w, c, "Gebirgs-Brigade");
    let t = &w.training_state.templates[c as usize][i];
    // The file places six mountaineers at (0,0)(0,1)(0,2)(1,0)(1,1)(1,2).
    let mountaineers = DivisionTemplate::LINE_NAMES.iter().position(|&n| n == "mountaineers").unwrap() as u8;
    let mut want = vec![0u8; 25];
    for (x, y) in [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)] {
        want[x * 5 + y] = mountaineers;
    }
    assert_eq!(t.line_layout, want);
    assert!(t.layout_valid(&w.st.unit_data) && t.layout_consistent());
    assert_eq!(t.infantry_battalions, 0, "they are not counted as plain infantry any more");
    assert_eq!(t.special_forces_split(&w.st.unit_data), (6, 0));
    let units = &w.st.unit_data;
    // 6 x 140 rifles (not 6 x 100), 6000 men, 120 days.
    assert_eq!(t.equipment_costs_from(units)[0], 840);
    assert_eq!(t.manpower_cost_from(units), 6000);
    assert_eq!(t.training_days(units), 120);
    // The Italian Alpini template has the same battalions plus its engineer and artillery support.
    let alpini = &w.training_state.templates[w.st.tags.iter().position(|t| t == "ITA").unwrap()]
        .iter()
        .find(|t| t.name == "Divisione Alpina")
        .unwrap()
        .clone();
    assert_eq!(alpini.special_forces_split(units).0, 6);
    assert!(alpini.engineer && alpini.support_artillery);
    // A template that also uses something the layout cannot hold keeps the aggregate approximation
    // (the special battalions count as infantry, as before).
    let oob = crate::history_oob::OobTemplate {
        name: "Mixed".into(),
        battalions: [("mountaineers".to_owned(), 2), ("sp_anti_air_brigade".to_owned(), 1)].into(),
        cells: vec![(0, 0, "mountaineers".into()), (0, 1, "mountaineers".into()), (0, 2, "sp_anti_air_brigade".into())],
        ..Default::default()
    };
    let aggregate = template_from_oob_with_units(&oob, 9, units);
    assert!(aggregate.line_layout.is_empty());
    assert_eq!(aggregate.infantry_battalions, 2);
    // Without positions the file gives (an old-style template), the aggregate is kept as well.
    let unplaced =
        crate::history_oob::OobTemplate { name: "Unplaced".into(), battalions: [("marine".to_owned(), 3)].into(), ..Default::default() };
    assert!(template_from_oob_with_units(&unplaced, 9, units).line_layout.is_empty());
    // Positions that fit are used for marines and paratroopers too.
    let exact = crate::history_oob::OobTemplate {
        name: "Exact".into(),
        battalions: [("marine".to_owned(), 2), ("paratrooper".to_owned(), 1)].into(),
        cells: vec![(0, 0, "marine".into()), (0, 1, "marine".into()), (1, 0, "paratrooper".into())],
        ..Default::default()
    };
    let e = template_from_oob_with_units(&exact, 9, units);
    assert_eq!(e.special_forces_split(units), (3, 0));
    assert_eq!(e.training_days(units), 150, "the longest training of its battalions");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn special_forces_template_stats_use_the_units_terrain_bonuses_and_equipment_need() {
    let Some((w, c)) = fixture() else { return };
    let mountain = &w.countries.template_combat[c as usize][template_index(&w, c, "Gebirgs-Brigade")].unwrap();
    // Six mountaineers: the average of the line battalions' terrain values, in percent.
    assert_eq!((mountain.terrain_attack[terrain("hills")], mountain.terrain_attack[terrain("mountain")]), (20, 35));
    assert_eq!((mountain.terrain_defense[terrain("hills")], mountain.terrain_defense[terrain("mountain")]), (5, 10));
    assert_eq!((mountain.terrain_attack[terrain("plains")], mountain.terrain_defense[terrain("plains")]), (0, 0));
    // The standard infantry division only has its engineer company's terrain defence
    // (engineer.txt: forest, marsh and jungle +25%, hills +10%), added on top of the line average of 0.
    let plain = w.countries.template_combat[c as usize][0].unwrap();
    assert_eq!(plain.terrain_defense, [0, 25, 10, 0, 25, 25, 0, 0]);
    // 20 HP battalions (not 25): six of them give 120 hit points; their organisation is 70.
    assert_eq!(mountain.profile.hp, 120.0);
    assert!((mountain.profile.org - 70.0).abs() < 1e-3);
    // The +30% breakthrough of the unit file is part of its stats.
    let t = &w.training_state.templates[c as usize][template_index(&w, c, "Gebirgs-Brigade")];
    let infantry_only = {
        let mut i = DivisionTemplate::default();
        i.set_layout_cells(
            &[(0, 0, "infantry"), (0, 1, "infantry"), (0, 2, "infantry"), (1, 0, "infantry"), (1, 1, "infantry"), (1, 2, "infantry")],
            &w.st.unit_data,
        )
        .unwrap();
        i
    };
    let eq = |a: &str| w.st.equipment.best(a, 1936);
    let (sf, base) =
        (t.stats(&w.st.unit_data, eq).unwrap(), infantry_only.stats(&w.st.unit_data, |a| w.st.equipment.best(a, 1936)).unwrap());
    assert!((sf.breakthrough - base.breakthrough * 1.3).abs() < 1e-3, "{} vs {}", sf.breakthrough, base.breakthrough);
    assert!((sf.soft_attack - base.soft_attack).abs() < 1e-3, "attack carries no flat bonus");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn special_forces_defender_terrain_defence_reduces_the_damage_it_takes() {
    // This fixture mutates static data after setup. Keep the library test's cache mode
    // so cached lookups cannot retain weak references to its formerly unique Arc.
    aoww_core::testkit::cache_mode::without_caches(|| {
        // The same fight twice; only the defender's mountain defence bonus differs.
        let fight = |defence: f32| -> Option<(i32, i32)> {
            let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
            let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
            declare_war(&mut w, CountryId(ger), CountryId(pol));
            let (at, to) = w.controller.iter().enumerate().filter(|&(_, &c)| c == ger).find_map(|(p, _)| {
                w.st.map
                    .neighbors(p)
                    .iter()
                    .find(|&&q| w.controller[q as usize] == pol && w.st.land[q as usize] && (w.st.prov_terrain[q as usize] as usize) < 8)
                    .map(|&q| (p as u32, q))
            })?;
            let t = w.st.prov_terrain[to as usize] as usize;
            // Enough attackers that their attacks exceed what one defender absorbs with its defence.
            let mut divisions = Vec::new();
            for _ in 0..4 {
                let mut attacker = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), at, DivisionKind::Infantry, 0);
                attacker.next = to;
                attacker.manual = true;
                attacker.org = FULL;
                divisions.push(attacker);
                w.divisions = divisions.clone();
            }
            let defender = aoww_core::testkit::equipment::new_division(&mut w, CountryId(pol), to, DivisionKind::Infantry, 0);
            let id = defender.id;
            divisions.push(defender);
            w.divisions = divisions;
            // The defender's infantry battalions get this terrain defence from their unit definition.
            let st = Arc::get_mut(&mut w.st).expect("the test world owns its static data");
            let units = Arc::make_mut(&mut st.unit_data);
            units.sub_units.get_mut("infantry").unwrap().terrain_defence.insert(LAND_TERRAINS[t].to_owned(), defence);
            refresh_template_combat(&mut w);
            aoww_core::testkit::steps::rebuild_front(&mut w);
            aoww_core::testkit::steps::hours(&mut w);
            let d = w.divisions.iter().find(|d| d.id == id)?;
            Some((d.strength, d.org))
        };
        let Some(none) = fight(0.0) else { return };
        let strong = fight(0.6).unwrap();
        assert!(none.0 < FULL || none.1 < FULL, "the fight happened: {none:?}");
        // A defender that already absorbs everything the attackers throw loses the same strength with
        // or without a bonus; a penalty takes it below that point, and a smaller penalty costs less.
        let (weak, mild) = (fight(-0.5).unwrap(), fight(-0.25).unwrap());
        assert!(weak.0 < mild.0 && mild.0 <= none.0, "penalties cost strength in proportion: {weak:?} {mild:?} {none:?}");
        assert!(strong.0 >= none.0 && strong.1 >= none.1, "a bonus never makes it worse: {strong:?} vs {none:?}");
    });
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn special_forces_battalions_need_their_technology_to_be_added_to_a_template() {
    let Some((mut w, c)) = fixture() else { return };
    let unlocking =
        w.st.tech.techs.iter().position(|t| t.enables_subunits.iter().any(|u| u == "marine")).expect("a technology enables marines");
    w.research.researched[c as usize].fill(false);
    let build = |w: &World| {
        let mut t = DivisionTemplate { name: "Marines".into(), ..Default::default() };
        t.set_layout_cells(&[(0, 0, "marine"), (0, 1, "marine")], &w.st.unit_data).unwrap();
        t
    };
    let count = w.training_state.templates[c as usize].len();
    let __cmd = Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(c), template: build(&w) });
    aoww_core::testkit::scenarios::apply(&mut w, &__cmd);
    assert_eq!(w.training_state.templates[c as usize].len(), count, "marines are locked");
    w.research.researched[c as usize][unlocking] = true;
    let __cmd = Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(c), template: build(&w) });
    aoww_core::testkit::scenarios::apply(&mut w, &__cmd);
    assert_eq!(w.training_state.templates[c as usize].len(), count + 1, "the technology unlocks them");
    assert_eq!(w.training_state.templates[c as usize][count].special_forces_split(&w.st.unit_data), (2, 0));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn special_forces_limit_blocks_training_conversion_and_template_changes() {
    let Some((mut w, c)) = fixture() else { return };
    let (sf0, _) = crate::sim::special_forces::special_forces_use(&w, CountryId(c));
    // Room for exactly 12 more special forces battalions, whatever the ordinary battalions do.
    set_define(&mut w, |d| {
        d.special_forces_cap_base = 0.0;
        d.special_forces_cap_min = (sf0 + 12) as f32;
    });
    assert_eq!(crate::sim::special_forces::special_forces_cap(&w, 1_000_000), sf0 + 12);
    let mut t = DivisionTemplate { name: "Marines 4".into(), ..Default::default() };
    t.set_layout_cells(&[(0, 0, "marine"), (0, 1, "marine"), (0, 2, "marine"), (0, 3, "marine")], &w.st.unit_data).unwrap();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(c), template: t }),
    );
    let index = (w.training_state.templates[c as usize].len() - 1) as u8;
    let queue = |w: &World| w.training_state.training[c as usize].len();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(c), template: index, count: 2 }),
    );
    assert_eq!((queue(&w), crate::sim::special_forces::special_forces_use(&w, CountryId(c)).0), (2, sf0 + 8));
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(c), template: index, count: 1 }),
    );
    assert_eq!(
        (queue(&w), crate::sim::special_forces::special_forces_use(&w, CountryId(c)).0),
        (3, sf0 + 12),
        "exactly at the limit is allowed"
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(c), template: index, count: 1 }),
    );
    assert_eq!(queue(&w), 3, "one more would exceed the limit");
    // Growing a run by one is refused as well.
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::ResizeTrainingRun { owner: CountryId(c), index: 0, count: 3, increase: true }),
    );
    assert_eq!(queue(&w), 3);
    // Converting an infantry division into the marine template is refused at the limit (the 4 marines are new).
    let id = w.divisions.iter().find(|d| d.owner == c && d.strength > 0 && d.template_id != index).unwrap().id;
    let err = crate::sim::equipment_refit::convert_divisions(&mut w, CountryId(c), index, &[id]).unwrap_err();
    assert!(err.to_string().contains("special forces"), "{err}");
    // Editing the template to 5 marines would add 3 to three queued runs: refused, nothing changes.
    let mut bigger = w.training_state.templates[c as usize][index as usize].clone();
    bigger.set_layout_cells(&[(1, 0, "marine")], &w.st.unit_data).unwrap();
    let before = w.training_state.templates[c as usize][index as usize].clone();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(c), index, template: bigger }),
    );
    assert_eq!(w.training_state.templates[c as usize][index as usize], before);
    // Fewer battalions are always allowed, and then freed room is usable again.
    let mut smaller = before.clone();
    smaller.set_layout_cells(&[(0, 3, "empty"), (0, 2, "empty")], &w.st.unit_data).unwrap();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(c), index, template: smaller.clone() }),
    );
    assert_eq!(w.training_state.templates[c as usize][index as usize], smaller);
    assert_eq!(crate::sim::special_forces::special_forces_use(&w, CountryId(c)).0, sf0 + 6);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(c), template: index, count: 3 }),
    );
    assert_eq!((queue(&w), crate::sim::special_forces::special_forces_use(&w, CountryId(c)).0), (6, sf0 + 12));
    // A country already over the limit may still change things without adding special forces.
    set_define(&mut w, |d| d.special_forces_cap_min = 0.0);
    assert!(!crate::sim::special_forces::special_forces_change_allowed(&w, CountryId(c), 1, 0));
    assert!(
        crate::sim::special_forces::special_forces_change_allowed(&w, CountryId(c), 0, 5)
            && crate::sim::special_forces::special_forces_change_allowed(&w, CountryId(c), -3, 0)
    );
    // The limit grows with ordinary battalions: 5% of them once that exceeds the minimum.
    set_define(&mut w, |d| {
        d.special_forces_cap_base = 0.05;
        d.special_forces_cap_min = 24.0;
    });
    assert_eq!(
        (
            crate::sim::special_forces::special_forces_cap(&w, 0),
            crate::sim::special_forces::special_forces_cap(&w, 479),
            crate::sim::special_forces::special_forces_cap(&w, 480),
            crate::sim::special_forces::special_forces_cap(&w, 500)
        ),
        (24, 24, 24, 25)
    );
}

type ChaosSummary = (u64, Vec<(usize, u32, u32)>);
fn chaos_run(threads: usize, days: usize) -> Option<ChaosSummary> {
    let (mut w, data) = crate::testkit::real_world(WarMode::Chaos)?;
    let ger = data.tag("GER").unwrap();
    Some(rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        let mut log = Vec::new();
        for _ in 0..days {
            crate::sim::world_day::step_day(&mut w);
            let (sf, other) = crate::sim::special_forces::special_forces_use(&w, CountryId(ger));
            log.push((w.divisions.len(), sf, other));
        }
        (crate::sim::world_day::checksum(&w), log)
    }))
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn special_forces_real_map_war_is_identical_on_one_and_eight_threads() {
    // The one-worker and eight-worker runs each use their own pool.
    let [one, eight] = crate::testkit::per_thread_count([1, 8], |threads| chaos_run(threads, 20));
    let Some(one) = one else { return };
    assert_eq!(one, eight.unwrap());
    assert!(one.1.iter().any(|&(_, sf, _)| sf > 0), "mountain troops are in the war");
}

/// Writes the CLI scenario: real data, Germany with only the technologies that unlock the special
/// forces battalions, army XP and manpower, saved to the path in `AOWW_SCENARIO_OUT`.
/// Run with `-- --ignored` to regenerate the CLI evidence.
#[test]
#[ignore]
fn special_forces_write_cli_scenario() {
    let Some(path) = std::env::var_os("AOWW_SCENARIO_OUT") else { return };
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let c = data.tag("GER").unwrap();
    for (i, tech) in w.st.tech.techs.iter().enumerate() {
        if tech.enables_subunits.iter().any(|u| w.st.unit_data.get(u).is_some_and(|unit| unit.special_forces)) {
            w.research.researched[c as usize][i] = true;
        }
    }
    w.experience.army_experience[c as usize] = 50_000;
    w.pools.manpower[c as usize] = 5_000_000;
    w.training_state.recruit_manual[c as usize] = true;
    crate::sim::save_state::save_to(&w, std::path::Path::new(&path)).unwrap();
}
