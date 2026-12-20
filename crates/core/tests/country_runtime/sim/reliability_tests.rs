//! Division equipment reliability (`NMilitary.RELIABILITY_*`): organisation regain, organisation
//! lost on the march (`HOURLY_ORG_MOVEMENT_IMPACT`), the weather's toll and out-of-supply losses.
use super::Division;
use super::DivisionTemplate;
use super::FULL;
use super::NO_HOP;
use super::WarMode;
use super::WeatherCondition;
use super::World;
use aoww_sim_land::combat;

struct Harness {
    w: World,
    ger: u16,
    at: u32,
    to: u32,
}

fn harness() -> Option<Harness> {
    let (w, data) = crate::testkit::real_world(WarMode::None)?;
    let ger = data.tag("GER").unwrap();
    let (at, to) = w.controller.iter().enumerate().filter(|&(_, &c)| c == ger).find_map(|(p, _)| {
        w.st.map
            .neighbors(p)
            .iter()
            .copied()
            .find(|&q| w.controller[q as usize] == ger && w.st.land[q as usize] && combat::edge_length(&w.st, p as u32, q) > 20000)
            .map(|q| (p as u32, q))
    })?;
    Some(Harness { w, ger, at, to })
}

impl Harness {
    /// One hour of a division of Germany's first template with reliability `rel`.
    fn hour(&self, rel: f32, moving: bool, supply: u16, weather: WeatherCondition, progress: i32) -> Division {
        self.hours(rel, moving, supply, weather, progress, 1)
    }

