//! Native NOperatives rules for persistent missions and network detection.
use std::collections::{BTreeMap, HashMap};

const RULES: &[(&str, f64)] = &[
    ("OPERATIVE_MIN_DAYS_HARMED", 30.0),
    ("OPERATIVE_MAX_DAYS_HARMED", 120.0),
    ("OPERATIVE_MIN_DAYS_FORCED_INTO_HIDING", 7.0),
    ("OPERATIVE_MAX_DAYS_FORCED_INTO_HIDING", 120.0),
    ("ON_CAPTURE_COUNTERINTELLIGENCE_OPERATIVE_XP_GAIN", 100.0),
    ("ON_CAPTURE_COUNTERINTELLIGENCE_OPERATIVE_WEIGHT_OWN_COUNTRY_FOR_XP", 2.0),
    ("ON_CAPTURE_COUNTERINTELLIGENCE_OPERATIVE_WEIGHT_DIFFERENT_COUNTRY_FOR_XP", 1.0),
    ("BASE_COUNTER_INTELLIGENCE_RATING", 0.0),
    ("COUNTER_INTELLIGENCE_FOREIGN_AGENT_FACTOR", 0.0),
    ("COUNTER_INTELLIGENCE_STACKING_FACTOR", 0.5),
    ("COUNTER_INTELLIGENCE_TO_DEFENSE_LOG_FACTOR", 0.0),
    ("COUNTER_INTELLIGENCE_TO_DEFENSE_DIVISOR", 1.0),
    ("COUNTER_INTELLIGENCE_DAILY_XP_GAIN", 0.112),
    ("OPERATIVE_BASE_INTEL_AGENCY_DEFENSE", 1.0),
    ("OPERATIVE_BASE_CONTROL_TRADE_DRIFT", 0.5),
    ("CONTROL_TRADE_STACKING_FACTOR", 0.5),
    ("CONTROL_TRADE_MAX_INFLUENCE", 50.0),
    ("CONTROL_TRADE_INFLUENCE_DAILY_DECAY", 0.1),
    ("CONTROL_TRADE_DAILY_XP_GAIN", 0.137),
    ("OPERATIVE_BASE_DIPLOMATIC_PRESSURE_AI_ACCEPTANCE_SCORE_DRIFT", 0.4),
    ("OPERATIVE_BASE_DIPLOMATIC_PRESSURE_TENSION_REQUIREMENTS_DRIFT", 0.001),
    ("DIPLOMATIC_PRESSURE_MAX_AI_ACCEPTANCE_SCORE_INCREASE", 20.0),
    ("DIPLOMATIC_PRESSURE_MAX_TENSION_REQUIREMENTS_DECREASE", 0.20),
    ("DIPLOMATIC_PRESSURE_OPERATIVE_STACKING_FACTOR", 0.5),
    ("DIPLOMATIC_PRESSURE_AI_ACCEPTANCE_SCORE_DECAY", 0.4),
    ("DIPLOMATIC_PRESSURE_TENSION_REQUIREMENTS_DECAY", 0.001),
    ("DIPLOMATIC_PRESSURE_DAILY_XP_GAIN", 0.137),
    ("OPERATIVE_BASE_BOOST_IDEOLOGY", 0.1),
    ("BOOST_IDEOLOGY_NATIONAL_COVERAGE_FACTOR", 1.0),
    ("BOOST_IDEOLOGY_MAX_DRIFT_BY_OPERATIVE", 0.25),
    ("BOOST_IDEOLOGY_DRIFT_STACKING_FACTOR", 0.5),
    ("BOOST_IDEOLOGY_DEFENSE_FACTOR", 0.2),
    ("BOOST_IDEOLOGY_DAILY_XP_GAIN", 0.274),
    ("MIN_NATIONAL_COVERAGE_FOR_BOOST_IDEOLOGY", 0.01),
    ("INTEL_NETWORK_MIN_SUB_NETWORK_SIZE_FOR_DETECTION", 0.0),
    ("INTEL_NETWORK_MIN_NATIONAL_COVERAGE_FOR_DETECTION", 0.02),
    ("INTEL_NETWORK_MIN_SUB_NETWORK_NATIONAL_COVERAGE_FOR_DETECTION", 0.01),
    ("INTEL_NETWORK_MIN_SUB_NETWORK_STRENGTH_FOR_DETECTION", 10.0),
    ("INTEL_NETWORK_INTELLIGENCE_AGENCY_DEFENSE_TO_DETECTION_FACTOR", 2.0),
    ("INTEL_NETWORK_INTELLIGENCE_AGENCY_DEFENSE_DETECTION_SCALE_FACTOR", 0.0),
    ("INTEL_NETWORK_MAX_INTELLIGENCE_AGENCY_DEFENSE_DETECTION_SCALE_FACTOR", 1.0),
    ("INTEL_NETWORK_NATIONAL_COVERAGE_TO_DETECTION_CHANCE_FACTOR", 1.0),
    ("INTEL_NETWORK_SUB_NETWORK_STRENGTH_TO_DETECTION_CHANCE_FACTOR", 0.1),
    ("INTEL_NETWORK_SUB_NETWORK_NATIONAL_COVERAGE_TO_DETECTION_CHANCE_FACTOR", 3.0),
    ("INTEL_NETWORK_DETECTION_GLOBAL_FACTOR", 0.01),
];

