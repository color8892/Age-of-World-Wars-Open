//! Localisation tables from `localisation/<language>/*.yml`.
//!
//! Lines look like ` KEY:0 "text"`. Values keep their markup (`§Y..§!` colour
//! codes, `$KEY$` references, `[Scope.Function]` calls); `resolve` expands the
//! `$KEY$` references that point at other entries.

use rayon::prelude::*;
use std::collections::HashMap;
use std::path::Path;

pub struct Loc {
    /// Language key, e.g. `l_simp_chinese`.
    pub language: String,
    pub entries: HashMap<String, String>,
}

mod engine_texts;
use engine_texts::ENGINE_TEXTS;

fn parse_line(line: &str) -> Option<(&str, String)> {
    let line = line.trim_start();
    if line.starts_with('#') {
        return None;
    }
    let (key, rest) = line.split_once(':')?;
    if key.is_empty() || key.contains(char::is_whitespace) {
        return None;
    }
    let (_, after_q1) = rest.split_once('"')?;
    let (raw, _) = after_q1.rsplit_once('"')?;
    Some((key, raw.replace("\\n", "\n").replace("\\\"", "\"")))
}

/// Where text overlays live: `AOWW_TEXT_OVERLAY`, else `content/text-overlay/` beside or above the
/// executable. `None` when neither exists.
pub fn text_overlay_dir() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("AOWW_TEXT_OVERLAY") {
        return Some(path.into()).filter(|p: &std::path::PathBuf| p.is_dir());
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).map(|dir| dir.join("content/text-overlay")).find(|dir| dir.is_dir())
}

/// Keep the selected layout and its translations together when the Cargo
/// target directory lives outside the checkout. Retain the installed layout
/// fallback for standalone UI directories without a sibling content pack.
fn own_strings_dir(ui_dir: &Path) -> Option<std::path::PathBuf> {
    if let Some(parent) = ui_dir.parent() {
        let root = parent.join("content/own/localisation");
        if root.is_dir() {
            return Some(root);
        }
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).map(|dir| dir.join("content/own/localisation")).find(|dir| dir.is_dir())
}

impl Loc {
    /// Native pronoun keys, bound to an event's frozen operative identity.
    #[cfg(feature = "gui")]
    pub fn operative_pronouns(&self, text: &str, female: Option<bool>) -> String {
        let mut text = text.to_owned();
        for (function, female_key, male_key, neutral) in [
            ("GetSheHe", "EV_SHE", "EV_HE", "they"),
            ("GetHerHim", "EV_HER", "EV_HIM", "them"),
            ("GetHerHis", "EV_HER", "EV_HIS", "their"),
            ("GetHerselfHimself", "EV_HERSELF", "EV_HIMSELF", "themselves"),
        ] {
            let word = match female {
                Some(true) => self.resolve(female_key),
                Some(false) => self.resolve(male_key),
                None => {
                    if self.language.contains("chinese") {
                        "他／她".into()
                    } else {
                        neutral.into()
                    }
                }
            };
            for scope in ["This", "THIS", "this"] {
                text = text.replace(&format!("[{scope}.{function}]"), &word);
            }
        }
        text
    }
    /// `folder` is the directory name under `localisation`, e.g. `simp_chinese`.
    /// A text overlay (see [`text_overlay_dir`]) is applied on top when one exists.
    pub fn load(game_dir: &Path, folder: &str) -> Loc {
        Self::load_with_overlay(game_dir, folder, text_overlay_dir().as_deref())
    }

    /// Like [`Loc::load`], then every `*.yml` under `overlay/<folder>` replaces the keys it names.
    /// The overlay changes what is shown, never the data underneath it.
    pub fn load_with_overlay(game_dir: &Path, folder: &str, overlay: Option<&Path>) -> Loc {
        let mut loc = Self::load_base(game_dir, folder);
        if let Some(root) = overlay {
            loc.apply_overlay(root, folder);
        }
        loc
    }

