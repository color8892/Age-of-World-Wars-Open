//! Static catalog of land combat tactics, parsed from the game's
//! `common/combat_tactics.txt`. Holds the original data only: sides, active
//! flags, triggers, base weights, `countered_by`, phase fields and the
//! per-tactic combat modifiers. Unknown keys are kept as diagnostics instead
//! of being dropped, and `phase = no` is kept distinct from a missing `phase`.
//! Selection, counters and battle state live in `land_tactics_runtime.rs`.

use crate::pdx::{self, Block, Op, Value};

/// Path inside the game install (`AOWW_DATA_DIR`) this catalog is read from.
pub const SOURCE_FILE: &str = "common/combat_tactics.txt";

/// Comparison operator of a numeric trigger (`skill > 2`, `hardness > 0.5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

impl Cmp {
    pub fn eval(self, lhs: f64, rhs: f64) -> bool {
        match self {
            Cmp::Eq => lhs == rhs,
            Cmp::Ne => lhs != rhs,
            Cmp::Lt => lhs < rhs,
            Cmp::Gt => lhs > rhs,
            Cmp::Le => lhs <= rhs,
            Cmp::Ge => lhs >= rhs,
        }
    }

    fn from_op(op: Op) -> Option<Cmp> {
        Some(match op {
            Op::Eq | Op::EqEq => Cmp::Eq,
            Op::Ne => Cmp::Ne,
            Op::Lt => Cmp::Lt,
            Op::Gt => Cmp::Gt,
            Op::Le => Cmp::Le,
            Op::Ge => Cmp::Ge,
            Op::None => return None,
        })
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Cmp::Eq => "=",
            Cmp::Ne => "!=",
            Cmp::Lt => "<",
            Cmp::Gt => ">",
            Cmp::Le => "<=",
            Cmp::Ge => ">=",
        }
    }
}

/// A trigger's `phase` requirement. `Standard` is an explicit `phase = no`;
/// the work order's distinction between `phase = no` and a missing `phase`
/// lives in `Trigger::Phase` versus no `Phase` arm at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhaseReq {
    Standard,
    Named(String),
}

/// A parsed trigger condition. Blocks are `All` (implicit AND of their items);
/// `Unknown` keeps the original key so eligibility can refuse the tactic
/// instead of silently passing it.
#[derive(Debug, Clone, PartialEq)]
pub enum Trigger {
    All(Vec<Trigger>),
    Any(Vec<Trigger>),
    Not(Box<Trigger>),
    IsAttacker(bool),
    Phase(PhaseReq),
    Skill(Cmp, f64),
    SkillAdvantage(Cmp, f64),
    HasTrait(String),
    HasArtilleryRatio(Cmp, f64),
    FrontageFull(bool),
    HasReserves(bool),
    Hardness(Cmp, f64),
    FightingInTerrain(String),
    HasCombatModifier(String),
    Tag(String),
    HasTactic(String),
    ProvinceVp(Cmp, f64),
    HasUnitType(String),
    /// `custom_trigger_tooltip = { ... }`: transparent to evaluation.
    CustomTooltip(Box<Trigger>),
    /// `OWNER = { ... }`: the file notes triggers run in a combined country +
    /// combatant scope, and the only vanilla use wraps `has_tactic`, so this
    /// evaluates against the same side's country scope.
    OwnerScope(Box<Trigger>),
    Unknown {
        key: String,
        detail: String,
    },
}

impl Trigger {
    /// Every unknown key inside the trigger, for exclusion diagnostics.
    pub fn collect_unknown<'a>(&'a self, out: &mut Vec<&'a str>) {
        match self {
            Trigger::All(v) | Trigger::Any(v) => v.iter().for_each(|t| t.collect_unknown(out)),
            Trigger::Not(t) | Trigger::CustomTooltip(t) | Trigger::OwnerScope(t) => t.collect_unknown(out),
            Trigger::Unknown { key, .. } => out.push(key),
            _ => {}
        }
    }

    fn always_true() -> Trigger {
        Trigger::All(Vec::new())
    }
}

