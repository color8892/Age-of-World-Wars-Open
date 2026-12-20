//! Narrow application queries for maps, focus, alerts, selection and diagnostics.

pub use crate::model::selection::{
    army_count, army_exercising, army_group_count, army_plan_executing, army_removal, battle_plan_lines, commander_candidate,
    directive_power_available, focus_id, held_states, marshal_candidate, operative_candidate_name, plan_border_enemy, plan_border_pairs,
    plan_target, province_controllers, selected_army_exercise, selected_plan_ids, simulation_day, state_capital, state_held_by,
    state_owned_and_held_by, supply_hub_positions,
};
use crate::view::app::{
    ActiveFocusView, ArmyAddition, ArmyGroupJoin, BattlePlanForecastView, BattlePlanLineView, FocusPanelView, GeneralAppointment,
    HubMotorizationPreview, MapBuildingPreview, RailwayBuildPreview,
};
use crate::view::{MapMode, Snapshot};
use aoww_types::CountryId;
use aoww_types::NONE;
use aoww_world::World;
use rayon::prelude::{IndexedParallelIterator, IntoParallelIterator, ParallelIterator};

pub fn naval_shore_sources(bindings: &crate::Bindings, w: &World, owner: u16) -> Vec<crate::view::navy::NavalShoreSourceView> {
    aoww_sim_naval_air::naval_shore::naval_shore_snapshot(w, bindings.naval_air, aoww_world::military_hour(w))
        .sources
        .into_iter()
        .filter(|s| s.owner == owner)
        .map(|s| crate::view::navy::NavalShoreSourceView {
            ship: s.ship,
            fleet: s.fleet,
            province: s.province,
            heavy: s.heavy,
            light: s.light,
            raw_fraction: s.power,
        })
        .collect()
}
pub fn simulation_date(w: &World) -> (u32, u32, u32) {
    aoww_world::date_of(w.day)
}
pub fn plans_through(w: &World, owner: u16, province: u32) -> Vec<u32> {
    aoww_sim_land::battle_plan::plans_through(w, CountryId(owner), province)
}

/// Catalog tree selected by the live country, independently of snapshot progress.
pub fn focus_tree(w: &World, owner: u16) -> Option<&aoww_data::focus::FocusTree> {
    w.focus.tree.get(owner as usize).copied().flatten().and_then(|tree| w.st.focus.trees.get(tree))
}

pub fn focus_selection_error(w: &World, owner: u16) -> Option<&str> {
    aoww_world::inspection::focus_selection_error(w, CountryId(owner))
}

/// A copied editable template draft, absent when the owner's slot does not exist.
pub fn division_template(w: &World, owner: u16, index: u8) -> Option<aoww_world::state::division_template::DivisionTemplate> {
    w.training_state.templates.get(owner as usize).and_then(|templates| templates.get(index as usize)).cloned()
}

pub fn armor_retool_line(w: &World, owner: u16) -> Option<u32> {
    w.production
        .production_lines
        .get(owner as usize)?
        .iter()
        .find(|line| line.equipment_type == aoww_logistics::equipment_types::EquipmentType::Tanks)
        .map(|line| line.id)
}

/// Screenshot previews use the original relevant-first list without release candidates.
pub fn diplomacy_preview_countries(w: &World, snap: &Snapshot, owner: u16) -> Vec<u16> {
    crate::query::government::diplomacy_list_order(snap, owner, &w.st.major)
}

/// Immutable event telemetry, in the append order used by the tension window.
pub fn tension_history(w: &World) -> &[aoww_diplomacy::tension::TensionEntry] {
    &w.statecraft.world_tension.tension_log
}

/// Visible occupation laws and current selection; titles are localised by the app.
pub fn occupation_law_choices(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    occupied: Option<u16>,
) -> Vec<crate::view::app::OccupationLawChoice> {
    if owner as usize >= w.st.n_countries {
        return Vec::new();
    }
    let selected = occupied.map_or_else(
        || w.occupation.default_occupation_law.get(owner as usize).copied().unwrap_or(0),
        |country| aoww_sim_politics::occupation::occupation_law_for(w, owner, country),
    );
    let mut choices =
        w.st.occupation_laws
            .laws
            .iter()
            .enumerate()
            .filter_map(|(index, law)| {
                let id = u16::try_from(index).ok()?;
                (aoww_sim_politics::occupation_rules::occupation_law_visible(w, bindings.politics, CountryId(owner), id) == Some(true))
                    .then(|| {
                        (
                            law.order,
                            index,
                            crate::view::app::OccupationLawChoice {
                                index,
                                name_key: law.id.clone(),
                                selected: index == selected as usize,
                                error: aoww_sim_politics::occupation_rules::occupation_law_check(
                                    w,
                                    bindings.politics,
                                    aoww_types::CountryId(owner),
                                    occupied,
                                    id,
                                )
                                .map_err(aoww_commands::CommandError::from)
                                .err()
                                .map(|error| error.to_string()),
                            },
                        )
                    })
            })
            .collect::<Vec<_>>();
    choices.sort_by_key(|(order, index, _)| (*order, *index));
    choices.into_iter().map(|(_, _, choice)| choice).collect()
}

/// Read-only geometry/catalog access for projection and texture construction.
pub fn map_geometry(w: &World) -> &aoww_data::map::MapData {
    &w.st.map
}

