//! Native NFactions costs and commander membership limits.
use super::DefinesError;
use std::collections::HashMap;
#[derive(Clone, Debug)]
pub struct FactionTheaterRules {
    pub sharing_cost: f64,
    pub unlock_cost: f64,
    pub replace_cost: f64,
    pub country_base: u32,
    pub country_skill: u32,
    pub region_base: u32,
    pub region_skill: u32,
}
impl Default for FactionTheaterRules {
    fn default() -> Self {
        Self { sharing_cost: 1.0, unlock_cost: 1.0, replace_cost: 1.0, country_base: 3, country_skill: 1, region_base: 3, region_skill: 1 }
    }
}
pub(super) fn load_sections(
    sections: &HashMap<String, HashMap<String, String>>,
    rules: &mut FactionTheaterRules,
) -> Result<(), DefinesError> {
    let Some(section) = sections.get("NFACTIONS") else {
        return Ok(());
    };
    for (key, field) in [
        ("FACTION_DOCTRINE_SHARING_UNLOCK_COST", &mut rules.sharing_cost),
        ("FACTION_UNLOCK_COMMANDER_COST", &mut rules.unlock_cost),
        ("FACTION_REPLACE_COMMANDER_COST", &mut rules.replace_cost),
    ] {
        if let Some(raw) = section.get(key) {
            *field = raw
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid NFactions.{key}")))?;
        }
    }
    for (key, field) in [
        ("FACTION_THEATER_COMMANDER_COUNTRY_LIMIT_BASE", &mut rules.country_base),
        ("FACTION_THEATER_COMMANDER_COUNTRY_LIMIT_SKILL_FACTOR", &mut rules.country_skill),
        ("FACTION_THEATER_COMMANDER_REGION_LIMIT_BASE", &mut rules.region_base),
        ("FACTION_THEATER_COMMANDER_REGION_LIMIT_SKILL_FACTOR", &mut rules.region_skill),
    ] {
        if let Some(raw) = section.get(key) {
            *field = raw.parse().map_err(|_| DefinesError::from_args(format_args!("invalid NFactions.{key}")))?;
        }
    }
    Ok(())
}
