//! Air and naval training missions. v152 air_training settles physical fuel,
//! national/wing XP and daily replay gates; training fleets earn national navy
//! experience below and individual ship XP on the shared naval hourly cursor.
//! Training wings also have more accidents. See docs/air.md and
//! docs/navy.md.
use crate::NavalAirHost;
use crate::air_training::prepare_air_flights_day;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::CountryId;
use aoww_world::types::NavalMission;
use aoww_world::{Bin, World};

/// Daily country experience from training:
/// - air: `NAir.AIR_WING_COUNTRY_XP_FROM_TRAINING_FACTOR` × `AIR_WING_XP_TRAINING_MISSION_GAIN_DAILY`
///   × the planes that fly × (1 + `air_training_xp_gain_factor`);
/// - navy, the formula the `NNavy` defines spell out: min(`TRAINING_MAX_DAILY_COUNTRY_EXP` ×
///   ratio, `TRAINING_DAILY_COUNTRY_EXP_FACTOR` × (`_SHIP_RATIO_FACTOR` × training ships ÷ ships
///   + `_MANPOWER_FACTOR` × training crews + `_MANPOWER_RATIO_FACTOR` × training crews ÷ ships)),
///     the ratio being training ships ÷ ships, × (1 + `experience_gain_navy_factor`).
///
/// The air factors' combination is an engine estimate.
pub fn tick_training_missions(w: &mut World, host: &dyn NavalAirHost) {
    prepare_air_flights_day(w, host);
    if !w.naval.fleet_registry.fleets.iter().any(|f| f.mission == NavalMission::Training && f.mission_efficiency > 0) {
        return;
    }
    // Per country: (training ships, their crews, all live ships).
    let mut navy = vec![(0.0f64, 0.0f64, 0.0f64); w.st.n_countries];
    for ship in w.naval.runtime.active_ships() {
        if let Some(x) = navy.get_mut(ship.owner as usize) {
            x.2 += 1.0;
        }
    }
    for f in w.naval.fleet_registry.fleets.iter().filter(|f| f.mission == NavalMission::Training && f.mission_efficiency > 0) {
        let Some(&fid) = w.naval.fleets.get(&f.id) else { continue };
        let Some(record) = w.naval.runtime.fleet(fid) else { continue };
        for ship in record.members.iter().filter_map(|&id| w.naval.runtime.ship(ShipId(id))).filter(|s| {
            s.fleet == Some(fid) && s.status == ShipStatus::Available && s.hp / s.hp_max >= w.st.defines.navy_ship_experience.min_strength
        }) {
            if let Ok(design) = crate::naval_construction::designs::resolve_naval_service_design(w, ship)
                && let Some(x) = navy.get_mut(f.owner as usize)
            {
                x.0 += 1.0;
                x.1 += design.stats.manpower.max(0.0) as f64;
            }
        }
    }
    let d = &w.st.defines;
    let navy: Vec<f64> = navy
        .into_iter()
        .map(|(training, crews, ships)| {
            if training <= 0.0 || ships <= 0.0 {
                return 0.0;
            }
            let ratio = training / ships;
            (d.navy_training_max_daily as f64 * ratio).min(
                d.navy_training_country_xp as f64
                    * (d.navy_training_ship_ratio_xp as f64 * ratio
                        + d.navy_training_manpower_xp as f64 * crews
                        + d.navy_training_manpower_ratio_xp as f64 * crews / ships),
            )
        })
        .collect();
    for c in 0..w.st.n_countries {
        if w.alive.get(c) != Some(&true) {
            continue;
        }
        let Some(&m) = w.countries.country_mods.get(c) else {
            continue;
        };
        if let Some(&navy_xp) = navy.get(c)
            && navy_xp > 0.0
        {
            host.add_branch_experience(
                w,
                CountryId(aoww_types::cast::to_u16(c)),
                false,
                navy_xp * (1.0 + m.navy_experience_factor as f64).max(0.0),
            );
        }
    }
}

/// The interpolated division count of exercise experience.
pub fn state_army_training_divisions(w: &mut World, b: &mut Bin) {
    let n = w.st.n_countries;
    b.vec_len(&mut w.experience.army_training_divisions, n);
    if w.experience.army_training_divisions.iter().any(|&v| v < 0) {
        b.fail("invalid exercise division count");
    }
}
