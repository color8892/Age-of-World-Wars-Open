//! Loads `history/units/TAG_YEAR.txt` files — the real starting order of battle.
//!
//! Produces `OobData` per country-tag, containing division templates and the
//! initial deployment of divisions to provinces.

use crate::pdx;
use std::collections::HashMap;
use std::path::Path;

/// One division template as described in the OOB file.
#[derive(Debug, Clone, Default)]
pub struct OobTemplate {
    pub name: String,
    /// Native HQ identity; inactive HQ-only units cannot define a normal template.
    pub is_army_hq: bool,
    /// Sub-unit name → count (e.g. "infantry" → 9).
    pub battalions: std::collections::BTreeMap<String, u8>,
    /// Support company name → count.
    pub support: std::collections::BTreeMap<String, u8>,
    /// Division names group key (for display names).
    pub names_group: Option<String>,
    /// The regiments with the `x`/`y` positions the file gives (column, row), in file order.
    pub cells: Vec<(u8, u8, String)>,
}

/// One deployed division as described in the OOB file.
#[derive(Debug, Clone)]
pub struct OobDivision {
    pub name: String,
    /// Province ID.
    pub location: u32,
    pub template_name: String,
    /// 0.0–1.0
    pub experience: f32,
    /// 0.0–1.0
    pub equipment: f32,
}

/// OOB data for one country tag.
#[derive(Debug, Clone, Default)]
pub struct OobCountry {
    pub templates: Vec<OobTemplate>,
    pub divisions: Vec<OobDivision>,
}

/// All OOB data, keyed by upper-case country tag.
#[derive(Debug, Default, Clone)]
pub struct OobData {
    pub countries: HashMap<String, OobCountry>,
    /// Starting (fighters, close-air-support) aircraft from the air OOB file.
    pub air: HashMap<String, (i32, i32, i32)>,
    /// Explicit ship-name air manifests, kept separate from their legacy aggregate projection.
    pub carrier_air: HashMap<String, Vec<carriers::OobCarrierAircraft>>,
    /// Numeric native state locations, with exact owner/creator and model payload.
    pub land_air: HashMap<String, Vec<carriers::OobLandAircraft>>,
    /// Starting transport planes (`transport_plane_equipment_*`) from the air OOB file.
    pub transports: HashMap<String, i32>,
    /// Fixed and modular scout planes, kept separate from bombers.
    pub scouts: HashMap<String, i32>,
    /// Starting (surface ships, submarines) from the naval OOB file.
    pub navy: HashMap<String, (i32, i32)>,
}

impl OobData {
    pub fn get(&self, tag: &str) -> Option<&OobCountry> {
        self.countries.get(tag)
    }
}

/// Loads the unit files the country histories name (`set_oob = "GER_1936"`),
/// as (tag, file stem) pairs.
pub fn load(dir: &Path, wanted: &[(String, String)]) -> OobData {
    let mut data = OobData::default();
    for (tag, stem) in wanted {
        let path = dir.join(format!("{stem}.txt"));
        let Ok(src) = pdx::read_text(&path) else { continue };
        let (block, _) = pdx::parse(&src);

        let mut country = OobCountry::default();
        for item in block.get_all("division_template") {
            if let Some(t) = item.as_block().and_then(parse_template) {
                country.templates.push(t);
            }
        }
        append_colonial_templates(&block, &mut country);
        if let Some(units_block) = block.get_block("units") {
            for item in units_block.get_all("division") {
                if let Some(d) = item.as_block().and_then(parse_division) {
                    country.divisions.push(d);
                }
            }
        }
        if !country.divisions.is_empty() {
            data.countries.insert(tag.clone(), country);
        }
    }
    data
}

