//! Static technology-sharing definitions. Membership, availability and research math live in
//! `sim/tech_sharing.rs`. Reads the prepared game root in sorted file order, without mounting
//! external DLC archives.

use crate::pdx::{self, Block, Op, Value};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

/// Owned copy of the parser AST. Unlike `pdx::Script`, retains quoted and tagged values.
#[derive(Clone, Debug, PartialEq)]
pub enum RawValue {
    Scalar(String),
    Quoted(String),
    Block(RawBlock),
    Tagged(String, RawBlock),
}

#[derive(Clone, Debug, PartialEq)]
pub struct RawItem {
    pub key: Option<String>,
    pub op: Op,
    pub value: RawValue,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RawBlock {
    pub items: Vec<RawItem>,
}

impl RawBlock {
    fn from_block(block: &Block<'_>) -> Self {
        Self {
            items: block
                .items
                .iter()
                .map(|item| RawItem {
                    key: item.key.map(str::to_owned),
                    op: item.op,
                    value: match &item.value {
                        Value::Scalar(s) => RawValue::Scalar((*s).to_owned()),
                        Value::Quoted(s) => RawValue::Quoted((*s).to_owned()),
                        Value::Block(b) => RawValue::Block(Self::from_block(b)),
                        Value::Tagged(tag, b) => RawValue::Tagged((*tag).to_owned(), Self::from_block(b)),
                    },
                })
                .collect(),
        }
    }

