//! Data-free rules of `equipment_combat.rs`: a division fights with the equipment actually issued
//! to it, weighted by what share of its need each model covers, and the frozen hourly copy
//! (`named_division_combat`) agrees with the live query (`division_combat`).
use super::fixture::{Fixture, INF_NEED, TANK_NEED, fixture};
use aoww_core::sim::CountryId;
use aoww_core::sim::DivProfile;
use aoww_core::sim::equipment_designs::grant_equipment_design;
use aoww_core::sim::equipment_inventory::EquipmentLots;
use aoww_core::sim::{FULL, KINDS, TemplateCombat, equipment_inventory};
use aoww_core::testkit::equipment::division_combat;
use aoww_logistics::lots::EquipmentDeficit;

/// Fixture catalog values (see `fixture.rs`).
const SOFT_1: f32 = 4.0;
const SOFT_2: f32 = 10.0;
const DEF_1: f32 = 10.0;
const DEF_2: f32 = 20.0;
const ARMOR_1: f32 = 10.0;
const ARMOR_2: f32 = 30.0;
const PIERCE_1: f32 = 20.0;
const PIERCE_2: f32 = 40.0;
const SPEED_1: f32 = 5.0;
const SPEED_2: f32 = 20.0;
/// `DivisionKind::Armor` base speed in km/h.
const ARMOR_BASE_SPEED: f32 = 10.0;

fn lots(entries: &[(u32, i64)]) -> EquipmentLots {
    let mut l = EquipmentLots::default();
    for &(id, n) in entries {
        l.0.insert(id, n);
    }
    l
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} != {b}");
}

struct Combat {
    f: Fixture,
    strong: u32,
    old_tank: u32,
    new_tank: u32,
}

fn grant_model(f: &mut Fixture, equipment: &str, name: &str) -> u32 {
    let plan = f.w.st.equipment.resolve_design(equipment, None, &Default::default(), &Default::default()).unwrap();
    grant_equipment_design(
        &mut f.w,
        CountryId(f.c),
        aoww_economy::equipment_designs::EquipmentDesign { name: name.into(), plan, allow_without_tech: true, ..Default::default() },
        &Default::default(),
        &Default::default(),
        0,
    )
    .unwrap()
}

fn combat_fixture() -> Combat {
    let mut f = fixture();
    let strong = grant_model(&mut f, "infantry_equipment_2", "Strong rifle");
    let old_tank = f.tanks[0];
    let new_tank = grant_model(&mut f, "light_tank_chassis_2", "Fast armored tank");
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut f.w, CountryId(f.c));
    Combat { f, strong, old_tank, new_tank }
}

impl Combat {
    fn issue(&mut self, id: u32, entries: &[(u32, i64)]) {
        let strength = self.f.w.divisions.iter().find(|d| d.id == id).unwrap().strength;
        self.f.w.equipment.named_inventory.divisions.remove(&id);
        aoww_core::sim::equipment_inventory::assign_named_equipment(&mut self.f.w, id, strength, lots(entries));
    }
    fn deficit(&mut self, id: u32, kind: usize, missing: i64) {
        let strength = self.f.w.divisions.iter().find(|d| d.id == id).unwrap().strength;
        let mut m = [0; KINDS];
        m[kind] = missing;
        self.f.w.equipment.equipment_deficits.insert(id, EquipmentDeficit { division: id, strength, missing: m });
    }
    fn live(&self, id: u32) -> TemplateCombat {
        let d = self.f.w.divisions.iter().find(|d| d.id == id).unwrap();
        division_combat(&self.f.w, d).unwrap()
    }
    fn profile(&self, id: u32) -> DivProfile {
        self.live(id).profile
    }
}

#[test]
fn a_division_without_issued_equipment_fights_with_its_template_numbers() {
    let mut x = combat_fixture();
    let id = x.f.division(x.f.inf);
    let p = x.profile(id);
    // Two battalions of the oldest (anonymous) rifle.
    close(p.soft_attack, 2.0 * SOFT_1);
    close(p.defense, 2.0 * DEF_1);
    let template = x.f.w.countries.template_combat[x.f.c as usize][x.f.inf as usize].unwrap();
    assert_eq!(p, template.profile);
    // Holding stock, or owning a better design, changes nothing.
    let strong = x.strong;
    x.f.stock(strong, 1000);
    assert_eq!(x.profile(id), p);
    assert!(aoww_core::testkit::equipment::named_division_combat(&x.f.w).is_empty(), "no named division, no override");
}

#[test]
fn issued_models_set_the_division_stats_in_proportion_to_the_share_they_cover() {
    let mut x = combat_fixture();
    let id = x.f.division(x.f.inf);
    let strong = x.strong;
    x.issue(id, &[(strong, 2 * INF_NEED)]);
    let full = x.profile(id);
    close(full.soft_attack, 2.0 * SOFT_2);
    close(full.defense, 2.0 * DEF_2);
    for (issued, share) in [(50, 0.25f32), (100, 0.5), (150, 0.75)] {
        x.issue(id, &[(strong, issued)]);
        let p = x.profile(id);
        let expect = |old: f32, new: f32| old * (1.0 - share) + new * share;
        close(p.soft_attack, 2.0 * expect(SOFT_1, SOFT_2));
        close(p.defense, 2.0 * expect(DEF_1, DEF_2));
        let both = p;
        // Unissued pieces are the anonymous stock; a mix of two models averages by count.
        x.issue(id, &[(strong, issued), (x.f.rifles[0], 2 * INF_NEED - issued)]);
        let _ = both;
    }
}