/// Loads the air and naval OOB files the country histories name
/// (`set_air_oob`, `set_naval_oob`), as (tag, file stem) pairs.
pub fn load_forces(dir: &Path, data: &mut OobData, air: &[(String, String)], naval: &[(String, String)]) -> Result<(), String> {
    for (tag, stem) in air {
        let Ok(src) = pdx::read_text(&dir.join(format!("{stem}.txt"))) else { continue };
        let (block, _) = pdx::parse(&src);
        let mut counts = (0, 0, 0);
        if let Some(wings) = block.get_block("air_wings") {
            count_aircraft(wings, tag, &mut counts);
        }
        let manifests = block
            .get_block("air_wings")
            .map(|wings| carriers::parse(wings, tag, stem))
            .transpose()
            .map_err(|e| format!("{stem}: {e}"))?
            .unwrap_or_default();
        data.carrier_air.insert(tag.clone(), manifests);
        let land = block
            .get_block("air_wings")
            .map(|wings| carriers::parse_land(wings, tag, stem))
            .transpose()
            .map_err(|e| format!("{stem}: {e}"))?
            .unwrap_or_default();
        data.land_air.insert(tag.clone(), land);
        data.air.insert(tag.clone(), counts);
        let mut transports = 0;
        if let Some(wings) = block.get_block("air_wings") {
            count_transports(wings, tag, &mut transports);
        }
        data.transports.insert(tag.clone(), transports);
        let mut scouts = 0;
        if let Some(wings) = block.get_block("air_wings") {
            count_scouts(wings, tag, &mut scouts);
        }
        data.scouts.insert(tag.clone(), scouts);
    }
    for (tag, stem) in naval {
        let Ok(src) = pdx::read_text(&dir.join(format!("{stem}.txt"))) else { continue };
        let (block, _) = pdx::parse(&src);
        let mut counts = (0, 0);
        count_ships(&block, &mut counts);
        data.navy.insert(tag.clone(), counts);
    }
    Ok(())
}

/// Adds the aircraft of `owner` in a wing tree to (fighters, CAS, strategic
/// bombers): a block keyed by an airframe with `amount = N` and `owner = TAG`.
/// The simulation has three wing kinds: fighters, ground attack, which takes
/// the CAS, naval bomber and medium (tactical) airframes, and strategic
/// bombers (the large airframes and `strat_bomber` equipment). Transports are
/// not counted. This matches the role the materialised wings get.
fn count_aircraft(b: &pdx::Block, owner: &str, counts: &mut (i32, i32, i32)) {
    for item in &b.items {
        let Some(child) = item.value.as_block() else { continue };
        if let (Some(key), Some(amount)) = (item.key, child.get_i64("amount")) {
            if child.get_str("owner").is_some_and(|o| o == owner) {
                let is_cas = key.contains("cas") || key.contains("naval_bomber") || key.starts_with("medium_plane_airframe");
                let is_fighter = !is_cas && (key.contains("small_plane_airframe") || key.starts_with("fighter"));
                if key.contains("large_plane") || key.contains("strat_bomber") {
                    counts.2 += aoww_types::cast::wrap_i64_to_i32(amount);
                } else if is_cas {
                    counts.1 += aoww_types::cast::wrap_i64_to_i32(amount);
                } else if is_fighter {
                    counts.0 += aoww_types::cast::wrap_i64_to_i32(amount);
                }
            }
        } else {
            count_aircraft(child, owner, counts);
        }
    }
}

/// Adds the transport planes of `owner` in a wing tree: blocks keyed `transport_plane_equipment*`.
fn count_transports(b: &pdx::Block, owner: &str, total: &mut i32) {
    for item in &b.items {
        let Some(child) = item.value.as_block() else { continue };
        if let (Some(key), Some(amount)) = (item.key, child.get_i64("amount")) {
            if key.starts_with("transport_plane_equipment") && child.get_str("owner").is_some_and(|o| o == owner) {
                *total = total.saturating_add(aoww_types::cast::to_i32(amount.clamp(0, i64::from(i32::MAX))));
            }
        } else {
            count_transports(child, owner, total);
        }
    }
}

fn count_scouts(b: &pdx::Block, owner: &str, total: &mut i32) {
    for item in &b.items {
        let Some(child) = item.value.as_block() else { continue };
        if let (Some(key), Some(amount)) = (item.key, child.get_i64("amount")) {
            if key.contains("scout_plane") && child.get_str("owner") == Some(owner) {
                *total = total.saturating_add(aoww_types::cast::to_i32(amount.clamp(0, i64::from(i32::MAX))));
            }
        } else {
            count_scouts(child, owner, total);
        }
    }
}

