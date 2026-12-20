//! Game rules (`common/game_rules`: each rule's options and default) and the AI's lend-lease
//! wishes (`send_lend_lease_desire` entries of `common/ai_strategy`) and production preferences
//! (`equipment_production_factor` and `equipment_production_min_factories` entries).
use crate::pdx::{self, Block, Script};
use aoww_types::cast;
use std::collections::HashMap;
use std::path::Path;

/// One game rule: its options in file order and the default (the `default = { }` option, else
/// the first).
#[derive(Clone, Debug, Default)]
pub struct GameRule {
    pub name: String,
    pub options: Vec<String>,
    pub default: String,
}

/// A strategy plan's `send_lend_lease_desire` entries: towards `id`, `value` while `allowed` and
/// `enable` hold for the country.
#[derive(Clone, Debug, Default)]
pub struct LendLeaseDesire {
    pub allowed: Option<Script>,
    pub enable: Option<Script>,
    pub entries: Vec<(String, i32)>,
}

/// One production preference of a strategy plan: `id` is an equipment role (`infantry`,
/// `fighter`) or, for the `_archetype` forms, an equipment archetype.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductionPreference {
    pub id: String,
    pub archetype: bool,
    pub value: i32,
}

/// A strategy plan's production preferences while `allowed` and `enable` hold for the country.
#[derive(Clone, Debug, Default)]
pub struct ProductionStrategy {
    pub allowed: Option<Script>,
    pub enable: Option<Script>,
    pub factors: Vec<ProductionPreference>,
    pub min_factories: Vec<ProductionPreference>,
}

/// A strategy plan's research preferences while `allowed` and `enable` hold for the country:
/// `weights` are `research_weight_factor` percentages per technology, `forced` the
/// `research_tech` technologies the AI researches as soon as it can.
#[derive(Clone, Debug, Default)]
pub struct ResearchStrategy {
    pub allowed: Option<Script>,
    pub enable: Option<Script>,
    pub weights: Vec<(String, i32)>,
    pub forced: Vec<String>,
}

/// One `build_building` entry: the building `id`, an optional `target` (a state id, or a
/// province id for provincial buildings) and its weight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildEntry {
    pub id: String,
    pub target: Option<u32>,
    pub value: i32,
}

/// A strategy plan's construction preferences while `allowed` and `enable` hold for the
/// country: `build_building` entries and `building_target` minimums.
#[derive(Clone, Debug, Default)]
pub struct BuildStrategy {
    pub allowed: Option<Script>,
    pub enable: Option<Script>,
    pub builds: Vec<BuildEntry>,
    pub targets: Vec<(String, i32)>,
}

/// A strategy plan's `role_ratio` entries while `allowed` and `enable` hold: how many divisions
/// of each role the AI wants relative to the others.
#[derive(Clone, Debug, Default)]
pub struct RoleStrategy {
    pub allowed: Option<Script>,
    pub enable: Option<Script>,
    pub ratios: Vec<(String, i32)>,
}

#[derive(Clone, Debug, Default)]
pub struct GameRules {
    pub rules: Vec<GameRule>,
    pub lend_lease_desires: Vec<LendLeaseDesire>,
    pub production_strategies: Vec<ProductionStrategy>,
    pub research_strategies: Vec<ResearchStrategy>,
    pub build_strategies: Vec<BuildStrategy>,
    pub role_strategies: Vec<RoleStrategy>,
}

impl GameRules {
    pub fn rule(&self, name: &str) -> Option<&GameRule> {
        self.rules.iter().find(|r| r.name == name)
    }
}

fn files(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "txt")).collect();
    out.sort();
    out
}

pub fn load(game_dir: &Path) -> GameRules {
    let read = |dir: &str| -> Vec<String> { files(&game_dir.join(dir)).iter().filter_map(|p| pdx::read_text(p).ok()).collect() };
    from_texts(&read("common/game_rules"), &read("common/ai_strategy"))
}

