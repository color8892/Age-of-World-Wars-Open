//! Pure game-data models, state/country history parsers, and autonomy/wargoal loaders.
use aoww_types::cast;

use crate::pdx::{self, Block, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const REACTOR_IDS: [&str; 3] = ["nuclear_reactor", "nuclear_reactor_heavy_water", "commercial_nuclear_reactor"];

pub use aoww_types::{LeaderInfo, RosterLeader};

/// 1936 start values from `history/countries/*.txt`.
#[derive(Clone, Debug, Default)]
pub struct CountryHistory {
    pub ruling_party: Option<String>,
    /// The `set_politics` election fields, or `None` when the history writes
    /// no `elections_allowed` at all.
    pub elections: Option<CountryElections>,
    /// Unconditional start-date cosmetic identity; conditional history is not replayed here.
    pub cosmetic_tag: Option<String>,
    /// The start's undated `set_power_balance`: (id, left side, right side, set_value).
    pub power_balance: Option<(String, Option<String>, Option<String>, Option<f64>)>,
    /// 0..1
    pub stability: Option<f64>,
    pub war_support: Option<f64>,
    pub convoys: Option<i64>,
    /// Party popularity 0..1, in `PARTIES` order.
    pub popularity: Option<[f64; 4]>,
    pub puppets: Vec<String>,
    /// Subject autonomy chosen by start-date `set_autonomy` history effects.
    pub autonomy: std::collections::BTreeMap<String, InitialAutonomy>,
    pub guarantees: Vec<String>,
    pub faction: Option<String>,
    pub faction_members: Vec<String>,
    pub technologies: Vec<String>,
    /// Active 1936 historical light designs used only by USA/JAP tank reconnaissance.
    pub light_recon_designs: Vec<crate::pdx::Script>,
    /// Active native equipment variant candidates, classified by catalogs when consumed.
    pub initial_equipment_variants: Vec<crate::pdx::Script>,
    /// `complete_special_project` effects admitted by the country history at the 1936 start.
    /// These are retained in source order, with the original effect AST for world initialization.
    pub historical_special_projects: Vec<crate::pdx::Script>,
    /// Selected start-date persistent array effects, retaining their original scope AST.
    /// Only this bounded initializer subset is replayed; unrelated history effects remain typed.
    pub initial_arrays: Vec<crate::pdx::Script>,
    /// Array-producing wrappers outside the bounded replay subset; never guessed or flattened.
    pub initial_array_pending: Vec<String>,
    pub research_slots: u8,
    /// Ideas (national spirits, laws, advisors) the country starts with.
    pub ideas: Vec<String>,
    /// Grand doctrines (land, sea, air) the country starts with.
    pub grand_doctrines: Vec<String>,
    /// Starting army file in history/units (`set_oob`), without `.txt`. The
    /// first one in the file is the one without DLC.
    pub oob: Option<String>,
    /// Starting air and naval order-of-battle files (`set_air_oob`,
    /// `set_naval_oob`), the variants for the installed DLC.
    pub air_oob: Option<String>,
    pub naval_oob: Option<String>,
    /// Initial scripted variables (`set_variable`).
    pub variables: HashMap<String, f64>,
    /// Starting recruited characters (`recruit_character`).
    pub recruited_characters: Vec<String>,
    /// `create_operative_leader` candidates of the start date, with the `limit`s of the `if`
    /// blocks around each (all must hold, e.g. `has_dlc = "La Resistance"`).
    pub operative_leaders: Vec<HistoryOperative>,
    /// `declare_war_on` of the start date, with the `limit`s of the `if` blocks around each.
    pub wars: Vec<HistoryWar>,
    /// Technology sharing groups joined by the start-date history (`add_to_tech_sharing_group`).
    pub tech_sharing_groups: Vec<String>,
    /// Country leader in office in 1936.
    pub leader: Option<LeaderInfo>,
    /// Every leader role the starting characters and `create_country_leader` give, in order.
    pub roster: Vec<RosterLeader>,
}

/// Borrowed scenario information for presentation and design previews.
/// Loading, asset mounts and the simulation runtime stay outside this interface.
pub trait ScenarioCatalog: Sync {
    fn tag(&self, tag: &str) -> Option<u16>;
    fn countries(&self) -> &[Country];
    fn states(&self) -> &[StateDef];
    fn history(&self) -> &[CountryHistory];
    fn installed_dlcs(&self) -> &HashSet<String>;
    fn regions(&self) -> &crate::strategic_regions::RegionData;
    fn tech(&self) -> &crate::tech::TechData;
    fn defines(&self) -> &crate::defines::Defines;
}

#[path = "world_data_history.rs"]
mod history;
pub use history::*;

pub struct Country {
    pub tag: String,
    pub color: [u8; 3],
    pub ui_color: Option<[u8; 3]>,
}

pub struct StateDef {
    pub catalog_buildings: Vec<(u32, String, u16, Option<crate::pdx::Script>)>,
    pub id: u32,
    pub owner: Option<u16>,
    /// Countries whose cores are listed in the state's start-date history.
    pub cores: Vec<u16>,
    /// First-occurrence order of validated direct, undated `add_core_of` entries.
    /// `None` marks unsupported or malformed core history; this is not a full
    /// native new-game history replay. `cores` remains sorted membership.
    pub undated_core_order: Option<Vec<u16>>,
    pub category: String,
    /// State-level `impassable = yes` from `history/states`, distinct from map adjacency flags.
    pub impassable: bool,
    pub demilitarized: bool,
    pub provinces: Vec<u32>,
    pub manpower: i64,
    pub civ_factories: i32,
    pub mil_factories: i32,
    pub dockyards: i32,
    pub extra_slots: i32,
    pub infrastructure: i32,
    /// The state's resources, indexed by `sim::res` (oil, aluminium, rubber,
    /// tungsten, steel, chromium).
    pub resources: [i32; aoww_types::res::N],
    /// Coal (the seventh resource, `ENERGY_RESOURCE`). Read-only for now: it feeds the energy
    /// readout only, see docs/economy-supply.md#script-energy-evidence.
    pub coal: i32,
    pub synthetic_refinery: i32,
    /// (province, victory points)
    pub victory_points: Vec<(u32, i32)>,
    /// (province, bunker level 1..=10)
    pub land_forts: Vec<(u32, u8)>,
    /// (province, coastal bunker level 1..=10)
    pub coastal_forts: Vec<(u32, u8)>,
    /// (province, naval base level 1..=10)
    pub naval_bases: Vec<(u32, u8)>,
    /// (province, building) for the special project facilities in the start-date history.
    pub facilities: Vec<(u32, String)>,
    /// State-level nuclear production buildings, distinct from research facilities.
    pub reactors: Vec<(String, u8)>,
    /// Air base level 0..=10
    pub air_base: u8,
    /// Completed state AA/radar levels from start-date building history.
    pub anti_air: u8,
    pub radar: u8,
    pub rocket_site: u8,
    pub energy_infrastructure: u8,
    pub industrial_infrastructure: u8,
    pub dams: Vec<(u32, String, u8)>,
}

/// The game's four ideologies, in the order used for popularities.
pub const PARTIES: [&str; 4] = ["democratic", "fascism", "communism", "neutrality"];

/// One start-date `create_operative_leader` of a country history.
#[derive(Clone, Debug)]
pub struct HistoryOperative {
    pub limits: Vec<crate::pdx::Script>,
    pub leader: crate::pdx::Script,
}

/// One start-date `declare_war_on` of a country history: on `target`, with the war goal `kind`
/// when it names one, while every `limit` around it holds.
#[derive(Clone, Debug)]
pub struct HistoryWar {
    pub limits: Vec<crate::pdx::Script>,
    pub target: String,
    pub kind: Option<String>,
}

/// Start-date election settings of a country history's `set_politics`: while
/// `allowed` holds, the game schedules `on_new_term_election` every
/// `frequency_months` months after `last_election`. See docs/country.md#elections.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CountryElections {
    pub allowed: bool,
    /// Months between terms, as the history wrote it. Only TUR (allowed) and
    /// HAW (disallowed) write none in the vanilla 1936 start; the world layer
    /// treats a missing cadence as never scheduling a term.
    pub frequency_months: Option<u32>,
    /// The `last_election` date as written (`"1932.11.8"`-style), if any.
    pub last_election: Option<(u32, u32, u32)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InitialAutonomy {
    pub state: String,
    /// 0..1, when the history script specifies an explicit freedom level.
    pub freedom_level: Option<f64>,
}

/// One war goal type from `common/wargoals/*.txt`: the id and the idle days
/// before the goal lapses (`expire`). `None` when the type does not expire —
/// in the vanilla file the claims, cores, annexation, civil war, topple and
/// independence goals. See docs/country.md#wargoal-sources.
#[derive(Clone, Debug, PartialEq)]
pub struct WargoalType {
    pub id: String,
    pub expire_days: Option<u32>,
}

/// The `wargoal_types` of every `common/wargoals/*.txt`, files sorted by name
/// and definitions in file order; a repeated id keeps the last definition.
/// A missing directory or an empty table supplies no synthetic expiry data.
/// Present unreadable/malformed data is a hard failure, never a permanent goal.
pub fn load_wargoal_types(game_dir: &Path) -> Result<Vec<WargoalType>, String> {
    let dir = game_dir.join("common/wargoals");
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read wargoal directory {}: {error}", dir.display())),
    };
    let mut paths: Vec<_> = entries
        .map(|entry| entry.map(|e| e.path()).map_err(|error| format!("cannot enumerate wargoal directory {}: {error}", dir.display())))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    paths.sort();
    let mut out: Vec<WargoalType> = Vec::new();
    for p in paths {
        let text = pdx::read_text(&p).map_err(|error| format!("cannot read wargoal file {}: {error}", p.display()))?;
        let (root, errors) = pdx::parse(&text);
        if !errors.is_empty() {
            return Err(format!("malformed wargoal file {}: {errors:?}", p.display()));
        }
        for definition in root.items.iter().filter(|item| item.key == Some("wargoal_types")) {
            if definition.op != pdx::Op::Eq {
                return Err(format!("wargoal_types must be assigned in {}", p.display()));
            }
            let Value::Block(block) = &definition.value else {
                return Err(format!("wargoal_types must be a block in {}", p.display()));
            };
            for item in &block.items {
                let name =
                    item.key.filter(|name| !name.is_empty()).ok_or_else(|| format!("wargoal type id is missing in {}", p.display()))?;
                if item.op != pdx::Op::Eq {
                    return Err(format!("wargoal type {name} must be assigned in {}", p.display()));
                }
                let Value::Block(body) = &item.value else {
                    return Err(format!("wargoal type {name} must be a block in {}", p.display()));
                };
                let mut expiry = body.items.iter().filter(|field| field.key == Some("expire"));
                let expire_days = expiry
                    .next()
                    .map(|field| {
                        if expiry.next().is_some() {
                            return Err(format!("duplicate expire for wargoal {name} in {}", p.display()));
                        }
                        if field.op != pdx::Op::Eq {
                            return Err(format!("expire for wargoal {name} must be assigned in {}", p.display()));
                        }
                        field
                            .value
                            .as_str()
                            .and_then(|raw| raw.parse::<u32>().ok())
                            .filter(|days| *days > 0)
                            .ok_or_else(|| format!("expire for wargoal {name} must be a positive u32 integer in {}", p.display()))
                    })
                    .transpose()?;
                if let Some(existing) = out.iter_mut().find(|t| t.id == name) {
                    existing.expire_days = expire_days;
                } else {
                    out.push(WargoalType { id: name.to_owned(), expire_days });
                }
            }
        }
    }
    Ok(out)
}

