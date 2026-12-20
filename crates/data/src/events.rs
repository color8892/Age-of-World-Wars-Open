//! Events from `events/*.txt` (`country_event`, `news_event`, `state_event`
//! and `unit_leader_event`): title, description, picture, the `immediate`
//! effects and the options with their AI weights and effects, all kept as
//! scripts for `script.rs` to run.
//!
//! Script-fired events and random events with `mean_time_to_happen` use the
//! same definitions. The latter are checked on the game's country event tick
//! and only ever poll country and news definitions (see `random_candidate`).

use crate::pdx::{self, Block, Op, Script};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct EventOption {
    /// Localisation key of the option's text.
    pub name: String,
    pub ai_chance: Option<Script>,
    /// Shown only if this holds.
    pub trigger: Option<Script>,
    /// Everything else in the option: its effects.
    pub effects: Script,
}

#[derive(Debug, Clone)]
pub struct EventDef {
    pub id: String,
    pub news: bool,
    /// `state_event`: FROM is the state (packed as `0x8000 | state`), and the
    /// recipient comes from the reference's `trigger_for`.
    pub state: bool,
    /// `unit_leader_event`: fired from a character scope and delivered to that
    /// leader's owner country.
    pub leader: bool,
    pub once_marker: String,
    /// A direct `tag`/`original_tag` in the trigger rules out other countries.
    pub random_tag: Option<String>,
    /// Random eligibility and mean time in days. Explicit script-fired events
    /// can have a trigger too, but are not polled when `is_triggered_only`.
    pub trigger: Option<Script>,
    pub mtth: Option<Script>,
    pub triggered_only: bool,
    pub fire_only_once: bool,
    pub title: String,
    pub desc: String,
    pub picture: Option<String>,
    /// Handled without a window (`hidden = yes`).
    pub hidden: bool,
    pub immediate: Option<Script>,
    /// Runs after the selected option, in the same ROOT/FROM context.
    pub after: Option<Script>,
    pub options: Vec<EventOption>,
}

#[derive(Debug, Clone, Default)]
pub struct EventData {
    pub events: Vec<EventDef>,
    /// Event id in the spelling the file used. The original game matches ids
    /// without regard to case, and vanilla mixes the two spellings, so resolve
    /// ids with [`EventData::index_of`] instead of reading this map directly.
    pub index: HashMap<String, u32>,
    /// The same ids lowercased, inserted in the same order, so the last
    /// definition of an id wins here exactly as it does in `index`.
    pub index_folded: HashMap<String, u32>,
    pub random: Vec<u32>,
}

impl EventData {
    /// Register an event, keeping the exact-case and folded maps in step.
    pub fn insert(&mut self, id: String, index: u32) {
        self.index_folded.insert(id.to_lowercase(), index);
        self.index.insert(id, index);
    }

    /// Resolve an event id the way the original game does: the exact spelling
    /// first, then ignoring case. Vanilla references 13 ids in a different case
    /// than their definition, and the game fires them.
    pub fn index_of(&self, id: &str) -> Option<u32> {
        self.index.get(id).copied().or_else(|| self.index_folded.get(&id.to_lowercase()).copied())
    }
}

/// A separate namespace: adding these events never changes country/news ids or Header.events.
#[derive(Debug, Clone, Default)]
pub struct OperativeEventData {
    pub events: Vec<EventDef>,
    pub index: HashMap<String, u32>,
    pub catalog_ids: Vec<String>,
}

pub fn load_operative_events(game_dir: &Path) -> OperativeEventData {
    let mut paths: Vec<_> = std::fs::read_dir(game_dir.join("events")).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    paths.sort();
    let mut data = OperativeEventData::default();
    for path in paths {
        let Ok(text) = pdx::read_text(&path) else { continue };
        let (root, _) = pdx::parse(&text);
        let constants: HashMap<&str, f64> = root
            .items
            .iter()
            .filter_map(|i| {
                let key = i.key?;
                key.starts_with('@').then(|| i.value.as_str()?.parse().ok().map(|v| (key, v)))?
            })
            .collect();
        for item in &root.items {
            if item.key != Some("operative_leader_event") {
                continue;
            }
            let Some(event) = item.value.as_block().and_then(|b| parse_event(b, &constants, item.key?)) else { continue };
            let index = aoww_types::cast::to_u32(data.events.len());
            data.index.insert(event.id.clone(), index);
            data.catalog_ids.push(event.id.clone());
            data.events.push(event);
        }
    }
    data
}

