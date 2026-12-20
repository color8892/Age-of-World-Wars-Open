//! Characters (`common/characters`): the people a country can appoint as
//! advisors — political advisors, army/navy/air chiefs, high command, theorists. An advisor is
//! hired by granting its `idea_token` idea, whose modifiers are the summed
//! character traits (`common/country_leader/*_traits.txt`); the starting
//! advisors sit in the country history's `add_ideas` as those tokens.
//!
//! One character often fills several offices (each with its own token), and
//! a character belongs to the country whose file defines it: only an
//! explicit `allowed` trigger can widen that.
use aoww_types::cast;

use crate::numeric_constants::numeric_constants as constants;
#[path = "characters_navy_skills.rs"]
mod navy_skills;
pub use navy_skills::NavySkillTables;
#[path = "characters_navy_traits.rs"]
mod navy_traits;
pub use navy_traits::{NavyTraitCatalog, NavyTraitDefinition};

use crate::pdx::{self, Block, Script};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// One office a character can fill.
#[derive(Clone, Debug, Default)]
pub struct Advisor {
    /// `political_advisor`, `army_chief`, `navy_chief`, `air_chief`, `high_command`, `theorist`.
    pub slot: String,
    /// The idea the country gains when this advisor is hired.
    pub token: String,
    pub allowed: Option<Script>,
    pub visible: Option<Script>,
    pub available: Option<Script>,
    /// Character traits, whose modifiers come from the trait tables.
    pub traits: Vec<String>,
    /// Political power the appointment costs.
    pub cost: i32,
    /// `ledger = army|navy|air` (`military` in a few files): the branch the role belongs to, for
    /// `has_army_ledger` and its siblings.
    pub ledger: Option<String>,
}

/// A general or field marshal a country can put in command of an army
/// (`corps_commander` / `field_marshal` in the character file). Skills are
/// the game's 1..=10 ratings; traits are names (their modifiers are not
/// modelled yet).
#[derive(Clone, Debug, Default)]
pub struct Leader {
    /// `corps_commander` or `field_marshal`.
    pub rank: String,
    pub skill: u8,
    pub attack_skill: u8,
    pub defense_skill: u8,
    pub planning_skill: u8,
    pub logistics_skill: u8,
    pub traits: Vec<String>,
    /// Optional army-role visibility condition, evaluated for its recruited owner.
    pub visible: Option<Script>,
}

impl Leader {
    /// Whether this is a field marshal (commanding an army group).
    pub fn is_field_marshal(&self) -> bool {
        self.rank == "field_marshal"
    }

    /// Attack bonus this commander's skill gives its divisions, per mille.
    pub fn attack_bonus_per_mille(&self) -> i16 {
        skill_attack_bonus(self.attack_skill)
    }

    /// Defence bonus, per mille, likewise.
    pub fn defense_bonus_per_mille(&self) -> i16 {
        skill_defense_bonus(self.defense_skill)
    }
}

/// Each point of a leader's skill (`common/unit_leader/00_*_skills.txt`, the
/// same for corps commanders and field marshals): attack `offence` +2.5%,
/// defence +2.5%, `max_planning` +2% and `planning_speed` +5%, and
/// supply consumption -2.5%.
pub const SKILL_ATTACK_PER_MILLE: i16 = 25;
pub const SKILL_DEFENSE_PER_MILLE: i16 = 25;
pub const SKILL_MAX_PLANNING_PER_MILLE: i16 = 20;
pub const SKILL_PLANNING_SPEED_PER_CENT: i32 = 5;
/// The highest level a skill reaches (the tables end at 9).
pub const SKILL_MAX: u8 = 9;
/// Navy attack/defence/maneuvering/coordination tables contain explicit level10 rows.
/// This is independent of the overall leader level and of Army numeric policy.
pub const NAVY_STAT_MAX: u8 = 10;
/// Experience needed to reach level 1, 2, ... 9 (`00_skills.txt`, `cost`).
pub const XP_TO_LEVEL: [i32; 9] = [100, 300, 500, 1000, 1500, 2500, 5000, 7500, 10000];

/// Division experience levels: the experience (0..=1) at which a division
/// becomes Trained, Regular, Seasoned and Veteran (`UNIT_EXP_LEVELS`).
pub const UNIT_EXP_LEVELS: [f32; 4] = [0.1, 0.3, 0.75, 0.9];
pub const UNIT_LEVEL_NAMES: [&str; 5] = ["Green", "Trained", "Regular", "Seasoned", "Veteran"];