/// A subject tier from `common/autonomous_states`.
#[derive(Clone, Debug, Default)]
pub struct AutonomyStateDef {
    pub id: String,
    pub min_freedom_level: f64,
    pub is_puppet: bool,
    pub is_default: bool,
    /// The tier's modifier to autonomy gained from all sources.
    pub autonomy_gain_global_factor: f64,
    /// Whether the overlord may start constructions in this tier's territory
    /// (vanilla `can_master_build_for_us`).
    pub can_master_build_for_us: bool,
    /// `rule = { can_not_declare_war = yes ... }`: what a country at this tier may do.
    pub rules: Vec<(String, bool)>,
    /// `extra_trade_to_overlord_factor`: the share of the resources the subject keeps back from the
    /// market that its overlord can still buy.
    pub extra_trade_to_overlord: f64,
    /// `overlord_trade_cost_factor` (negative): the overlord pays this much less per unit, so one
    /// civilian factory buys 1 / (1 + factor) times as many.
    pub overlord_trade_cost: f64,
    /// License-cost factor between this subject and its master (in either direction).
    pub license_subject_master_purchase_cost: f64,
    /// Native tier share of the subject's peace contribution transferred to its master.
    pub peace_score_ratio_transferred_to_overlord: f64,
    /// `cic_to_overlord_factor`, `mic_to_overlord_factor`: the share of the subject's civilian and
    /// military factories its overlord controls instead (dockyards are not affected).
    pub civ_to_overlord: f64,
    pub mil_to_overlord: f64,
    /// `autonomy_manpower_share`: the share of a colonial division's manpower the subject pays when
    /// its overlord recruits one with the subject's template.
    pub manpower_share: f64,
    /// `research_sharing_per_country_bonus_factor`: scales the technology sharing bonus a subject
    /// at this tier receives (puppets −0.5).
    pub research_sharing_factor: f64,
    /// `lend_lease_tension_with_overlord`: added to the overlord's lend-lease tension limit
    /// towards a subject at this tier.
    pub lend_lease_tension_with_overlord: f64,
    /// Vanilla transition conditions from `common/autonomous_states`.
    pub allowed: Option<pdx::Script>,
    pub can_take_level: Option<pdx::Script>,
    pub can_lose_level: Option<pdx::Script>,
}