/// One `base = { ... }` step in file order: `add`/`factor` with a condition.
/// Weight starts at 1.0; `add` adds, `factor` multiplies the running weight
/// (matches the game's documented numbers, e.g. Counter-Attack 4 + 4 with
/// Unyielding Defender = 8; Assault 2 + 2, then × 0.2 outside urban = 0.8).
#[derive(Debug, Clone, PartialEq)]
pub struct WeightStep {
    pub op: WeightOp,
    pub cond: Trigger,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WeightOp {
    Add(f64),
    Factor(f64),
}

/// A phase change written by a tactic: `phase = close_combat` enters a special
/// phase, `phase = no` returns to the standard phase. Missing means no change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhaseChange {
    Standard,
    Named(String),
}

/// The per-tactic combat modifiers the file defines. Values are the original
/// percentage-point numbers (e.g. `attacker = 0.25` is +25% damage for the
/// attacker side); keys outside these six are kept in `other` untouched.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TacticModifiers {
    pub attacker: f64,
    pub defender: f64,
    pub attacker_movement_speed: f64,
    pub combat_width: f64,
    pub attacker_org_damage_modifier: f64,
    pub defender_org_damage_modifier: f64,
    /// Unrecognized keys, preserved with their value for diagnostics; never applied.
    pub other: Vec<(String, f64)>,
}

/// One tactic definition from the file, with its source line for diagnostics.
#[derive(Debug, Clone, PartialEq)]
pub struct TacticDef {
    pub id: String,
    pub is_attacker: bool,
    /// `active = yes/no`; `None` when the file omits it (treated as active).
    pub active: Option<bool>,
    pub trigger: Trigger,
    /// `base` steps in file order (see `WeightStep`).
    pub weight: Vec<WeightStep>,
    pub countered_by: Vec<String>,
    pub phase: Option<PhaseChange>,
    pub display_phase: Option<String>,
    pub only_show_for: Option<String>,
    pub picture: Option<String>,
    pub mods: TacticModifiers,
    /// False when required fields are missing or numbers are not finite; such
    /// tactics are never eligible (bad data must not poison selection).
    pub valid: bool,
    pub unknown_keys: Vec<String>,
    pub line: u32,
}

/// A parse or validation problem, with the source line when known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: u32,
    pub message: String,
}

/// The parsed `combat_tactics.txt`: the phase list and one entry per tactic,
/// sorted by id. `diagnostics` records unknown keys and broken values so the
/// host can log them; parsing never fails outright (the game is lenient too).
#[derive(Debug, Clone, Default)]
pub struct TacticCatalog {
    pub phases: Vec<String>,
    /// Sorted by id; lookups go through `index`.
    pub tactics: Vec<TacticDef>,
    index: std::collections::HashMap<String, usize>,
    pub diagnostics: Vec<Diagnostic>,
    /// Root keys that are neither `phases` nor a `tactic_*` block.
    pub unknown_root_keys: Vec<String>,
}

impl TacticCatalog {
    /// Parses the file's text. Game data is immutable afterwards.
    pub fn parse(src: &str) -> TacticCatalog {
        let (root, warnings) = pdx::parse(src);
        let mut cat = TacticCatalog::default();
        for w in warnings {
            cat.diagnostics.push(Diagnostic { line: w.line, message: w.msg.to_string() });
        }
        for item in &root.items {
            match item.key {
                Some("phases") => {
                    if let Value::Block(b) = &item.value {
                        cat.phases = b.values().filter_map(|v| v.as_str().map(str::to_owned)).collect();
                    } else {
                        cat.diagnostics.push(Diagnostic { line: line_of(src, "phases"), message: "phases is not a block".into() });
                    }
                }
                Some(key) if key.starts_with("tactic_") => {
                    let line = line_of(src, key);
                    if let Value::Block(b) = &item.value {
                        let (def, messages) = parse_tactic(key, b, src);
                        for m in messages {
                            cat.diagnostics.push(Diagnostic { line, message: m });
                        }
                        cat.tactics.push(def);
                    } else {
                        cat.diagnostics.push(Diagnostic { line, message: format!("{key} is not a block") });
                    }
                }
                Some(key) => cat.unknown_root_keys.push(key.to_string()),
                None => {}
            }
        }
        cat.finish();
        cat
    }