/// Adds every `ship = { definition = X }` to (surface ships, submarines).
fn count_ships(b: &pdx::Block, counts: &mut (i32, i32)) {
    for item in &b.items {
        let Some(child) = item.value.as_block() else { continue };
        if item.key == Some("ship")
            && let Some(def) = child.get_str("definition")
        {
            if def == "submarine" { counts.1 += 1 } else { counts.0 += 1 }
        } else {
            count_ships(child, counts);
        }
    }
}

// These nested definitions belong to the issuing country's roster. Append
// them after ordinary templates so existing IDs and exact-name lookups are stable.
// Subject access and deployment legality are separate runtime checks.
fn append_colonial_templates(block: &pdx::Block, country: &mut OobCountry) {
    for wrapper in block.get_all("create_colonial_division_template").filter_map(|item| item.as_block()) {
        let Some(subject) = wrapper.get_str("subject") else { continue };
        if subject.len() != 3 || !subject.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
            continue;
        }
        let Some(template) = wrapper.get_block("division_template").and_then(parse_template) else { continue };
        if !template.name.is_empty() && !template.battalions.is_empty() && !country.templates.iter().any(|t| t.name == template.name) {
            country.templates.push(template);
        }
    }
}

fn parse_template(b: &crate::pdx::Block) -> Option<OobTemplate> {
    let name = b.get("name").or_else(|| b.get("localization_key"))?.as_str()?.to_string();
    let mut t = OobTemplate { name, is_army_hq: b.get_str("is_army_hq") == Some("yes"), ..Default::default() };

    if let Some(v) = b.get("division_names_group") {
        t.names_group = v.as_str().map(|s| s.to_string());
    }

    if let Some(reg) = b.get_block("regiments") {
        for item in &reg.items {
            if let Some(k) = item.key {
                *t.battalions.entry(k.to_string()).or_default() += 1;
                if let Some(cell) = item.value.as_block()
                    && let (Some(x), Some(y)) = (cell.get_i64("x"), cell.get_i64("y"))
                    && (0..256).contains(&x)
                    && (0..256).contains(&y)
                {
                    t.cells.push((aoww_types::cast::to_u8(x), aoww_types::cast::to_u8(y), k.to_string()));
                }
            }
        }
    }
    if let Some(sup) = b.get_block("support") {
        for item in &sup.items {
            if let Some(k) = item.key {
                *t.support.entry(k.to_string()).or_default() += 1;
            }
        }
    }

    Some(t)
}

fn parse_division(b: &crate::pdx::Block) -> Option<OobDivision> {
    // location or province
    let location = aoww_types::cast::wrap_i64_to_u32(b.get("location").or_else(|| b.get("province")).and_then(|v| v.as_i64())?);
    let template_name = b.get("division_template")?.as_str()?.to_string();
    let name = b.get("name").and_then(|v| v.as_str()).unwrap_or(&template_name).to_string();
    let experience = aoww_types::cast::f64_to_f32(b.get("start_experience_factor").and_then(|v| v.as_f64()).unwrap_or(0.3));
    let equipment = aoww_types::cast::f64_to_f32(b.get("start_equipment_factor").and_then(|v| v.as_f64()).unwrap_or(1.0));

    Some(OobDivision { name, location, template_name, experience, equipment })
}

#[path = "history_oob_carriers.rs"]
pub mod carriers;

#[cfg(test)]
mod tests {
    use super::{OobCountry, OobTemplate, append_colonial_templates, pdx};

    #[test]
    fn colonial_template_keeps_local_ids_and_requires_subject_and_regiments() {
        let (block, warnings) = pdx::parse(
            r#"
            create_colonial_division_template={subject=ABC division_template={name=local regiments={infantry={}}}}
            create_colonial_division_template={division_template={name=orphan regiments={infantry={}}}}
            create_colonial_division_template={subject=ABC division_template={name=empty}}
            create_colonial_division_template={subject=ABC division_template={name=remote regiments={infantry={x=0 y=0}}}}
        "#,
        );
        assert!(warnings.is_empty());
        let mut country = OobCountry::default();
        country.templates.push(OobTemplate { name: "local".into(), ..Default::default() });
        append_colonial_templates(&block, &mut country);
        assert_eq!(country.templates.len(), 2);
        assert!(country.templates[0].battalions.is_empty());
        assert_eq!(country.templates[1].name, "remote");
        assert_eq!(country.templates[1].battalions["infantry"], 1);
        assert!(country.divisions.is_empty());
    }
}