pub fn hsv_to_rgb(h: f64, s: f64, v: f64) -> [u8; 3] {
    let h = (h.fract() + 1.0).fract() * 6.0;
    let i = h.floor();
    let f = h - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match cast::f64_to_i32(i) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let c = |x: f64| cast::f64_to_u8((x.clamp(0.0, 1.0) * 255.0).round());
    [c(r), c(g), c(b)]
}

pub fn parse_color(v: &Value) -> Option<[u8; 3]> {
    let (tag, block) = match v {
        Value::Tagged(t, b) => (t.to_ascii_lowercase(), b),
        Value::Block(b) => ("rgb".to_owned(), b),
        _ => return None,
    };
    let n: Vec<f64> = block.values().filter_map(|v| v.as_f64()).collect();
    let &[x, y, z, ..] = n.as_slice() else {
        return None;
    };
    Some(match tag.as_str() {
        "hsv" => hsv_to_rgb(x, y, z),
        "hsv360" => hsv_to_rgb(x / 360.0, y / 100.0, z / 100.0),
        _ => [cast::f64_to_u8(x), cast::f64_to_u8(y), cast::f64_to_u8(z)],
    })
}

pub fn script_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    files.sort();
    files
}

pub fn load_country_scorers(game_dir: &Path) -> Result<std::collections::BTreeMap<String, pdx::Script>, String> {
    let mut scorers = std::collections::BTreeMap::new();
    for file in script_files(&game_dir.join("common/scorers/country")) {
        let text = pdx::read_text(&file).map_err(|e| format!("country scorer {}: {e}", file.display()))?;
        let (root, warnings) = pdx::parse(&text);
        if !warnings.is_empty() {
            return Err(format!("country scorer {} has parse warnings: {warnings:?}", file.display()));
        }
        for item in &root.items {
            if let (Some(id), Some(block)) = (item.key, item.value.as_block()) {
                scorers.insert(id.to_owned(), pdx::Script::from_block(block, &Default::default()));
            }
        }
    }
    Ok(scorers)
}

pub fn load_army_hq_history(game_dir: &Path) -> Result<Option<pdx::Script>, String> {
    let file = game_dir.join("history/general/taog_hq_template.txt");
    if !file.exists() {
        return Ok(None);
    }
    let text = pdx::read_text(&file).map_err(|e| format!("HQ history {}: {e}", file.display()))?;
    let (root, warnings) = pdx::parse(&text);
    if !warnings.is_empty() {
        return Err(format!("HQ history {} has parse warnings: {warnings:?}", file.display()));
    }
    Ok(Some(pdx::Script::from_block(&root, &Default::default())))
}

/// Cosmetic definitions first, explicit country colour overrides last.
pub fn load_cosmetic_colors(game_dir: &Path, field: &str) -> HashMap<String, [u8; 3]> {
    let mut out = HashMap::new();
    for file in ["cosmetic.txt", "colors.txt"] {
        let Ok(text) = pdx::read_text(&game_dir.join("common/countries").join(file)) else {
            continue;
        };
        let (root, _) = pdx::parse(&text);
        for item in &root.items {
            let (Some(tag), Some(block)) = (item.key, item.value.as_block()) else {
                continue;
            };
            if let Some(color) = block.get(field).and_then(parse_color) {
                out.insert(tag.to_owned(), color);
            }
        }
    }
    out
}

pub fn undated_core_order(state: &Block, tag_index: &HashMap<String, u16>) -> Option<Vec<u16>> {
    fn contains_core_mutation(block: &Block) -> bool {
        block.items.iter().any(|item| {
            matches!(item.key, Some("add_core_of" | "remove_core_of" | "add_state_core" | "remove_state_core"))
                || item.value.as_block().is_some_and(contains_core_mutation)
        })
    }
    let mut histories = state.items.iter().filter(|item| item.key == Some("history"));
    let Some(history) = histories.next() else {
        return Some(Vec::new());
    };
    if histories.next().is_some() || history.op != pdx::Op::Eq {
        return None;
    }
    let pdx::Value::Block(history) = &history.value else {
        return None;
    };
    let mut order = Vec::new();
    for item in &history.items {
        match item.key {
            Some("add_core_of") => {
                if item.op != pdx::Op::Eq {
                    return None;
                }
                let country = *tag_index.get(item.value.as_str()?)?;
                if !order.contains(&country) {
                    order.push(country);
                }
            }
            Some("remove_core_of" | "add_state_core" | "remove_state_core") => return None,
            _ if item.value.as_block().is_some_and(contains_core_mutation) => return None,
            _ => {}
        }
    }
    Some(order)
}

