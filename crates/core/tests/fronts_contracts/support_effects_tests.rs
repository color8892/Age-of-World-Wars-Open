//! What a support company does for its whole division: casualty trickleback and experience loss
//! (field hospital), reliability and equipment capture (maintenance), garrison suppression
//! (military police) and fuel use (logistics). Values come from `common/units` and
//! `common/technologies/support.txt`; see docs/land.md#support-companies.
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::FULL;
use aoww_core::sim::KINDS;
use aoww_core::sim::LAND_TERRAINS;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::RAIL_LAND;
use aoww_core::sim::TankClass;
use aoww_core::sim::TemplateCombat;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::experience_multiplier;
use aoww_core::sim::template_combat;
use aoww_core::sim::template_of;
use aoww_core::testkit::scenarios::capture_from_fallen;
use aoww_core::testkit::scenarios::division_upkeep;
#[cfg(test)]
use aoww_core::testkit::scenarios::plan_exercise_attrition;
use aoww_core::testkit::scenarios::refresh_garrisons;
use aoww_core::testkit::scenarios::refresh_template_combat;
use aoww_core::testkit::steps::declare_war;
use aoww_sim_land::combat;
use aoww_sim_land::support_companies::settle_casualties;
use std::collections::HashMap;
use std::sync::Arc;

const FIELD_HOSPITAL: usize = 2;
const LOGISTICS: usize = 3;
const MAINTENANCE: usize = 4;
const MILITARY_POLICE: usize = 6;

fn terrain_movement_units() -> aoww_core::units_data::UnitData {
    let mut units = aoww_core::units_data::UnitData::default();
    for (name, movement, support) in [("infantry", -0.2, false), ("cavalry", -0.5, false), ("engineer", 0.1, true)] {
        units.sub_units.insert(
            name.into(),
            aoww_core::units_data::SubUnit {
                name: name.into(),
                is_support: support,
                terrain_movement: [("forest".into(), movement)].into_iter().collect(),
                ..Default::default()
            },
        );
    }
    units
}

#[test]
fn terrain_movement_line_average_and_support_reach_the_target_province_only() {
    let units = terrain_movement_units();
    let t = DivisionTemplate { infantry_battalions: 2, cavalry_battalions: 1, engineer: true, ..Default::default() };
    let tc = template_combat(&t, &Default::default(), &units, |_| Default::default()).unwrap();
    assert!((tc.terrain_movement[1] + 0.2).abs() < 1e-6);
    assert!(tc.terrain_movement.iter().enumerate().all(|(i, &m)| i == 1 || m == 0.0));
    let unsupported =
        template_combat(&DivisionTemplate { engineer: false, ..t.clone() }, &Default::default(), &units, |_| Default::default()).unwrap();
    assert!((unsupported.terrain_movement[1] + 0.3).abs() < 1e-6);
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.training_state.templates[0][0] = t;
    let n = w.controller.len();
    let division = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 1, DivisionKind::Infantry, 0);
    let step = |combat: TemplateCombat, target_terrain, railway, kind| {
        let mut st = (*w.st).clone();
        st.prov_terrain[1] = 2; // The origin's hills must not select the modifier.
        st.prov_terrain[2] = target_terrain;
        st.terrain_speed[2] = 50;
        std::sync::Arc::make_mut(&mut st.map).adj_len_m.fill(200_000);
        let mut d = division;
        d.kind = kind;
        d.next = 2;
        d.manual = true;
        d.org = FULL / 2;
        d.progress_m = 0;
        aoww_core::testkit::scenarios::move_one_with_combat(
            &st,
            &vec![4; n],
            &w.controller,
            &vec![1000; n],
            &vec![0; n],
            &vec![1000; n],
            &vec![0; n],
            &[],
            &vec![railway; n],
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
        (d.loc, d.progress_m, d.org)
    };
    let plain = TemplateCombat { terrain_movement: [0.0; 8], ..tc };
    let baseline = step(plain, 1, 0, DivisionKind::Infantry);
    let forest = step(tc, 1, 0, DivisionKind::Infantry);
    assert_eq!(baseline.0, 1);
    assert!(baseline.1 > 0);
    assert_eq!(forest.1, baseline.1 * 80 / 100);
    assert_eq!(step(tc, 2, 0, DivisionKind::Infantry), step(plain, 2, 0, DivisionKind::Infantry));
    assert_eq!(step(tc, u8::MAX, 0, DivisionKind::Infantry), step(plain, u8::MAX, 0, DivisionKind::Infantry));
    assert_eq!(step(tc, 1, RAIL_LAND, DivisionKind::Infantry), step(plain, 1, RAIL_LAND, DivisionKind::Infantry));
    assert_eq!(step(tc, 1, 0, DivisionKind::Armor).1, 4_000, "native unit terrain modifiers replace the fixed rough-terrain armor penalty");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn terrain_movement_native_modern_armor_cavalry_and_bicycle_values_are_consumed() {
    let dir = aoww_core::testkit::game_dir().unwrap();
    let units = aoww_core::units_data::load(&dir.join("common/units"));
    for (name, terrain, expected) in [("modern_armor", "forest", -40), ("cavalry", "mountain", -5), ("bicycle_battalion", "plains", 20)] {
        assert!((units.get(name).unwrap().terrain_movement[terrain] * 100.0 - expected as f32).abs() < 1e-5);
        let mut t = DivisionTemplate::default();
        t.set_layout_cells(&[(0, 0, name)], &units).unwrap();
        let combat = template_combat(&t, &Default::default(), &units, |_| Default::default()).unwrap();
        let index = LAND_TERRAINS.iter().position(|&t| t == terrain).unwrap();
        assert!((combat.terrain_movement[index] - expected as f32 / 100.0).abs() < 1e-6, "{name}/{terrain}");
    }
}

#[test]
fn terrain_movement_cache_rebuild_save_continuation_and_one_eight_threads_match() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let dir = std::path::Path::new("target/validation/stage1-round1/tmp");
    let equipment_dir = dir.join(format!("terrain-equipment-{}", std::process::id()));
    std::fs::create_dir_all(&equipment_dir).unwrap();
    let equipment_file = equipment_dir.join("equipment.txt");
    std::fs::write(&equipment_file, "equipments = { infantry_equipment = { is_archetype = yes reliability = 0.8 } }").unwrap();
    let equipment = aoww_core::equipment::load(&equipment_dir).unwrap();
    std::fs::remove_file(equipment_file).unwrap();
    std::fs::remove_dir(equipment_dir).unwrap();
    let mut units = terrain_movement_units();
    // The full loader also validates the other saved default templates.
    for template in w.training_state.templates.iter().flatten() {
        for (name, count) in template.sub_units() {
            if count > 0 {
                units.sub_units.entry(name.into()).or_insert_with(|| aoww_core::units_data::SubUnit {
                    name: name.into(),
                    is_support: !DivisionTemplate::LINE_NAMES.contains(&name),
                    ..Default::default()
                });
            }
        }
    }
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.unit_data = std::sync::Arc::new(units);
    st.equipment = std::sync::Arc::new(equipment);
    st.prov_terrain.fill(1);
    std::sync::Arc::make_mut(&mut st.map).adj_len_m.fill(200_000);
    w.training_state.templates[0][0] =
        DivisionTemplate { infantry_battalions: 2, cavalry_battalions: 1, engineer: true, ..Default::default() };
    refresh_template_combat(&mut w);
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 1, DivisionKind::Infantry, 0);
    d.manual = true;
    d.next = 2;
    d.order = 2;
    w.divisions = vec![d];
    w.session.human_country = Some(0);
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("terrain-movement-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.countries.template_combat[0][0].as_mut().unwrap().terrain_movement.fill(0.0);
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert!((loaded.countries.template_combat[0][0].unwrap().terrain_movement[1] + 0.2).abs() < 1e-6);
    let run = |mut world: World, threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            for _ in 0..3 {
                aoww_core::sim::world_day::step_day(&mut world);
            }
            (aoww_core::sim::world_day::checksum(&world), aoww_core::testkit::world_bytes(&world))
        })
    };
    assert_eq!(run(w, 1), run(loaded, 8));
}

