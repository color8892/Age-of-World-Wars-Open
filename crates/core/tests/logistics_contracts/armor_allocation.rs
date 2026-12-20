//! Data-free coverage of the armour family accounting: which templates need named chassis,
//! what each family needs, and how family-pinned draws take stock without touching other models.
use aoww_core::sim::{DivisionTemplate, FULL, TankClass, land_rules};
use aoww_core::units_data::{SubUnit, UnitData};
use aoww_logistics::lots::EquipmentLots;
use aoww_sim_land::armor_allocation::{draw_families, draw_families_in_order, family_count, family_ratio};
use std::collections::BTreeMap;

fn lots(entries: &[(u32, i64)]) -> EquipmentLots {
    EquipmentLots(entries.iter().copied().collect(), Default::default(), Default::default())
}

fn models() -> BTreeMap<u32, String> {
    BTreeMap::from([(10, "fam_a".to_owned()), (11, "fam_a".to_owned()), (20, "fam_b".to_owned())])
}

fn needs(entries: &[(&str, i64)]) -> BTreeMap<String, i64> {
    entries.iter().map(|&(family, n)| (family.to_owned(), n)).collect()
}

fn unit(name: &str, group: &str, need: &[(&str, i32)]) -> SubUnit {
    SubUnit {
        name: name.into(),
        group: group.into(),
        need: need.iter().map(|&(family, n)| (family.to_owned(), n)).collect(),
        ..Default::default()
    }
}

/// Every line battalion exists as an armour unit; only the three below carry tank equipment needs.
fn units() -> UnitData {
    let mut units = UnitData::default();
    for &name in &DivisionTemplate::LINE_NAMES[1..] {
        units.sub_units.insert(name.into(), unit(name, "armor", &[]));
    }
    for (name, need) in [
        ("light_armor", &[("light_tank_chassis", 20), ("infantry_equipment", 7), ("armored_car_equipment", 3)][..]),
        ("medium_armor", &[("medium_tank_chassis", 25)][..]),
        ("heavy_sp_artillery_brigade", &[("heavy_tank_artillery_chassis", 20)][..]),
    ] {
        units.sub_units.insert(name.into(), unit(name, "armor", need));
    }
    units
}

fn template(cells: &[(usize, usize, &str)]) -> DivisionTemplate {
    let mut t = DivisionTemplate::default();
    t.set_layout_cells(cells, &units()).unwrap();
    t
}

fn with_support(names: &[&str]) -> DivisionTemplate {
    let mut t = DivisionTemplate::default();
    for name in names {
        t.set_extra_support_named(name, true).unwrap();
    }
    t
}

#[test]
fn family_count_sums_only_the_models_of_that_family() {
    let held = lots(&[(10, 5), (11, 7), (20, 11), (99, 1000)]);
    let models = models();
    assert_eq!(family_count(&held, &models, "fam_a"), 12);
    assert_eq!(family_count(&held, &models, "fam_b"), 11);
    assert_eq!(family_count(&held, &models, "fam_c"), 0);
    assert_eq!(family_count(&EquipmentLots::default(), &models, "fam_a"), 0);
}

#[test]
fn family_ratio_is_limited_by_the_scarcest_family_and_never_exceeds_one() {
    let stock = lots(&[(10, 5), (11, 1), (20, 40)]);
    let captured = lots(&[(10, 6)]);
    let models = models();
    // fam_a holds 6 of 12 needed, fam_b 40 of 10: the scarcer family decides.
    assert_eq!(family_ratio(&stock, &EquipmentLots::default(), &models, &needs(&[("fam_a", 12), ("fam_b", 10)]), false), 0.5);
    // Captured stock only counts when foreign equipment is allowed.
    assert_eq!(family_ratio(&stock, &captured, &models, &needs(&[("fam_a", 12)]), false), 0.5);
    assert_eq!(family_ratio(&stock, &captured, &models, &needs(&[("fam_a", 12)]), true), 1.0);
    assert_eq!(family_ratio(&stock, &captured, &models, &needs(&[("fam_a", 24)]), true), 0.5);
    // A plentiful family cannot push the ratio above 1; a family nobody needs is ignored.
    assert_eq!(family_ratio(&stock, &captured, &models, &needs(&[("fam_b", 10), ("fam_a", 0), ("fam_c", -3)]), false), 1.0);
    assert_eq!(family_ratio(&stock, &captured, &models, &needs(&[]), false), 1.0);
    // A needed family with no models at all is unavailable.
    assert_eq!(family_ratio(&stock, &captured, &models, &needs(&[("fam_c", 4)]), true), 0.0);
}