    /// Reads `game_dir/common/combat_tactics.txt`. A pack without the file has
    /// no tactics: an empty catalog, not an error. Any other read failure stays one.
    pub fn load_file(game_dir: &std::path::Path) -> std::io::Result<TacticCatalog> {
        match pdx::read_text(&game_dir.join(SOURCE_FILE)) {
            Ok(text) => Ok(TacticCatalog::parse(&text)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(TacticCatalog::parse("")),
            Err(error) => Err(error),
        }
    }

    fn finish(&mut self) {
        // Validate references and numbers now, so the runtime can trust ids.
        let phases = self.phases.clone();
        let ids: std::collections::HashSet<String> = self.tactics.iter().map(|t| t.id.clone()).collect();
        for t in &mut self.tactics {
            if let Some(name) = &t.display_phase
                && !phases.iter().any(|p| p == name)
            {
                self.diagnostics.push(Diagnostic { line: t.line, message: format!("{}: display_phase {name} is not a known phase", t.id) });
            }
            if let Some(PhaseChange::Named(name)) = &t.phase
                && !phases.iter().any(|p| p == name)
            {
                self.diagnostics.push(Diagnostic { line: t.line, message: format!("{}: phase {name} is not a known phase", t.id) });
            }
            for cb in &t.countered_by {
                if !ids.contains(cb) {
                    self.diagnostics.push(Diagnostic { line: t.line, message: format!("{}: countered_by {cb} has no tactic entry", t.id) });
                }
            }
            for step in &t.weight {
                let bad = match step.op {
                    WeightOp::Add(x) | WeightOp::Factor(x) => !x.is_finite(),
                };
                if bad {
                    t.valid = false;
                    self.diagnostics.push(Diagnostic { line: t.line, message: format!("{}: non-finite weight", t.id) });
                }
            }
            let m = &t.mods;
            let mod_bad = [
                m.attacker,
                m.defender,
                m.attacker_movement_speed,
                m.combat_width,
                m.attacker_org_damage_modifier,
                m.defender_org_damage_modifier,
            ]
            .iter()
            .any(|x| !x.is_finite());
            if mod_bad {
                t.valid = false;
                self.diagnostics.push(Diagnostic { line: t.line, message: format!("{}: non-finite modifier", t.id) });
            }
        }
        // Duplicate ids keep the first file entry (stable sort keeps the file
        // order of equal ids); the later ones become diagnostics.
        self.tactics.sort_by(|a, b| a.id.cmp(&b.id));
        let mut kept: Vec<TacticDef> = Vec::with_capacity(self.tactics.len());
        for t in self.tactics.drain(..) {
            if kept.last().is_some_and(|prev| prev.id == t.id) {
                self.diagnostics.push(Diagnostic { line: t.line, message: format!("duplicate tactic {}", t.id) });
            } else {
                kept.push(t);
            }
        }
        self.tactics = kept;
        self.index = self.tactics.iter().enumerate().map(|(i, t)| (t.id.clone(), i)).collect();
    }

    pub fn get(&self, id: &str) -> Option<&TacticDef> {
        self.index.get(id).and_then(|&i| self.tactics.get(i))
    }

    pub fn phase_known(&self, name: &str) -> bool {
        self.phases.iter().any(|p| p == name)
    }
}

/// First source line where `key` appears as a definition (`key = {`), for
/// diagnostics (the parser's AST has no per-item line numbers). References to
/// the same word without the opening brace are skipped.
fn line_of(src: &str, key: &str) -> u32 {
    let bytes = src.as_bytes();
    let mut scanned = 0usize;
    while let Some(rel) = src[scanned..].find(key) {
        let pos = scanned + rel;
        let after = pos + key.len();
        let before_ok = pos == 0 || bytes.get(pos - 1).is_none_or(|&b| !is_word_byte(b));
        let rest = src[after..].trim_start();
        if before_ok && rest.starts_with('=') && rest[1..].trim_start().starts_with('{') {
            return aoww_types::cast::to_u32(src[..pos].matches('\n').count()) + 1;
        }
        scanned = after;
    }
    0
}

fn is_word_byte(b: u8) -> bool {
    !(b.is_ascii_whitespace() || matches!(b, b'{' | b'}' | b'=' | b'<' | b'>' | b'!' | b'#' | b'"'))
}

fn yes_no(v: &Value) -> Option<bool> {
    match v.as_str() {
        Some("yes") => Some(true),
        Some("no") => Some(false),
        _ => None,
    }
}

/// Parses one `tactic_*` block. Unknown keys are collected into the def and as
/// diagnostics; structural problems (missing side, missing trigger, bad
/// numbers) mark the def invalid instead of dropping the data.
fn parse_tactic(id: &str, b: &Block, src: &str) -> (TacticDef, Vec<String>) {
    let mut def = TacticDef {
        id: id.to_string(),
        is_attacker: false,
        active: None,
        trigger: Trigger::always_true(),
        weight: Vec::new(),
        countered_by: Vec::new(),
        phase: None,
        display_phase: None,
        only_show_for: None,
        picture: None,
        mods: TacticModifiers::default(),
        valid: true,
        unknown_keys: Vec::new(),
        line: line_of(src, id),
    };
    let mut messages: Vec<String> = Vec::new();
    let mut has_trigger = false;
    let mut has_is_attacker = false;
    macro_rules! mod_field {
        ($field:ident, $item:expr) => {
            match $item.value.as_f64() {
                Some(x) => def.mods.$field = x,
                None => {
                    def.valid = false;
                    def.mods.$field = f64::NAN;
                    messages.push(format!("{id}: {} is not a number", stringify!($field)));
                }
            }
        };
    }
    for item in &b.items {
        let key = item.key.unwrap_or("");
        match key {
            "is_attacker" => {
                has_is_attacker = true;
                match yes_no(&item.value) {
                    Some(v) => def.is_attacker = v,
                    None => {
                        def.valid = false;
                        messages.push(format!("{id}: is_attacker is not yes/no"));
                    }
                }
            }
            "trigger" => {
                has_trigger = true;
                if let Value::Block(tb) = &item.value {
                    def.trigger = parse_trigger_items(&tb.items);
                } else {
                    def.valid = false;
                    messages.push(format!("{id}: trigger is not a block"));
                }
            }
            "active" => match yes_no(&item.value) {
                Some(v) => def.active = Some(v),
                None => {
                    def.valid = false;
                    messages.push(format!("{id}: active is not yes/no"));
                }
            },
            "base" => {
                if let Value::Block(wb) = &item.value {
                    def.weight = parse_weight(wb);
                } else {
                    def.valid = false;
                    messages.push(format!("{id}: base is not a block"));
                }
            }
            "countered_by" => {
                if let Some(s) = item.value.as_str() {
                    def.countered_by.push(s.to_string());
                } else {
                    messages.push(format!("{id}: countered_by is not a tactic id"));
                }
            }
            "phase" => match item.value.as_str() {
                Some("no") => def.phase = Some(PhaseChange::Standard),
                Some(name) => def.phase = Some(PhaseChange::Named(name.to_string())),
                None => {
                    def.valid = false;
                    messages.push(format!("{id}: phase is not a name or no"));
                }
            },
            "display_phase" => def.display_phase = item.value.as_str().map(str::to_owned),
            "only_show_for" => def.only_show_for = item.value.as_str().map(str::to_owned),
            "picture" => def.picture = item.value.as_str().map(str::to_owned),
            "attacker" => mod_field!(attacker, item),
            "defender" => mod_field!(defender, item),
            "attacker_movement_speed" => mod_field!(attacker_movement_speed, item),
            "combat_width" => mod_field!(combat_width, item),
            "attacker_org_damage_modifier" => mod_field!(attacker_org_damage_modifier, item),
            "defender_org_damage_modifier" => mod_field!(defender_org_damage_modifier, item),
            "" => {}
            other => {
                def.unknown_keys.push(other.to_string());
                if let Some(n) = item.value.as_str().and_then(|s| s.parse::<f64>().ok()) {
                    def.mods.other.push((other.to_string(), n));
                }
                messages.push(format!("{id}: unknown key {other} kept as diagnostic"));
            }
        }
    }
    if !has_is_attacker {
        def.valid = false;
        messages.push(format!("{id}: missing is_attacker; tactic side unknown, kept but never eligible"));
    }
    if !has_trigger {
        // No trigger at all is not the same as `phase = no`: the file always
        // writes one, so treat its absence as broken data, not as pass-all.
        def.valid = false;
        messages.push(format!("{id}: missing trigger; refusing silently-passing eligibility"));
    }
    let mut unknowns = Vec::new();
    def.trigger.collect_unknown(&mut unknowns);
    for key in unknowns {
        messages.push(format!("{id}: unknown trigger key {key} kept as diagnostic"));
    }
    (def, messages)
}

/// Parses a trigger block's items as an implicit AND.
fn parse_trigger_items(items: &[pdx::Item]) -> Trigger {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(parse_trigger_item(item));
    }
    Trigger::All(out)
}

