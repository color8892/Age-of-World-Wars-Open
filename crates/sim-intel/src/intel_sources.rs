//! Actual combat/captive intelligence pools; native daily aggregation and decay.
//! The pool records, settlement and gain formulas live in `aoww_intel::sources`;
//! this adapter supplies liveness, country modifiers, captives and radar.
//! Radar uses the existing approximate station centers/ranges, and no hidden ship IDs.
use crate::IntelHost;
use crate::intel_visibility::country_intel_modifier;
use crate::operative_recruitment::operative_modifier;
use aoww_intel::sources;
pub use aoww_intel::sources::MICRO;
use aoww_save::Bin;
use aoww_types::CountryId;
use aoww_types::rng::{self, Stream};
use aoww_world::{World, radar_range, state_holder};
use std::collections::{BTreeMap, BTreeSet};

fn intel_source_pair(w: &World, observer: u16, target: u16) -> bool {
    observer != target && w.alive.get(observer as usize) == Some(&true) && w.alive.get(target as usize) == Some(&true)
}

pub fn add_source_intel(w: &mut World, observer: u16, target: u16, source: u8, gain: [f64; 4]) {
    if !intel_source_pair(w, observer, target) {
        return;
    }
    sources::add(&mut w.intel.source_pools, observer, target, source, gain, w.day, &w.st.intel_data.visibility.sources.pools);
}

fn intel_coefficient(w: &World, key: &str) -> f64 {
    w.st.intel_data.visibility.sources.coefficients.get(key).copied().unwrap_or(0.0)
}

pub fn record_land_combat_intel(
    host: &dyn IntelHost,
    w: &mut World,
    observer: u16,
    target: u16,
    committed: u32,
    reserve: u32,
    retreating: u32,
    planes: u32,
    recon: f64,
) {
    if !recon.is_finite() || recon < 0.0 {
        return;
    }
    let Some(factor) = country_intel_modifier(host, w, CountryId(observer), "intel_from_combat_factor") else {
        return;
    };
    let (army, air) = sources::land_combat_gain(|k| intel_coefficient(w, k), committed, reserve, retreating, planes, recon);
    let scale = (1.0 + factor).max(0.0);
    add_source_intel(w, observer, target, sources::LAND_COMBAT, [0.0, army * scale, 0.0, air * scale]);
}