/// The level (0 Green .. 4 Veteran) of a division with `exp` ten-thousandths.
pub fn division_level(exp: u16) -> u8 {
    aoww_types::cast::to_u8(UNIT_EXP_LEVELS.iter().filter(|&&t| exp as f32 >= t * 10_000.0).count())
}

pub fn skill_attack_bonus(skill: u8) -> i16 {
    skill.min(SKILL_MAX) as i16 * SKILL_ATTACK_PER_MILLE
}

pub fn skill_defense_bonus(skill: u8) -> i16 {
    skill.min(SKILL_MAX) as i16 * SKILL_DEFENSE_PER_MILLE
}

#[derive(Clone, Debug, Default)]
pub struct Character {
    pub id: String,
    /// Localisation key for the name.
    pub name: String,
    /// `GFX_idea_…` portrait (army, then navy, air, civilian).
    pub portrait: Option<String>,
    /// Every office the character can fill — often more than one (the same
    /// person as high command and army chief, say), each with its own token.
    pub advisors: Vec<Advisor>,
    /// The character as a commander, when their file gives them a
    /// `corps_commander` or `field_marshal` block.
    pub leader: Option<Leader>,
    /// Separate navy office; never becomes an ordinary army assignment.
    pub navy_leader: Option<Leader>,
    /// Whether the file gives the character a `country_leader` role.
    pub country_leader: bool,
    /// `legacy_id` of the character's unit leader role (`corps_commander`, `field_marshal` or
    /// `navy_leader`): the number scripts test with `has_id`.
    pub legacy_id: Option<u32>,
    /// The `scientist` role: specialization skill levels and traits.
    pub scientist: Option<ScientistRole>,
}

/// A character's `scientist = { skills = { specialization_x = 2 } traits = { ... } }`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScientistRole {
    pub skills: Vec<(String, u8)>,
    pub traits: Vec<String>,
}