struct Stores {
    stock: [i64; aoww_core::sim::KINDS],
    captured: [i64; aoww_core::sim::KINDS],
    named: EquipmentLots,
    foreign: EquipmentLots,
}

fn stores() -> Stores {
    let mut stock = [0; aoww_core::sim::KINDS];
    let mut captured = [0; aoww_core::sim::KINDS];
    // Slot 3 is the tank stockpile: 185 named hulls and 815 anonymous ones.
    stock[3] = 1000;
    captured[3] = 40;
    stock[0] = 77;
    Stores { stock, captured, named: lots(&[(10, 30), (11, 50), (20, 5), (30, 100)]), foreign: lots(&[(20, 40)]) }
}

fn draw(s: &mut Stores, needs: &BTreeMap<String, i64>, foreign_ok: bool, order: &[u32]) -> (i64, EquipmentLots) {
    draw_families_in_order(land_rules(), &mut s.stock, &mut s.captured, &mut s.named, &mut s.foreign, &models(), needs, foreign_ok, order)
}

#[test]
fn drawing_takes_named_models_family_by_family_in_model_order() {
    let mut s = stores();
    let (total, drawn) = draw_families(
        land_rules(),
        &mut s.stock,
        &mut s.captured,
        &mut s.named,
        &mut s.foreign,
        &models(),
        &needs(&[("fam_a", 60), ("fam_b", 10)]),
        false,
    );
    // fam_a: all 30 of model 10, then 30 of model 11. fam_b: the 5 named hulls, short by 5.
    assert_eq!(total, 65);
    assert_eq!((drawn.count(10), drawn.count(11), drawn.count(20)), (30, 30, 5));
    assert_eq!(drawn.count(30), 0, "a model outside every family is never drawn");
    assert_eq!(s.stock[3], 1000 - 65);
    assert_eq!(s.named, lots(&[(11, 20), (30, 100)]));
    assert_eq!(s.captured[3], 40);
    assert_eq!(s.foreign, lots(&[(20, 40)]));
    assert_eq!(s.stock[0], 77, "other equipment kinds are untouched");
}

#[test]
fn drawing_uses_captured_models_only_when_foreign_equipment_is_allowed() {
    let mut s = stores();
    let (total, drawn) = draw(&mut s, &needs(&[("fam_b", 10)]), false, &[]);
    assert_eq!((total, drawn.count(20)), (5, 5));
    assert_eq!((s.captured[3], s.foreign.count(20)), (40, 40));
    let mut s = stores();
    let (total, drawn) = draw(&mut s, &needs(&[("fam_b", 10)]), true, &[]);
    assert_eq!((total, drawn.count(20)), (10, 10));
    // Domestic stock first, the rest from the captured pool.
    assert_eq!((s.stock[3], s.named.count(20)), (1000 - 5, 0));
    assert_eq!((s.captured[3], s.foreign.count(20)), (40 - 5, 35));
}

#[test]
fn a_preferred_model_order_overrides_the_default_id_order() {
    let mut s = stores();
    let (total, drawn) = draw(&mut s, &needs(&[("fam_a", 60)]), false, &[11, 10]);
    assert_eq!((total, drawn.count(11), drawn.count(10)), (60, 50, 10));
    assert_eq!(s.named, lots(&[(10, 20), (20, 5), (30, 100)]));
    // A model missing from the order list still ranks after the listed ones.
    let mut s = stores();
    let (_, drawn) = draw(&mut s, &needs(&[("fam_a", 60)]), false, &[11]);
    assert_eq!((drawn.count(11), drawn.count(10)), (50, 10));
}

#[test]
fn drawing_stops_at_the_need_and_ignores_unknown_or_empty_requests() {
    let mut s = stores();
    let (total, drawn) = draw(&mut s, &needs(&[("fam_a", 10)]), false, &[]);
    assert_eq!((total, drawn.count(10), drawn.count(11)), (10, 10, 0), "the first model alone covers it");
    assert_eq!(s.named.count(10), 20);
    let before = (s.stock, s.captured, s.named.clone(), s.foreign.clone());
    for request in [needs(&[]), needs(&[("fam_c", 5)]), needs(&[("fam_a", 0)])] {
        let (total, drawn) = draw(&mut s, &request, true, &[]);
        assert_eq!((total, drawn), (0, EquipmentLots::default()), "{request:?}");
        assert_eq!((s.stock, s.captured, s.named.clone(), s.foreign.clone()), before);
    }
}