fn parse_trigger_block(v: &Value) -> Option<Trigger> {
    match v {
        Value::Block(b) => Some(parse_trigger_items(&b.items)),
        _ => None,
    }
}

fn parse_trigger_items_of(v: &Value) -> Option<Vec<Trigger>> {
    match v {
        Value::Block(b) => Some(b.items.iter().map(parse_trigger_item).collect()),
        _ => None,
    }
}

fn unknown(key: &str, v: &Value) -> Trigger {
    Trigger::Unknown { key: key.to_string(), detail: v.as_str().unwrap_or("?").to_string() }
}

fn parse_trigger_item(item: &pdx::Item) -> Trigger {
    let key = item.key.unwrap_or("");
    let op_num = |item: &pdx::Item| -> Option<(Cmp, f64)> { Some((Cmp::from_op(item.op)?, item.value.as_f64()?)) };
    match key {
        "is_attacker" => yes_no(&item.value).map(Trigger::IsAttacker).unwrap_or_else(|| unknown(key, &item.value)),
        "phase" => match item.value.as_str() {
            Some("no") => Trigger::Phase(PhaseReq::Standard),
            Some(name) => Trigger::Phase(PhaseReq::Named(name.to_string())),
            None => unknown(key, &item.value),
        },
        "skill" => op_num(item).map(|(c, n)| Trigger::Skill(c, n)).unwrap_or_else(|| unknown(key, &item.value)),
        "skill_advantage" => op_num(item).map(|(c, n)| Trigger::SkillAdvantage(c, n)).unwrap_or_else(|| unknown(key, &item.value)),
        "hardness" => op_num(item).map(|(c, n)| Trigger::Hardness(c, n)).unwrap_or_else(|| unknown(key, &item.value)),
        "has_artillery_ratio" => op_num(item).map(|(c, n)| Trigger::HasArtilleryRatio(c, n)).unwrap_or_else(|| unknown(key, &item.value)),
        "province_vp" => op_num(item).map(|(c, n)| Trigger::ProvinceVp(c, n)).unwrap_or_else(|| unknown(key, &item.value)),
        "has_trait" => item.value.as_str().map(|s| Trigger::HasTrait(s.to_string())).unwrap_or_else(|| unknown(key, &item.value)),
        "is_fighting_in_terrain" => {
            item.value.as_str().map(|s| Trigger::FightingInTerrain(s.to_string())).unwrap_or_else(|| unknown(key, &item.value))
        }
        "has_combat_modifier" => {
            item.value.as_str().map(|s| Trigger::HasCombatModifier(s.to_string())).unwrap_or_else(|| unknown(key, &item.value))
        }
        "tag" => item.value.as_str().map(|s| Trigger::Tag(s.to_string())).unwrap_or_else(|| unknown(key, &item.value)),
        "has_tactic" => item.value.as_str().map(|s| Trigger::HasTactic(s.to_string())).unwrap_or_else(|| unknown(key, &item.value)),
        "has_unit_type" => item.value.as_str().map(|s| Trigger::HasUnitType(s.to_string())).unwrap_or_else(|| unknown(key, &item.value)),
        "frontage_full" => yes_no(&item.value).map(Trigger::FrontageFull).unwrap_or_else(|| unknown(key, &item.value)),
        "has_reserves" => yes_no(&item.value).map(Trigger::HasReserves).unwrap_or_else(|| unknown(key, &item.value)),
        "OR" => parse_trigger_items_of(&item.value).map(Trigger::Any).unwrap_or_else(|| unknown(key, &item.value)),
        "AND" => parse_trigger_items_of(&item.value).map(Trigger::All).unwrap_or_else(|| unknown(key, &item.value)),
        "NOT" => match parse_trigger_block(&item.value) {
            Some(t) => Trigger::Not(Box::new(t)),
            None => unknown(key, &item.value),
        },
        "custom_trigger_tooltip" => match &item.value {
            Value::Block(b) => {
                let inner: Vec<Trigger> = b.items.iter().filter(|i| i.key != Some("tooltip")).map(parse_trigger_item).collect();
                Trigger::CustomTooltip(Box::new(Trigger::All(inner)))
            }
            _ => unknown(key, &item.value),
        },
        "OWNER" => match parse_trigger_block(&item.value) {
            Some(t) => Trigger::OwnerScope(Box::new(t)),
            None => unknown(key, &item.value),
        },
        "" => Trigger::Unknown { key: "<bare>".into(), detail: item.value.as_str().unwrap_or("?").to_string() },
        other => Trigger::Unknown { key: other.to_string(), detail: item.value.as_str().unwrap_or("?").to_string() },
    }
}