pub fn parse_state(root: &Block, tag_index: &HashMap<String, u16>) -> Result<Option<StateDef>, String> {
    let Some(s) = root.get_block("state") else { return Ok(None) };
    let history = s.get_block("history");
    let owner = history.and_then(|h| h.get_str("owner")).and_then(|t| tag_index.get(t).copied());
    let mut cores: Vec<u16> = history
        .into_iter()
        .flat_map(|h| h.get_all("add_core_of"))
        .filter_map(|v| v.as_str().and_then(|tag| tag_index.get(tag).copied()))
        .collect();
    cores.sort_unstable();
    cores.dedup();
    let buildings = history.and_then(|h| h.get_block("buildings"));
    let b = |k: &str| cast::wrap_i64_to_i32(buildings.and_then(|b| b.get_i64(k)).unwrap_or(0));
    let air_building = |key: &str| -> Result<u8, String> {
        let Some(value) = buildings.and_then(|b| b.get(key)) else { return Ok(0) };
        let level = value.as_i64().filter(|v| (0..=15).contains(v)).ok_or_else(|| format!("state history has invalid {key} level"))?;
        Ok(cast::to_u8(level))
    };
    let resources = s.get_block("resources");
    let coal = cast::to_i32(resources.and_then(|r| r.get_i64("coal")).unwrap_or(0).clamp(0, i32::MAX as i64));
    let resources = crate::resources::parse(resources);
    let synthetic_refinery = b("synthetic_refinery");
    let provinces: Vec<u32> =
        s.get_block("provinces").map(|p| p.values().filter_map(|v| v.as_i64()).map(cast::wrap_i64_to_u32).collect()).unwrap_or_default();
    let mut land_forts: Vec<(u32, u8)> = Vec::new();
    let mut coastal_forts: Vec<(u32, u8)> = Vec::new();
    let mut naval_bases: Vec<(u32, u8)> = Vec::new();
    let mut facilities: Vec<(u32, String)> = Vec::new();
    let mut dams = Vec::new();
    if let Some(b_blk) = buildings {
        for item in &b_blk.items {
            if let Some(k) = item.key
                && let Ok(prov_id) = k.parse::<u32>()
                && let Some(p_blk) = item.value.as_block()
            {
                for id in ["dam", "dam_mountain", "cataract_dam_mountain"] {
                    if let Some(value) = p_blk.get(id) {
                        let level = value
                            .as_i64()
                            .filter(|&n| (0..=1).contains(&n))
                            .ok_or_else(|| format!("invalid historical {id} level in province {prov_id}"))?;
                        if level > 0 {
                            dams.push((prov_id, id.to_owned(), cast::to_u8(level)));
                        }
                    }
                }
                if let Some(b) = p_blk.get_i64("bunker")
                    && b > 0
                {
                    land_forts.push((prov_id, cast::wrap_i64_to_u8(b.min(10))));
                }
                if let Some(cb) = p_blk.get_i64("coastal_bunker")
                    && cb > 0
                {
                    coastal_forts.push((prov_id, cast::wrap_i64_to_u8(cb.min(10))));
                }
                if let Some(nb) = p_blk.get_i64("naval_base")
                    && nb > 0
                {
                    naval_bases.push((prov_id, cast::wrap_i64_to_u8(nb.min(10))));
                }
                for f in &p_blk.items {
                    if let Some(k) = f.key.filter(|k| k.ends_with("_facility"))
                        && f.value.as_i64().is_some_and(|n| n > 0)
                    {
                        facilities.push((prov_id, k.to_owned()));
                    }
                }
            }
        }
        if land_forts.is_empty()
            && let Some(b) = b_blk.get_i64("bunker")
            && b > 0
            && let Some(&first) = provinces.first()
        {
            land_forts.push((first, cast::to_u8(b.min(10))));
        }
        if coastal_forts.is_empty()
            && let Some(cb) = b_blk.get_i64("coastal_bunker")
            && cb > 0
            && let Some(&first) = provinces.first()
        {
            coastal_forts.push((first, cast::to_u8(cb.min(10))));
        }
        if naval_bases.is_empty()
            && let Some(nb) = b_blk.get_i64("naval_base")
            && nb > 0
            && let Some(&first) = provinces.first()
        {
            naval_bases.push((first, cast::to_u8(nb.min(10))));
        }
    }
    let victory_points = history
        .map(|h| {
            h.get_all("victory_points")
                .filter_map(|v| {
                    let n: Vec<i64> = v.as_block()?.values().filter_map(|x| x.as_i64()).collect();
                    let &[province, value, ..] = n.as_slice() else { return None };
                    Some((cast::wrap_i64_to_u32(province), cast::wrap_i64_to_i32(value)))
                })
                .collect()
        })
        .unwrap_or_default();
    let keystone = |name: &str| -> Result<u8, String> {
        let Some(v) = buildings.and_then(|b| b.get(name)) else { return Ok(0) };
        let level = v.as_i64().filter(|&n| (0..=1).contains(&n)).ok_or_else(|| format!("invalid historical {name}"))?;
        Ok(cast::to_u8(level))
    };
    let energy_infrastructure = keystone("energy_infrastructure")?;
    let industrial_infrastructure = keystone("industrial_infrastructure")?;
    if energy_infrastructure as u16 + industrial_infrastructure as u16 > 1 {
        return Err("historical infrastructure keystone group exceeds one level".to_owned());
    }
    let mut catalog_buildings = Vec::new();
    if let Some(buildings) = buildings {
        for item in &buildings.items {
            let Some(key) = item.key else {
                continue;
            };
            if let Ok(province) = key.parse::<u32>() {
                if let Some(block) = item.value.as_block() {
                    for entry in &block.items {
                        let Some(id) = entry.key else {
                            continue;
                        };
                        let declared = entry.value.as_i64().or_else(|| entry.value.as_block().and_then(|b| b.get_i64("level")));
                        let allowed = entry
                            .value
                            .as_block()
                            .and_then(|b| b.get_block("allowed"))
                            .map(|b| crate::pdx::Script::from_block(b, &Default::default()));
                        if let Some(level) = declared.filter(|&n| n > 0 && n <= u16::MAX as i64) {
                            catalog_buildings.push((province, id.into(), cast::to_u16(level), allowed));
                        }
                    }
                }
            } else {
                let declared = item.value.as_i64().or_else(|| item.value.as_block().and_then(|b| b.get_i64("level")));
                let allowed = item
                    .value
                    .as_block()
                    .and_then(|b| b.get_block("allowed"))
                    .map(|b| crate::pdx::Script::from_block(b, &Default::default()));
                if let Some(level) = declared.filter(|&n| n > 0 && n <= u16::MAX as i64) {
                    catalog_buildings.push((0, key.into(), cast::to_u16(level), allowed));
                }
            }
        }
    }
    let Some(id) = s.get_i64("id") else { return Ok(None) };
    let mut reactors = Vec::new();
    if let Some(b_blk) = buildings {
        for reactor_id in REACTOR_IDS {
            let Some(value) = b_blk.get(reactor_id) else { continue };
            let level = value
                .as_i64()
                .filter(|v| (0..=255).contains(v))
                .ok_or_else(|| format!("invalid historical reactor level in state {:?}", s.get_i64("id")))?;
            if level > 0 {
                reactors.push((reactor_id.to_owned(), cast::to_u8(level)));
            }
        }
    }
    let rocket_site = match buildings.and_then(|b| b.get("rocket_site")) {
        None => 0,
        Some(v) => {
            cast::to_u8(v.as_i64().filter(|n| (0..=3).contains(n)).ok_or_else(|| "state history has invalid rocket_site level".to_owned())?)
        }
    };
    Ok(Some(StateDef {
        catalog_buildings,
        id: cast::wrap_i64_to_u32(id),
        owner,
        cores,
        undated_core_order: undated_core_order(s, tag_index),
        category: s.get_str("state_category").unwrap_or("").to_owned(),
        impassable: s.get_str("impassable") == Some("yes"),
        demilitarized: history.and_then(|h| h.get_str("set_demilitarized_zone")) == Some("yes"),
        provinces,
        manpower: s.get_i64("manpower").unwrap_or(0),
        civ_factories: b("industrial_complex"),
        mil_factories: b("arms_factory"),
        dockyards: b("dockyard"),
        extra_slots: cast::wrap_i64_to_i32(history.and_then(|h| h.get_i64("add_extra_state_shared_building_slots")).unwrap_or(0)),
        infrastructure: b("infrastructure").max(1),
        resources,
        coal,
        synthetic_refinery,
        victory_points,
        land_forts,
        coastal_forts,
        naval_bases,
        facilities,
        dams,
        energy_infrastructure,
        industrial_infrastructure,
        reactors,
        air_base: cast::to_u8(b("air_base").clamp(0, 10)),
        anti_air: air_building("anti_air_building")?,
        radar: air_building("radar_station")?,
        rocket_site,
    }))
}