#[test]
fn a_family_pinned_draw_hides_and_restores_the_other_models_of_the_slot() {
    let mut s = stores();
    // Draw one family; every other named model keeps both its lot and its share of the slot total.
    let (total, _) = draw(&mut s, &needs(&[("fam_b", 5)]), false, &[]);
    assert_eq!(total, 5);
    assert_eq!(s.named, lots(&[(10, 30), (11, 50), (30, 100)]));
    assert_eq!(s.stock[3], 995);
    let named_total: i64 = s.named.0.values().sum();
    assert!(s.stock[3] >= named_total, "named lots are a subset of the slot total");
}

#[test]
fn mixed_armor_needs_two_tank_families_or_any_named_only_family() {
    assert!(!DivisionTemplate::default().mixed_armor());
    assert!(!template(&[(0, 0, "light_armor"), (0, 1, "light_armor")]).mixed_armor(), "one classic family stays in the shared slot");
    assert!(template(&[(0, 0, "light_armor"), (1, 0, "medium_armor")]).mixed_armor());
    // Each new chassis family (modern/amphibious/SP-AA/modern SPG and TD) must name its chassis,
    // as must the three HQ armour entries; amphibious mechanized and armoured cars do not.
    let names = DivisionTemplate::LINE_NAMES;
    let named_only: Vec<_> = (34..=44).chain([49, 51, 52]).map(|code| names[code]).collect();
    for name in &named_only {
        assert!(template(&[(0, 0, name)]).mixed_armor(), "{name}");
    }
    for name in ["amphibious_mechanized", "armored_car", "infantry", "motorized", "railway_gun"] {
        assert!(!template(&[(0, 0, name)]).mixed_armor(), "{name}");
    }
    // The aggregate (layout-less) form with a single class is not mixed either.
    let legacy = DivisionTemplate { tank_battalions: 3, tank_class: TankClass::Heavy, ..Default::default() };
    assert!(!legacy.mixed_armor());
}

#[test]
fn armoured_support_companies_make_a_template_mixed_armor() {
    for name in ["light_tank_recon", "super_heavy_armor"] {
        assert!(with_support(&[name]).mixed_armor(), "{name}");
    }
    // Chassis-bearing support companies, but not other extended or ordinary companies.
    for name in [
        "airborne_light_armor",
        "heavy_flame_tank",
        "heavy_sp_anti_air_support",
        "heavy_tank_destroyer_support",
        "light_flame_tank",
        "light_sp_anti_air_support",
        "light_tank_destroyer_support",
        "medium_flame_tank",
        "medium_sp_anti_air_support",
        "medium_tank_destroyer_support",
        "modern_sp_anti_air_support",
        "modern_tank_destroyer_support",
        "super_heavy_sp_anti_air_brigade",
        "super_heavy_sp_artillery_brigade",
        "super_heavy_tank_destroyer_brigade",
    ] {
        let t = with_support(&[name]);
        assert_ne!(t.chassis_support_mask(), 0, "{name}");
        assert!(t.mixed_armor(), "{name}");
    }
    for name in ["anti_air_battery", "armored_car_recon", "land_cruiser", "hq_recon", "field_hospital", "engineer"] {
        if DivisionTemplate::EXTRA_SUPPORT.contains(&name) || DivisionTemplate::EXTENDED_SUPPORT.contains(&name) {
            let t = with_support(&[name]);
            assert_eq!(t.chassis_support_mask(), 0, "{name}");
            assert!(!t.mixed_armor(), "{name}: independent vehicles are not tank-slot cargo");
        }
    }
}

#[test]
fn the_chassis_support_mask_keeps_exactly_the_declared_bits() {
    const KEPT: [usize; 15] = [0, 12, 13, 14, 32, 33, 34, 36, 37, 38, 39, 40, 50, 51, 52];
    for bit in 0..64 {
        let t = DivisionTemplate { support_extended: 1 << bit, ..Default::default() };
        assert_eq!(t.chassis_support_mask(), if KEPT.contains(&bit) { 1 << bit } else { 0 }, "bit {bit}");
    }
    let all = DivisionTemplate { support_extended: u64::MAX, ..Default::default() };
    assert_eq!(all.chassis_support_mask().count_ones(), 15);
}