    fn hours(&self, rel: f32, moving: bool, supply: u16, weather: WeatherCondition, progress: i32, hours: usize) -> Division {
        let w = &self.w;
        let n = w.st.map.num_provinces();
        let (infra, sup, incoming, field, rail) = (vec![5; n], vec![1000; n], vec![0; n], vec![0; n], vec![0; n]);
        let ratio = vec![supply; n];
        let weather = vec![weather; n];
        let mut tc = w.countries.template_combat[self.ger as usize][0].unwrap();
        tc.reliability = rel;
        let mut d = w.divisions.iter().find(|d| d.owner == self.ger).copied().unwrap();
        d.loc = self.at;
        d.next = if moving { self.to } else { NO_HOP };
        d.manual = true;
        d.org = FULL / 2;
        d.strength = FULL;
        d.supply_lack = 1000_u16.saturating_sub(supply);
        d.supply_grace_left = 0;
        d.progress_m = progress;
        for _ in 0..hours {
            aoww_core::sim::test_runtime::move_one_with_combat(
                &w.st,
                &infra,
                &w.controller,
                &sup,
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
        }
        d
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_reliability_defines_are_read_and_templates_carry_a_reliability() {
    let Some(h) = harness() else { return };
    let d = &h.w.st.defines;
    assert_eq!(
        (d.reliability_org_regain, d.reliability_org_moving, d.reliability_weather, d.hourly_org_movement_impact),
        (-0.3, -1.0, 3.0, -0.2)
    );
    let rel = h.w.countries.template_combat[h.ger as usize][0].unwrap().reliability;
    assert!((0.5..1.0).contains(&rel), "the average of the 1936 equipment: {rel}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_maintenance_company_raises_the_division_reliability() {
    let Some(mut h) = harness() else { return };
    let ger = h.ger as usize;
    let mut t = h.w.training_state.templates[ger][0].clone();
    let plain = h.w.countries.template_combat[ger][0].unwrap().reliability;
    t.support_extra |= 1 << DivisionTemplate::EXTRA_SUPPORT.iter().position(|&n| n == "maintenance_company").unwrap();
    h.w.training_state.templates[ger].push(t);
    aoww_core::sim::test_runtime::refresh_template_combat_of(&mut h.w, h.ger);
    let upkept = h.w.countries.template_combat[ger].last().unwrap().unwrap().reliability;
    assert!(upkept > plain, "{plain} -> {upkept}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn missing_reliability_slows_organisation_regain() {
    let Some(h) = harness() else { return };
    let (good, poor) = (h.hour(1.0, false, 1000, WeatherCondition::Clear, 0), h.hour(0.5, false, 1000, WeatherCondition::Clear, 0));
    let (gain_good, gain_poor) = (good.org - FULL / 2, poor.org - FULL / 2);
    assert!(gain_good > 0);
    // 1 + RELIABILITY_ORG_REGAIN x 0.5 = 0.85.
    assert!((gain_poor as f32 - gain_good as f32 * 0.85).abs() <= 1.0, "{gain_good} -> {gain_poor}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn an_army_on_the_march_loses_organisation_and_more_when_unreliable() {
    let Some(h) = harness() else { return };
    let still = h.hour(1.0, false, 1000, WeatherCondition::Clear, 0);
    let marching = h.hour(1.0, true, 1000, WeatherCondition::Clear, 0);
    let worn = h.hour(0.5, true, 1000, WeatherCondition::Clear, 0);
    let worn_still = h.hour(0.5, false, 1000, WeatherCondition::Clear, 0);
    let loss = still.org - marching.org;
    let max_org = h.w.countries.template_combat[h.ger as usize][0].unwrap().profile.org;
    assert_eq!(loss, (0.2 / max_org * FULL as f32).round() as i32, "HOURLY_ORG_MOVEMENT_IMPACT points of the maximum");
    // 1 - RELIABILITY_ORG_MOVING x 0.5 = 1.5 times the loss.
    assert_eq!(worn_still.org - worn.org, (0.2 * 1.5 / max_org * FULL as f32).round() as i32);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn unreliable_equipment_suffers_more_from_the_weather_and_less_is_saved_out_of_supply() {
    let Some(h) = harness() else { return };
    // Crossing into the next province in deep snow costs strength once.
    let edge = combat::edge_length(&h.w.st, h.at, h.to);
    let snow = |rel| FULL - h.hour(rel, true, 1000, WeatherCondition::DeepSnow, edge).strength;
    let (good, poor) = (snow(1.0), snow(0.5));
    let base = h.w.st.defines.march_attrition_deep_snow;
    assert_eq!(good, base);
    assert_eq!(poor, (base as f32 * 2.5).round() as i32, "1 + RELIABILITY_WEATHER x 0.5");
    // Out of supply, equipment losses are scaled down by reliability.
    let cut = |rel| FULL - h.hours(rel, false, 0, WeatherCondition::Clear, 0, 100).strength;
    assert!(cut(0.5) > cut(0.9), "{} vs {}", cut(0.5), cut(0.9));
    assert_eq!(cut(1.0), 0, "fully reliable equipment does not break down");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn fractional_supply_losses_accumulate_across_hours() {
    let Some(h) = harness() else { return };
    let d = h.hours(0.8, false, 0, WeatherCondition::Clear, 0, 100);
    assert_eq!(FULL - d.strength, 20, "80% reliability retains one fifth of the loss, rather than zero");
    assert_eq!(d.supply_attrition_carry, 0);
    let half = h.hours(0.8, false, 0, WeatherCondition::Clear, 0, 3);
    assert_eq!(half.strength, FULL);
    assert_eq!(half.supply_attrition_carry, 600_000);
}

#[test]
fn world_saves_and_checksums_include_supply_loss_remainders() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some(mut h) = harness() else { return };
    let before = crate::sim::world_day::checksum(&h.w);
    h.w.divisions[0].supply_attrition_carry = 600_000;
    assert_ne!(before, crate::sim::world_day::checksum(&h.w));
    let mut writer = crate::save::Bin::writer();
    writer.header(&mut crate::save::Header::default());
    aoww_core::testkit::steps::state_all(&mut h.w, &mut writer);
    let mut reader = crate::save::Bin::reader(writer.written().unwrap());
    reader.header(&mut crate::save::Header::default());
    let mut loaded = h.w.clone();
    loaded.divisions[0].supply_attrition_carry = 0;
    aoww_core::testkit::steps::state_all(&mut loaded, &mut reader);
    reader.done().unwrap();
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&h.w));
    assert_eq!(loaded.divisions[0].supply_attrition_carry, 600_000);
}