/// Direct numeric scopes in country history may also set a state's starting
/// demilitarization (for example Finland's Åland state 145).
pub fn apply_country_state_demilitarization(game_dir: &Path, states: &mut [StateDef]) {
    for file in script_files(&game_dir.join("history/countries")) {
        let Ok(text) = pdx::read_text(&file) else { continue };
        let (root, _) = pdx::parse(&text);
        for item in &root.items {
            let Some(id) = item.key.and_then(|k| k.parse::<u32>().ok()) else { continue };
            let Some(value) = item.value.as_block().and_then(|b| b.get_str("set_demilitarized_zone")) else { continue };
            if let Some(state) = states.binary_search_by_key(&id, |s| s.id).ok().and_then(|i| states.get_mut(i)) {
                state.demilitarized = value.eq_ignore_ascii_case("yes");
            }
        }
    }
}

/// First value for `key` anywhere in the tree, depth first. Start values such
/// as `set_politics` are sometimes nested in conditional or dated blocks; the
/// first occurrence is the unconditional 1936 one in the game's files.
/// The block to search inside `item`, skipping dated blocks
/// (`1939.1.1 = { ... }`): they set up later start dates, not 1936.
pub fn nested<'b, 'a>(item: &'b crate::pdx::Item<'a>) -> Option<&'b Block<'a>> {
    let dated =
        item.key.is_some_and(|k| k.split('.').count() == 3 && k.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())));
    if dated { None } else { item.value.as_block() }
}

pub fn find_value<'a>(b: &Block<'a>, key: &str) -> Option<&'a str> {
    for item in &b.items {
        if item.key == Some(key)
            && let Some(s) = item.value.as_str()
        {
            return Some(s);
        }
        if let Some(found) = nested(item).and_then(|blk| find_value(blk, key)) {
            return Some(found);
        }
    }
    None
}

/// The `set_politics` election settings of a country history: `elections_allowed`,
/// `election_frequency` (months) and `last_election`, each the first value in
/// the tree like `ruling_party`. `None` when the history writes no
/// `elections_allowed` at all — such a country never holds elections.
pub fn initial_elections(root: &Block) -> Option<CountryElections> {
    let allowed = find_value(root, "elections_allowed")?.eq_ignore_ascii_case("yes");
    let frequency_months = find_value(root, "election_frequency")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|f| f.is_finite() && *f >= 1.0 && *f <= u16::MAX as f64 && f.fract() == 0.0)
        .map(cast::f64_to_u32);
    let last_election = find_value(root, "last_election").and_then(parse_history_date);
    Some(CountryElections { allowed, frequency_months, last_election })
}

/// A `"1932.11.8"`-style history date. The day is kept as written (the
/// campaign calendar clamps month length when converting to a day number).
pub fn parse_history_date(s: &str) -> Option<(u32, u32, u32)> {
    let mut it = s.split('.');
    let y: u32 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let d: u32 = it.next()?.parse().ok()?;
    (it.next().is_none() && y > 0 && (1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m, d))
}

/// First block for `key` anywhere in the tree, depth first (see `find_value`).
pub fn find_block<'b, 'a>(b: &'b Block<'a>, key: &str) -> Option<&'b Block<'a>> {
    for item in &b.items {
        if item.key == Some(key)
            && let Some(blk) = item.value.as_block()
        {
            return Some(blk);
        }
        if let Some(found) = nested(item).and_then(|blk| find_block(blk, key)) {
            return Some(found);
        }
    }
    None
}