#[test]
fn armor_counts_pick_classic_new_and_hq_armour_in_a_fixed_order() {
    let t = template(&[
        (0, 0, "light_armor"),
        (0, 1, "light_armor"),
        (1, 0, "modern_armor"),
        (2, 0, "hq_heavy_armor"),
        (3, 0, "hq_light_armor"),
    ]);
    let counts = t.armor_counts();
    assert_eq!(counts.len(), 23);
    assert_eq!(counts[0], 2, "light armour");
    assert_eq!(counts[9], 1, "modern armour opens the new-family block");
    assert_eq!(counts[20], 1, "hq heavy");
    assert_eq!(counts[21], 1, "hq light");
    assert_eq!(counts[22], 0, "hq medium");
    assert_eq!(counts.iter().map(|&n| n as u32).sum::<u32>(), 5);
    let last = template(&[(0, 0, "modern_tank_destroyer_brigade"), (1, 0, "hq_medium_armor")]).armor_counts();
    assert_eq!((last[19], last[22]), (1, 1));
}

#[test]
fn armor_needs_scale_with_strength_and_keep_only_tank_families() {
    let t = template(&[
        (0, 0, "light_armor"),
        (0, 1, "light_armor"),
        (1, 0, "medium_armor"),
        (2, 0, "heavy_sp_artillery_brigade"),
        (3, 0, "infantry"),
    ]);
    let units = units();
    // Two light battalions at 20, one medium at 25, one heavy SPG at 20; the infantry and
    // non-tank equipment never appear.
    assert_eq!(
        t.armor_needs(&units, FULL),
        needs(&[("light_tank_chassis", 40), ("medium_tank_chassis", 25), ("heavy_tank_artillery_chassis", 20)])
    );
    // Families of battalions the template does not field are absent, not zero entries.
    assert_eq!(template(&[(0, 0, "light_armor")]).armor_needs(&units, FULL), needs(&[("light_tank_chassis", 20)]));
    // Strength scales every family and floors: 25 * 0.5 = 12.
    assert_eq!(
        t.armor_needs(&units, FULL / 2),
        needs(&[("light_tank_chassis", 20), ("medium_tank_chassis", 12), ("heavy_tank_artillery_chassis", 10)])
    );
    let empty = t.armor_needs(&units, 0);
    assert!(empty.values().all(|&n| n == 0));
    assert_eq!(t.armor_needs(&units, -50), empty, "negative strength is treated as none");
    assert!(DivisionTemplate::default().armor_needs(&units, FULL).is_empty());
    // A battalion the catalog does not define contributes nothing instead of panicking.
    assert!(t.armor_needs(&UnitData::default(), FULL).is_empty());
}

#[test]
fn retooling_is_needed_for_any_armour_identity_change_but_not_for_plain_resizing() {
    let light = template(&[(0, 0, "light_armor")]);
    let two_light = template(&[(0, 0, "light_armor"), (0, 1, "light_armor")]);
    let medium = template(&[(0, 0, "medium_armor")]);
    // Same family, other size: the shared tank slot absorbs it.
    assert!(!light.armor_retool_required(&two_light));
    assert!(!light.armor_retool_required(&light.clone()));
    // Another tank class changes the chassis.
    assert!(light.armor_retool_required(&medium));
    assert!(medium.armor_retool_required(&light));
    // Support companies that bring their own chassis.
    for name in ["light_tank_recon", "super_heavy_armor", "heavy_flame_tank"] {
        let armed = {
            let mut t = light.clone();
            t.set_extra_support_named(name, true).unwrap();
            t
        };
        assert!(light.armor_retool_required(&armed), "{name}");
        assert!(armed.armor_retool_required(&light), "{name}");
        assert!(!armed.armor_retool_required(&armed.clone()), "{name}");
    }
    // Resizing a plain template into a mixed one with the same class still changes the family counts.
    let mixed_light = template(&[(0, 0, "light_armor"), (1, 0, "light_armor"), (2, 0, "medium_armor")]);
    assert_eq!(light.tank_class, mixed_light.tank_class);
    assert!(light.armor_retool_required(&mixed_light));
    assert!(mixed_light.armor_retool_required(&light));
    // A mixed template compares its per-family counts.
    let mixed = template(&[(0, 0, "light_armor"), (1, 0, "medium_armor")]);
    let mixed_more = template(&[(0, 0, "light_armor"), (0, 1, "light_armor"), (1, 0, "medium_armor")]);
    assert!(mixed.armor_retool_required(&mixed_more));
    assert!(!mixed.armor_retool_required(&mixed.clone()));
    // ... and so does a single named-only family once either side is mixed.
    let modern = template(&[(0, 0, "modern_armor")]);
    let modern_two = template(&[(0, 0, "modern_armor"), (0, 1, "modern_armor")]);
    assert!(modern.armor_retool_required(&modern_two));
}
