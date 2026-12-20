//! Data-free rules of `equipment_families.rs`: the family table, per-family template needs and the
//! AI's allocation of production lines to families the army actually needs.
use super::fixture::fixture;
use aoww_core::sim::equipment_families::family_production_shares;
use aoww_core::sim::equipment_families::{EquipmentFamily, kit_from_first_nine};
use aoww_core::sim::{BASIC_KINDS, DivisionTemplate, EquipmentType};
use aoww_core::sim::{CountryId, Training};

#[test]
fn every_family_archetype_maps_back_to_its_family_and_slot() {
    let mut seen = std::collections::BTreeSet::new();
    for family in EquipmentFamily::ALL {
        assert!(!family.archetypes().is_empty());
        for archetype in family.archetypes() {
            assert!(seen.insert(*archetype), "{archetype} belongs to one family only");
            assert_eq!(EquipmentFamily::of(archetype), Some(family));
            // Each family owns the kit slot after the five basic ones, in table order.
            assert_eq!(
                EquipmentFamily::slot_today(archetype),
                EquipmentType::LAND[BASIC_KINDS + family as usize].kit_slot(),
                "{archetype}"
            );
        }
    }
    assert_eq!(seen.len(), 15);
    for plain in ["infantry_equipment", "support_equipment", "artillery_equipment", "motorized_equipment", "medium_tank_chassis"] {
        assert_eq!(EquipmentFamily::of(plain), None, "{plain} is not split off");
    }
    assert_eq!(EquipmentFamily::of("anti_tank_equipment_1"), None, "only the archetype itself names a family");
    assert_eq!(EquipmentFamily::of(""), None);
}

#[test]
fn the_family_table_lists_each_family_once_in_slot_order() {
    let all = EquipmentFamily::ALL;
    for (i, family) in all.into_iter().enumerate() {
        assert_eq!(family as usize, i, "table order is the enum order");
    }
    let mut sorted = all;
    sorted.sort();
    assert_eq!(sorted, all);
}