/// Per-province overlay colours, R in the low byte and strength in alpha.
pub fn province_colors(bindings: &crate::Bindings, w: &World, snap: &Snapshot, player: u16, mode: MapMode) -> Vec<u32> {
    let rgb = crate::map_colors::province_colors(&w.st, snap, mode);
    // The simulation already derives coverage from live friendly stations.
    // It exposes only the observer's own air-zone coverage, never enemy stations.
    let radar = if mode == MapMode::Radar && w.alive.get(player as usize) == Some(&true) {
        (0..w.st.num_air_zones)
            .map(|z| aoww_sim_naval_air::air_defense::radar_coverage(w, bindings.naval_air, CountryId(player), aoww_types::cast::to_u16(z)))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let pack = |c: u32, a: u32| ((c >> 16) & 0xff) | (((c >> 8) & 0xff) << 8) | ((c & 0xff) << 16) | (a << 24);
    let observer_alive = w.alive.get(player as usize) == Some(&true);
    let zone_colours = if matches!(mode, MapMode::Air | MapMode::Naval) {
        let levels = zone_intel_levels(bindings, w, player);
        let n = if mode == MapMode::Air { w.st.num_air_zones } else { w.st.num_sea_zones };
        // Finish all scripted intel reads before sharing the immutable levels.
        // The indexed collection must keep each colour at its zone ID.
        (0..n)
            .into_par_iter()
            .with_min_len(4)
            .map(|zone| {
                let view = if mode == MapMode::Air {
                    air_zone_projection(bindings, w, player, aoww_types::cast::to_u16(zone), &levels)
                } else {
                    naval_zone_projection(bindings, w, player, aoww_types::cast::to_u16(zone), &levels)
                };
                let country =
                    view.activity_countries.iter().copied().find(|&c| c == player).or_else(|| view.activity_countries.first().copied());
                country
                    .map(|c| {
                        let [r, g, b] = aoww_world::inspection::country_color(w, CountryId(c));
                        crate::map_colors::scale((r as u32) << 16 | (g as u32) << 8 | b as u32, 2, 3)
                    })
                    .unwrap_or(0x50555b)
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let own_contact_provs = if observer_alive && mode == MapMode::Supply {
        let mut has_own = vec![false; rgb.len()];
        for u in &snap.units {
            if u.owner == player
                && u.strength > 0
                && let Some(slot) = has_own.get_mut(u.loc as usize)
            {
                *slot = true;
            }
        }
        Some(has_own)
    } else {
        None
    };
    (0..rgb.len())
        .into_par_iter()
        .map(|p| {
            if mode == MapMode::Radar {
                let coverage = w.st.prov_air_zone.get(p).and_then(|&z| radar.get(z as usize)).copied();
                return coverage
                    .map(|v| {
                        let n = aoww_types::cast::f64_to_u32((v.clamp(0.0, 1.0) * 1000.0).round());
                        pack(crate::map_colors::blend_color(0x50555b, 0x4bc9a0, n), 255)
                    })
                    .unwrap_or(0);
            }
            // Raw supremacy palettes contain exact national totals in their blend
            // ratio. Show guarded activity at a fixed colour strength instead;
            // unresolved zones retain no hidden RGB under a transparent alpha.
            if matches!(mode, MapMode::Air) || matches!(mode, MapMode::Naval) && !w.st.is_land(p) {
                let zone = if mode == MapMode::Air { w.st.prov_air_zone.get(p) } else { w.st.prov_sea_zone.get(p) };
                return pack(zone.and_then(|&z| zone_colours.get(z as usize)).copied().unwrap_or(0x50555b), 220);
            }
            if matches!(mode, MapMode::Supply | MapMode::Resistance | MapMode::Compliance | MapMode::Resources | MapMode::Infrastructure)
                && (!observer_alive || snap.controller.get(p).copied() != Some(player))
            {
                let own_contact = own_contact_provs.as_ref().is_some_and(|has_own| has_own.get(p).copied().unwrap_or(false));
                if w.st.is_land(p) && !own_contact {
                    return pack(0x50555b, 255);
                }
            }
            let rgb_p = rgb.get(p).copied().unwrap_or(0);
            if !w.st.is_land(p) {
                return if matches!(mode, MapMode::Naval | MapMode::Air)
                    && w.st.map.defs.get(p).is_some_and(|d| d.kind == aoww_data::map::ProvKind::Sea)
                {
                    pack(rgb_p, 220)
                } else {
                    0
                };
            }
            let owned = snap.controller.get(p).is_some_and(|&c| c != NONE);
            let owner = snap.occupied_from.get(p).copied().unwrap_or(NONE);
            match mode {
                MapMode::Terrain => 0,
                MapMode::Political if owner != NONE => {
                    let [r, g, b] = aoww_world::inspection::country_color(w, CountryId(owner));
                    pack((r as u32) << 16 | (g as u32) << 8 | b as u32, 255)
                }
                MapMode::Political if owned => pack(rgb_p, 255),
                MapMode::Political => pack(rgb_p, 128),
                _ => pack(rgb_p, 255),
            }
        })
        .collect()
}

fn zone_intel_levels(bindings: &crate::Bindings, w: &World, observer: u16) -> Vec<[f64; 4]> {
    (0..aoww_types::cast::to_u16(w.st.n_countries))
        .map(|target| {
            let intel = aoww_sim_intel::intel_visibility::country_intel(bindings.intel, w, observer, target);
            std::array::from_fn(|i| {
                if intel.modifier_valid.get(i).copied().unwrap_or(false) {
                    intel.levels.get(i).copied().unwrap_or(f64::NAN)
                } else {
                    f64::NAN
                }
            })
        })
        .collect()
}
/// Native air mission-array order differs from the runtime enum's discriminants.
fn native_air_mission(mission: aoww_world::types::AirMission) -> Option<usize> {
    use aoww_world::types::AirMission::*;
    Some(match mission {
        None => return Option::None,
        AirSuperiority => 0,
        CloseAirSupport => 1,
        Interception => 2,
        StrategicBombing => 3,
        NavalStrike => 4,
        NavalKamikaze => 7,
        PortStrike => 8,
        LogisticsStrike => 9,
        AirSupply => 10,
        Training => 11,
        NavalMineLaying => 12,
        NavalMineSweeping => 13,
        Recon => 14,
        NavalPatrol => 15,
    })
}
fn positive_count(count: &aoww_intel::visibility::IntelCount) -> bool {
    matches!(count,aoww_intel::visibility::IntelCount::Exact(n) if *n>0)
        || matches!(count,aoww_intel::visibility::IntelCount::Range {lower,..} if *lower>0)
}
fn air_zone_projection(
    bindings: &crate::Bindings,
    w: &World,
    observer: u16,
    zone: u16,
    levels: &[[f64; 4]],
) -> crate::view::app::ZoneIntelView {
    use crate::view::app::{ZoneIntelView, ZoneMissionIntel};
    use aoww_intel::visibility::IntelCount;
    use aoww_world::types::AirMission;
    let mut view = ZoneIntelView { zone, ..Default::default() };
    if zone as usize >= w.st.num_air_zones || w.alive.get(observer as usize) != Some(&true) {
        return view;
    }
    let mut counts = std::collections::BTreeMap::<(u16, u8), u64>::new();
    for wing in &w.air.wings {
        if wing.owner == observer {
            let base_zone = if let Some(ship) = aoww_sim_naval_air::carrier_aircraft::carrier_air_wing_ship(w, wing.id) {
                aoww_sim_naval_air::carrier_aircraft::carrier_location(w, bindings.naval_air, ship)
                    .and_then(|loc| w.st.prov_air_zone.get(loc.province as usize).copied())
            } else {
                w.st.state_air_zone.get(wing.base_state as usize).copied()
            };
            if base_zone == Some(zone) {
                view.own_based_planes = view.own_based_planes.saturating_add(wing.count as u64);
            }
        }
        if wing.target_zone != Some(zone) || wing.mission == AirMission::None {
            continue;
        }
        *counts.entry((wing.owner, wing.mission as u8)).or_default() += wing.count as u64;
        if wing.owner == observer {
            view.own_assigned_planes = view.own_assigned_planes.saturating_add(wing.count as u64);
        }
    }
    let missions = [
        AirMission::AirSuperiority,
        AirMission::CloseAirSupport,
        AirMission::Interception,
        AirMission::StrategicBombing,
        AirMission::NavalStrike,
        AirMission::NavalKamikaze,
        AirMission::PortStrike,
        AirMission::LogisticsStrike,
        AirMission::AirSupply,
        AirMission::Training,
        AirMission::Recon,
        AirMission::NavalPatrol,
    ];
    for target in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if w.alive.get(target as usize) != Some(&true) {
            continue;
        }
        for mission in missions {
            let actual = counts.get(&(target, mission as u8)).copied().unwrap_or(0);
            let count = if target == observer {
                IntelCount::Exact(actual)
            } else {
                native_air_mission(mission).map_or(IntelCount::Unknown, |native_mission| {
                    w.st.intel_data.visibility.air_mission_count(
                        native_mission,
                        levels.get(target as usize).map_or(f64::NAN, |a| a[3]),
                        actual,
                    )
                })
            };
            if positive_count(&count) {
                view.activity_countries.push(target);
            }
            // Emit each allowed mission, including zero. Filtering foreign rows
            // by the private actual count would leak presence below exact intel.
            if !matches!(count, IntelCount::Unknown) {
                view.mission_counts.push(ZoneMissionIntel { owner: target, mission: mission as u8, count });
            }
        }
    }
    if view.own_based_planes > 0 || view.own_assigned_planes > 0 {
        view.activity_countries.push(observer);
    }
    view.activity_countries.sort_unstable();
    view.activity_countries.dedup();
    view
}
/// Actual own assignments and native per-mission foreign count guards. These do
/// not claim flight payment, contacts, or a precise air-superiority percentage.
#[cfg(feature = "test-support")]
pub fn air_zone_intel(bindings: &crate::Bindings, w: &World, observer: u16, zone: u16) -> crate::view::app::ZoneIntelView {
    air_zone_projection(bindings, w, observer, zone, &zone_intel_levels(bindings, w, observer))
}
fn naval_zone_projection(
    bindings: &crate::Bindings,
    w: &World,
    observer: u16,
    zone: u16,
    levels: &[[f64; 4]],
) -> crate::view::app::ZoneIntelView {
    use crate::view::app::{ZoneIntelView, ZoneMissionIntel};
    use aoww_intel::visibility::IntelCategory;
    use aoww_intel::visibility::IntelCount;
    use aoww_world::types::NavalMission;
    let mut view = ZoneIntelView { zone, ..Default::default() };
    if zone as usize >= w.st.num_sea_zones || w.alive.get(observer as usize) != Some(&true) {
        return view;
    }
    let mut missions = std::collections::BTreeMap::<(u16, u8), u64>::new();
    for fleet in &w.naval.fleet_registry.fleets {
        let ships = fleet.capitals as u64 + fleet.screens as u64 + fleet.submarines as u64;
        if ships == 0 {
            continue;
        }
        if fleet.owner == observer
            && (fleet.target_zone.is_none() || matches!(fleet.mission, NavalMission::Hold | NavalMission::Training))
            && w.st.coastal_sea_zone.get(fleet.base_prov as usize).copied() == Some(zone)
        {
            // Only this owner's base zone needs a count of unnamed members.
            // Named ships use their individual physical location below.
            let named = w.naval.fleets.get(&fleet.id).map_or(0, |runtime| {
                w.naval
                    .runtime
                    .active_ships()
                    .filter(|ship| ship.owner == observer && ship.fleet == Some(*runtime) && ship.hp > 0.0)
                    .count() as u64
            });
            view.own_based_ships = view.own_based_ships.saturating_add(ships.saturating_sub(named));
        }
        if fleet.target_zone != Some(zone) || fleet.mission == NavalMission::Hold {
            continue;
        }
        *missions.entry((fleet.owner, fleet.mission as u8)).or_default() += 1;
        if fleet.owner == observer {
            view.own_assigned_ships = view.own_assigned_ships.saturating_add(ships);
        }
    }
    for ship in w.naval.runtime.active_ships().filter(|s| s.owner == observer && s.hp > 0.0) {
        if aoww_sim_naval_air::naval_physical_ports::named_ship_physical_port(w, ship.id.0)
            .and_then(|port| w.st.coastal_sea_zone.get(port as usize).copied())
            == Some(zone)
        {
            view.own_based_ships = view.own_based_ships.saturating_add(1);
        }
    }
    let rules = &w.st.intel_data.visibility;
    for ((target, mission), actual) in missions {
        if w.alive.get(target as usize) != Some(&true) {
            continue;
        }
        let l = levels.get(target as usize).copied().unwrap_or([f64::NAN; 4]);
        if target == observer || rules.visible("NAVY_MAPICON_MISSION_COUNT_INTEL_MIN", IntelCategory::Navy, l) {
            let count = if target == observer || rules.visible("NAVY_MAPICON_MISSION_COUNT_INTEL_MAX", IntelCategory::Navy, l) {
                IntelCount::Exact(actual)
            } else {
                IntelCount::Unknown
            };
            // Native permits the assigned mission at 50%, but specifies no
            // fuzzy-count amplitude before the 80% exact endpoint.
            view.mission_counts.push(ZoneMissionIntel { owner: target, mission, count });
            view.activity_countries.push(target);
        }
    }
    let hour = aoww_world::military_hour(w);
    for spot in w.naval.air_recon_spots.iter().filter(|s| {
        s.observer == observer && s.zone == zone && aoww_sim_naval_air::naval_air_recon::naval_recon_visible(w, bindings.naval_air, s, hour)
    }) {
        view.observed_ships.push(spot.ship);
        view.activity_countries.push(spot.target);
    }
    if view.own_based_ships > 0 || view.own_assigned_ships > 0 {
        view.activity_countries.push(observer);
    }
    view.observed_ships.sort_unstable();
    view.observed_ships.dedup();
    view.activity_countries.sort_unstable();
    view.activity_countries.dedup();
    view
}
/// Paid individual sightings do not expose other ships in the same taskforce.
#[cfg(feature = "test-support")]
pub fn naval_zone_intel(bindings: &crate::Bindings, w: &World, observer: u16, zone: u16) -> crate::view::app::ZoneIntelView {
    naval_zone_projection(bindings, w, observer, zone, &zone_intel_levels(bindings, w, observer))
}

/// Occupier colours for diagonal political-map stripes.
pub fn stripe_colors(w: &World, snap: &Snapshot, mode: MapMode) -> Vec<u32> {
    (0..snap.controller.len())
        .map(|p| {
            let occupied = snap.occupied_from.get(p).is_some_and(|&o| o != NONE);
            if mode != MapMode::Political || !occupied || !w.st.is_land(p) {
                return 0;
            }
            let [r, g, b] = aoww_world::inspection::country_color(w, CountryId(snap.controller.get(p).copied().unwrap_or(NONE)));
            r as u32 | (g as u32) << 8 | (b as u32) << 16 | 255 << 24
        })
        .collect()
}

pub use crate::model::map_alerts::province_flags;

pub fn focus_panel<'a>(bindings: &crate::Bindings, w: &'a World, snap: &'a Snapshot, player: u16) -> Option<FocusPanelView<'a>> {
    let tree = w.st.focus.trees.get(w.focus.tree.get(player as usize).copied().flatten()?)?;
    Some(FocusPanelView {
        bypass: (0..tree.focuses.len())
            .map(|f| (bindings.can_bypass_focus)(w, CountryId(player), aoww_types::cast::to_u16(f)).is_ok())
            .collect(),
        tree,
        done: snap.focus_done.get(player as usize).map_or(&[], Vec::as_slice),
        current: snap.focus_current.get(player as usize).copied().flatten(),
        allowed: snap.focus_allowed.get(player as usize).map_or(&[], Vec::as_slice),
    })
}

/// A foreign focus inspection contains no blocked current-focus ID or progress.
/// Own-country focus_panel retains its edit permissions and complete catalog.
#[cfg(feature = "test-support")]
pub fn foreign_focus_intel(
    bindings: &crate::Bindings,
    w: &World,
    observer: u16,
    target: u16,
) -> crate::view::government::ForeignFocusIntel {
    use crate::view::government::ForeignFocusIntel;
    let caps = aoww_sim_intel::intel_visibility::country_intel_capabilities(bindings.intel, w, observer, target);
    let Some(tree) = w.focus.tree.get(target as usize).copied().flatten().and_then(|i| w.st.focus.trees.get(i)) else {
        return ForeignFocusIntel::default();
    };
    let current = w.focus.current.get(target as usize).copied().flatten();
    ForeignFocusIntel {
        tree: caps.focus_tree.then(|| tree.id.clone()),
        completed: caps.focus_tree.then(|| {
            w.focus
                .done
                .get(target as usize)
                .into_iter()
                .flatten()
                .enumerate()
                .filter(|(_, done)| **done)
                .filter_map(|(i, _)| tree.focuses.get(i).map(|f| f.id.clone()))
                .collect()
        }),
        current: caps.current_focus.then(|| current.and_then(|(i, _)| tree.focuses.get(i as usize).map(|f| f.id.clone()))).flatten(),
        progress_days: caps.focus_progress.then(|| current.map(|(_, days)| days)).flatten(),
    }
}

pub fn active_focus(bindings: &crate::Bindings, w: &World, snap: &Snapshot, player: u16) -> Option<ActiveFocusView> {
    let focus = focus_panel(bindings, w, snap, player)?;
    let (index, progress) = focus.current?;
    let f = focus.tree.focuses.get(index as usize)?;
    Some(ActiveFocusView { name_key: f.id.clone(), icon_key: f.icon.clone(), days_left: f.days.saturating_sub(progress) })
}

pub use crate::model::map_alerts::alerts;

pub fn next_available_medal(bindings: &crate::Bindings, w: &World, owner: u16, division: u32) -> Option<u16> {
    aoww_sim_politics::country_overview::available_medals(w, bindings.politics, CountryId(owner))
        .into_iter()
        .map(|(m, _)| m)
        .find(|&m| !aoww_sim_politics::country_overview::division_has_medal(w, division, m))
}

pub fn hub_motorization(w: &World, owner: u16, province: u32) -> Option<HubMotorizationPreview> {
    let p = province as usize;
    if aoww_world::supply_hub_level(w, aoww_types::cast::to_u32(p)) == 0 {
        return None;
    }
    let current = if w.logistics.hub_motorization_owner.get(p).copied() == Some(owner) {
        w.logistics.hub_motorization.get(p).copied().unwrap_or(0).min(aoww_world::HUB_MOTORIZATION_LEVELS)
    } else {
        0
    };
    let next_level = (current + 1) % (aoww_world::HUB_MOTORIZATION_LEVELS + 1);
    let cost_delta = aoww_sim_economy::hub_trucks::hub_motorization_truck_cost(next_level, &w.st.defines)
        - aoww_sim_economy::hub_trucks::hub_motorization_truck_cost(current, &w.st.defines);
    let trucks = w
        .equipment
        .stockpiles
        .get(owner as usize)
        .and_then(|s| s.get(aoww_logistics::equipment_types::EquipmentType::Motorized as usize))
        .copied()
        .unwrap_or(0);
    Some(HubMotorizationPreview { next_level, cost_delta, trucks, affordable: cost_delta <= 0 || trucks >= cost_delta })
}

pub fn railway_start_allowed(bindings: &crate::Bindings, w: &World, owner: u16, province: u32) -> bool {
    let controller = w.controller.get(province as usize).copied().unwrap_or(aoww_types::CountryId(NONE));
    controller != NONE && aoww_sim_economy::supply::railway::railway_build_allowed(w, bindings.economy, owner, province, controller.raw())
}

/// None means no route, zero projects means the selected route is already full.
pub fn railway_build(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    start: u32,
    target: u32,
    maximum: bool,
) -> Option<RailwayBuildPreview> {
    let path = aoww_sim_economy::supply::railway::railway_build_route(w, bindings.economy, owner, start, target)?;
    let levels = if maximum { w.st.defines.max_railway_level } else { 1 };
    let projects = path
        .windows(2)
        .filter_map(|pair| pair.first().zip(pair.get(1)))
        .map(|(&a, &b)| aoww_sim_economy::supply::railway::railway_queueable_levels(w, bindings.economy, owner, a, b).min(levels) as usize)
        .sum();
    Some(RailwayBuildPreview { levels, projects })
}

pub fn map_building(
    bindings: &crate::Bindings,
    w: &World,
    data: &dyn aoww_data::world_data::ScenarioCatalog,
    owner: u16,
    province: u32,
    kind: aoww_country::ai::BuildingKind,
) -> MapBuildingPreview {
    let Some(state) = data.states().iter().position(|s| s.provinces.contains(&province)) else {
        return MapBuildingPreview::NoState;
    };
    if !(bindings.master_build_allowed)(w, owner, aoww_types::cast::to_u32(state)) {
        return MapBuildingPreview::NotAllowed;
    }
    MapBuildingPreview::Available {
        state: aoww_types::cast::to_u32(state),
        levels: (bindings.queueable_levels)(w, owner, aoww_types::cast::to_u32(state), province, kind),
    }
}

pub fn army_addition(w: &World, player: u16, army_id: u32, selected: &[u32]) -> ArmyAddition {
    let Some(army) = w.army_command.armies.iter().find(|a| a.owner == player && a.id == army_id) else {
        return ArmyAddition::MissingArmy;
    };
    if selected.is_empty() {
        return ArmyAddition::EmptySelection;
    }
    let eligible: Vec<u32> = selected.iter().copied().filter(|id| w.divisions.iter().any(|d| d.owner == player && d.id == *id)).collect();
    if eligible.is_empty() {
        return ArmyAddition::NoEligibleDivisions;
    }
    let added = eligible.iter().filter(|id| !army.divisions.contains(id)).count();
    if added == 0 {
        return ArmyAddition::AlreadyMembers;
    }
    let after = army.divisions.len() + added;
    if let Some(capacity) = aoww_world::inspection::army_division_capacity(w, army.general)
        && after > capacity
    {
        return ArmyAddition::Capacity { after, capacity, added };
    }
    ArmyAddition::Ready { divisions: eligible, added }
}

pub fn army_group_join(w: &World, player: u16, army_id: u32, group_id: u32) -> ArmyGroupJoin {
    if !w.army_command.armies.iter().any(|a| a.id == army_id && a.owner == player) {
        return ArmyGroupJoin::MissingArmy;
    }
    let Some(group) = w.army_command.army_groups.iter().find(|g| g.id == group_id && g.owner == player) else {
        return ArmyGroupJoin::Rejected;
    };
    if group.armies.contains(&army_id) {
        return ArmyGroupJoin::AlreadyMember;
    }
    if !aoww_world::inspection::army_group_capacity(w).is_none_or(|cap| group.armies.len() < cap) {
        return ArmyGroupJoin::Rejected;
    }
    ArmyGroupJoin::Ready
}

pub fn general_appointment(w: &World, player: u16, army_id: u32, character: u32) -> GeneralAppointment {
    let current = w.army_command.armies.iter().find(|a| a.id == army_id && a.owner == player).map(|a| a.divisions.len());
    if !commander_candidate(w, player, character, false) || current.is_none() {
        return GeneralAppointment::Invalid;
    }
    if let (Some(current), Some(capacity)) = (current, aoww_world::inspection::army_division_capacity(w, Some(character)))
        && current > capacity
    {
        return GeneralAppointment::Capacity { current, capacity };
    }
    GeneralAppointment::Ready
}

pub fn battle_plan_forecasts(w: &World, player: u16, hover: u32, all: bool) -> Vec<BattlePlanForecastView> {
    w.army_command
        .battle_plans
        .iter()
        .filter(|p| p.owner == player && p.kind.is_advance())
        .filter_map(|p| {
            let root = aoww_sim_land::battle_plan::plan_root(w, p.id)?;
            if !(all || p.path.contains(&hover) || root.path.contains(&hover)) {
                return None;
            }
            Some(BattlePlanForecastView {
                root_path: root.path.clone(),
                layers: aoww_sim_land::battle_plan::plan_forecast(w, CountryId(player), p.id).into_iter().map(|s| s.provinces).collect(),
            })
        })
        .collect()
}

/// Stable targeted-offer status key used by diagnostic JSON and GUI localisation.
pub fn targeted_offer_status(offer: &aoww_sim_politics::targeted_decision_frontend::TargetedOffer) -> &'static str {
    use aoww_sim_politics::targeted_decision_runtime::TargetedIssue as I;
    use aoww_sim_politics::targeted_decision_runtime::TargetedVerdict as V;
    if offer.target.is_none() {
        return "ENGINE_TARGETED_NO_TARGET";
    }
    if offer.verdict == V::Allowed {
        return "ENGINE_TARGETED_READY";
    }
    if offer.issues.contains(&I::AlreadyActive) {
        return "ENGINE_TARGETED_ACTIVE";
    }
    if offer.issues.iter().any(|i| matches!(i, I::CooldownActive { .. })) {
        return "ENGINE_TARGETED_COOLING";
    }
    if offer.issues.contains(&I::InsufficientPower) {
        return "ENGINE_TARGETED_NO_POWER";
    }
    if offer.verdict == V::Unknown {
        return "ENGINE_TARGETED_UNKNOWN";
    }
    "ENGINE_TARGETED_REJECTED"
}

/// Exact world.snapshot diagnostic payload, evaluated against the published World/snapshot pair.
pub fn automation_world_state(bindings: &crate::Bindings, w: &World, snap: &Snapshot, player: u16) -> serde_json::Value {
    use serde_json::json;
    let p = player as usize;
    let tree = w.focus.tree.get(p).copied().flatten().and_then(|t| w.st.focus.trees.get(t));
    json!({
        "focus_tree":tree.map(|t| &t.id),
        "focus_selection_error":focus_selection_error(w, player),
        "focus_current":w.focus.current.get(p).copied().flatten().and_then(|(i,progress)|tree.and_then(|t|t.focuses.get(i as usize)).map(|f|json!({"id":f.id,"index":i,"progress":progress}))),
        "focus_completed":tree.map(|t|t.focuses.iter().enumerate().filter(|(i,_)|w.focus.done.get(p).and_then(|d|d.get(*i)).copied().unwrap_or(false)).map(|(_,f)|&f.id).collect::<Vec<_>>()).unwrap_or_default(),
        "country":w.st.tags.get(p),"checksum":format!("{:016x}",(bindings.checksum)(w)),"air_xp":w.air.experience.get(p).copied().unwrap_or(0),
        "air_recon":crate::query::government::air_recon_rows(bindings, w,player).into_iter().map(|r|json!({"target":r.appearance.original_tag,
            "levels":r.levels,"observed_provinces":r.provinces,"observed_fleets":r.fleets,
            "observed_ships":r.ships.iter().map(|s|json!({"ship":s.ship,"zone":s.zone,"fleet":(s.fleet!=0).then_some(s.fleet),"observed_hour":s.observed_hour,"quality":s.quality})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "air_wings":w.air.wings.iter().filter(|a|a.owner==player).map(|a|{let mut row=json!({"id":a.id,"count":a.count,"role":format!("{:?}",a.wing_type),
            "experience":aoww_sim_naval_air::air_training::air_wing_xp(w, bindings.naval_air, a.id),"experience_level":aoww_sim_naval_air::air_training::air_wing_level(w, bindings.naval_air, a.id),"training_max":w.st.defines.air_wing_training_max,
            "region_recovery":crate::query::air_recovery::wing(w,player,a.id),
            "training_fuel_estimate":(a.mission==aoww_world::types::AirMission::Training).then(||aoww_sim_naval_air::air_training::air_mission_fuel(w, bindings.naval_air, a,aoww_sim_naval_air::air_operations::air_mission_assessment(w, bindings.naval_air, a).sorties)).flatten(),
            "training_fuel_used":w.air.wing_flights.iter().find(|r|r.wing==a.id&&r.mission==aoww_world::types::AirMission::Training).map(|r|r.fuel_used),
            "training_settled_day":w.air.wing_flights.iter().find(|r|r.wing==a.id&&r.mission==aoww_world::types::AirMission::Training).and_then(|r|r.last_day),
            "mission_fuel_estimate":(a.wing_type!=aoww_world::types::AirWingType::Transport&&a.mission!=aoww_world::types::AirMission::None)
                .then(||aoww_sim_naval_air::air_training::air_mission_fuel(w, bindings.naval_air, a,aoww_sim_naval_air::air_operations::air_mission_assessment(w, bindings.naval_air, a).sorties)).flatten(),
            "mission_fuel_used":w.air.wing_flights.iter().find(|r|r.wing==a.id&&r.last_day.is_some()).map(|r|r.fuel_used),
            "flight_settled_day":w.air.wing_flights.iter().find(|r|r.wing==a.id).and_then(|r|r.last_day),
            "flight_settled_mission":w.air.wing_flights.iter().find(|r|r.wing==a.id&&r.last_day.is_some()).map(|r|format!("{:?}",r.mission)),
            "fuel_shortfall":w.air.wing_flights.iter().find(|r|r.wing==a.id&&r.last_day==Some(w.day)).is_some_and(|r|r.fuel_shortfall),
            "completion_day":w.air.wing_flights.iter().find(|r|r.wing==a.id).and_then(|r|r.completion_day),
            "completed_sorties":w.air.wing_flights.iter().find(|r|r.wing==a.id).map_or(0.0,|r|r.completion_sorties_micro as f64/1_000_000.0),
            "allowed_missions":super::presentation::air_wing_missions(bindings, w,a.id).iter().map(|&(_,m)|format!("{m:?}")).collect::<Vec<_>>(),
            "batches":w.air.air_service.aircraft_service.wing_assignment(a.id).map(|b|b.named.iter().map(|(&model,&count)|json!({"model":model,"count":count})).collect::<Vec<_>>()).unwrap_or_default()});if let Some(name)=aoww_sim_naval_air::air_wing_names::air_wing_name(w, a.id) && let Some(obj)=row.as_object_mut() {obj.insert("name".into(),json!(name));}row}).collect::<Vec<_>>(),
        "air_stock":w.air.air_service.aircraft_service.snapshot().stock.iter().filter(|e|e.owner==player).map(|e|json!({"model":e.model,"count":e.count,"role":format!("{:?}",e.role)})).collect::<Vec<_>>(),
        "fleets":w.naval.fleet_registry.fleets.iter().filter(|f|f.owner==player).map(|f|json!({"id":f.id,"base":f.base_prov,"count":f.capitals+f.screens+f.submarines,"named":w.naval.fleets.contains_key(&f.id)})).collect::<Vec<_>>(),
        "ships":w.naval.runtime.ships().filter(|s|s.owner==player).map(|s|json!({"id":s.id.0,"name":s.name,"hull":s.hull,"hp":s.hp,"max_hp":s.hp_max,"status":format!("{:?}",s.status),"fleet":s.fleet.and_then(|id|w.naval.fleets.iter().find(|(_,v)|**v==id).map(|(k,_)|*k)),
            "organisation":aoww_sim_naval_air::naval_condition::naval_ship_organisation(w, bindings.naval_air, s.id.0),"support_sources":aoww_sim_naval_air::naval_support::naval_ship_support_sources(w, bindings.naval_air, s.id.0),
            "general_support_ratio":aoww_sim_naval_air::naval_support::naval_ship_support_info(w, bindings.naval_air, s.id.0).general_ratio,
            "repair_support_ratio":aoww_sim_naval_air::naval_support::naval_ship_support_info(w, bindings.naval_air, s.id.0).repair_ratio,
            "support_recovery_refusal":aoww_sim_naval_air::naval_repair_return::naval_support_recovery_refusal(w, bindings.naval_air, s.id.0),"support_crew":aoww_sim_naval_air::naval_support::naval_support_crew(w, s.id.0),"support_source_refusal":aoww_sim_naval_air::naval_support::naval_ship_has_support_actor(w, s.id.0).then(||aoww_sim_naval_air::naval_support::naval_support_catalog_refusal(w)).flatten()})).collect::<Vec<_>>(),
        "tactics":w.combat.tactics.land_tactics.iter().enumerate().filter_map(|(p,s)|s.as_ref().map(|s|(p,s))).filter(|(_,s)|s.attacker_country==player || s.defender_country==player).map(|(p,s)|json!({"province":p,"attacker":s.attacker_tactic,"defender":s.defender_tactic,"rounds":s.rounds})).collect::<Vec<_>>(),
        "candidates":w.intel.recruitment.pool().list_candidates(player).iter().map(|c|json!({"id":c.id.0,"name":c.spec.name.as_ref()})).collect::<Vec<_>>(),
        "recruiting":w.intel.recruitment.in_flight_records(player).iter().map(|c|json!({"id":c.candidate_id.0,"name":c.spec.name.as_ref(),"slot":c.slot,"days_left":c.days_left})).collect::<Vec<_>>(),
        "operatives":w.people.agency.get(p).and_then(Option::as_ref).map(|a|a.operatives.iter().map(|o|json!({"id":o.identity,"name":aoww_sim_intel::operative_recruitment::operative_name(w, CountryId(player),o),"slot":o.slot,"ready":o.ready})).collect::<Vec<_>>()).unwrap_or_default(),
        "designs":w.equipment.equipment_designs.get(p).into_iter().flatten().filter(|d| !d.retired).map(|d|json!({"id":d.id,"name":d.name,"equipment":d.plan.equipment,"modules":d.plan.modules,"ic":d.plan.ic_cost})).collect::<Vec<_>>(),
        "production":w.production.production_lines.get(p).into_iter().flatten().map(|l|json!({"id":l.id,"design_id":l.design_id,"ic":w.equipment.equipment_designs.get(p).into_iter().flatten().find(|d|d.id == l.design_id).map(|d|d.plan.ic_cost)})).collect::<Vec<_>>(),
        "targeted":snap.targeted_active.iter().map(|r|json!({"category":r.category,"decision":r.decision,"target":r.target_key,"days_left":r.days_left,"ready":r.completion.as_ref().map(Result::is_ok)})).collect::<Vec<_>>(),
        "political_power":w.politics.political_power.get(p).copied().unwrap_or(0),
        "targeted_offers":snap.targeted_offers.iter().map(|r|json!({"category":r.category,"decision":r.decision,"target":if r.target.is_some(){Some(&r.target_key)}else{None},"verdict":format!("{:?}",r.verdict),"status":targeted_offer_status(r),"cost":format!("{:?}",r.cost),"duration":format!("{:?}",r.duration),"cooldown":r.cooldown_days,"pool":format!("{:?}",r.pool)})).collect::<Vec<_>>(),
        "flags":w.script_vars.flags.iter().enumerate().filter(|(_,f)|!f.is_empty()).map(|(c,f)|json!({"country":w.st.tags.get(c),"values":f.iter().collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "pending_events":w.event_queue.pending_events.iter().map(|e|json!({"day":e.0,"event":w.st.events.events.get(e.1 as usize).map(|ev|&ev.id),"root":w.st.tags.get(e.2 as usize),"from":w.st.tags.get(e.3 as usize),
            "from_state":crate::query::event_from_state(e.3).and_then(|s|w.st.states.get(s)).map(|s|s.id)})).collect::<Vec<_>>(),
        "pending_hourly_events":w.event_queue.pending_hourly_events.iter().map(|e|json!({"hour":e.0,"event":w.st.events.events.get(e.1 as usize).map(|ev|&ev.id),"root":w.st.tags.get(e.2 as usize),"from":w.st.tags.get(e.3 as usize),
            "from_state":crate::query::event_from_state(e.3).and_then(|s|w.st.states.get(s)).map(|s|s.id)})).collect::<Vec<_>>(),
        "player_event":snap.player_event.map(|e|json!({"event":e.0,"from":e.1})),
        "operative_event":snap.operative_event.as_ref().map(|e|json!({"event":e.event_id,"dispatch_id":e.dispatch_id,"actor_id":e.actor_id,
            "actor_name":e.actor_name,"recipient":e.recipient,"from":e.from,"from_from_country":e.from_from_country})),
    })
}

/// Read-only physical refit journey projection. Navigation internals stay in Core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefitVoyageView {
    pub ship: u64,
    pub work: u64,
    pub fleet: u32,
    pub origin: Option<u32>,
    pub origin_runtime: Option<u64>,
    pub port: u32,
    pub phase: aoww_world::types::VoyagePhase,
    pub cancelled: bool,
    pub position: Option<u32>,
    pub leg: Option<u32>,
    pub progress_mm: Option<u64>,
    pub physical_port: Option<u32>,
}
pub fn naval_refit_voyages(w: &World, owner: u16) -> Vec<RefitVoyageView> {
    w.naval
        .refit_voyages
        .values()
        .filter(|v| v.owner == owner)
        .map(|v| {
            let row = w.naval.fleets.get(&v.fleet).and_then(|id| w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == id.0));
            RefitVoyageView {
                ship: v.ship,
                work: v.work,
                fleet: v.fleet,
                origin: v.origin,
                origin_runtime: v.origin_runtime,
                port: v.port,
                phase: v.phase,
                cancelled: v.cancelled,
                position: row.and_then(|r| r.province()),
                leg: row.map(|r| r.leg),
                progress_mm: row.map(|r| r.progress_mm),
                physical_port: aoww_sim_naval_air::naval_physical_ports::named_ship_physical_port(w, v.ship),
            }
        })
        .collect()
}

/// This is an owner-only semantic projection, not a second navigation planner.
pub fn naval_ship_positions(bindings: &crate::Bindings, w: &World, owner: u16) -> Vec<crate::view::navy::NavalShipPositionView> {
    let mut ready = std::collections::BTreeSet::new();
    let ports: std::collections::BTreeSet<_> = w
        .naval
        .runtime
        .active_ships()
        .filter(|s| s.owner == owner && s.fleet.is_none())
        .filter_map(|s| aoww_sim_naval_air::naval_physical_ports::named_ship_physical_port(w, s.id.0))
        .collect();
    for port in ports {
        for submarines in [false, true] {
            ready.extend(
                aoww_sim_naval_air::naval_transfer_commands::named_reserve_deploy_candidates(
                    w,
                    bindings.naval_air,
                    CountryId(owner),
                    port,
                    submarines,
                    usize::MAX,
                )
                .into_iter()
                .map(|id| id.0),
            );
        }
    }
    w.naval
        .runtime
        .active_ships()
        .filter(|s| s.owner == owner)
        .map(|s| {
            let cursor = aoww_sim_naval_air::naval_transfer_voyages::naval_transfer_position(w, s.id.0);
            let voyage = w.naval.transfer_voyages.get(&s.id.0).filter(|v| v.owner == owner);
            let blocked = voyage
                .and_then(|_| aoww_sim_naval_air::naval_transfer_voyages::naval_transfer_route_blocked(w, bindings.naval_air, s.id.0));
            let repair = w.naval.repair_returns.get(&s.id.0).filter(|r| r.owner == owner);
            let position = cursor.as_ref().and_then(|c| c.province());
            let next = cursor.as_ref().and_then(|c| c.route.get(c.leg as usize + 1).copied());
            let leg = cursor.as_ref().map(|c| c.leg);
            let progress_mm = cursor.as_ref().map(|c| c.progress_mm);
            let last_hour = cursor.as_ref().map(|c| c.last_hour);
            let physical_port = aoww_sim_naval_air::naval_physical_ports::named_ship_physical_port(w, s.id.0);
            let fleet = s.fleet.and_then(|runtime| w.naval.fleets.iter().find(|(_, id)| **id == runtime).map(|(&id, _)| id));
            let check = aoww_sim_naval_air::naval_transfer_commands::named_ship_manual_transfer_available(
                w,
                bindings.naval_air,
                CountryId(owner),
                s.id.0,
            )
            .map_err(aoww_commands::CommandError::from);
            let status = if voyage.is_some() {
                if cursor.as_ref().and_then(|c| c.province()).is_none() || blocked.is_none() {
                    "unknown"
                } else if blocked == Some(true) {
                    "blocked"
                } else if voyage.is_some_and(|v| v.target.is_some()) {
                    "merging"
                } else {
                    "returning_to_reserve"
                }
            } else if let Some(r) = repair {
                match r.phase {
                    aoww_world::types::VoyagePhase::Outbound => "travelling_to_repair",
                    aoww_world::types::VoyagePhase::Docked => "docked_repair",
                    aoww_world::types::VoyagePhase::Returning => "rejoining",
                }
            } else if cursor.is_none() {
                "unknown"
            } else if physical_port.is_some() {
                "docked"
            } else if cursor.as_ref().is_some_and(|c| c.progress_mm > 0) {
                "underway"
            } else {
                "at_sea"
            };
            crate::view::navy::NavalShipPositionView {
                ship: s.id.0,
                fleet,
                configured_port: s.home_port,
                configured_base: fleet.and_then(|id| w.naval.fleet_registry.fleets.iter().find(|f| f.id == id).map(|f| f.base_prov)),
                position,
                next,
                leg,
                progress_mm,
                last_hour,
                physical_port,
                transfer_kind: voyage.map(|v| if v.target.is_some() { "merge" } else { "reserve" }),
                target_fleet: voyage.and_then(|v| v.target),
                destination: voyage.and_then(|v| v.destination),
                blocked,
                status,
                reserve_ready: ready.contains(&s.id.0),
                manual_transfer_available: check.is_ok(),
                transfer_unavailable: check.err().map(|error| error.to_string()),
            }
        })
        .collect()
}

/// Read-only, explicitly consented same-faction overlay. No divisions, orders or forecast leakage.
pub fn visible_battle_plan_lines(w: &World, player: u16) -> Vec<(u16, BattlePlanLineView)> {
    w.army_command
        .battle_plans
        .iter()
        .filter(|p| p.owner == player || aoww_sim_intel::intelligence_coordination::can_observe_shared_plan(w, player, CountryId(p.owner)))
        .map(|p| {
            (
                p.owner,
                BattlePlanLineView {
                    id: p.id,
                    kind: p.kind,
                    active: p.active,
                    path: p.path.clone(),
                    border_enemy: (!p.kind.is_advance()).then(|| plan_border_enemy(w, p.owner, &p.path)).flatten(),
                },
            )
        })
        .collect()
}