#[derive(Debug, Clone, PartialEq)]
pub struct OperativeMissionRules {
    pub values: BTreeMap<String, f64>,
    /// PARTIES order; ideology join_faction_tension is distinct from the
    /// country's additive join_faction_tension_limit modifier.
    pub base_join_tension: [f64; 4],
    /// Native order: none, build, quiet, counter, resistance, ideology, trade,
    /// diplomatic pressure, propaganda. These are not the public command codes.
    pub detection_factors: [f64; 9],
}
impl Default for OperativeMissionRules {
    fn default() -> Self {
        Self {
            values: RULES.iter().map(|(k, n)| ((*k).into(), *n)).collect(),
            // A synthetic world without ideology data has no inferred gates.
            // Installed data replaces this with each ideology's native rule.
            base_join_tension: [0.0; 4],
            detection_factors: [0.0, 1.0, 1.0, 1.0, 0.0, 3.0, 0.1, 0.1, 3.0],
        }
    }
}
impl OperativeMissionRules {
    pub fn number(&self, key: &str) -> f64 {
        self.values.get(key).copied().unwrap_or(0.0)
    }
    pub fn load(game_dir: &std::path::Path) -> Result<Self, String> {
        let mut rules = Self::from_sections(&crate::defines::read_sections(&game_dir.join("common/defines")))?;
        let dir = game_dir.join("common/ideologies");
        if dir.exists() {
            rules.base_join_tension = [0.0; 4];
            let entries = std::fs::read_dir(&dir).map_err(|e| format!("read mission ideology gates {}: {e}", dir.display()))?;
            let mut files = Vec::new();
            for entry in entries {
                let path = entry.map_err(|e| format!("read mission ideology entry in {}: {e}", dir.display()))?.path();
                if path.extension().is_some_and(|e| e == "txt") {
                    files.push(path);
                }
            }
            files.sort();
            for file in files {
                let text = crate::pdx::read_text(&file).map_err(|e| format!("read mission ideology {}: {e}", file.display()))?;
                let (root, errors) = crate::pdx::parse(&text);
                if !errors.is_empty() {
                    return Err(format!("malformed mission ideology {}", file.display()));
                }
                let Some(ideologies) = root.get_block("ideologies") else {
                    continue;
                };
                for (i, party) in crate::world_data::PARTIES.iter().enumerate() {
                    let Some(body) = ideologies.get_block(party).and_then(|b| b.get_block("modifiers")) else {
                        continue;
                    };
                    if let Some(value) = body.get("join_faction_tension") {
                        let n = value.as_f64().filter(|n| n.is_finite()).ok_or("numeric finite ideology faction tension")?;
                        if let Some(slot) = rules.base_join_tension.get_mut(i) {
                            *slot = n;
                        }
                    }
                    if let Some(value) = body.get_block("hidden_modifier").and_then(|b| b.get("join_faction_tension")) {
                        let n = value.as_f64().filter(|n| n.is_finite()).ok_or("numeric finite hidden ideology faction tension")?;
                        if let Some(slot) = rules.base_join_tension.get_mut(i) {
                            *slot += n;
                        }
                    }
                }
            }
        }
        Ok(rules)
    }
    /// Present malformed data is refused; missing data retains synthetic defaults.
    pub fn from_sections(sections: &HashMap<String, HashMap<String, String>>) -> Result<Self, String> {
        let mut rules = Self::default();
        let Some(section) = sections.get("NOPERATIVES") else {
            return Ok(rules);
        };
        for &(key, _) in RULES {
            let Some(raw) = section.get(key) else {
                continue;
            };
            let value = raw.parse::<f64>().map_err(|_| format!("invalid NOperatives.{key}"))?;
            if !value.is_finite()
                || (value < 0.0
                    && !matches!(
                        key,
                        "BOOST_IDEOLOGY_MAX_DRIFT_BY_OPERATIVE" | "OPERATIVE_MAX_DAYS_HARMED" | "OPERATIVE_MAX_DAYS_FORCED_INTO_HIDING"
                    ))
            {
                return Err(format!("invalid NOperatives.{key}"));
            }
            rules.values.insert(key.into(), value);
        }
        if rules.number("COUNTER_INTELLIGENCE_TO_DEFENSE_DIVISOR") <= 0.0 {
            return Err("counter intelligence defense divisor must be positive".into());
        }
        if rules.number("INTEL_NETWORK_MAX_INTELLIGENCE_AGENCY_DEFENSE_DETECTION_SCALE_FACTOR") < 1.0 {
            return Err("network defense detection scale cap must be at least one".into());
        }
        if let Some(raw) = section.get("OPERATIVE_MISSION_DETECTION_CHANCE_FACTOR") {
            let parsed: Result<Vec<f64>, _> = raw.split(',').map(|s| s.trim().parse::<f64>()).collect();
            let values = parsed.map_err(|_| "invalid operative mission detection factors")?;
            if values.len() != 9 || values.iter().any(|n| !n.is_finite() || *n < 0.0) {
                return Err("operative mission detection factors require nine nonnegative values".into());
            }
            rules.detection_factors.copy_from_slice(&values);
        }
        Ok(rules)
    }
}

#[cfg(test)]
#[path = "operative_mission_rules_unit_tests.rs"]
mod tests;