/// Additional actual retreats from the movement phase. The accepted battle
/// frontage already contributes PER_INSTANCE, so this channel adds only
/// the explicitly documented per-retreating-division term.
pub fn settle_land_retreat_intel(host: &dyn IntelHost, w: &mut World, mut receipts: Vec<(u32, u32, u16, u16, u16, u32)>) {
    receipts.sort_unstable();
    receipts.dedup();
    let mut counts = BTreeMap::<(u32, u32, u16, u16, u16), BTreeSet<u32>>::new();
    for (hour, province, observer, target, belligerent, division) in receipts {
        if (hour as u64) < w.day as u64 * 24
            || hour as u64 > w.day as u64 * 24 + 24
            || province as usize >= w.controller.len()
            || !intel_source_pair(w, observer, target)
            || !w.wars.at_war(observer, belligerent)
        {
            continue;
        }
        counts.entry((hour, province, observer, target, belligerent)).or_default().insert(division);
    }
    for ((_, _, observer, target, _), divisions) in counts {
        let Some(factor) = country_intel_modifier(host, w, CountryId(observer), "intel_from_combat_factor") else {
            continue;
        };
        let c = &w.st.intel_data.visibility.sources.coefficients;
        let gain = divisions.len() as f64
            * c.get("LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_RETREATING_DIVISIONS").copied().unwrap_or(0.0)
            * c.get("LAND_COMBAT_ARMY_INTEL_FACTOR").copied().unwrap_or(0.0)
            * (1.0 + factor).max(0.0);
        add_source_intel(w, observer, target, 0, [0.0, gain, 0.0, 0.0]);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn record_naval_combat_intel(
    host: &dyn IntelHost,
    w: &mut World,
    observer: u16,
    target: u16,
    submarines: u32,
    screens: u32,
    capitals: u32,
    internal_planes: u32,
    external_planes: u32,
    trade_convoys: u32,
    transfer_convoys: u32,
) {
    let Some(factor) = country_intel_modifier(host, w, CountryId(observer), "intel_from_combat_factor") else {
        return;
    };
    let gain = sources::naval_combat_gain(
        |k| intel_coefficient(w, k),
        submarines,
        screens,
        capitals,
        internal_planes,
        external_planes,
        trade_convoys,
        transfer_convoys,
    );
    add_source_intel(w, observer, target, sources::NAVAL_COMBAT, gain.map(|v| v * (1.0 + factor).max(0.0)));
}

pub fn record_air_combat_intel(host: &dyn IntelHost, w: &mut World, observer: u16, target: u16, planes: u32) {
    if planes == 0 {
        return;
    }
    let Some(factor) = country_intel_modifier(host, w, CountryId(observer), "intel_from_combat_factor") else {
        return;
    };
    let air = sources::air_combat_gain(|k| intel_coefficient(w, k), planes) * (1.0 + factor).max(0.0);
    add_source_intel(w, observer, target, sources::AIR_COMBAT, [0.0, 0.0, 0.0, air]);
}

/// Extra actual aircraft participating in an accepted naval engagement.
/// The ship hook already supplies PER_INSTANCE, so do not award it twice.
pub fn record_naval_air_intel(host: &dyn IntelHost, w: &mut World, observer: u16, target: u16, internal: u32, external: u32) {
    if internal as u64 + external as u64 == 0 {
        return;
    }
    let Some(factor) = country_intel_modifier(host, w, CountryId(observer), "intel_from_combat_factor") else {
        return;
    };
    let (navy, air) = sources::naval_air_gain(|k| intel_coefficient(w, k), internal, external);
    add_source_intel(w, observer, target, sources::NAVAL_COMBAT, [0.0, 0.0, navy, air].map(|n| n * (1.0 + factor).max(0.0)));
}

pub fn tick_intel_source_pools(host: &dyn IntelHost, w: &mut World) {
    let captives = w
        .people
        .agency
        .iter()
        .enumerate()
        .flat_map(|(owner, a)| {
            a.iter().flat_map(move |a| {
                a.operatives.iter().filter_map(move |op| {
                    op.captured
                        .filter(|&c| c != aoww_types::cast::to_u16(owner) && op.days_left > 0)
                        .map(|captor| (captor, aoww_types::cast::to_u16(owner), op.slot, op.identity))
                })
            })
        })
        .collect::<Vec<_>>();
    for (captor, owner, slot, identity) in captives {
        if sources::captive_settled(&w.intel.source_pools, captor, owner, w.day) {
            continue;
        }
        let Some(factor) = country_intel_modifier(host, w, CountryId(captor), "intel_from_operatives_factor") else {
            continue;
        };
        let extraction = (1.0 + operative_modifier(w, CountryId(owner), slot, "enemy_operative_intel_extraction_rate")).max(0.0);
        let r = &w.st.intel_data.visibility.sources;
        // Native specifies a randomized factor, without its RNG stream.
        // Stable per-captive/day sampling is the documented engine estimate.
        let roll =
            rng::unit(Stream::IntelSources, &[u64::from(w.day), captor as u64, owner as u64, slot as u64, identity.unwrap_or(u64::MAX)]);
        let random = r.captured_factor[0] + roll * (r.captured_factor[1] - r.captured_factor[0]);
        add_source_intel(w, captor, owner, 3, r.captured_yield.map(|v| v * random * (1.0 + factor).max(0.0) * extraction));
    }
    let alive = &w.alive;
    sources::tick(&mut w.intel.source_pools, w.day, &w.st.intel_data.visibility.sources.pools, |c| alive.get(c as usize) == Some(&true));
}

pub fn source_intel_levels(w: &World, observer: u16, target: u16, source: u8) -> [f64; 4] {
    let Some(&rule) = w.st.intel_data.visibility.sources.pools.get(source as usize) else {
        return [0.0; 4];
    };
    sources::levels(&w.intel.source_pools, observer, target, source, rule, w.day)
}

pub fn radar_intel_levels(host: &dyn IntelHost, w: &World, observer: u16, target: u16) -> [f64; 4] {
    if !intel_source_pair(w, observer, target) {
        return [0.0; 4];
    }
    let r = &w.st.intel_data.visibility.sources;
    let cap = w.st.buildings.defs.get("radar_station").map_or(6.0, |d| d.state_max.max(1) as f64);
    let stations = w
        .buildings
        .state_radar
        .iter()
        .enumerate()
        .filter_map(|(s, &level)| {
            // Each faction member contributes its own radar through the native
            // nonrecursive alliance share; borrowing peers' stations here doubles it.
            if level == 0 || state_holder(w, s) != observer {
                return None;
            }
            host.radar_state_center(w, s)
                .map(|center| (center, radar_range(level, &w.st.defines), (level as f64 / cap * r.radar_level_factor).min(1.0)))
        })
        .collect::<Vec<_>>();
    if stations.is_empty() {
        return [0.0; 4];
    }
    let provinces =
        w.controller.iter().enumerate().filter(|&(p, &ctrl)| ctrl == target && w.st.is_land(p)).map(|(p, _)| p).collect::<Vec<_>>();
    if provinces.is_empty() {
        return [0.0; 4];
    }
    let width = w.st.map.width.max(1) as f64;
    let mut efficiency = 0.0;
    for p in provinces.iter().copied() {
        let Some(&(x, y)) = w.st.map.centroid.get(p) else {
            continue;
        };
        let mut covered = stations
            .iter()
            .filter_map(|&((rx, ry), range, value)| {
                let dx = (x as f64 - rx).abs().rem_euclid(width);
                (dx.min(width - dx).hypot(y as f64 - ry) <= range).then_some(value)
            })
            .collect::<Vec<_>>();
        covered.sort_by(|a, b| b.total_cmp(a));
        efficiency += covered
            .into_iter()
            .enumerate()
            .map(|(rank, v)| v * r.radar_stacking.powi(aoww_types::cast::to_i32(rank)))
            .sum::<f64>()
            .min(1.0);
    }
    // Only the documented country-coverage term has an unambiguous denominator.
    // Covered-land station normalization and sea convoy/ship distribution stay open.
    std::array::from_fn(|i| {
        (r.radar_country_coverage.get(i).copied().unwrap_or(0.0) * efficiency / provinces.len() as f64)
            .min(r.radar_maximums.get(i).copied().unwrap_or(0.0))
    })
}

pub fn clear_intel_source_country(w: &mut World, owner: CountryId) {
    sources::clear_country(&mut w.intel.source_pools, owner.raw());
}

pub fn state_intel_sources(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.intel.source_pools);
    if b.is_err() {
        return;
    }
    if !sources::is_valid(&w.intel.source_pools, w.st.n_countries, w.day, &w.st.intel_data.visibility.sources.pools) {
        b.fail("invalid combat/captive intelligence source identity or daily pool");
    }
}