/// Parses a `base = { ... }` block into ordered weight steps: direct
/// `factor`/`add` items are unconditional steps; each `modifier = { ... }`
/// block carries its op plus the remaining items as its condition.
fn parse_weight(b: &Block) -> Vec<WeightStep> {
    let mut out = Vec::new();
    for item in &b.items {
        match item.key.unwrap_or("") {
            "factor" => {
                if let Some(x) = item.value.as_f64() {
                    out.push(WeightStep { op: WeightOp::Factor(x), cond: Trigger::always_true() });
                }
            }
            "add" => {
                if let Some(x) = item.value.as_f64() {
                    out.push(WeightStep { op: WeightOp::Add(x), cond: Trigger::always_true() });
                }
            }
            "modifier" => {
                if let Value::Block(mb) = &item.value {
                    let mut op = None;
                    let mut conds: Vec<Trigger> = Vec::new();
                    for mi in &mb.items {
                        match mi.key.unwrap_or("") {
                            "factor" => op = mi.value.as_f64().map(WeightOp::Factor),
                            "add" => op = mi.value.as_f64().map(WeightOp::Add),
                            "" => {}
                            _ => conds.push(parse_trigger_item(mi)),
                        }
                    }
                    if let Some(op) = op {
                        out.push(WeightStep { op, cond: Trigger::All(conds) });
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
#[path = "land_tactics_catalog_unit_tests.rs"]
mod tests;