pub fn find_puppets(b: &Block, out: &mut Vec<String>) {
    for item in &b.items {
        if item.key == Some("puppet") {
            if let Some(s) = item.value.as_str()
                && s.len() == 3
            {
                out.push(s.to_ascii_uppercase());
            }
        } else if item.key == Some("set_autonomy")
            && let Some(blk) = item.value.as_block()
            && let Some(t) = blk.get_str("target").or_else(|| blk.get_str("puppet"))
            && t.trim().len() == 3
            && !blk.get_str("autonomous_state").is_some_and(|state| state.trim().eq_ignore_ascii_case("autonomy_free"))
        {
            out.push(t.trim().to_ascii_uppercase());
        }
        if let Some(blk) = nested(item) {
            find_puppets(blk, out);
        }
    }
}

pub fn find_initial_autonomy(b: &Block, out: &mut std::collections::BTreeMap<String, InitialAutonomy>) {
    for item in &b.items {
        if item.key.is_some_and(|key| key.eq_ignore_ascii_case("set_autonomy"))
            && let Some(block) = item.value.as_block()
            && let (Some(target), Some(state)) =
                (block.get_str("target").or_else(|| block.get_str("puppet")), block.get_str("autonomous_state"))
            && target.trim().len() == 3
        {
            out.insert(
                target.trim().to_ascii_uppercase(),
                InitialAutonomy {
                    state: state.trim().to_ascii_lowercase(),
                    freedom_level: block.get_f64("freedom_level").map(|v| v.clamp(0.0, 1.0)),
                },
            );
        }
        if let Some(block) = nested(item) {
            find_initial_autonomy(block, out);
        }
    }
}

