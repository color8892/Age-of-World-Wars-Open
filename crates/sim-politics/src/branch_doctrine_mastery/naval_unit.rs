//! Naval mastery preparation, delegated from World without changing evaluation order.
use super::{BTreeMap, BTreeSet, BranchMasteryContribution, PoliticsHost, World};
use super::{naval_mission_mastery_factor, unit_mastery_tracks};
use crate::faction_theaters::faction_theater_unit_mastery_recipient;
use aoww_types::CountryId;
use std::collections::HashMap;

pub(super) enum Exposure<'a> {
    Active(u32),
    Reported(&'a [(u64, u32, bool)]),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ShipMasteryMeta<'a> {
    variant_source: Option<&'a str>,
    owner: u16,
    hull: &'a str,
    variant_name: Option<&'a str>,
    class: &'a str,
}

pub(super) fn prepare_naval_unit_mastery(
    world: &World,
    host: &dyn PoliticsHost,
    exposure: Exposure<'_>,
    training: bool,
) -> Vec<BranchMasteryContribution> {
    let (mission, mut reports) = match exposure {
        Exposure::Active(0) | Exposure::Reported([]) => return Vec::new(),
        Exposure::Active(hours) => (Some(hours), Vec::new()),
        Exposure::Reported(rows) => (None, rows.to_vec()),
    };
    // Preserve the original first matching formation, including a missing
    // target zone: a later alias cannot supply another formation's order.
    let mut fleet_lookup = HashMap::with_capacity(world.naval.fleet_registry.fleets.len());
    for fleet in &world.naval.fleet_registry.fleets {
        if fleet.mission_efficiency > 0
            && let Some(&runtime) = world.naval.fleets.get(&fleet.id)
        {
            fleet_lookup.entry((runtime.0, fleet.owner)).or_insert(fleet);
        }
    }
    if !training && !reports.iter().any(|x| x.2) && !fleet_lookup.values().any(|f| f.target_zone.is_some()) {
        return Vec::new();
    }
    let mut out = BTreeMap::<(u16, u16, String), u64>::new();
    let mut theater = BTreeMap::<(u16, u16, String), BTreeMap<u16, f64>>::new();
    // Only explicit reports may repeat a ship or arrive out of order.
    // Mission hours stream the same ordered registry without a second lookup.
    reports.sort_by_key(|x| x.0);
    reports.dedup_by_key(|x| x.0);
    let active = mission.into_iter().flat_map(|hours| world.naval.available_ships().map(move |s| (s, hours, false)));
    let reported = reports.into_iter().filter_map(|(id, hours, combat)| world.naval.available_ship(id).map(|s| (s, hours, combat)));
    // Raw design/class metadata only. Live doctrine/theater queries below
    // still execute for every ship in their original order and frame.
    let mut metadata = HashMap::<ShipMasteryMeta<'_>, Option<(f64, BTreeSet<String>)>>::new();
    let mut owner_tracks = BTreeMap::<u16, Vec<(String, &aoww_data::doctrines::MasteryRule)>>::new();
    for (ship, hours, combat) in active.chain(reported) {
        let id = ship.id.0;
        let (zone, factor) = if let Some(ship_fleet) = ship.fleet {
            let Some(fleet) = fleet_lookup.get(&(ship_fleet.0, ship.owner)).copied() else {
                continue;
            };
            let Some(zone) = fleet.target_zone else {
                continue;
            };
            (
                zone,
                if training {
                    world.st.defines.mastery_training_factor as f64
                } else if combat {
                    1.0
                } else {
                    naval_mission_mastery_factor(world, fleet.mission)
                },
            )
        } else {
            if !combat || training {
                continue;
            }
            let Some(zone) = host.naval_repair_transit_zone(world, id) else {
                continue;
            };
            (zone, 1.0)
        };
        if !factor.is_finite() || factor <= 0.0 || hours == 0 {
            continue;
        }
        let tracks = owner_tracks.entry(ship.owner).or_insert_with(|| {
            unit_mastery_tracks(world, host, CountryId(ship.owner), &["naval"])
                .into_iter()
                .filter_map(|track| host.unit_mastery_rule(world, CountryId(ship.owner), &track).map(|rule| (track, rule)))
                .collect()
        });
        if tracks.is_empty() {
            continue;
        }
        let key = ShipMasteryMeta {
            variant_source: ship.variant.as_ref().map(|v| v.0.as_str()),
            owner: ship.owner,
            hull: &ship.hull,
            variant_name: ship.variant.as_ref().map(|v| v.1.as_str()),
            class: &ship.class,
        };
        let Some((manpower, types)) = metadata.entry(key).or_insert_with(|| host.naval_ship_mastery_metadata(world, id)).as_ref() else {
            continue;
        };
        let manpower = *manpower;
        let unit_data = world.st.unit_data.get(&ship.class);
        let mut recipient: Option<Option<(u16, f64)>> = None;
        for (track, rule) in tracks.iter() {
            let matches = rule.sub_units.iter().any(|id| id == &ship.class)
                || unit_data.is_some_and(|unit| rule.categories.iter().any(|category| unit.categories.contains(category)))
                || rule.equipment.iter().any(|id| id == &ship.hull || types.contains(id));
            if !matches {
                continue;
            }
            let value = manpower * hours.min(24) as f64 / 24.0 * rule.multiplier * factor * host.unit_mastery_contribution_scale();
            if !value.is_finite() || value <= 0.0 {
                continue;
            }
            let recipient = *recipient.get_or_insert_with(|| {
                if world.diplomacy.factions.theaters.is_empty() {
                    return None;
                }
                ship.fleet
                    .and_then(|fleet| host.naval_fleet_province(world, fleet.0))
                    .or_else(|| world.naval.repair_returns.get(&id).map(|r| r.position()))
                    .or_else(|| host.naval_transfer_position_province(world, id))
                    .and_then(|p| faction_theater_unit_mastery_recipient(world, host, CountryId(ship.owner), p))
            });
            let key = (zone, ship.owner, track.clone());
            let micro = aoww_types::cast::f64_to_u64(value.round().min(u64::MAX as f64));
            let row = out.entry(key.clone()).or_default();
            *row = row.saturating_add(micro);
            if let Some((country, fraction)) = recipient.filter(|(_, fraction)| *fraction > 0.0) {
                *theater.entry(key).or_default().entry(country).or_default() += micro as f64 * fraction;
            }
        }
    }
    out.into_iter()
        .map(|(key, micro)| {
            let shares = theater.remove(&key).unwrap_or_default().into_iter().map(|(c, n)| (c, n.to_bits())).collect();
            let (zone, owner, track) = key;
            BranchMasteryContribution { zone, owner, track, micro, theater: shares }
        })
        .collect()
}
