//! Visibility-filtered physical counts; missing hierarchy/units stay unknown.
use crate::view::government::{CountryIntelCounts, IntelTypeCount};
use aoww_intel::visibility_rules::{IntelCount, IntelCountKind as Count};
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::CountryId;
use aoww_world::{FULL, World};
use std::collections::{BTreeMap, BTreeSet};

/// A launched raiding division remains physically deployed while its ordinary
/// world entry is detached for outbound travel and the return journey.
pub fn deployed_divisions(w: &World, target: u16) -> impl Iterator<Item = &aoww_world::types::Division> {
    w.divisions
        .iter()
        .chain(w.war.conflicts.active_raids.iter().filter(move |r| r.actor == target).filter_map(|r| r.division.as_ref()))
        .filter(move |d| d.owner == target && d.strength > 0)
}

pub fn counts(
    host: &dyn aoww_sim_intel::IntelHost,
    wing_manpower: impl Fn(&World, u32) -> Option<i64>,
    w: &World,
    observer: u16,
    target: u16,
) -> CountryIntelCounts {
    let c = target as usize;
    let project = |kind, actual: Option<u64>| {
        actual.map_or(IntelCount::Unknown, |n| aoww_sim_intel::intel_visibility::country_intel_count(host, w, observer, target, kind, n))
    };
    let caps = aoww_sim_intel::intel_visibility::country_intel_capabilities(host, w, observer, target);
    let own = observer == target;
    let stock = |slot: usize| {
        w.equipment.stockpiles.get(c)?.get(slot)?.checked_add(*w.equipment.captured.get(c)?.get(slot)?).and_then(|n| u64::try_from(n).ok())
    };
    let divisions: Vec<_> = deployed_divisions(w, target).collect();
    let army = divisions.iter().try_fold(0u64, |total, d| {
        let template = w.training_state.templates.get(c)?.get(d.template_id as usize)?;
        let full = u64::try_from(template.manpower_cost_from(&w.st.unit_data)).ok()?;
        total.checked_add(full.checked_mul(aoww_types::cast::to_u64(d.strength.clamp(0, FULL)))? / FULL as u64)
    });
    let templates = (own || caps.basic_templates).then(|| {
        w.training_state
            .templates
            .get(c)
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(id, t)| IntelTypeCount {
                key: id.to_string(),
                name: t.name.clone(),
                count: project(Count::TemplateUnits, Some(divisions.iter().filter(|d| d.template_id as usize == id).count() as u64)),
            })
            .collect()
    });
    let stockpile = EquipmentType::LAND
        .into_iter()
        .enumerate()
        .map(|(slot, kind)| IntelTypeCount {
            key: kind.id().into(),
            name: kind.name().into(),
            count: project(Count::ArmyStockpile, stock(slot)),
        })
        .collect();

    let ships: Vec<_> = w.naval.runtime.active_ships().filter(|s| s.owner == target).collect();
    let total_ships = w.pools.ships.get(c).and_then(|n| n.checked_add(*w.pools.submarines.get(c)?)).and_then(|n| u64::try_from(n).ok());
    let complete = total_ships == Some(ships.len() as u64);
    let navy = complete
        .then(|| {
            ships.iter().try_fold(0u64, |total, s| {
                let mp = aoww_sim_naval_air::naval_construction::designs::resolve_naval_service_design(w, s).ok()?.stats.manpower as f64;
                if !mp.is_finite() || mp < 0.0 || mp.fract() != 0.0 || mp >= u64::MAX as f64 {
                    return None;
                }
                total.checked_add(aoww_types::cast::f64_to_u64(mp))
            })
        })
        .flatten();
    let types = if complete && (own || caps.navy_categories) && project(Count::ShipTypes, Some(0)) != IntelCount::Unknown {
        let mut types = BTreeMap::<String, u64>::new();
        for s in &ships {
            *types.entry(s.class.clone()).or_default() += 1;
        }
        Some(
            types
                .into_iter()
                .map(|(key, n)| IntelTypeCount { name: key.clone(), key, count: project(Count::ShipTypes, Some(n)) })
                .collect(),
        )
    } else {
        None
    };
    // National aircraft books already include deployed wings and reserves.
    // Adding wing allocations here would count the same physical planes twice.
    let air_types = [
        ("fighter", &w.pools.fighters),
        ("cas", &w.pools.cas),
        ("strategic_bomber", &w.pools.bombers),
        ("transport", &w.pools.transports),
        ("scout", &w.pools.scouts),
    ]
    .into_iter()
    .map(|(key, totals)| IntelTypeCount {
        key: key.into(),
        name: key.into(),
        count: project(Count::AirwingTypes, totals.get(c).and_then(|&n| u64::try_from(n).ok())),
    })
    .collect();
    let air = w
        .air
        .wings
        .iter()
        .filter(|a| a.owner == target && a.count > 0)
        .try_fold(0u64, |total, wing| total.checked_add(u64::try_from(wing_manpower(w, wing.id)?).ok()?));
    CountryIntelCounts {
        trucks: project(Count::Trucks, stock(EquipmentType::Motorized as usize)),
        trains: project(Count::Trains, w.equipment.train_stockpiles.get(c).and_then(|&n| u64::try_from(n).ok())),
        supply: IntelCount::Unknown,
        army_manpower: project(Count::ArmyManpower, army),
        template_units: templates,
        army_stockpile: stockpile,
        fleets: project(
            Count::Fleets,
            aoww_sim_naval_air::naval_organization::naval_parent_hierarchy_known(w, CountryId(target))
                .then(|| aoww_sim_naval_air::naval_organization::naval_parent_fleets(w, CountryId(target)).len() as u64),
        ),
        taskforces: project(Count::Taskforces, Some(w.naval.fleet_registry.fleets.iter().filter(|f| f.owner == target).count() as u64)),
        ship_types: types,
        navy_manpower: project(Count::NavyManpower, navy),
        airwing_types: air_types,
        air_manpower: project(Count::AirManpower, air),
    }
}