pub fn load_autonomy_states(game_dir: &Path) -> Result<Vec<AutonomyStateDef>, String> {
    let mut states = vec![AutonomyStateDef {
        id: "autonomy_free".to_owned(),
        min_freedom_level: 1.0,
        is_puppet: false,
        is_default: true,
        autonomy_gain_global_factor: 0.0,
        can_master_build_for_us: false,
        rules: Vec::new(),
        extra_trade_to_overlord: 0.0,
        overlord_trade_cost: 0.0,
        license_subject_master_purchase_cost: 0.0,
        peace_score_ratio_transferred_to_overlord: 0.0,
        civ_to_overlord: 0.0,
        mil_to_overlord: 0.0,
        manpower_share: 0.0,
        research_sharing_factor: 0.0,
        lend_lease_tension_with_overlord: 0.0,
        allowed: None,
        can_take_level: None,
        can_lose_level: None,
    }];
    for file in script_files(&game_dir.join("common/autonomous_states")) {
        let Ok(text) = pdx::read_text(&file) else { continue };
        let (root, _) = pdx::parse(&text);
        for item in &root.items {
            if !item.key.is_some_and(|key| key.eq_ignore_ascii_case("autonomy_state")) {
                continue;
            }
            let Some(block) = item.value.as_block() else { continue };
            let Some(id) = block.get_str("id").map(str::trim).filter(|id| !id.is_empty()) else { continue };
            let peace_ratio = match block.get_block("modifier").and_then(|m| m.get("peace_score_ratio_transferred_to_overlord")) {
                None => 0.0,
                Some(value) => value.as_f64().filter(|v| v.is_finite() && (0.0..=1.0).contains(v)).ok_or_else(|| {
                    format!("invalid autonomy state {id}.peace_score_ratio_transferred_to_overlord in {}", file.display())
                })?,
            };
            states.push(AutonomyStateDef {
                id: id.to_ascii_lowercase(),
                min_freedom_level: block.get_f64("min_freedom_level").unwrap_or(0.0).clamp(0.0, 1.0),
                is_puppet: block.get_str("is_puppet").is_some_and(|v| v.eq_ignore_ascii_case("yes")),
                is_default: block.get_str("default").is_some_and(|v| v.eq_ignore_ascii_case("yes")),
                autonomy_gain_global_factor: block
                    .get_block("modifier")
                    .and_then(|modifier| modifier.get_f64("autonomy_gain_global_factor"))
                    .unwrap_or(0.0),
                can_master_build_for_us: block
                    .get_block("modifier")
                    .and_then(|modifier| modifier.get_str("can_master_build_for_us"))
                    .is_some_and(|v| v.eq_ignore_ascii_case("yes") || v == "1"),
                rules: block
                    .get_block("rule")
                    .map(|r| {
                        r.items
                            .iter()
                            .filter_map(|i| match (i.key, i.value.as_str()) {
                                (Some(k), Some("yes")) => Some((k.to_owned(), true)),
                                (Some(k), Some("no")) => Some((k.to_owned(), false)),
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                extra_trade_to_overlord: block
                    .get_block("modifier")
                    .and_then(|m| m.get_f64("extra_trade_to_overlord_factor"))
                    .unwrap_or(0.0)
                    .clamp(0.0, 10.0),
                overlord_trade_cost: block
                    .get_block("modifier")
                    .and_then(|m| m.get_f64("overlord_trade_cost_factor"))
                    .unwrap_or(0.0)
                    .clamp(-0.99, 0.0),
                license_subject_master_purchase_cost: block
                    .get_block("modifier")
                    .and_then(|m| m.get_f64("license_subject_master_purchase_cost"))
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0),
                peace_score_ratio_transferred_to_overlord: peace_ratio,
                civ_to_overlord: block
                    .get_block("modifier")
                    .and_then(|m| m.get_f64("cic_to_overlord_factor"))
                    .unwrap_or(0.0)
                    .clamp(0.0, 1.0),
                manpower_share: block
                    .get_block("modifier")
                    .and_then(|m| m.get_f64("autonomy_manpower_share"))
                    .unwrap_or(0.0)
                    .clamp(0.0, 1.0),
                mil_to_overlord: block
                    .get_block("modifier")
                    .and_then(|m| m.get_f64("mic_to_overlord_factor"))
                    .unwrap_or(0.0)
                    .clamp(0.0, 1.0),
                research_sharing_factor: block
                    .get_block("modifier")
                    .and_then(|m| m.get_f64("research_sharing_per_country_bonus_factor"))
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0),
                lend_lease_tension_with_overlord: block
                    .get_block("modifier")
                    .and_then(|m| m.get_f64("lend_lease_tension_with_overlord"))
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0),
                allowed: block.get_block("allowed").map(|b| pdx::Script::from_block(b, &HashMap::new())),
                can_take_level: block.get_block("can_take_level").map(|b| pdx::Script::from_block(b, &HashMap::new())),
                can_lose_level: block.get_block("can_lose_level").map(|b| pdx::Script::from_block(b, &HashMap::new())),
            });
        }
    }
    states.sort_by(|a, b| a.min_freedom_level.total_cmp(&b.min_freedom_level).then_with(|| a.id.cmp(&b.id)));
    states.dedup_by(|a, b| a.id == b.id);
    Ok(states)
}

pub fn find_faction_members(b: &Block, out: &mut Vec<String>) {
    for item in &b.items {
        if item.key == Some("add_to_faction")
            && let Some(s) = item.value.as_str()
            && s.len() == 3
        {
            out.push(s.to_ascii_uppercase());
        }
        if let Some(blk) = nested(item) {
            find_faction_members(blk, out);
        }
    }
}

/// The last undated `set_power_balance` of a country history (inside `if` blocks too).
pub fn find_power_balance(b: &Block) -> Option<(String, Option<String>, Option<String>, Option<f64>)> {
    let mut found = None;
    for item in &b.items {
        if item.key == Some("set_power_balance")
            && let Some(blk) = item.value.as_block()
            && let Some(id) = blk.get_str("id")
        {
            found = Some((
                id.to_owned(),
                blk.get_str("left_side").map(str::to_owned),
                blk.get_str("right_side").map(str::to_owned),
                blk.get_f64("set_value"),
            ));
        }
        if let Some(blk) = nested(item)
            && let Some(inner) = find_power_balance(blk)
        {
            found = Some(inner);
        }
    }
    found
}

pub fn find_technologies(b: &Block, out: &mut Vec<String>) {
    for item in &b.items {
        if item.key == Some("set_technology")
            && let Some(blk) = item.value.as_block()
        {
            for tech_item in &blk.items {
                if let Some(k) = tech_item.key {
                    out.push(k.to_owned());
                }
            }
        }
        if let Some(blk) = nested(item) {
            find_technologies(blk, out);
        }
    }
}

pub fn find_research_slots(b: &Block) -> Option<u8> {
    for item in &b.items {
        if item.key == Some("set_research_slots")
            && let Some(n) = item.value.as_str().and_then(|s| s.parse().ok())
        {
            return Some(n);
        }
        if let Some(blk) = nested(item)
            && let Some(n) = find_research_slots(blk)
        {
            return Some(n);
        }
    }
    None
}

/// Values of `key` at the top level of a history file, where a value is one
/// name (`add_ideas = x`) or a list (`add_ideas = { x y }`). Nested ones are
/// conditional or for later start dates, so they are skipped.
pub fn top_level_names(root: &Block, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    for item in root.items.iter().filter(|i| i.key == Some(key)) {
        if let Some(s) = item.value.as_str() {
            out.push(s.to_owned());
        } else if let Some(blk) = item.value.as_block() {
            out.extend(blk.items.iter().filter(|i| i.key.is_none()).filter_map(|i| i.value.as_str()).map(str::to_owned));
        }
    }
    out
}

/// Start-date country variables, in file order: `set_variable` and the arithmetic history uses
/// (`add_to_variable`, `subtract_from_variable`, `multiply_variable`, `divide_variable`,
/// `clamp_variable`, `round_variable`). An operand is a number or a variable set earlier
/// (`set_variable = { FIN_x_trigger = FIN_x }`); an operation whose operand cannot be resolved is
/// skipped rather than guessed. Arithmetic on an unset variable starts from 0, as in the game.
pub fn find_variables(b: &Block, out: &mut HashMap<String, f64>) {
    find_variables_following(b, out, &HashMap::new(), 0);
}

/// `common/scripted_effects` sources, so that a history call `NAME = yes` can be followed into the
/// named effect (Austria's `AUS_set_army_defaults = yes` sets its army variables that way).
pub fn scripted_effect_sources(game_dir: &Path) -> Vec<String> {
    script_files(&game_dir.join("common/scripted_effects")).iter().filter_map(|p| pdx::read_text(p).ok()).collect()
}

/// As [`find_variables`], following `NAME = yes` into the scripted effect `effects[NAME]`
/// (names lower-case, nesting bounded) and reading its variables in place.
pub fn find_variables_following(b: &Block, out: &mut HashMap<String, f64>, effects: &HashMap<String, &Block>, depth: u32) {
    fn operand(v: &pdx::Value, out: &HashMap<String, f64>) -> Option<f64> {
        v.as_f64().or_else(|| {
            let s = v.as_str()?;
            s.parse().ok().or_else(|| out.get(s).copied())
        })
    }
    // `{ A = B }` or `{ var = A value = B }`.
    fn pairs<'a>(blk: &'a Block<'a>) -> Vec<(&'a str, &'a pdx::Value<'a>)> {
        if let Some(var) = blk.get_str("var") {
            blk.items.iter().filter(|i| i.key == Some("value")).map(|i| (var, &i.value)).collect()
        } else {
            blk.items.iter().filter_map(|i| Some((i.key?, &i.value))).collect()
        }
    }
    for item in &b.items {
        match (item.key, item.value.as_block()) {
            (
                Some(op @ ("set_variable" | "add_to_variable" | "subtract_from_variable" | "multiply_variable" | "divide_variable")),
                Some(blk),
            ) => {
                for (var, value) in pairs(blk) {
                    let Some(x) = operand(value, out) else { continue };
                    let current = out.get(var).copied().unwrap_or(0.0);
                    let result = match op {
                        "set_variable" => x,
                        "add_to_variable" => current + x,
                        "subtract_from_variable" => current - x,
                        "multiply_variable" => current * x,
                        _ if x == 0.0 => continue,
                        _ => current / x,
                    };
                    if result.is_finite() {
                        out.insert(var.to_owned(), result);
                    }
                }
            }
            (Some("clamp_variable"), Some(blk)) => {
                if let Some(var) = blk.get_str("var") {
                    let bound = |k: &str| blk.items.iter().find(|i| i.key == Some(k)).and_then(|i| operand(&i.value, out));
                    let mut value = out.get(var).copied().unwrap_or(0.0);
                    if let Some(max) = bound("max") {
                        value = value.min(max);
                    }
                    if let Some(min) = bound("min") {
                        value = value.max(min);
                    }
                    out.insert(var.to_owned(), value);
                }
            }
            (Some("round_variable"), _) => {
                if let Some(var) = item.value.as_str()
                    && let Some(value) = out.get_mut(var)
                {
                    *value = value.round();
                }
            }
            (Some(name), None) if depth < 16 && item.value.as_str().is_some_and(|v| v.eq_ignore_ascii_case("yes")) => {
                if let Some(effect) = effects.get(&name.to_ascii_lowercase()) {
                    find_variables_following(effect, out, effects, depth + 1);
                }
            }
            _ => {}
        }
        if let Some(blk) = nested(item) {
            find_variables_following(blk, out, effects, depth);
        }
    }
}