#[test]
fn kits_pad_the_first_nine_slots_and_leave_the_rest_empty() {
    let kit = kit_from_first_nine([1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert_eq!(&kit[..9], &[1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert!(kit[9..].iter().all(|&n| n == 0));
}

fn unit(name: &str, need: &[(&str, i32)]) -> aoww_core::units_data::SubUnit {
    aoww_core::units_data::SubUnit {
        name: name.into(),
        manpower: 100,
        need: need.iter().map(|&(k, v)| (k.to_owned(), v)).collect(),
        ..Default::default()
    }
}

#[test]
fn family_needs_sum_each_units_family_equipment_by_battalion_count() {
    let mut units = aoww_core::units_data::UnitData::default();
    for u in [
        unit("infantry", &[("infantry_equipment", 100)]),
        unit("anti_tank", &[("anti_tank_equipment", 24)]),
        unit("anti_air", &[("anti_air_equipment", 18), ("support_equipment", 5)]),
        unit("recon", &[("armored_car_equipment", 6), ("motorbike_equipment", 4)]),
    ] {
        units.sub_units.insert(u.name.clone(), u);
    }
    let mut t = DivisionTemplate { infantry_battalions: 2, ..Default::default() };
    t.set_extra_support_named("anti_tank", true).unwrap();
    t.set_extra_support_named("anti_air", true).unwrap();
    t.recon = true;
    let needs = aoww_core::sim::equipment_families::family_needs(&t, &units);
    assert_eq!(needs[EquipmentFamily::AntiTank as usize], 24);
    assert_eq!(needs[EquipmentFamily::AntiAir as usize], 18, "support equipment of the same unit is not a family");
    assert_eq!(needs[EquipmentFamily::ArmoredCar as usize], 6);
    assert_eq!(needs[EquipmentFamily::Motorbike as usize], 4);
    assert_eq!(needs.iter().sum::<i64>(), 24 + 18 + 6 + 4);
    // The plain archetypes are not families.
    assert_eq!(
        aoww_core::sim::equipment_families::family_needs(&DivisionTemplate { infantry_battalions: 3, ..Default::default() }, &units),
        [0; 11]
    );
    // Units the template does not field, or has a zero count of, add nothing.
    t.set_extra_support_named("anti_tank", false).unwrap();
    assert_eq!(aoww_core::sim::equipment_families::family_needs(&t, &units)[EquipmentFamily::AntiTank as usize], 0);
}

// ---- production shares ------------------------------------------------------------------------

/// Germany with anti-tank and anti-air models unlocked by a technology, two supply units in the
/// unit catalog, and one division fielding anti-tank (24 guns) and anti-air (18 guns) companies.
fn shares_fixture() -> (super::fixture::Fixture, usize) {
    let mut f = fixture();
    let c = f.c as usize;
    {
        let st = std::sync::Arc::make_mut(&mut f.w.st);
        let text = r#"equipments = {
            anti_tank_equipment = { is_archetype = yes build_cost_ic = 1 }
            anti_tank_equipment_1 = { archetype = anti_tank_equipment year = 1936 }
            anti_air_equipment = { is_archetype = yes build_cost_ic = 1 }
            anti_air_equipment_1 = { archetype = anti_air_equipment year = 1936 }
        }"#;
        // One directory per call: tests in this process run in parallel, and a shared name let
        // one test delete the directory while another was still loading from it.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aoww-families-{}-{sequence}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("extra.txt"), text).unwrap();
        let extra = aoww_core::equipment::load(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        st.equipment = std::sync::Arc::new(extra);
        let unit_data = std::sync::Arc::make_mut(&mut st.unit_data);
        for u in [unit("anti_tank", &[("anti_tank_equipment", 24)]), unit("anti_air", &[("anti_air_equipment", 18)])] {
            unit_data.sub_units.insert(u.name.clone(), u);
        }
        let tech = std::sync::Arc::make_mut(&mut st.tech);
        tech.techs.push(aoww_core::tech::Technology {
            id: "family_unlock".into(),
            enables: vec!["anti_tank_equipment_1".into(), "anti_air_equipment_1".into()],
            ..Default::default()
        });
        let index = tech.techs.len() - 1;
        tech.id_to_index.insert("family_unlock".into(), index as u16);
    }
    f.w.research.researched[c].resize(f.w.st.tech.techs.len(), false);
    let tech = f.w.st.tech.techs.len() - 1;
    f.w.research.researched[c][tech] = true;
    let t = &mut f.w.training_state.templates[c][f.inf as usize];
    t.set_extra_support_named("anti_tank", true).unwrap();
    t.set_extra_support_named("anti_air", true).unwrap();
    f.division(f.inf);
    (f, c)
}

#[test]
fn production_shares_move_one_line_to_each_researched_family_the_army_needs() {
    let (f, c) = shares_fixture();
    let base = vec![(EquipmentType::InfantryWeapons, 8), (EquipmentType::Artillery, 4)];
    let shares = family_production_shares(&f.w, c, base.clone());
    assert_eq!(shares.iter().map(|(_, n)| n).sum::<u32>(), 12, "the factory budget is preserved");
    // The larger shortage (24 guns) is served first and each donor is the biggest line.
    assert_eq!(
        shares,
        vec![(EquipmentType::InfantryWeapons, 6), (EquipmentType::Artillery, 4), (EquipmentType::AntiTank, 1), (EquipmentType::AntiAir, 1)]
    );
}

#[test]
fn production_shares_ignore_unresearched_stocked_or_unneeded_families() {
    let (mut f, c) = shares_fixture();
    let base = vec![(EquipmentType::InfantryWeapons, 8), (EquipmentType::Artillery, 4)];
    let tech = f.w.st.tech.techs.len() - 1;
    f.w.research.researched[c][tech] = false;
    assert_eq!(family_production_shares(&f.w, c, base.clone()), base, "nothing unlocked");
    f.w.research.researched[c][tech] = true;
    // Anti-tank guns in stock cover twice the need: the line is not needed.
    f.w.equipment.stockpiles[c][EquipmentType::AntiTank.kit_slot().unwrap()] = 48;
    let shares = family_production_shares(&f.w, c, base.clone());
    assert!(!shares.iter().any(|(k, _)| *k == EquipmentType::AntiTank));
    assert!(shares.contains(&(EquipmentType::AntiAir, 1)));
    f.w.equipment.stockpiles[c][EquipmentType::AntiTank.kit_slot().unwrap()] = 47;
    assert!(family_production_shares(&f.w, c, base.clone()).contains(&(EquipmentType::AntiTank, 1)), "one short of twice the need");
    // The army must actually field the company: another country's divisions do not count.
    f.w.divisions.iter_mut().for_each(|d| d.owner = CountryId(1));
    assert_eq!(family_production_shares(&f.w, c, base), vec![(EquipmentType::InfantryWeapons, 8), (EquipmentType::Artillery, 4)]);
}

#[test]
fn production_shares_count_templates_in_training_and_respect_the_line_budget() {
    let (mut f, c) = shares_fixture();
    f.w.divisions.clear();
    let base = vec![(EquipmentType::InfantryWeapons, 8), (EquipmentType::Artillery, 4)];
    assert_eq!(family_production_shares(&f.w, c, base.clone()), base, "no army, no family lines");
    f.w.training_state.training[c].push(Training { template_id: f.inf, ..Default::default() });
    let shares = family_production_shares(&f.w, c, base.clone());
    assert!(shares.contains(&(EquipmentType::AntiTank, 1)), "a queued division counts like a fielded one");
    // A third of the budget (at least one line) is the most that can be redirected.
    let small = family_production_shares(&f.w, c, vec![(EquipmentType::InfantryWeapons, 3)]);
    assert_eq!(small, vec![(EquipmentType::InfantryWeapons, 2), (EquipmentType::AntiTank, 1)]);
    // The only infantry line is never the donor of its last factory.
    assert_eq!(family_production_shares(&f.w, c, vec![(EquipmentType::InfantryWeapons, 1)]), vec![(EquipmentType::InfantryWeapons, 1)]);
    // Other lines may give up their last factory.
    let both = family_production_shares(&f.w, c, vec![(EquipmentType::Artillery, 1), (EquipmentType::InfantryWeapons, 1)]);
    assert_eq!(both, vec![(EquipmentType::Artillery, 0), (EquipmentType::InfantryWeapons, 1), (EquipmentType::AntiTank, 1)]);
}
