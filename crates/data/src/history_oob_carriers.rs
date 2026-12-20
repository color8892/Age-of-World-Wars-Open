//! Exact carrier-name air OOB records; legacy projection is retained until physical initialization.
use crate::pdx::Block;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OobCarrierAircraft {
    pub source_stem: String,
    pub ship: String,
    pub equipment: String,
    pub owner: String,
    pub creator: String,
    pub version_name: Option<String>,
    /// Native display metadata attaches to the preceding OOB aircraft entry.
    pub wing_name: Option<String>,
    pub count: u32,
    pub unresolved: Vec<String>,
    /// Quantities already represented by the old fighter/CAS/bomber/transport/scout totals.
    pub legacy_counts: [u32; 5],
}
/// A numeric native air-OOB key is a state identity, separate from carrier names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OobLandAircraft {
    pub state: u32,
    pub aircraft: OobCarrierAircraft,
}
pub(super) fn parse(wings: &Block<'_>, receiver: &str, stem: &str) -> Result<Vec<OobCarrierAircraft>, String> {
    parse_locations(wings, receiver, stem, false)
}
pub(super) fn parse_land(wings: &Block<'_>, receiver: &str, stem: &str) -> Result<Vec<OobLandAircraft>, String> {
    parse_locations(wings, receiver, stem, true)?
        .into_iter()
        .map(|mut aircraft| {
            let state = aircraft.ship.parse().map_err(|_| "invalid air OOB state")?;
            aircraft.ship.clear();
            Ok(OobLandAircraft { state, aircraft })
        })
        .collect()
}
fn parse_locations(wings: &Block<'_>, receiver: &str, stem: &str, land: bool) -> Result<Vec<OobCarrierAircraft>, String> {
    let mut out = Vec::<OobCarrierAircraft>::new();
    for item in &wings.items {
        let Some(ship) = item.key else {
            return Err("unnamed air OOB location".into());
        };
        if ship.parse::<u32>().is_ok() != land {
            continue;
        }
        if ship.is_empty() {
            return Err("empty carrier name".into());
        }
        let entries = item.value.as_block().ok_or_else(|| format!("{ship}: expected carrier manifest"))?;
        let first = out.len();
        for aircraft in &entries.items {
            let equipment = aircraft.key.ok_or_else(|| format!("{ship}: unnamed aircraft"))?;
            if equipment == "name" {
                let name = aircraft.value.as_str().filter(|s| !s.is_empty()).ok_or("invalid native air wing name")?;
                let Some(row) = (out.len() > first).then(|| out.last_mut()).flatten() else {
                    return Err("air wing name has no preceding aircraft".into());
                };
                if row.wing_name.replace(name.into()).is_some() {
                    return Err("duplicate native air wing name".into());
                }
                continue;
            }
            let b = aircraft.value.as_block().ok_or_else(|| format!("{ship}/{equipment}: expected aircraft record"))?;
            let mut seen = std::collections::BTreeSet::new();
            if b.items.iter().any(|i| i.key.is_none_or(|k| !seen.insert(k))) {
                return Err(format!("{ship}/{equipment}: duplicate or unnamed aircraft field"));
            }
            let count = aoww_types::cast::f64_to_u32(
                b.get("amount")
                    .and_then(|v| v.as_f64())
                    .filter(|&n| n.is_finite() && n.fract() == 0.0 && (0.0..=f64::from(i32::MAX)).contains(&n))
                    .ok_or_else(|| format!("{ship}/{equipment}: invalid aircraft amount"))?,
            );
            let owner = b.get_str("owner").filter(|s| !s.is_empty()).ok_or_else(|| format!("{ship}/{equipment}: missing owner"))?;
            let creator = match b.get("creator") {
                None => owner,
                Some(v) => v.as_str().filter(|s| !s.is_empty()).ok_or("invalid aircraft creator")?,
            };
            let version_name = match b.get("version_name") {
                None => None,
                Some(v) => Some(
                    v.as_str().filter(|s| !s.is_empty()).ok_or_else(|| format!("{ship}/{equipment}: invalid version name"))?.to_owned(),
                ),
            };
            let record = Block { items: vec![aircraft.clone()] };
            let mut old = (0, 0, 0);
            let (mut transport, mut scout) = (0, 0);
            super::count_aircraft(&record, receiver, &mut old);
            super::count_transports(&record, receiver, &mut transport);
            super::count_scouts(&record, receiver, &mut scout);
            if count > 0 {
                out.push(OobCarrierAircraft {
                    source_stem: stem.into(),
                    ship: ship.into(),
                    equipment: equipment.into(),
                    owner: owner.into(),
                    creator: creator.into(),
                    version_name,
                    wing_name: None,
                    count,
                    unresolved: b
                        .items
                        .iter()
                        .filter_map(|i| i.key.filter(|k| !matches!(*k, "owner" | "creator" | "amount" | "version_name")).map(str::to_owned))
                        .collect(),
                    legacy_counts: [
                        aoww_types::cast::wrap_i64_to_u32(i64::from(old.0)),
                        aoww_types::cast::wrap_i64_to_u32(i64::from(old.1)),
                        aoww_types::cast::wrap_i64_to_u32(i64::from(old.2)),
                        aoww_types::cast::wrap_i64_to_u32(i64::from(transport)),
                        aoww_types::cast::wrap_i64_to_u32(i64::from(scout)),
                    ],
                });
            }
        }
    }
    Ok(out)
}
#[cfg(test)]
#[path = "history_oob_carriers_unit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "history_oob_carriers_creator_tests.rs"]
mod creator_tests;

#[cfg(test)]
#[path = "history_oob_carriers_land_tests.rs"]
mod land_tests;

#[cfg(test)]
#[path = "history_oob_carriers_land_name_tests.rs"]
mod land_name_tests;
