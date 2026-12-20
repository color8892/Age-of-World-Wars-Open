use crate::sim::Division;
use crate::sim::FULL;
use crate::sim::NO_HOP;
use crate::sim::NONE;
use crate::sim::RAIL_LAND;
use crate::sim::WarMode;
use crate::sim::WeatherCondition;
use crate::sim::World;
use aoww_core::testkit::scenarios::province_modifier_values;
use std::sync::Arc;

fn setup() -> (World, u32, u32) {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let (at, to) = w
        .controller
        .iter()
        .enumerate()
        .filter(|&(_, &c)| c == 0)
        .find_map(|(p, _)| {
            w.st.map.neighbors(p).iter().copied().find(|&q| w.controller[q as usize] == 0 && w.st.land[q as usize]).map(|q| (p as u32, q))
        })
        .unwrap();
    let st = Arc::get_mut(&mut w.st).unwrap();
    let intel = Arc::get_mut(&mut st.intel_data).unwrap();
    intel.static_modifiers.insert("backend_slow".into(), vec![("army_speed_factor".into(), -0.5)]);
    intel.static_modifiers.insert("backend_block".into(), vec![("army_speed_factor".into(), -1.0)]);
    w.logistics.rail_connected.fill(0);
    (w, at, to)
}

fn march(w: &World, at: u32, to: u32, rail: &[u8]) -> Division {
    let n = w.st.map.num_provinces();
    let mut d = w.divisions.iter().find(|d| d.owner == 0).copied().unwrap();
    d.loc = at;
    d.next = to;
    d.manual = true;
    d.org = FULL;
    d.progress_m = 0;
    d.supply_lack = 0;
    let speed = province_modifier_values(w, "army_speed_factor");
    aoww_core::sim::test_runtime::move_one_with_province_modifiers(
        &w.st,
        &vec![5; n],
        &w.controller,
        &vec![1000; n],
        &vec![0; n],
        &vec![1000; n],
        &vec![0; n],
        &[],
        rail,
        &w.wars,
        &[],
        &w.pools.fuel,
        &vec![WeatherCondition::Clear; n],
        &w.training_state.templates,
        &[],
        (0, 0),
        false,
        &mut d,
        None,
        &speed,
    );
    d
}

#[test]
fn backend_rules_batch_province_speed_affects_marching_and_survives_save() {
    let (mut w, at, to) = setup();
    let plain = march(&w, at, to, &w.logistics.rail_connected);
    assert!(plain.progress_m > 0 && plain.loc == at);
    let text = format!("add_province_modifier = {{ province = {to} static_modifiers = {{ backend_slow }} }}");
    let (parsed, _) = crate::pdx::parse(&text);
    crate::script::effect_dispatch::run_effects(&mut w, &crate::pdx::Script::from_block(&parsed, &Default::default()), 0);
    let slowed = march(&w, at, to, &w.logistics.rail_connected);
    assert!((slowed.progress_m * 2 - plain.progress_m).abs() <= 1);
    // The destination's modifier applies, an unrelated province does not.
    aoww_core::testkit::scenarios::change_province_modifier(&mut w, to, "backend_slow", false);
    aoww_core::testkit::scenarios::change_province_modifier(&mut w, at, "backend_slow", true);
    assert_eq!(march(&w, at, to, &w.logistics.rail_connected).progress_m, plain.progress_m);
    aoww_core::testkit::scenarios::change_province_modifier(&mut w, to, "backend_slow", true);
    let bytes = crate::testkit::encode_world(&w).unwrap();
    let (mut loaded, _, _) = setup();
    crate::testkit::decode_world(&mut loaded, bytes).unwrap();
    assert_eq!(march(&loaded, at, to, &loaded.logistics.rail_connected).progress_m, slowed.progress_m);
    // Strategic redeployment uses its own speed and is unaffected by the marching modifier.
    let rail = vec![RAIL_LAND; w.st.map.num_provinces()];
    let rail_slowed = march(&w, at, to, &rail);
    aoww_core::testkit::scenarios::change_province_modifier(&mut w, to, "backend_slow", false);
    assert_eq!(march(&w, at, to, &rail).progress_m, rail_slowed.progress_m);
}

#[test]
fn backend_rules_batch_province_speed_is_used_by_the_daily_runtime() {
    let (mut w, at, to) = setup();
    let mut d = w.divisions.iter().find(|d| d.owner == 0).copied().unwrap();
    d.loc = at;
    d.org = FULL;
    d.next = to;
    d.manual = true;
    d.progress_m = 0;
    d.order = NO_HOP;
    d.front = aoww_types::CountryId(NONE);
    w.divisions = vec![d];
    aoww_core::testkit::scenarios::change_province_modifier(&mut w, to, "backend_block", true);
    aoww_core::testkit::steps::hours(&mut w);
    assert_eq!((w.divisions[0].loc, w.divisions[0].progress_m), (at, 0));
    aoww_core::testkit::scenarios::change_province_modifier(&mut w, to, "backend_block", false);
    aoww_core::testkit::steps::hours(&mut w);
    assert!(w.divisions[0].loc != at || w.divisions[0].progress_m > 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn backend_rules_batch_real_province_speed_has_static_data() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let (name, value) =
        w.st.intel_data
            .static_modifiers
            .iter()
            .find_map(|(name, values)| {
                values.iter().find(|(key, value)| key == "army_speed_factor" && *value != 0.0).map(|(_, value)| (name.clone(), *value))
            })
            .expect("installed province speed modifiers");
    let p = w.divisions[0].loc;
    assert!(aoww_core::testkit::scenarios::change_province_modifier(&mut w, p, &name, true));
    assert_eq!(province_modifier_values(&w, "army_speed_factor"), vec![(p, value)]);
}