fn world() -> Option<(World, u16)> {
    let (w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    Some((w, data.tag("GER").unwrap()))
}

fn tag(w: &World, name: &str) -> u16 {
    w.st.tags.iter().position(|t| t == name).unwrap() as u16
}

/// A copy of the standard infantry template with the given support companies, as the last template.
fn add_template(w: &mut World, c: u16, extras: &[usize]) -> u8 {
    let mut t = DivisionTemplate::standard_infantry();
    for &i in extras {
        t.support_extra |= 1 << i;
    }
    w.training_state.templates[c as usize].push(t);
    aoww_core::testkit::equipment::refresh_template_combat_of(w, aoww_core::sim::CountryId(c));
    (w.training_state.templates[c as usize].len() - 1) as u8
}

fn support(w: &World, c: u16, template: u8) -> aoww_core::units_data::SupportStats {
    w.countries.template_combat[c as usize][template as usize].unwrap().support
}

fn research(w: &mut World, c: u16, ids: &[&str]) {
    for id in ids {
        let idx = w.st.tech.index(id).unwrap_or_else(|| panic!("{id} is a technology"));
        w.research.researched[c as usize][idx as usize] = true;
    }
    aoww_core::testkit::equipment::refresh_template_combat_of(w, aoww_core::sim::CountryId(c));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_companies_carry_the_division_stats_their_files_give_them() {
    let Some((w, _)) = world() else { return };
    let units = &w.st.unit_data;
    let s = |name: &str| units.get(name).unwrap().support;
    assert_eq!((s("field_hospital").casualty_trickleback, s("field_hospital").experience_loss), (0.20, -0.15));
    assert_eq!((s("maintenance_company").reliability, s("maintenance_company").equipment_capture), (0.05, 0.05));
    assert_eq!(s("military_police").suppression, 0.20);
    assert_eq!(s("logistics_company").fuel, -0.05);
    assert_eq!(s("infantry"), Default::default(), "a line battalion has none of them");
    // Each technology level adds to the company by name (support.txt).
    let tech = |id: &str, unit: &str| w.st.tech.get(w.st.tech.index(id).unwrap()).unwrap().sub_unit_modifiers[unit].support;
    let hospital = tech("tech_field_hospital2", "field_hospital");
    assert_eq!((hospital.casualty_trickleback, hospital.experience_loss), (0.10, -0.10));
    let upkeep = tech("tech_maintenance_company2", "maintenance_company");
    assert_eq!((upkeep.reliability, upkeep.equipment_capture), (0.05, 0.05));
    assert_eq!(tech("tech_military_police2", "military_police").suppression, 0.10);
    assert_eq!(tech("tech_logistics_company2", "logistics_company").fuel, -0.05);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_template_adds_up_its_companies_and_technology_levels_only_for_those_it_holds() {
    let Some((mut w, ger)) = world() else { return };
    let (plain, medic, mixed) = (
        add_template(&mut w, ger, &[]),
        add_template(&mut w, ger, &[FIELD_HOSPITAL]),
        add_template(&mut w, ger, &[FIELD_HOSPITAL, MAINTENANCE, MILITARY_POLICE, LOGISTICS]),
    );
    w.research.researched[ger as usize].fill(false);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(ger));
    assert_eq!(support(&w, ger, plain), Default::default());
    let base = support(&w, ger, medic);
    assert!((base.casualty_trickleback - 0.20).abs() < 1e-6 && (base.experience_loss + 0.15).abs() < 1e-6);
    let all = support(&w, ger, mixed);
    assert!(
        (all.reliability - 0.05).abs() < 1e-6
            && (all.equipment_capture - 0.05).abs() < 1e-6
            && (all.suppression - 0.20).abs() < 1e-6
            && (all.fuel + 0.05).abs() < 1e-6
    );
    research(&mut w, ger, &["tech_field_hospital2", "tech_maintenance_company2", "tech_military_police2", "tech_logistics_company2"]);
    let upgraded = support(&w, ger, mixed);
    assert!((upgraded.casualty_trickleback - 0.30).abs() < 1e-6 && (upgraded.experience_loss + 0.25).abs() < 1e-6, "{upgraded:?}");
    assert!((upgraded.reliability - 0.10).abs() < 1e-6 && (upgraded.equipment_capture - 0.10).abs() < 1e-6);
    assert!((upgraded.suppression - 0.30).abs() < 1e-6 && (upgraded.fuel + 0.10).abs() < 1e-6);
    assert_eq!(support(&w, ger, plain), Default::default(), "without the company the upgrades do nothing");
}

/// A Polish division of `template` is attacked by a German one at the border; returns Poland and the division's id.
fn staged_battle(w: &mut World, ger: u16, template: u8) -> (u16, u32) {
    let pol = tag(w, "POL");
    declare_war(w, CountryId(ger), CountryId(pol));
    let (at, to) = w
        .controller
        .iter()
        .enumerate()
        .filter(|&(_, &c)| c == ger)
        .find_map(|(p, _)| {
            w.st.map.neighbors(p).iter().find(|&&q| w.controller[q as usize] == pol && w.st.land[q as usize]).map(|&q| (p as u32, q))
        })
        .unwrap();
    let attacker = w.divisions.iter().position(|d| d.owner == ger && d.strength > 0).unwrap();
    w.divisions[attacker].loc = at;
    w.divisions[attacker].next = to;
    w.divisions[attacker].manual = true;
    w.divisions[attacker].org = FULL;
    let mut defender = aoww_core::testkit::equipment::new_division(w, CountryId(pol), to, DivisionKind::Infantry, template);
    defender.exp = 6000;
    let id = defender.id;
    w.divisions.push(defender);
    aoww_core::testkit::steps::rebuild_front(w);
    (pol, id)
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_field_hospital_returns_casualties_to_the_manpower_pool_and_saves_experience() {
    let Some((mut with, ger)) = world() else { return };
    let pol = tag(&with, "POL");
    Arc::make_mut(&mut Arc::make_mut(&mut with.st).defines).winter_attrition_level = 0.0;
    let template = add_template(&mut with, pol, &[FIELD_HOSPITAL]);
    let mut without = with.clone();
    // The same division, but its hospital does nothing: everything else in the battle is equal.
    without.countries.template_combat[pol as usize][template as usize].as_mut().unwrap().support = Default::default();
    assert!(support(&with, pol, template).casualty_trickleback > 0.0);
    let mut out = Vec::new();
    for w in [&mut with, &mut without] {
        let (pol, id) = staged_battle(w, ger, template);
        let (manpower, carry) = (w.pools.manpower[pol as usize], w.countries.trickle_carry[pol as usize]);
        rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap().install(|| aoww_core::testkit::steps::hours(w));
        let d = *w.divisions.iter().find(|d| d.id == id).expect("the defender survived the day");
        let cost = w.training_state.templates[pol as usize][template as usize].manpower_cost_from(&w.st.unit_data);
        out.push((
            FULL - d.strength,
            d.exp,
            (w.pools.manpower[pol as usize] - manpower) * 1_000_000 + w.countries.trickle_carry[pol as usize] - carry,
            cost,
        ));
    }
    let ((lost, exp, returned, cost), (lost_ctrl, exp_ctrl, returned_ctrl, _)) = (out[0], out[1]);
    assert!(lost > 0 && lost_ctrl > 0);
    assert_eq!(returned_ctrl, 0);
    // 20% of the casualties (lost/FULL of the division's men) come back, to the millionth of a person.
    assert_eq!(returned, lost as i64 * cost * 200, "casualty_trickleback = 0.20");
    // Experience goes with the men in both battles, and the hospital's saves some: it keeps more of
    // it for the same share of men lost.
    assert!(exp < 6000 && exp_ctrl < 6000);
    let (kept, kept_ctrl) = (exp as f64 / 6000.0, exp_ctrl as f64 / 6000.0);
    assert!(
        kept.ln() / (1.0 - lost as f64 / FULL as f64).ln() < kept_ctrl.ln() / (1.0 - lost_ctrl as f64 / FULL as f64).ln(),
        "{kept} {kept_ctrl}"
    );
}

#[test]
fn casualties_take_experience_in_proportion_and_a_hospital_saves_a_share_of_it() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let Some((mut w, _)) = world() else { return };
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 0, DivisionKind::Infantry, 0);
    let (plain, hospital) = (
        aoww_core::units_data::SupportStats::default(),
        aoww_core::units_data::SupportStats { casualty_trickleback: 0.2, experience_loss: -0.15, ..Default::default() },
    );
    let one = |lost: i32, support: &aoww_core::units_data::SupportStats, roll: f64| {
        let mut d = d;
        d.exp = 8000;
        let returned = settle_casualties(&mut d, lost, support, 1.0, 10_000, roll);
        (8000 - d.exp as i32, returned)
    };
    // 250 of 1000 strength: a quarter of 8000 goes; a hospital leaves 85% of that; 20% of 10 000 men come back.
    assert_eq!(one(250, &plain, 0.99), (2000, 0));
    assert_eq!(one(250, &hospital, 0.99), (1700, 250 * 10_000 * 200));
    // The fraction of a point is a roll: 8000 x 3/1000 x 0.85 = 20.4.
    assert_eq!(one(3, &hospital, 0.1).0, 21);
    assert_eq!(one(3, &hospital, 0.9).0, 20);
    // No casualties, nothing happens; the factor in the define scales the loss.
    assert_eq!(one(0, &hospital, 0.0), (0, 0));
    d.exp = 8000;
    settle_casualties(&mut d, 500, &plain, 0.5, 10_000, 0.99);
    assert_eq!(d.exp, 6000);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_logistics_company_cuts_the_fuel_an_armoured_division_burns() {
    let Some((mut w, ger)) = world() else { return };
    let mut tank =
        template_of(&w.training_state.templates, w.divisions.iter().find(|d| d.owner == ger && d.kind == DivisionKind::Armor).unwrap())
            .unwrap()
            .clone();
    tank.support_extra |= 1 << LOGISTICS;
    let template = w.training_state.templates[ger as usize].len() as u8;
    w.training_state.templates[ger as usize].push(tank);
    w.research.researched[ger as usize].fill(false);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(ger));
    let loc = w.capital[ger as usize];
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.logistics.unit_fuel_buffers.clear();
    w.logistics.unit_fuel_last_hour = None;
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    for _ in 0..20 {
        let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), loc.raw(), DivisionKind::Armor, template);
        w.divisions.push(d);
    }
    // Hold supply and combat activity constant: this witness isolates the native
    // logistics-company multiplier and actual equipped battalion consumption.
    w.army_command.front_line = w.divisions.iter().map(|d| d.id).collect();
    w.army_command.front_line.sort_unstable();
    aoww_core::testkit::scenarios::supply(&mut w);
    w.supply.fill(100000);
    w.logistics.supply_demand.fill(0);
    w.logistics.supply_ratio.fill(1000);
    w.pools.fuel[ger as usize] = 100000;
    w.air.fuel_carry[ger as usize] = 0;
    let burnt = |source: &World, support_fuel: f32| {
        let mut w = source.clone();
        for ts in &mut w.countries.template_combat {
            for t in ts.iter_mut().flatten() {
                t.support.fuel = support_fuel;
            }
        }
        let hourly = aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &w.divisions[0]);
        for h in 0..24 {
            aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut w, h);
        }
        let consumed =
            w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 0 && b.owner == ger).map(|b| b.consumed_micro).sum::<u64>();
        assert_eq!(consumed, 20 * 24 * (hourly * 1000000.0).round() as u64);
        let transferred =
            w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 0 && b.owner == ger).map(|b| b.transferred_micro).sum::<u64>();
        let available = aoww_logistics::fuel::national_available(w.pools.fuel[ger as usize], w.air.fuel_carry[ger as usize]);
        assert_eq!(100000 * 1000000 - available, transferred, "national debit pays both local storage and consumed fuel exactly once");
        for b in &w.logistics.unit_fuel_buffers {
            assert_eq!(b.transferred_micro, b.stored_micro + b.consumed_micro);
        }
        consumed
    };
    let (none, base, trimmed) = (burnt(&w, -1.0), burnt(&w, 0.0), burnt(&w, -0.05));
    assert_eq!(none, 0);
    assert!(base > 0, "actually equipped tank battalions burn fuel");
    assert!(
        (trimmed as i128 * 100 - base as i128 * 95).abs() <= 20 * 24 * 100,
        "native logistics reduces consumption by 5%, within one micro-unit per hourly rounding"
    );
    assert!((support(&w, ger, template).fuel + 0.05).abs() < 1e-6);
    w.research.researched[ger as usize].fill(false);
    for (tech, expected) in
        [(None, 95), (Some("tech_logistics_company2"), 90), (Some("tech_logistics_company3"), 85), (Some("tech_logistics_company4"), 80)]
    {
        if let Some(tech) = tech {
            research(&mut w, ger, &[tech]);
        } else {
            aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(ger));
        }
        let consumed = burnt(&w, support(&w, ger, template).fuel);
        assert!(
            (consumed as i128 * 100 - base as i128 * expected).abs() <= 20 * 24 * 100,
            "{tech:?}: native company/technology multiplier"
        );
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn experience_thresholds_affect_actual_land_battles_and_ai_assessment() {
    let Some((mut base, ger)) = world() else { return };
    let (pol, defender) = staged_battle(&mut base, ger, 0);
    let attacker = base.divisions.iter().find(|d| d.owner == ger && d.manual && d.next != NO_HOP).unwrap().id;
    base.divisions.retain(|d| d.id == attacker || d.id == defender);
    base.state_grid.weather.fill(WeatherCondition::Clear);
    let df = &base.st.defines;
    assert_eq!(df.unit_exp_levels, [0.1, 0.3, 0.75, 0.9]);
    assert_eq!(df.experience_combat_factor, 0.25);
    for (exp, expected) in [
        (0, 0.75),
        (999, 0.75),
        (1000, 1.0),
        (2999, 1.0),
        (3000, 1.25),
        (7499, 1.25),
        (7500, 1.5),
        (8999, 1.5),
        (9000, 1.75),
        (10000, 1.75),
    ] {
        assert_eq!(experience_multiplier(exp, &df.unit_exp_levels, df.experience_combat_factor), expected);
    }
    let mut damage = Vec::new();
    for exp in [0, 1000, 9000] {
        let mut w = base.clone();
        w.divisions.iter_mut().find(|d| d.id == attacker).unwrap().exp = exp;
        let d = w.divisions.iter().find(|d| d.id == attacker).unwrap();
        let power = combat::div_power(&w.countries.template_combat, &HashMap::new(), d, &w.st.defines).0;
        rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::testkit::steps::hours(&mut w));
        let lost = FULL - w.divisions.iter().find(|d| d.id == defender).unwrap().strength;
        assert_eq!(w.divisions.iter().find(|d| d.id == defender).unwrap().owner, pol);
        damage.push((power, lost));
    }
    assert!(damage[0].0 < damage[1].0 && damage[1].0 < damage[2].0, "AI strength: {damage:?}");
    assert!(damage[0].1 < damage[1].1 && damage[1].1 < damage[2].1, "actual battle losses: {damage:?}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn zero_suppression_templates_release_garrison_resources_and_leave_no_coverage() {
    let Some((mut w, ger)) = world() else { return };
    let pol = tag(&w, "POL");
    let t = DivisionTemplate { artillery_battalions: 9, ..Default::default() };
    assert_eq!(t.suppression_from(&w.st.unit_data), 0.0);
    w.training_state.templates[ger as usize].push(t);
    let index = (w.training_state.templates[ger as usize].len() - 1) as u8;
    w.occupation.garrison_template[ger as usize] = index;
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(ger));
    let state = (0..w.st.states.len())
        .find(|&i| {
            w.st.orig_owner[w.st.states[i].capital as usize] == pol
                && !aoww_core::sim::world_map_state::state_has_core(&w, CountryId(ger), i)
        })
        .unwrap();
    w.controller[w.st.states[state].capital as usize] = aoww_types::CountryId(ger);
    w.occupation.state_resistance_target[state] = 4000;
    w.occupation.garrison_manpower[ger as usize] = 1234;
    w.occupation.garrison_equipment[ger as usize][2] = 100;
    let before = (w.pools.manpower[ger as usize], w.equipment.stockpiles[ger as usize][2]);
    refresh_garrisons(&mut w);
    assert_eq!(w.occupation.garrison_manpower[ger as usize], 0);
    assert_eq!(w.occupation.garrison_equipment[ger as usize], [0; aoww_core::sim::KINDS]);
    assert_eq!(w.occupation.state_garrison_coverage[state], 0);
    assert_eq!(w.pools.manpower[ger as usize], before.0 + 1234);
    assert_eq!(w.equipment.stockpiles[ger as usize][2], before.1 + 100);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn engineer_and_signal_data_reach_entrenchment_and_planning_upkeep() {
    let Some((mut w, ger)) = world() else { return };
    w.research.researched[ger as usize].fill(false);
    let plain = add_template(&mut w, ger, &[]);
    let signal = add_template(&mut w, ger, &[5]);
    let combat = w.countries.template_combat[ger as usize][plain as usize].unwrap();
    // Engineer: its own 2 points plus 0.20 for each of nine light-infantry battalions.
    assert!((combat.entrenchment - 3.8).abs() < 1e-5, "{combat:?}");
    let loc = w.divisions.iter().find(|d| d.owner == ger).unwrap().loc;
    w.divisions.clear();
    for template in [plain, signal] {
        let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), loc, DivisionKind::Infantry, template);
        d.front = aoww_types::CountryId(tag(&w, "POL"));
        d.org = FULL;
        d.entrenchment = 250;
        w.divisions.push(d);
    }
    division_upkeep(&mut w);
    assert!(w.divisions[1].planning > w.divisions[0].planning, "signal initiative accelerates planning");
    assert_eq!(w.divisions[0].entrenchment, 33);
    let before = w.countries.template_combat[ger as usize][plain as usize].unwrap().entrenchment;
    research(&mut w, ger, &["tech_engineers2"]);
    assert!(w.countries.template_combat[ger as usize][plain as usize].unwrap().entrenchment > before, "engineer research upgrades the cap");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn category_morale_speed_initiative_and_flat_entrenchment_are_aggregated_per_battalion() {
    let Some((w, _)) = world() else { return };
    let mut units = w.st.unit_data.as_ref().clone();
    let category = "category_test_infantry";
    let infantry = units.sub_units.get_mut("infantry").unwrap();
    infantry.categories.push(category.to_owned());
    infantry.default_morale = 0.3;
    infantry.entrenchment = 0.0;
    infantry.maximum_speed = 0.0;
    infantry.initiative = 0.0;
    infantry.suppression = 1.5;
    let (block, warnings) = aoww_core::pdx::parse(
        r#"
        battalion_mult = { category = category_test_infantry default_morale = 0.5 maximum_speed = 0.5 suppression_factor = 0.2 }
        battalion_mult = { category = category_test_infantry add = yes default_morale = 0.05 maximum_speed = 0.1 entrenchment = 0.2 initiative = 0.03 suppression_factor = 0.2 }
    "#,
    );
    assert!(warnings.is_empty());
    let signal = units.sub_units.get_mut("signal_company").unwrap();
    signal.battalion_mult = aoww_core::units_data::BattalionMult::parse_all(&block);
    signal.default_morale = 0.3;
    signal.initiative = 0.1;
    let t = DivisionTemplate { infantry_battalions: 2, support_extra: 1 << 5, ..Default::default() };
    let combat = template_combat(&t, &aoww_core::equipment::Stats::default(), &units, |_| Default::default()).unwrap();
    assert!((combat.morale - 1.3 / 3.0).abs() < 1e-6);
    assert!((combat.speed_factor - 1.6).abs() < 1e-6);
    assert!((combat.entrenchment - 0.4).abs() < 1e-6);
    assert!((combat.initiative - 0.13).abs() < 1e-6);
    assert!((combat.suppression - 4.0).abs() < 1e-6);
    // Removing the company removes every category modifier, even with the same battalions.
    let plain = DivisionTemplate { support_extra: 0, ..t };
    let plain = template_combat(&plain, &aoww_core::equipment::Stats::default(), &units, |_| Default::default()).unwrap();
    assert_eq!(plain.speed_factor, 1.0);
    assert_eq!(plain.entrenchment, 0.0);
    assert_eq!(plain.initiative, 0.0);
    assert_eq!(plain.suppression, 3.0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn template_morale_and_speed_are_consumed_by_the_hourly_movement_path() {
    let Some((w, ger)) = world() else { return };
    let (at, to) = w
        .controller
        .iter()
        .enumerate()
        .filter(|&(_, &c)| c == ger)
        .find_map(|(p, _)| {
            w.st.map
                .neighbors(p)
                .iter()
                .copied()
                .find(|&q| w.controller[q as usize] == ger && w.st.land[q as usize] && combat::edge_length(&w.st, p as u32, q) > 20000)
                .map(|q| (p as u32, q))
        })
        .unwrap();
    let n = w.st.map.num_provinces();
    let infra = vec![5; n];
    let supply = vec![1000; n];
    let incoming = vec![0; n];
    let ratio = vec![1000; n];
    let field = vec![0; n];
    let rail = vec![0; n];
    let weather = vec![WeatherCondition::Clear; n];
    let mut tc = w.countries.template_combat[ger as usize][0].unwrap();
    tc.morale = 0.3;
    tc.speed_factor = 1.0;
    let step = |tc| {
        let mut d = w.divisions.iter().find(|d| d.owner == ger).copied().unwrap();
        d.loc = at;
        d.next = to;
        d.manual = true;
        d.org = FULL / 2;
        d.supply_lack = 0;
        d.progress_m = 0;
        aoww_core::testkit::scenarios::move_one_with_combat(
            &w.st,
            &infra,
            &w.controller,
            &supply,
            &incoming,
            &ratio,
            &field,
            &[],
            &rail,
            &w.wars,
            &[],
            &w.pools.fuel,
            &weather,
            &w.training_state.templates,
            &[],
            (0, 0),
            false,
            &mut d,
            Some(tc),
        );
        d
    };
    let plain = step(tc);
    // The march costs the same organisation whatever the recovery rate (HOURLY_ORG_MOVEMENT_IMPACT).
    let mut idle = tc;
    idle.morale = 0.0;
    let march_loss = FULL / 2 - step(idle).org;
    assert!(march_loss > 0);
    tc.morale = 0.6;
    tc.speed_factor = 2.0;
    let upgraded = step(tc);
    assert_eq!(plain.loc, at);
    assert_eq!(upgraded.loc, at);
    assert!(plain.org > FULL / 2 && plain.progress_m > 0);
    assert_eq!(upgraded.org - FULL / 2 + march_loss, (plain.org - FULL / 2 + march_loss) * 2);
    assert!((upgraded.progress_m - plain.progress_m * 2).abs() <= 1);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn maintenance_companies_raise_the_share_of_equipment_captured_from_a_fallen_division() {
    let Some((mut w, ger)) = world() else { return };
    let pol = tag(&w, "POL");
    let template = add_template(&mut w, ger, &[MAINTENANCE]);
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    let at = w.controller.iter().position(|&c| c == pol).unwrap() as u32;
    w.controller[at as usize] = aoww_types::CountryId(ger);
    let captured = |holder: u8| {
        let mut w = w.clone();
        w.divisions.retain(|d| d.loc != at);
        let mut fallen = aoww_core::testkit::equipment::new_division(&mut w, CountryId(pol), at, DivisionKind::Infantry, 0);
        fallen.strength = 40;
        w.divisions.push(fallen);
        let held = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), at, DivisionKind::Infantry, holder);
        w.divisions.push(held);
        let before = w.equipment.captured[ger as usize];
        let st = w.st.clone();
        capture_from_fallen(&mut w, &st);
        let after = w.equipment.captured[ger as usize];
        std::array::from_fn::<i64, KINDS, _>(|k| after[k] - before[k])
    };
    let (plain, maintained) = (captured(0), captured(template));
    let cost = w.training_state.templates[pol as usize][0].equipment_costs_from(&w.st.unit_data);
    for k in 0..aoww_core::sim::KINDS {
        // Vanilla base capture is zero; maintenance contributes five percent.
        let share = |per_mille: i64| cost[k] * 40 * per_mille / (FULL as i64 * 1000);
        assert_eq!(plain[k], share(0), "kind {k}");
        assert_eq!(maintained[k], share(50), "kind {k}");
    }
    assert!(maintained.iter().sum::<i64>() > plain.iter().sum::<i64>());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn military_police_raise_the_suppression_of_the_garrison_division() {
    let Some((mut w, ger)) = world() else { return };
    let pol = tag(&w, "POL");
    let template = add_template(&mut w, ger, &[MILITARY_POLICE]);
    w.occupation.garrison_template[ger as usize] = template;
    let state = (0..w.st.states.len())
        .find(|&i| {
            w.st.orig_owner[w.st.states[i].capital as usize] == pol
                && !aoww_core::sim::world_map_state::state_has_core(&w, CountryId(ger), i)
        })
        .unwrap();
    w.controller[w.st.states[state].capital as usize] = aoww_types::CountryId(ger);
    w.occupation.state_resistance_target[state] = 4000;
    w.pools.manpower[ger as usize] = 1 << 40;
    let committed = |with_police: bool| {
        let mut w = w.clone();
        if !with_police {
            w.countries.template_combat[ger as usize][template as usize].as_mut().unwrap().support.suppression = 0.0;
        }
        w.occupation.garrison_manpower[ger as usize] = 0;
        refresh_garrisons(&mut w);
        w.occupation.garrison_manpower[ger as usize]
    };
    let (plain, police) = (committed(false), committed(true));
    assert!(plain > 0 && police > 0);
    // The need falls by 1 / (1 + 0.20): the same resistance is suppressed with fewer divisions.
    assert!((police as f64 * 1.2 - plain as f64).abs() <= plain as f64 * 0.001 + 2.0, "{plain} -> {police}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_maintenance_company_lowers_the_equipment_lost_to_exercise_attrition() {
    let Some((mut w, ger)) = world() else { return };
    let template = add_template(&mut w, ger, &[MAINTENANCE]);
    let loc = w.divisions.iter().find(|d| d.owner == ger).unwrap().loc;
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), loc, DivisionKind::Infantry, template);
    let id = d.id;
    w.divisions.push(d);
    // The plan rounds with a daily dither, so add up many days.
    let total = |w: &mut World| -> f64 {
        (0..300)
            .map(|day| {
                w.day = day;
                plan_exercise_attrition(w, &[id]).iter().map(|&(_, _, _, lost)| lost as f64).sum::<f64>()
            })
            .sum()
    };
    let mut plain = w.clone();
    plain.countries.template_combat[ger as usize][template as usize].as_mut().unwrap().support.reliability = 0.0;
    let (with, without) = (total(&mut w), total(&mut plain));
    assert!(without > 0.0, "equipment is lost without the company");
    assert!(with < without, "{with} vs {without}");
}

fn combat_of(w: &World, t: &DivisionTemplate, soft_of: &str) -> TemplateCombat {
    let stats =
        |archetype: &str| aoww_core::equipment::Stats { soft_attack: if archetype == soft_of { 10.0 } else { 0.0 }, ..Default::default() };
    template_combat(t, &aoww_core::equipment::Stats::default(), &w.st.unit_data, stats).unwrap()
}

fn with_extras(mut t: DivisionTemplate, extras: &[usize]) -> DivisionTemplate {
    for &i in extras {
        t.support_extra |= 1 << i;
    }
    t
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_hospitals_battalion_mult_gives_the_infantry_battalions_more_strength() {
    let Some((w, _)) = world() else { return };
    let units = &w.st.unit_data;
    let plain = DivisionTemplate::standard_infantry();
    let medic = with_extras(plain.clone(), &[FIELD_HOSPITAL]);
    let hospital = units.get("field_hospital").unwrap();
    assert_eq!(hospital.battalion_mult.len(), 1, "max_strength + 10% on category_all_infantry");
    let infantry_hp: f32 = medic
        .sub_units()
        .iter()
        .filter_map(|&(name, n)| {
            units.get(name).filter(|u| u.categories.iter().any(|c| c == "category_all_infantry")).map(|u| u.max_strength * n as f32)
        })
        .sum();
    assert!(infantry_hp > 0.0);
    let diff = combat_of(&w, &medic, "").profile.hp - combat_of(&w, &plain, "").profile.hp;
    assert!(
        (diff - (hospital.max_strength + 0.10 * infantry_hp)).abs() < 1e-3,
        "{diff} vs {} + 10% of {infantry_hp}",
        hospital.max_strength
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_recon_companys_battalion_mult_raises_the_soft_attack_of_artillery_only() {
    let Some((w, _)) = world() else { return };
    let units = &w.st.unit_data;
    let plain = DivisionTemplate::standard_infantry();
    let mut scouted = plain.clone();
    scouted.recon = true;
    let recon = units.get("recon").unwrap();
    let mult = recon.battalion_mult.iter().find(|m| m.category == "category_artillery").expect("recon gives artillery soft attack");
    assert_eq!((mult.stats.soft_attack, mult.add), (0.10, false));
    // Only the artillery archetype has attack here: +10% of what the artillery battalions bring.
    let artillery: f32 = scouted
        .sub_units()
        .iter()
        .filter_map(|&(name, n)| {
            units.get(name).filter(|u| u.categories.iter().any(|c| c == "category_artillery")).map(|u| {
                10.0 * (1.0 + u.stat_mult.soft_attack) * u.need.keys().filter(|k| *k == "artillery_equipment").count() as f32 * n as f32
            })
        })
        .sum();
    assert!(artillery > 0.0);
    let diff = combat_of(&w, &scouted, "artillery_equipment").profile.soft_attack
        - combat_of(&w, &plain, "artillery_equipment").profile.soft_attack;
    assert!((diff - 0.10 * artillery).abs() < 1e-3, "{diff} vs {}", 0.10 * artillery);
    // Infantry battalions get nothing from it.
    let (share, flat) = units.battalion_bonus(units.get("infantry").unwrap(), &[(recon, 1)], &Default::default());
    assert_eq!((share.soft_attack, flat.soft_attack), (0.0, 0.0));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn motorized_military_police_add_their_suppression_factor_for_the_vehicle_infantry_in_the_division() {
    let Some((w, _)) = world() else { return };
    let units = &w.st.unit_data;
    // The plain military police carry it only as a division stat; the motorized ones also give each
    // vehicle infantry battalion +20% (mechanised and motorized units have the category).
    assert!(units.get("military_police").unwrap().battalion_mult.iter().all(|m| m.stats.suppression == 0.0));
    let motorized_mp = units.get("motorized_military_police").unwrap();
    let target = units.get("motorized").unwrap();
    assert!(target.categories.iter().any(|c| c == "category_vehicle_infantry"));
    let (share, flat) = units.battalion_bonus(target, &[(motorized_mp, 1)], &Default::default());
    assert_eq!((share.suppression, flat.suppression), (0.20, 0.0));
    let (infantry_share, _) = units.battalion_bonus(units.get("infantry").unwrap(), &[(motorized_mp, 1)], &Default::default());
    assert_eq!(infantry_share.suppression, 0.0, "plain infantry is not vehicle infantry");
    // Two companies double it; a technology's `battalion_mult` adds through the modifier map.
    assert_eq!(units.battalion_bonus(target, &[(motorized_mp, 2)], &Default::default()).0.suppression, 0.40);
    let mut mods = HashMap::new();
    let tech = |key: &str, stats: aoww_core::units_data::BattalionStats| {
        let defaults = aoww_core::units_data::SubUnitModifier::default();
        let m = aoww_core::units_data::SubUnitModifier { battalion: stats, ..defaults };
        (key.to_owned(), m)
    };
    let (key, m) = tech(
        &aoww_core::units_data::battalion_mult_key("motorized_military_police", "category_vehicle_infantry", false),
        aoww_core::units_data::BattalionStats { suppression: 0.1, ..Default::default() },
    );
    mods.insert(key, m);
    assert!((units.battalion_bonus(target, &[(motorized_mp, 1)], &mods).0.suppression - 0.30).abs() < 1e-6);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_technology_battalion_mult_reaches_only_the_companys_division() {
    let Some((mut w, ger)) = world() else { return };
    let tech = w.st.tech.get(w.st.tech.index("tech_maintenance_company3").unwrap()).unwrap();
    let key = aoww_core::units_data::battalion_mult_key("maintenance_company", "category_all_armor", true);
    assert_eq!(tech.sub_unit_modifiers[&key].battalion.equipment_capture, 0.01, "support.txt gives +1% capture per armoured battalion");
    w.research.researched[ger as usize].fill(false);
    let mut tanks = DivisionTemplate::standard_infantry();
    tanks.infantry_battalions = 3;
    tanks.tank_battalions = 6;
    tanks.tank_class = TankClass::Medium;
    tanks.support_extra = 1 << MAINTENANCE;
    let plain_tanks = DivisionTemplate { support_extra: 0, ..tanks.clone() };
    w.training_state.templates[ger as usize].extend([tanks.clone(), plain_tanks]);
    let (with, without) =
        ((w.training_state.templates[ger as usize].len() - 2) as u8, (w.training_state.templates[ger as usize].len() - 1) as u8);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(ger));
    let before = support(&w, ger, with).equipment_capture;
    research(&mut w, ger, &["tech_maintenance_company3"]);
    let after = support(&w, ger, with).equipment_capture;
    let units = &w.st.unit_data;
    let armour: u32 = tanks
        .sub_units()
        .iter()
        .filter_map(|&(name, n)| units.get(name).filter(|u| u.categories.iter().any(|c| c == "category_all_armor")).map(|_| n))
        .sum();
    let line: u32 = tanks.sub_units().iter().filter_map(|&(name, n)| units.get(name).filter(|u| !u.is_support).map(|_| n)).sum();
    assert!(armour >= 6);
    // The technology's own +5% on the company, and its 1% for each armoured battalion's share of the line.
    assert!((after - before - 0.01 * armour as f32 / line as f32).abs() < 1e-5, "{before} -> {after}");
    assert_eq!(support(&w, ger, without).equipment_capture, 0.0, "no company, no bonus");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn units_without_a_suppression_value_add_none_to_a_garrison() {
    let Some((w, _)) = world() else { return };
    let units = &w.st.unit_data;
    assert_eq!(units.get("infantry").unwrap().suppression, 1.5);
    for name in ["artillery", "engineer", "recon", "military_police", "field_hospital", "logistics_company"] {
        assert_eq!(units.get(name).unwrap().suppression, 0.0, "{name} names none in common/units");
    }
}

#[test]
fn river_palette_indices_map_to_small_and_large_rivers() {
    let d = aoww_core::defines::Defines::default();
    assert_eq!(d.river_class(None), None);
    assert_eq!(d.river_class(Some(0)), Some(0));
    assert_eq!(d.river_class(Some(6)), Some(0));
    assert_eq!(d.river_class(Some(7)), Some(1));
    assert_eq!(d.river_class(Some(11)), Some(1));
    assert_eq!(d.river_class(Some(12)), None);
    let mut map = aoww_core::testkit::grid_map(4, 2, 0);
    map.set_river_edges(vec![(1, 2, 3), (2, 3, 9)]);
    assert_eq!(map.river_index(2, 1), Some(3));
    assert_eq!(map.river_index(3, 2), Some(9));
    assert_eq!(map.river_index(1, 3), None);
    // The CSR-aligned lookup agrees with the search on every adjacency slot.
    for p in 0..map.num_provinces() {
        for (q, river) in map.neighbors_with_river(p) {
            assert_eq!(river, map.river_index(aoww_types::cast::to_u32(p), q), "{p}-{q}");
        }
    }
    assert!(map.neighbors_with_river(2).any(|(q, river)| q == 3 && river == Some(9)));
    assert!(map.neighbors_with_river(3).any(|(q, river)| q == 2 && river == Some(9)));
    assert!(map.neighbors_with_river(1).any(|(q, river)| q == 5 && river.is_none()));
    map.set_river_edges(Vec::new());
    assert!((0..map.num_provinces()).all(|p| map.neighbors_with_river(p).all(|(_, river)| river.is_none())));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn the_installed_map_has_small_and_large_river_borders() {
    let (w, _) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data required");
    let classes: Vec<_> = w.st.map.river_edges.iter().filter_map(|&(_, _, i)| w.st.defines.river_class(Some(i))).collect();
    assert!(classes.contains(&0) && classes.contains(&1), "{} river borders", classes.len());
    assert!(w.st.map.river_edges.windows(2).all(|e| (e[0].0, e[0].1) < (e[1].0, e[1].1)));
}