pub fn find_recruited_characters(b: &Block, out: &mut Vec<String>) {
    for item in &b.items {
        if item.key == Some("recruit_character")
            && let Some(s) = item.value.as_str()
        {
            out.push(s.to_owned());
        }
        if let Some(blk) = nested(item) {
            find_recruited_characters(blk, out);
        }
    }
}

/// Undated `create_operative_leader` blocks, at the top level or inside `if` blocks (whose
/// `limit`s are kept). The vanilla histories hold no others.
pub fn find_operative_leaders(b: &Block, limits: &mut Vec<crate::pdx::Script>, out: &mut Vec<HistoryOperative>) {
    let consts = Default::default();
    for item in &b.items {
        let Some(key) = item.key else { continue };
        let Some(blk) = item.value.as_block() else { continue };
        if key == "create_operative_leader" {
            out.push(HistoryOperative { limits: limits.clone(), leader: crate::pdx::Script::from_block(blk, &consts) });
        } else if key.eq_ignore_ascii_case("if") {
            let limit = blk.get_block("limit").map(|l| crate::pdx::Script::from_block(l, &consts));
            let pushed = limit.is_some();
            limits.extend(limit);
            find_operative_leaders(blk, limits, out);
            if pushed {
                limits.pop();
            }
        }
    }
}

/// Undated `declare_war_on` blocks, at the top level or inside `if` blocks (whose `limit`s are
/// kept, e.g. `has_start_date < 1936.01.02`). Dated blocks belong to later start dates.
pub fn find_history_wars(b: &Block, limits: &mut Vec<crate::pdx::Script>, out: &mut Vec<HistoryWar>) {
    let consts = Default::default();
    for item in &b.items {
        let Some(key) = item.key else { continue };
        let Some(blk) = item.value.as_block() else { continue };
        if key == "declare_war_on" {
            if let Some(target) = blk.get_str("target") {
                out.push(HistoryWar { limits: limits.clone(), target: target.to_owned(), kind: blk.get_str("type").map(str::to_owned) });
            }
        } else if key.eq_ignore_ascii_case("if") {
            let limit = blk.get_block("limit").map(|l| crate::pdx::Script::from_block(l, &consts));
            let pushed = limit.is_some();
            limits.extend(limit);
            find_history_wars(blk, limits, out);
            if pushed {
                limits.pop();
            }
        }
    }
}

pub fn load_ideology_groups(game_dir: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let dir = game_dir.join("common/ideologies");
    for p in script_files(&dir) {
        let Ok(text) = pdx::read_text(&p) else { continue };
        let (root, _) = pdx::parse(&text);
        if let Some(ideologies) = root.get_block("ideologies") {
            for group in &ideologies.items {
                let Some(group_name) = group.key else { continue };
                let Some(gb) = group.value.as_block() else { continue };
                map.insert(group_name.to_owned(), group_name.to_owned());
                if let Some(types) = gb.get_block("types") {
                    for t in &types.items {
                        if let Some(sub) = t.key {
                            map.insert(sub.to_owned(), group_name.to_owned());
                        }
                    }
                }
            }
        }
    }
    map
}

pub struct CharacterLeader {
    pub character: String,
    pub name: String,
    pub ideology: String,
    pub id: i64,
    pub traits: Vec<String>,
}

pub fn load_character_leaders(game_dir: &Path, installed_dlcs: &HashSet<String>) -> HashMap<String, Vec<CharacterLeader>> {
    let mut leaders: HashMap<String, Vec<CharacterLeader>> = HashMap::new();
    let dir = game_dir.join("common/characters");
    for p in script_files(&dir) {
        let Ok(text) = pdx::read_text(&p) else { continue };
        let (root, _) = pdx::parse(&text);
        let blocks: Vec<&Block> = if let Some(cb) = root.get_block("characters") { vec![cb] } else { vec![&root] };
        for blk in blocks {
            for item in &blk.items {
                let (Some(char_id), Some(outer)) = (item.key, item.value.as_block()) else { continue };
                let Some(char_b) = crate::characters::select_active_instance(outer, installed_dlcs) else { continue };
                let blocks: Vec<_> = char_b.get_all("country_leader").filter_map(|v| v.as_block()).collect();
                let blocks =
                    if blocks.is_empty() { outer.get_all("country_leader").filter_map(|v| v.as_block()).collect() } else { blocks };
                for cl in blocks {
                    let ideology = cl.get_str("ideology").unwrap_or_default().to_owned();
                    let name = char_b.get_str("name").or_else(|| outer.get_str("name")).unwrap_or(char_id).to_owned();
                    let id = cl.get_i64("id").unwrap_or(-1);
                    let mut traits = Vec::new();
                    if let Some(tb) = cl.get_block("traits") {
                        for it in &tb.items {
                            if let Some(s) = it.value.as_str() {
                                traits.push(s.to_owned());
                            } else if let Some(k) = it.key {
                                traits.push(k.to_owned());
                            }
                        }
                    }
                    leaders.entry(char_id.to_owned()).or_default().push(CharacterLeader {
                        character: char_id.to_owned(),
                        name,
                        ideology,
                        id,
                        traits,
                    });
                }
            }
        }
    }
    leaders
}

#[cfg(test)]
#[path = "world_data_parser_tests.rs"]
mod parser_tests;