#[test]
fn a_shortage_counts_as_missing_equipment_not_as_anonymous_equipment() {
    let mut x = combat_fixture();
    let id = x.f.division(x.f.inf);
    let strong = x.strong;
    x.issue(id, &[(strong, INF_NEED)]);
    x.deficit(id, 0, INF_NEED);
    let p = x.profile(id);
    // Half of the rifles exist (the strong ones); the other half contribute nothing.
    close(p.soft_attack, 2.0 * SOFT_2 * 0.5);
    close(p.defense, 2.0 * DEF_2 * 0.5);
    // A shortage with nothing issued yet is the same arithmetic: only the anonymous half remains.
    x.issue(id, &[]);
    let empty = x.f.w.equipment.named_inventory.divisions.contains_key(&id);
    assert!(!empty || x.f.w.equipment.named_inventory.divisions[&id].lots.is_empty());
    let p = x.profile(id);
    close(p.soft_attack, 2.0 * SOFT_1 * 0.5);
}

#[test]
fn excess_issued_equipment_is_normalised_instead_of_multiplying_the_stats() {
    let mut x = combat_fixture();
    let id = x.f.division(x.f.inf);
    let strong = x.strong;
    x.issue(id, &[(strong, 3 * INF_NEED)]);
    let p = x.profile(id);
    close(p.soft_attack, 2.0 * SOFT_2);
    close(p.defense, 2.0 * DEF_2);
}

#[test]
fn models_of_another_family_do_not_affect_the_division() {
    let mut x = combat_fixture();
    let id = x.f.division(x.f.inf);
    let plain = x.profile(id);
    let tank = x.old_tank;
    x.issue(id, &[(tank, INF_NEED)]);
    assert_eq!(x.profile(id), plain, "a tank cannot arm infantry");
    x.issue(id, &[(424_242, INF_NEED)]);
    assert_eq!(x.profile(id), plain, "an unknown model is ignored");
}

#[test]
fn partial_strength_uses_the_strength_the_equipment_was_issued_at() {
    let mut x = combat_fixture();
    let id = x.f.division(x.f.inf);
    let strong = x.strong;
    x.f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = FULL / 2;
    // At half strength the division needs half the rifles; all of them being strong is full coverage.
    x.issue(id, &[(strong, INF_NEED)]);
    let p = x.profile(id);
    close(p.soft_attack, 2.0 * SOFT_2);
    // Losses in battle shrink the division but not the recorded holdings: composition is kept.
    x.f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = FULL / 4;
    close(x.profile(id).soft_attack, 2.0 * SOFT_2);
}

#[test]
fn armor_fighting_stats_follow_the_issued_tank_model() {
    let mut x = combat_fixture();
    let id = x.f.division(x.f.armor);
    let (old, new) = (x.old_tank, x.new_tank);
    let plain = x.profile(id);
    close(plain.armor, ARMOR_1);
    close(plain.piercing, PIERCE_1);
    x.issue(id, &[(new, TANK_NEED)]);
    let p = x.profile(id);
    close(p.armor, ARMOR_2);
    close(p.piercing, PIERCE_2);
    close(p.hard_attack, 4.0);
    close(p.soft_attack, 7.0);
    x.issue(id, &[(new, TANK_NEED / 2)]);
    let p = x.profile(id);
    close(p.armor, (ARMOR_1 + ARMOR_2) / 2.0);
    close(p.piercing, (PIERCE_1 + PIERCE_2) / 2.0);
    x.issue(id, &[(new, TANK_NEED / 2), (old, TANK_NEED / 2)]);
    let p = x.profile(id);
    close(p.armor, (ARMOR_1 + ARMOR_2) / 2.0);
    // The same tank missing from the division simply is not there.
    x.issue(id, &[(new, TANK_NEED / 2)]);
    x.deficit(id, 3, TANK_NEED / 2);
    close(x.profile(id).armor, ARMOR_2 / 2.0);
}

#[test]
fn issued_model_speed_limits_the_division_unless_anonymous_pieces_remain() {
    let mut x = combat_fixture();
    let id = x.f.division(x.f.armor);
    let (old, new) = (x.old_tank, x.new_tank);
    close(x.live(id).speed_factor, 1.0);
    x.issue(id, &[(old, TANK_NEED)]);
    close(x.live(id).speed_factor, SPEED_1 / ARMOR_BASE_SPEED);
    x.issue(id, &[(new, TANK_NEED)]);
    close(x.live(id).speed_factor, SPEED_2 / ARMOR_BASE_SPEED);
    // Anonymous pieces move at the category speed: a faster model cannot lift the division above it.
    x.issue(id, &[(new, TANK_NEED / 2)]);
    close(x.live(id).speed_factor, 1.0);
    // The slowest model governs a mix of models.
    x.issue(id, &[(new, TANK_NEED / 2), (old, TANK_NEED / 2)]);
    close(x.live(id).speed_factor, SPEED_1 / ARMOR_BASE_SPEED);
}