    /// [`Loc::load`] for the interface: with our own UI selected, its strings come on top.
    pub fn load_for_ui(game_dir: &Path, folder: &str) -> Loc {
        let mut loc = Self::load(game_dir, folder);
        let (source, ui_dir) = crate::assets::ui_source::active();
        if source == crate::assets::ui_source::UiSource::Own
            && let Some(root) = own_strings_dir(&ui_dir)
        {
            loc.apply_overlay(&root, folder);
        }
        loc
    }

    fn apply_overlay(&mut self, root: &Path, folder: &str) {
        let mut files: Vec<_> = std::fs::read_dir(root.join(folder))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "yml"))
            .collect();
        files.sort();
        for file in files {
            let text = crate::pdx::read_text(&file).unwrap_or_default();
            for (key, value) in text.lines().filter_map(parse_line) {
                self.entries.insert(key.to_owned(), value);
            }
        }
    }

    fn load_base(game_dir: &Path, folder: &str) -> Loc {
        let mut files = Vec::new();
        let mut stack = vec![game_dir.join("localisation").join(folder)];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "yml") {
                    files.push(p);
                }
            }
        }
        // `replace` folders override the base files, so they are merged last.
        files.sort_by_key(|p| (p.components().any(|c| c.as_os_str() == "replace"), p.clone()));
        let parsed: Vec<Vec<(String, String)>> = files
            .par_iter()
            .map(|f| {
                let text = crate::pdx::read_text(f).unwrap_or_default();
                text.lines().filter_map(parse_line).map(|(k, v)| (k.to_owned(), v)).collect()
            })
            .collect();
        let mut entries = HashMap::new();
        for file in parsed {
            for (k, v) in file {
                entries.insert(k, v);
            }
        }
        Loc { language: format!("l_{folder}"), entries }
    }

    /// Looks up `key` and expands `$OTHER_KEY$` references (bounded depth).
    /// Unknown keys come back unchanged, like the game shows them.
    pub fn resolve(&self, key: &str) -> String {
        self.resolve_depth(key, 0)
    }

    /// `resolve` with the engine's own text as a fallback: the game's entry
    /// wins, then `ENGINE_TEXTS` in this language, else the key itself.
    pub fn text(&self, key: &str) -> String {
        if self.entries.contains_key(key) {
            return self.resolve(key);
        }
        match ENGINE_TEXTS.iter().find(|(k, _, _)| *k == key) {
            Some((_, zh, _)) if self.language.contains("chinese") => (*zh).to_owned(),
            // Anything that is not the Chinese pack reads the English text;
            // adding another language means adding a column here.
            Some((_, _, en)) => (*en).to_owned(),
            None => key.to_owned(),
        }
    }

    /// `text` with `$NAME$` placeholders filled in, as the game's scripts do.
    pub fn template(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut out = self.text(key);
        for (name, value) in args {
            out = out.replace(&format!("${name}$"), value);
        }
        out
    }

    /// The engine's own text for a language, if it has one (`ENGINE_TEXTS`).
    pub fn engine_text(language: &str, key: &str) -> Option<&'static str> {
        let (_, zh, en) = ENGINE_TEXTS.iter().find(|(k, _, _)| *k == key)?;
        Some(if language.contains("chinese") { zh } else { en })
    }

    fn resolve_depth(&self, key: &str, depth: u32) -> String {
        let Some(text) = self.entries.get(key) else { return key.to_owned() };
        if depth > 4 || !text.contains('$') {
            return text.clone();
        }
        let mut out = String::new();
        let mut parts = text.split('$');
        out.push_str(parts.next().unwrap_or(""));
        let mut inside = true;
        for part in parts {
            if inside && self.entries.contains_key(part) {
                out.push_str(&self.resolve_depth(part, depth + 1));
            } else if inside {
                out.push('$');
                out.push_str(part);
                out.push('$');
            } else {
                out.push_str(part);
            }
            inside = !inside;
        }
        out
    }
}

#[cfg(test)]
mod tests;