/// `title = key`, or the first key of `title = { text = key ... }` variants.
fn text_key(b: &Block, key: &str) -> String {
    match b.get(key) {
        Some(v) => {
            v.as_str().map(str::to_owned).or_else(|| v.as_block().and_then(|x| x.get_str("text")).map(str::to_owned)).unwrap_or_default()
        }
        None => String::new(),
    }
}

pub fn parse_event(b: &Block, consts: &HashMap<&str, f64>, kind: &str) -> Option<EventDef> {
    let id = b.get("id")?.as_str()?.to_owned();
    let script = |k: &str| b.get_block(k).map(|x| Script::from_block(x, consts));
    let options = b
        .get_all("option")
        .filter_map(|v| v.as_block())
        .map(|o| {
            let rest = Block {
                items: o
                    .items
                    .iter()
                    .filter(|i| !matches!(i.key, Some("name" | "ai_chance" | "trigger" | "original_recipient_only" | "highlight_states")))
                    .cloned()
                    .collect(),
            };
            EventOption {
                name: o.get_str("name").unwrap_or("").to_owned(),
                ai_chance: o.get_block("ai_chance").map(|x| Script::from_block(x, consts)),
                trigger: o.get_block("trigger").map(|x| Script::from_block(x, consts)),
                effects: Script::from_block(&rest, consts),
            }
        })
        .collect();
    Some(EventDef {
        news: kind == "news_event",
        state: kind == "state_event",
        leader: kind == "unit_leader_event",
        once_marker: format!("__aoww_mtth_once_{id}"),
        random_tag: b
            .get_block("trigger")
            .and_then(|t| {
                t.items.iter().find(|i| matches!(i.key, Some("tag" | "original_tag")) && i.op == Op::Eq).and_then(|i| i.value.as_str())
            })
            .map(str::to_owned),
        trigger: script("trigger"),
        mtth: script("mean_time_to_happen"),
        triggered_only: b.get_str("is_triggered_only") == Some("yes"),
        fire_only_once: b.get_str("fire_only_once") == Some("yes"),
        title: text_key(b, "title"),
        desc: text_key(b, "desc"),
        picture: b.get_str("picture").map(str::to_owned),
        hidden: b.get_str("hidden") == Some("yes"),
        immediate: script("immediate"),
        after: script("after"),
        options,
        id,
    })
}

pub fn load(game_dir: &Path) -> EventData {
    let mut files: Vec<_> = std::fs::read_dir(game_dir.join("events")).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();
    let events: Vec<EventDef> = files
        .iter()
        .flat_map(|f| {
            let Ok(text) = pdx::read_text(f) else { return Vec::new() };
            let (root, _) = pdx::parse(&text);
            let consts: HashMap<&str, f64> = root
                .items
                .iter()
                .filter_map(|i| {
                    let k = i.key?;
                    k.starts_with('@').then(|| i.value.as_str()?.parse().ok().map(|v| (k, v)))?
                })
                .collect();
            root.items
                .iter()
                .filter(|i| matches!(i.key, Some("country_event" | "news_event" | "state_event" | "unit_leader_event")))
                .filter_map(|i| parse_event(i.value.as_block()?, &consts, i.key?))
                .collect::<Vec<_>>()
        })
        .collect();
    let index = events.iter().enumerate().map(|(i, e)| (e.id.clone(), aoww_types::cast::to_u32(i))).collect();
    let index_folded = events.iter().enumerate().map(|(i, e)| (e.id.to_lowercase(), aoww_types::cast::to_u32(i))).collect();
    let random = events.iter().enumerate().filter(|(_, e)| random_candidate(e)).map(|(i, _)| aoww_types::cast::to_u32(i)).collect();
    EventData { events, index, index_folded, random }
}

/// Random (MTTH) polls fire per country with `FROM = NONE`, so only country and
/// news definitions may enter the poll list: a `state_event` or
/// `unit_leader_event` needs its own state/leader FROM and its own tick.
pub fn random_candidate(e: &EventDef) -> bool {
    !e.triggered_only && e.trigger.is_some() && !e.state && !e.leader
}