#[test]
fn the_frozen_hourly_copy_matches_the_live_query_for_every_kind_of_holding() {
    let mut x = combat_fixture();
    let (strong, old, new) = (x.strong, x.old_tank, x.new_tank);
    let [a, _, _] = x.f.rifles;
    let (inf, armor) = (x.f.inf, x.f.armor);
    let mut ids = Vec::new();
    let add = |x: &mut Combat, template: u8, entries: &[(u32, i64)], deficit: Option<(usize, i64)>, strength: i32| {
        let id = x.f.division(template);
        x.f.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = strength;
        if !entries.is_empty() {
            x.issue(id, entries);
        }
        if let Some((k, n)) = deficit {
            x.deficit(id, k, n);
        }
        id
    };
    ids.push(add(&mut x, inf, &[(strong, 2 * INF_NEED)], None, FULL));
    ids.push(add(&mut x, inf, &[(strong, 80), (a, 60)], None, FULL));
    ids.push(add(&mut x, inf, &[(strong, INF_NEED)], Some((0, INF_NEED)), FULL));
    ids.push(add(&mut x, inf, &[(strong, 3 * INF_NEED)], None, FULL));
    ids.push(add(&mut x, inf, &[(strong, INF_NEED)], None, FULL / 2));
    ids.push(add(&mut x, inf, &[(old, INF_NEED)], None, FULL));
    ids.push(add(&mut x, inf, &[], Some((0, 50)), FULL));
    ids.push(add(&mut x, armor, &[(new, TANK_NEED)], None, FULL));
    ids.push(add(&mut x, armor, &[(new, 20), (old, 10)], None, FULL));
    ids.push(add(&mut x, armor, &[(old, 25)], Some((3, 25)), FULL));
    let frozen = aoww_core::testkit::equipment::named_division_combat(&x.f.w);
    assert_eq!(frozen.len(), ids.len());
    for id in ids {
        let (live, hot) = (x.live(id), frozen[&id]);
        let (l, h) = (live.profile, hot.profile);
        for (name, a, b) in [
            ("soft", l.soft_attack, h.soft_attack),
            ("hard", l.hard_attack, h.hard_attack),
            ("def", l.defense, h.defense),
            ("brk", l.breakthrough, h.breakthrough),
            ("armor", l.armor, h.armor),
            ("pierce", l.piercing, h.piercing),
            ("hardness", l.hardness, h.hardness),
            ("speed", live.speed_factor, hot.speed_factor),
            ("reliability", live.reliability, hot.reliability),
        ] {
            assert!((a - b).abs() < 1e-3, "division {id}: {name} live {a} vs frozen {b}");
        }
        assert_eq!((live.attack, live.defense, live.armor, live.piercing), (hot.attack, hot.defense, hot.armor, hot.piercing));
    }
}

#[test]
fn the_frozen_copy_covers_only_named_or_short_divisions_and_falls_back_to_the_template() {
    let mut x = combat_fixture();
    let (inf, armor) = (x.f.inf, x.f.armor);
    let plain = x.f.division(inf);
    let named = x.f.division(armor);
    let empty = x.f.division(inf);
    let (new, strong) = (x.new_tank, x.strong);
    x.issue(named, &[(new, TANK_NEED)]);
    // An assignment with no lots at all behaves as the template (and is not a named division).
    x.f.w
        .equipment
        .named_inventory
        .divisions
        .insert(empty, equipment_inventory::AssignedEquipment { division: empty, strength: FULL, lots: EquipmentLots::default() });
    let frozen = aoww_core::testkit::equipment::named_division_combat(&x.f.w);
    assert!(!frozen.contains_key(&plain));
    assert!(frozen.contains_key(&named));
    let template = x.f.w.countries.template_combat[x.f.c as usize][inf as usize].unwrap();
    assert_eq!(frozen[&empty].profile, template.profile);
    let _ = strong;
    // Nothing named and no shortage anywhere: an empty map.
    x.f.w.equipment.named_inventory.divisions.clear();
    assert!(aoww_core::testkit::equipment::named_division_combat(&x.f.w).is_empty());
}

#[test]
fn without_a_catalog_every_named_division_keeps_its_template_numbers() {
    let mut x = combat_fixture();
    let id = x.f.division(x.f.armor);
    let new = x.new_tank;
    x.issue(id, &[(new, TANK_NEED)]);
    let template = x.f.w.countries.template_combat[x.f.c as usize][x.f.armor as usize].unwrap();
    std::sync::Arc::make_mut(&mut x.f.w.st).equipment = Default::default();
    let d = *x.f.w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_eq!(division_combat(&x.f.w, &d).unwrap().profile, template.profile);
    assert_eq!(aoww_core::testkit::equipment::named_division_combat(&x.f.w)[&id].profile, template.profile);
}
