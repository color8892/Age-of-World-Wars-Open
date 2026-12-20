//! Pure map palette queries; no window, texture or GPU dependencies.

use crate::view::{MapMode, Snapshot};
use aoww_data::map::ProvKind;
use aoww_world::{NONE, Static};
use rayon::prelude::{IntoParallelIterator, ParallelIterator};

const SEA: u32 = 0x1d3b57;
const LAKE: u32 = 0x2f5f86;
const WASTELAND: u32 = 0x6b6b6b;
pub const BACKGROUND: u32 = 0x0c1520;

pub fn rgb(c: [u8; 3]) -> u32 {
    (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
}

pub fn scale(c: u32, num: u32, den: u32) -> u32 {
    let ch = |s: u32| (((c >> s) & 0xff) * num / den).min(255) << s;
    ch(16) | ch(8) | ch(0)
}

fn terrain_color(t: &str) -> u32 {
    match t {
        "plains" => 0xb5b56a,
        "forest" => 0x3f7a3a,
        "hills" => 0x9c8a5a,
        "mountain" => 0x7d6e62,
        "marsh" => 0x5f8a7a,
        "jungle" => 0x2b5e2a,
        "desert" => 0xd8c38a,
        "urban" => 0x9a9a9a,
        _ => WASTELAND,
    }
}

/// Supply map colour like the game's: green where supply covers the troops
/// there, through yellow, to red where it falls short. Empty provinces show
/// whether they could supply a small stack (two divisions of 1.0).
fn supply_color(snap: &Snapshot, p: usize) -> u32 {
    let ratio = if snap.supply_demand.get(p).copied().unwrap_or(0) > 0 {
        snap.supply_ratio.get(p).copied().unwrap_or(1000).min(1000) as u32
    } else {
        aoww_types::cast::to_u32((snap.supply.get(p).copied().unwrap_or(0).max(0) * 1000 / 200).min(1000))
    };
    let lerp = |a: u32, b: u32, t: u32| -> u32 {
        let ch = |s: u32| ((((a >> s) & 0xff) * (1000 - t) + ((b >> s) & 0xff) * t) / 1000) << s;
        ch(16) | ch(8) | ch(0)
    };
    const RED: u32 = 0xb4302a;
    const YELLOW: u32 = 0xd8b33c;
    const GREEN: u32 = 0x4f9a3a;
    if ratio < 500 { lerp(RED, YELLOW, ratio * 2) } else { lerp(YELLOW, GREEN, (ratio - 500) * 2) }
}

pub fn blend_color(a: u32, b: u32, t: u32) -> u32 {
    let t = t.min(1000);
    let ch = |s: u32| ((((a >> s) & 0xff) * (1000 - t) + ((b >> s) & 0xff) * t) / 1000) << s;
    ch(16) | ch(8) | ch(0)
}

fn live_color(st: &Static, snap: &Snapshot, country: u16) -> Option<[u8; 3]> {
    snap.country_colors.get(country as usize).or_else(|| st.country_color.get(country as usize)).copied()
}

fn zone_color(st: &Static, snap: &Snapshot, zone: Option<(u16, u16)>) -> u32 {
    let Some((country, share)) = zone else { return 0x50555b };
    let Some(color) = live_color(st, snap, country) else { return 0x50555b };
    blend_color(0x555b62, rgb(color), 350 + (share as u32).min(1000) * 650 / 1000)
}

pub fn province_colors(st: &Static, snap: &Snapshot, mode: MapMode) -> Vec<u32> {
    let map = &st.map;
    let mut province_state = vec![usize::MAX; map.num_provinces()];
    if matches!(mode, MapMode::Resistance | MapMode::Compliance | MapMode::Resources | MapMode::Infrastructure) {
        for (index, state) in st.states.iter().enumerate() {
            for &province in &state.provinces {
                if let Some(slot) = province_state.get_mut(province as usize) {
                    *slot = index;
                }
            }
        }
    }
    (0..map.num_provinces())
        .into_par_iter()
        .map(|p| {
            let Some(def) = map.defs.get(p) else {
                return 0x62686a;
            };
            match def.kind {
                ProvKind::Sea => {
                    return match mode {
                        MapMode::Naval => zone_color(
                            st,
                            snap,
                            st.prov_sea_zone.get(p).and_then(|&z| snap.zone_naval_supremacy.get(z as usize)).copied().flatten(),
                        ),
                        MapMode::Air => zone_color(
                            st,
                            snap,
                            st.prov_air_zone.get(p).and_then(|&z| snap.zone_air_superiority.get(z as usize)).copied().flatten(),
                        ),
                        _ => SEA,
                    };
                }
                ProvKind::Lake => return LAKE,
                ProvKind::Unknown => return BACKGROUND,
                ProvKind::Land => {}
            }
            let c = snap.controller.get(p).copied().unwrap_or(NONE);
            match mode {
                MapMode::Political => {
                    if c == NONE {
                        WASTELAND
                    } else {
                        rgb(live_color(st, snap, c).unwrap_or([128; 3]))
                    }
                }
                MapMode::Supply => {
                    if c == NONE {
                        WASTELAND
                    } else {
                        supply_color(snap, p)
                    }
                }
                MapMode::Terrain => terrain_color(&def.terrain),
                MapMode::Naval => {
                    if c == NONE {
                        WASTELAND
                    } else {
                        scale(rgb(live_color(st, snap, c).unwrap_or([128; 3])), 1, 3)
                    }
                }
                MapMode::Air => zone_color(
                    st,
                    snap,
                    st.prov_air_zone.get(p).and_then(|&z| snap.zone_air_superiority.get(z as usize)).copied().flatten(),
                ),
                MapMode::Resistance | MapMode::Compliance => {
                    let s = province_state.get(p).copied().unwrap_or(usize::MAX);
                    if s == usize::MAX || c == NONE || st.orig_owner.get(p).copied() == Some(aoww_types::CountryId(c)) {
                        0x62686a
                    } else {
                        if mode == MapMode::Resistance {
                            let resistance = snap.state_resistance.get(s).copied().unwrap_or(0) as u32;
                            blend_color(0x657969, 0xc5342d, resistance / 10)
                        } else {
                            let compliance = snap.state_compliance.get(s).copied().unwrap_or(0) as u32;
                            blend_color(0xa4322b, 0x4fa14f, compliance / 10)
                        }
                    }
                }
                MapMode::Resources => {
                    let s = province_state.get(p).copied().unwrap_or(usize::MAX);
                    let amount = snap
                        .state_resource_totals
                        .get(s)
                        .copied()
                        .unwrap_or_else(|| st.states.get(s).map_or(0, |s| s.resources.iter().sum::<i32>().max(0)));
                    blend_color(0x4b5053, 0xd8c35a, aoww_types::cast::to_u32(amount.max(0)).saturating_mul(20).min(1000))
                }
                MapMode::Infrastructure => {
                    let s = province_state.get(p).copied().unwrap_or(usize::MAX);
                    let level = st.states.get(s).map_or(0, |s| s.infra.clamp(0, 5));
                    blend_color(0xa84b3b, 0x4fa14f, (aoww_types::cast::to_u32(level) * 200).min(1000))
                }
                MapMode::Radar => 0x50555b, // observer-specific coverage is supplied by query::app
                MapMode::Factions => {
                    let leader = snap.faction_leader.get(c as usize).copied().flatten();
                    leader.and_then(|l| live_color(st, snap, l)).map_or(0x62686a, rgb)
                }
            }
        })
        .collect()
}