pub fn from_texts(rule_texts: &[String], strategy_texts: &[String]) -> GameRules {
    let mut data = GameRules::default();
    for src in rule_texts {
        let (root, _) = pdx::parse(src);
        for item in &root.items {
            let (Some(name), Some(b)) = (item.key, item.value.as_block()) else { continue };
            let mut rule = GameRule { name: name.to_owned(), ..Default::default() };
            let mut default = None;
            for o in &b.items {
                let (Some(k @ ("option" | "default")), Some(ob)) = (o.key, o.value.as_block()) else { continue };
                let Some(option) = ob.get_str("name") else { continue };
                if k == "default" {
                    default = Some(option.to_owned());
                }
                rule.options.push(option.to_owned());
            }
            let Some(first) = rule.options.first().cloned() else { continue };
            rule.default = default.unwrap_or(first);
            data.rules.retain(|r| r.name != rule.name);
            data.rules.push(rule);
        }
    }
    let consts = HashMap::new();
    for src in strategy_texts {
        let (root, _) = pdx::parse(src);
        for item in &root.items {
            let Some(b) = item.value.as_block() else { continue };
            let strategies = || b.items.iter().filter(|i| i.key == Some("ai_strategy")).filter_map(|i| i.value.as_block());
            let entries: Vec<(String, i32)> = strategies()
                .filter(|s| s.get_str("type") == Some("send_lend_lease_desire"))
                .filter_map(|s| Some((s.get_str("id")?.to_owned(), cast::f64_to_i32(s.get_f64("value")?))))
                .collect();
            let preferences = |kind: &str| -> Vec<ProductionPreference> {
                strategies()
                    .filter_map(|s| {
                        let ty = s.get_str("type")?;
                        let archetype = ty.strip_prefix(kind)? == "_archetype";
                        if !archetype && ty != kind {
                            return None;
                        }
                        Some(ProductionPreference {
                            id: s.get_str("id")?.to_owned(),
                            archetype,
                            value: cast::f64_to_i32(s.get_f64("value")?),
                        })
                    })
                    .collect()
            };
            let factors = preferences("equipment_production_factor");
            let min_factories = preferences("equipment_production_min_factories");
            let script = |k: &str| b.get_block(k).map(|x: &Block| Script::from_block(x, &consts));
            if !factors.is_empty() || !min_factories.is_empty() {
                data.production_strategies.push(ProductionStrategy {
                    allowed: script("allowed"),
                    enable: script("enable"),
                    factors,
                    min_factories,
                });
            }
            let weights: Vec<(String, i32)> = strategies()
                .filter(|s| s.get_str("type") == Some("research_weight_factor"))
                .filter_map(|s| Some((s.get_str("id")?.to_owned(), cast::f64_to_i32(s.get_f64("value")?))))
                .collect();
            let forced: Vec<String> = strategies()
                .filter(|s| s.get_str("type") == Some("research_tech") && s.get_f64("value").is_some_and(|v| v > 0.0))
                .filter_map(|s| Some(s.get_str("id")?.to_owned()))
                .collect();
            if !weights.is_empty() || !forced.is_empty() {
                data.research_strategies.push(ResearchStrategy { allowed: script("allowed"), enable: script("enable"), weights, forced });
            }
            let builds: Vec<BuildEntry> = strategies()
                .filter(|s| s.get_str("type") == Some("build_building"))
                .filter_map(|s| {
                    Some(BuildEntry {
                        id: s.get_str("id")?.to_owned(),
                        target: s.get_f64("target").map(|t| cast::f64_to_u32(t.max(0.0))),
                        value: cast::f64_to_i32(s.get_f64("value")?),
                    })
                })
                .collect();
            let targets: Vec<(String, i32)> = strategies()
                .filter(|s| s.get_str("type") == Some("building_target"))
                .filter_map(|s| Some((s.get_str("id")?.to_owned(), cast::f64_to_i32(s.get_f64("value")?))))
                .collect();
            let ratios: Vec<(String, i32)> = strategies()
                .filter(|s| s.get_str("type") == Some("role_ratio"))
                .filter_map(|s| Some((s.get_str("id")?.to_owned(), cast::f64_to_i32(s.get_f64("value")?))))
                .collect();
            if !ratios.is_empty() {
                data.role_strategies.push(RoleStrategy { allowed: script("allowed"), enable: script("enable"), ratios });
            }
            if !builds.is_empty() || !targets.is_empty() {
                data.build_strategies.push(BuildStrategy { allowed: script("allowed"), enable: script("enable"), builds, targets });
            }
            if entries.is_empty() {
                continue;
            }
            data.lend_lease_desires.push(LendLeaseDesire { allowed: script("allowed"), enable: script("enable"), entries });
        }
    }
    data
}