    /// The block as a trigger script. Quoted and tagged values lose their marking, as in
    /// `pdx::Script::from_block`; no `@constants` are substituted.
    pub fn to_script(&self) -> pdx::Script {
        pdx::Script {
            items: self
                .items
                .iter()
                .map(|item| pdx::ScriptItem {
                    key: item.key.clone(),
                    op: item.op,
                    value: match &item.value {
                        RawValue::Scalar(s) | RawValue::Quoted(s) => pdx::ScriptValue::Scalar(s.clone()),
                        RawValue::Block(b) | RawValue::Tagged(_, b) => pdx::ScriptValue::Block(b.to_script()),
                    },
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub file: PathBuf,
    /// Zero-based top-level item position, including unhandled items.
    pub item: usize,
}

/// No guessed default or formula is substituted for an unmodelled scalar expression.
#[derive(Clone, Debug, PartialEq)]
pub enum PerCountryBonus {
    Literal(f64),
    Unresolved(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SharingGroupDef {
    /// Exact case-sensitive source ID; never a position in the file or catalog.
    pub id: String,
    /// Localisation keys, not translated text.
    pub name: Option<String>,
    pub desc: Option<String>,
    pub picture: Option<String>,
    pub per_country_bonus: PerCountryBonus,
    /// Original order and spelling; no category expansion or filtering.
    pub categories: Vec<String>,
    /// None (absent) is distinct from Some(empty). Conditions are never executed here.
    pub available: Option<RawBlock>,
    /// Whole group, including unsupported fields, operators and value variants.
    pub raw: RawBlock,
    pub source: Source,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagnosticKind {
    UnsupportedRootItem,
    UnsupportedField,
    UnresolvedBonus,
    OverriddenGroup { previous: Source },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub source: Source,
    pub group: Option<String>,
    pub key: Option<String>,
    pub kind: DiagnosticKind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SharingCatalog {
    pub groups: BTreeMap<String, SharingGroupDef>,
    pub diagnostics: Vec<Diagnostic>,
    /// All parsed sources in precedence order, including unhandled root data.
    pub sources: Vec<(PathBuf, RawBlock)>,
    /// All definitions in source order, including superseded ones. Needed when a later file
    /// defines the same ID more than once; the final map alone cannot reconstruct the chain.
    declarations: Vec<SharingGroupDef>,
}

impl SharingCatalog {
    pub fn get(&self, id: &str) -> Option<&SharingGroupDef> {
        self.groups.get(id)
    }

    fn insert_definition(&mut self, definition: SharingGroupDef) {
        if let Some(previous) = self.groups.insert(definition.id.clone(), definition.clone()) {
            self.diagnostics.push(Diagnostic {
                source: definition.source.clone(),
                group: Some(definition.id.clone()),
                key: Some("id".into()),
                kind: DiagnosticKind::OverriddenGroup { previous: previous.source },
            });
        }
        self.declarations.push(definition);
    }

    fn append(&mut self, other: Self) {
        // File-local override diagnostics must be recomputed against the preceding files.
        // Otherwise the final C would appear to replace both B and A, losing A -> B -> C.
        self.diagnostics.extend(other.diagnostics.into_iter().filter(|d| !matches!(d.kind, DiagnosticKind::OverriddenGroup { .. })));
        self.sources.extend(other.sources);
        for definition in other.declarations {
            self.insert_definition(definition);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError {
    pub file: PathBuf,
    pub message: String,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "technology sharing {}: {}", self.file.display(), self.message)
    }
}

impl std::error::Error for LoadError {}

fn error(file: &Path, message: impl Into<String>) -> LoadError {
    LoadError { file: file.to_owned(), message: message.into() }
}

fn scalar<'a>(block: &'a Block<'a>, key: &str, file: &Path) -> Result<Option<&'a str>, LoadError> {
    match block.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(Some)
            .ok_or_else(|| error(file, format!("{key} must be a non-empty scalar"))),
    }
}

fn definition(block: &Block<'_>, source: Source, diagnostics: &mut Vec<Diagnostic>) -> Result<SharingGroupDef, LoadError> {
    const KEYS: &[&str] = &["id", "name", "desc", "picture", "research_sharing_per_country_bonus", "categories", "available"];
    for key in KEYS {
        if block.get_all(key).count() > 1 {
            return Err(error(&source.file, format!("duplicate {key} in group at item {}", source.item)));
        }
    }
    let id = scalar(block, "id", &source.file)?.ok_or_else(|| error(&source.file, "group has no id"))?.to_owned();
    for item in &block.items {
        if !item.key.is_some_and(|key| KEYS.contains(&key)) {
            diagnostics.push(Diagnostic {
                source: source.clone(),
                group: Some(id.clone()),
                key: item.key.map(str::to_owned),
                kind: DiagnosticKind::UnsupportedField,
            });
        } else if item.op != Op::Eq {
            return Err(error(&source.file, format!("group {id}: definition field must use =")));
        }
    }
    let bonus = scalar(block, "research_sharing_per_country_bonus", &source.file)?
        .ok_or_else(|| error(&source.file, format!("group {id}: missing per-country bonus")))?;
    let per_country_bonus = match bonus.parse::<f64>() {
        Ok(value) if value.is_finite() => PerCountryBonus::Literal(value),
        Ok(_) => return Err(error(&source.file, format!("group {id}: non-finite bonus"))),
        Err(_) => {
            diagnostics.push(Diagnostic {
                source: source.clone(),
                group: Some(id.clone()),
                key: Some("research_sharing_per_country_bonus".into()),
                kind: DiagnosticKind::UnresolvedBonus,
            });
            PerCountryBonus::Unresolved(bonus.to_owned())
        }
    };
    let categories = match block.get("categories") {
        None => Vec::new(),
        Some(Value::Block(list)) => list
            .items
            .iter()
            .map(|item| {
                if item.key.is_some() || item.op != Op::None {
                    return Err(error(&source.file, format!("group {id}: categories must be a scalar list")));
                }
                item.value
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| error(&source.file, format!("group {id}: invalid category")))
            })
            .collect::<Result<_, _>>()?,
        Some(_) => {
            return Err(error(&source.file, format!("group {id}: categories must be a block")));
        }
    };
    let available = match block.get("available") {
        None => None,
        Some(Value::Block(b)) => Some(RawBlock::from_block(b)),
        Some(_) => {
            return Err(error(&source.file, format!("group {id}: available must be a block")));
        }
    };
    Ok(SharingGroupDef {
        id,
        name: scalar(block, "name", &source.file)?.map(str::to_owned),
        desc: scalar(block, "desc", &source.file)?.map(str::to_owned),
        picture: scalar(block, "picture", &source.file)?.map(str::to_owned),
        per_country_bonus,
        categories,
        available,
        raw: RawBlock::from_block(block),
        source,
    })
}

/// Pure parse, retaining arbitrary availability AST and diagnosing unconsumed schema fields.
/// Malformed syntax or known fields fail; unsupported scalar expressions remain explicit.
pub fn parse_source(file: &Path, text: &str) -> Result<SharingCatalog, LoadError> {
    let (root, warnings) = pdx::parse(text.trim_start_matches('\u{feff}'));
    if !warnings.is_empty() {
        return Err(error(file, warnings.iter().map(|w| format!("line {}: {}", w.line, w.msg)).collect::<Vec<_>>().join("; ")));
    }
    let mut out = SharingCatalog::default();
    out.sources.push((file.to_owned(), RawBlock::from_block(&root)));
    for (item, entry) in root.items.iter().enumerate() {
        let source = Source { file: file.to_owned(), item };
        if entry.key != Some("technology_sharing_group") {
            out.diagnostics.push(Diagnostic {
                source,
                group: None,
                key: entry.key.map(str::to_owned),
                kind: DiagnosticKind::UnsupportedRootItem,
            });
            continue;
        }
        let Value::Block(block) = &entry.value else {
            return Err(error(file, "technology_sharing_group must be a block"));
        };
        if entry.op != Op::Eq {
            return Err(error(file, "technology_sharing_group must use ="));
        }
        let group = definition(block, source, &mut out.diagnostics)?;
        out.insert_definition(group);
    }
    Ok(out)
}

/// Load direct .txt files from the already prepared game root. Later sorted files/definitions
/// replace an entire earlier group with the same exact ID, recording both source positions.
/// The DLC registry does not mount archives; this loader does not add that capability.
pub fn load(game_dir: &Path) -> Result<SharingCatalog, LoadError> {
    let directory = game_dir.join("common/technology_sharing");
    let entries = std::fs::read_dir(&directory).map_err(|e| error(&directory, e.to_string()))?;
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| error(&directory, e.to_string()))?.path();
        if path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")) {
            files.push(path);
        }
    }
    files.sort();
    let mut out = SharingCatalog::default();
    for file in files {
        let text = pdx::read_text(&file).map_err(|e| error(&file, e.to_string()))?;
        out.append(parse_source(&file, &text)?);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "technology_sharing_tests.rs"]
mod tests;