impl ScientistRole {
    pub fn from_block(b: &Block) -> ScientistRole {
        ScientistRole {
            skills: b
                .get_block("skills")
                .map(|s| s.items.iter().filter_map(|i| Some((i.key?.to_owned(), cast::to_u8(i.value.as_i64()?.clamp(0, 10))))).collect())
                .unwrap_or_default(),
            traits: b.get_block("traits").map(|t| t.values().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct CharacterData {
    /// Native normal naval skill rows; building-module rows remain separate.
    pub navy_skills: NavySkillTables,
    pub navy_traits: NavyTraitCatalog,
    pub characters: Vec<Character>,
    /// Character id -> index, for the panel's click targets.
    pub by_id: HashMap<String, u32>,
    /// Advisor idea token -> (character, advisor), for reading a country's
    /// holders and for the idea the token grants.
    pub by_token: HashMap<String, (u32, u32)>,
    /// All concrete role identities for each token. Different slots can share it.
    pub by_token_roles: HashMap<String, Vec<(u32, u32)>>,
    /// Male first names and surnames per country tag (`common/names`), for leaders made in play
    /// (exiled army leaders).
    pub names: HashMap<String, (Vec<String>, Vec<String>)>,
}

impl CharacterData {
    pub fn advisor_candidates(&self, token: &str) -> std::borrow::Cow<'_, [(u32, u32)]> {
        if let Some(roles) = self.by_token_roles.get(token) {
            return std::borrow::Cow::Borrowed(roles);
        }
        if !self.by_token.contains_key(token) {
            return std::borrow::Cow::Borrowed(&[]);
        }
        // Synthetic catalogs may build public fields directly. Production
        // catalogs populate the complete index once while loading definitions.
        std::borrow::Cow::Owned(
            self.characters
                .iter()
                .enumerate()
                .flat_map(|(ch, definition)| {
                    definition
                        .advisors
                        .iter()
                        .enumerate()
                        .filter(move |(_, role)| role.token == token)
                        .map(move |(role, _)| (aoww_types::cast::to_u32(ch), aoww_types::cast::to_u32(role)))
                })
                .collect(),
        )
    }
    /// The advisor with this token, with its character.
    pub fn advisor(&self, token: &str) -> Option<(&Character, &Advisor)> {
        let &(c, a) = self.by_token.get(token)?;
        let character = self.characters.get(c as usize)?;
        Some((character, character.advisors.get(a as usize)?))
    }

    /// How many seats one slot has, from the original game's menu rules.
    pub fn seat_count(slot: &str) -> u32 {
        match slot {
            "high_command" | "political_advisor" => 3,
            _ => 1,
        }
    }
}

/// Character trait modifiers (`common/country_leader/*_traits.txt`).
#[derive(Debug, Default, Clone)]
pub struct TraitData {
    pub traits: HashMap<String, Vec<(String, f32)>>,
    /// Raw acceptance values, including present but unresolved definitions.
    /// Legacy field name: also retains raw starting_compliance inputs.
    pub ideology_acceptance: HashMap<String, crate::modifiers::FixedModifiers>,
    /// Ordered targeted_modifier blocks nested in each common/country_leader
    /// trait, with unexpanded scalar tokens and the exact file constants.
    pub targeted_modifiers: HashMap<String, Vec<crate::ideas_data::TargetedModifierSource>>,
}

fn files(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "txt")).collect();
    out.sort();
    out
}

/// Parses the characters and the trait tables.
pub fn load(game_dir: &Path, installed_dlcs: &HashSet<String>) -> (CharacterData, TraitData) {
    let mut data =
        CharacterData { navy_skills: NavySkillTables::load(game_dir), navy_traits: NavyTraitCatalog::load(game_dir), ..Default::default() };
    for p in files(&game_dir.join("common/characters")) {
        let Ok(src) = pdx::read_text(&p) else { continue };
        let (root, _) = pdx::parse(&src);
        let Some(all) = root.get_block("characters") else { continue };
        // Characters without an `allowed` trigger belong to the country
        // whose file defines them (`GER.txt`), never to everyone.
        let file_tag = p.file_stem().and_then(|s| s.to_str()).filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()));
        let default_allowed: Option<Script> =
            file_tag.map(|t| Script::from_block(&pdx::parse(&format!("original_tag = {t}")).0, &HashMap::new()));
        for item in &all.items {
            let (Some(id), Some(outer)) = (item.key, item.value.as_block()) else { continue };
            // A character can supply several DLC-specific instances. Only one
            // is active; its advisor and portrait live inside that instance.
            let Some(b) = select_active_instance(outer, installed_dlcs) else { continue };
            let portrait = ["army", "navy", "air", "civilian"].iter().find_map(|k| {
                b.get_block("portraits")
                    .and_then(|ps| ps.get_block(k))
                    .and_then(|x| x.get_str("small"))
                    .or_else(|| outer.get_block("portraits").and_then(|ps| ps.get_block(k)).and_then(|x| x.get_str("small")))
                    .map(str::to_owned)
            });
            let advisor_source = if b.get_all("advisor").next().is_some() { b } else { outer };
            let advisors: Vec<Advisor> = advisor_source
                .get_all("advisor")
                .filter_map(|v| v.as_block())
                .map(|a| Advisor {
                    slot: a.get_str("slot").unwrap_or_default().to_owned(),
                    token: a.get_str("idea_token").map_or_else(|| id.to_owned(), str::to_owned),
                    allowed: a.get_block("allowed").map(|x| Script::from_block(x, &HashMap::new())).or_else(|| default_allowed.clone()),
                    visible: a.get_block("visible").map(|x| Script::from_block(x, &HashMap::new())),
                    available: a.get_block("available").map(|x| Script::from_block(x, &HashMap::new())),
                    traits: a
                        .get_block("traits")
                        .map(|t| t.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                        .unwrap_or_default(),
                    cost: cast::to_i32(a.get_i64("cost").filter(|c| (0..=1_000_000).contains(c)).unwrap_or(150)),
                    ledger: a.get_str("ledger").map(|l| l.trim().to_owned()),
                })
                .collect();
            let skill = |b: &Block, k: &str| cast::to_u8(b.get_i64(k).unwrap_or(0).clamp(0, 10));
            let leader = ["corps_commander", "field_marshal"].iter().find_map(|rank| {
                let l = b.get_block(rank).or_else(|| outer.get_block(rank))?;
                Some(Leader {
                    rank: (*rank).to_owned(),
                    skill: skill(l, "skill"),
                    attack_skill: skill(l, "attack_skill"),
                    defense_skill: skill(l, "defense_skill"),
                    planning_skill: skill(l, "planning_skill"),
                    logistics_skill: skill(l, "logistics_skill"),
                    traits: l
                        .get_block("traits")
                        .map(|t| t.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                        .unwrap_or_default(),
                    visible: l.get_block("is_visible").or_else(|| l.get_block("visible")).map(|v| Script::from_block(v, &HashMap::new())),
                })
            });
            let legacy_id = ["corps_commander", "field_marshal", "navy_leader"].iter().find_map(|rank| {
                b.get_block(rank).or_else(|| outer.get_block(rank))?.get_i64("legacy_id").and_then(|v| u32::try_from(v).ok())
            });
            let navy_leader = b.get_block("navy_leader").or_else(|| outer.get_block("navy_leader")).map(|l| Leader {
                rank: "navy_leader".into(),
                skill: skill(l, "skill"),
                attack_skill: skill(l, "attack_skill"),
                defense_skill: skill(l, "defense_skill"),
                planning_skill: skill(l, "maneuvering_skill"),
                logistics_skill: skill(l, "coordination_skill"),
                traits: l
                    .get_block("traits")
                    .map(|t| t.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                    .unwrap_or_default(),
                visible: l.get_block("is_visible").or_else(|| l.get_block("visible")).map(|v| Script::from_block(v, &HashMap::new())),
            });
            let idx = aoww_types::cast::to_u32(data.characters.len());
            data.by_id.insert(id.to_owned(), idx);
            for (ai, a) in advisors.iter().enumerate() {
                data.by_token.insert(a.token.clone(), (idx, aoww_types::cast::to_u32(ai)));
                data.by_token_roles.entry(a.token.clone()).or_default().push((idx, aoww_types::cast::to_u32(ai)));
            }
            let scientist = b.get_block("scientist").or_else(|| outer.get_block("scientist")).map(ScientistRole::from_block);
            data.characters.push(Character {
                id: id.to_owned(),
                name: b.get_str("name").or_else(|| outer.get_str("name")).unwrap_or(id).to_owned(),
                portrait,
                advisors,
                leader,
                navy_leader,
                legacy_id,
                scientist,
                country_leader: b.get_block("country_leader").or_else(|| outer.get_block("country_leader")).is_some()
                    || b.get("country_leader").is_some(),
            });
        }
    }
    let mut traits = TraitData::default();
    for p in files(&game_dir.join("common/country_leader")) {
        let Ok(src) = pdx::read_text(&p) else { continue };
        let (root, _) = pdx::parse(&src);
        let consts = constants(&root);
        let raw_constants = crate::modifiers::FixedModifiers::constants_from_block(&root);
        let source_file = crate::ideas_data::source_file_label("common/country_leader", &p);
        // The traits sit inside a top-level `leader_traits` block; the file's
        // other top-level items are `@` constants.
        let items: Vec<&pdx::Item> = match root.get_block("leader_traits") {
            Some(lt) => lt.items.iter().collect(),
            None => root.items.iter().collect(),
        };
        for item in items {
            let (Some(name), Some(b)) = (item.key, item.value.as_block()) else { continue };
            if name.starts_with('@') {
                continue;
            }
            traits.ideology_acceptance.insert(name.to_owned(), crate::modifiers::FixedModifiers::native_from_block(b, &raw_constants));
            let targeted: Vec<_> = b
                .get_all("targeted_modifier")
                .filter_map(|value| value.as_block())
                .enumerate()
                .map(|(ordinal, row)| {
                    crate::ideas_data::TargetedModifierSource::from_block(name, &source_file, ordinal, row, &raw_constants)
                })
                .collect();
            // A later definition of the same trait replaces the earlier one,
            // including replacing its targeted rows with an empty list.
            traits.targeted_modifiers.insert(name.to_owned(), targeted);
            let mut mods = Vec::new();
            for i in &b.items {
                if let (Some(k), Some(v)) = (&i.key, i.value.as_str()) {
                    let v = consts.get(v).copied().or_else(|| v.parse().ok()).unwrap_or(0.0);
                    mods.push((k.to_string(), cast::f64_to_f32(v)));
                }
            }
            if !mods.is_empty() {
                traits.traits.insert(name.to_owned(), mods);
            }
        }
    }
    data.names = load_names(&game_dir.join("common/names"));
    (data, traits)
}

/// `common/names/*.txt`: per tag, `male = { names surnames }`; a country without male surnames
/// uses its top-level `surnames`.
fn load_names(dir: &Path) -> HashMap<String, (Vec<String>, Vec<String>)> {
    let mut out = HashMap::new();
    for p in files(dir) {
        let Ok(src) = pdx::read_text(&p) else { continue };
        let (root, _) = pdx::parse(&src);
        for item in &root.items {
            let (Some(tag), Some(b)) = (item.key, item.value.as_block()) else { continue };
            let list = |b: Option<&Block>, k: &str| -> Vec<String> {
                b.and_then(|b| b.get_block(k))
                    .map(|l| l.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                    .unwrap_or_default()
            };
            let male = b.get_block("male");
            let first = list(male, "names");
            let mut surnames = list(male, "surnames");
            if surnames.is_empty() {
                surnames = list(Some(b), "surnames");
            }
            if !first.is_empty() && !surnames.is_empty() {
                out.insert(tag.to_owned(), (first, surnames));
            }
        }
    }
    out
}

/// Select the one definition made active by this local data copy's DLC set.
pub fn select_active_instance<'a, 'b>(outer: &'b Block<'a>, dlcs: &HashSet<String>) -> Option<&'b Block<'a>> {
    if outer.get_all("instance").next().is_none() {
        return Some(outer);
    }
    // No decidable gate held: fall back to the outer block rather than dropping
    // the character.
    outer
        .get_all("instance")
        .filter_map(|v| v.as_block())
        .find(|instance| instance.get_block("allowed").is_none_or(|allowed| instance_dlc_allowed(allowed, dlcs) == Some(true)))
        .or(Some(outer))
}

/// Evaluate the DLC gate on a character `instance`. Other script conditions
/// are not safe to guess at load time, so an unknown gate cannot select it.
pub fn instance_dlc_allowed(gate: &Block<'_>, dlcs: &HashSet<String>) -> Option<bool> {
    let mut unknown = false;
    for item in &gate.items {
        let result = match item.key {
            Some(key) if key.eq_ignore_ascii_case("has_dlc") => item.value.as_str().map(|name| dlcs.contains(name)),
            Some(key) if key.eq_ignore_ascii_case("NOT") => item.value.as_block().and_then(|b| instance_dlc_allowed(b, dlcs).map(|v| !v)),
            Some(key) if key.eq_ignore_ascii_case("AND") => item.value.as_block().and_then(|b| instance_dlc_allowed(b, dlcs)),
            Some(key) if key.eq_ignore_ascii_case("OR") => item.value.as_block().and_then(|b| {
                let mut saw_unknown = false;
                for condition in &b.items {
                    match instance_dlc_allowed(&Block { items: vec![condition.clone()] }, dlcs) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => saw_unknown = true,
                    }
                }
                if saw_unknown { None } else { Some(false) }
            }),
            Some(key) if key.eq_ignore_ascii_case("always") => item.value.as_str().map(|v| v == "yes"),
            _ => None,
        };
        match result {
            Some(false) => return Some(false),
            Some(true) => {}
            None => unknown = true,
        }
    }
    if unknown { None } else { Some(true) }
}

/// Registers every advisor as an idea (`idea_token`), its modifiers the sum
/// of the character's traits, so the regular idea machinery applies them
/// (and the starting advisors in the country histories take effect).
pub fn register_ideas(characters: &CharacterData, traits: &TraitData, ideas: &mut crate::ideas_data::IdeaData) {
    for c in &characters.characters {
        for (role, a) in c.advisors.iter().enumerate() {
            if ideas.ideas.contains_key(&a.token) {
                continue;
            }
            let mut modifiers = std::collections::BTreeMap::new();
            let mut ideology_acceptance = crate::modifiers::FixedModifiers::default();
            for t in &a.traits {
                if let Some(raw) = traits.ideology_acceptance.get(t) {
                    ideology_acceptance.accumulate_scaled(raw, 100_000);
                }
                for (k, v) in traits.traits.get(t).into_iter().flatten() {
                    if (k.ends_with("_acceptance") || k == "starting_compliance")
                        && traits.ideology_acceptance.get(t).and_then(|raw| raw.get(k)).is_none()
                    {
                        ideology_acceptance.mark_unresolved(k);
                    }
                    *modifiers.entry(k.clone()).or_insert(0.0) += v;
                }
            }
            ideas.ideas.insert(
                a.token.clone(),
                crate::ideas_data::IdeaDef {
                    modifiers,
                    ideology_acceptance,
                    category: a.slot.clone(),
                    traits: a.traits.clone(),
                    generated_advisor: Some((c.id.clone(), aoww_types::cast::to_u32(role))),
                    picture: c.portrait.clone(),
                    cost: a.cost,
                    available: a.available.clone(),
                    ..Default::default()
                },
            );
        }
    }
}