pub fn navy_categories(host: &dyn aoww_sim_intel::IntelHost, w: &World, observer: u16, target: u16) -> Option<Vec<String>> {
    if observer != target && !aoww_sim_intel::intel_visibility::country_intel_capabilities(host, w, observer, target).navy_categories {
        return None;
    }
    let ships: Vec<_> = w.naval.runtime.active_ships().filter(|s| s.owner == target).collect();
    let total = w.pools.ships.get(target as usize)?.checked_add(*w.pools.submarines.get(target as usize)?)?;
    if total < 0 || aoww_types::cast::to_u64(total) != ships.len() as u64 {
        return None;
    }
    let mut categories = BTreeSet::new();
    for ship in ships {
        categories.extend(w.st.naval_catalog.classes.get(&ship.class)?.categories.iter().cloned());
    }
    Some(categories.into_iter().collect())
}

/// Current outbound warning only. No foreign order identity, route, cargo,
/// timing or type is copied, and an absence is not proof of no hidden raids.
pub fn raid_warning(host: &dyn aoww_sim_intel::IntelHost, w: &World, observer: u16, actor: u16) -> bool {
    use aoww_data::raids::IntelSource;
    if observer == actor {
        return false;
    }
    let caps = aoww_sim_intel::intel_visibility::country_intel_capabilities(host, w, observer, actor);
    w.war
        .conflicts
        .active_raids
        .iter()
        .filter(|r| {
            r.actor == actor
                && r.victim == observer
                && r.launched.is_some()
                && !r.returning
                && r.result.is_none()
                && !w.war.conflicts.raid_history.iter().any(|done| done.id == r.id)
        })
        .any(|r| {
            let Some(category) =
                w.st.raids.types.get(r.raid_type as usize).and_then(|kind| w.st.raids.categories.get(kind.category as usize))
            else {
                return false;
            };
            let index = match category.intel_source {
                IntelSource::Civilian => 0,
                IntelSource::Army => 1,
                IntelSource::Naval => 2,
                IntelSource::Air => 3,
            };
            caps.raid_launch_warning.get(index).copied().unwrap_or(false)
        })
}
