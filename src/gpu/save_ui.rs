//! The save / load dialog: a list of the save files with an editable name for
//! new saves. Built from the game's own window frame, button and tooltip art,
//! since the original layout is not part of the single-player interface.

use crate::assets::gui::TextAlign;
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use std::path::PathBuf;
use std::time::SystemTime;

/// Where named saves go. Files in the working directory (`save.aoww` from
/// the quick-save key, `autosave.aoww`) are listed too.
pub const DIR: &str = "saves";
const EXT: &str = "aoww";
const NAME_MAX: usize = 40;
const ROWS: usize = 9;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Save,
    Load,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub modified: Option<SystemTime>,
}

#[derive(Debug)]
pub struct SaveDialog {
    pub mode: Mode,
    pub entries: Vec<Entry>,
    pub selected: Option<usize>,
    /// The name typed for a new save.
    pub name: String,
    pub scroll: usize,
    #[cfg(test)]
    test_root: Option<PathBuf>,
}

/// What a click or key in the dialog asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Cancel,
    Save(PathBuf),
    Load(PathBuf),
    /// The typed name cannot be a file name.
    BadName,
}

impl SaveDialog {
    pub fn new(mode: Mode, default_name: &str) -> SaveDialog {
        let mut d = SaveDialog {
            mode,
            entries: Vec::new(),
            selected: None,
            name: sanitize(default_name),
            scroll: 0,
            #[cfg(test)]
            test_root: None,
        };
        d.refresh();
        d
    }

    /// Explicit test-only namespace: never reads the normal saves directory or cwd.
    #[cfg(test)]
    pub(super) fn new_in(mode: Mode, default_name: &str, root: PathBuf) -> Self {
        assert!(root.is_absolute(), "isolated saves require an absolute evidence root");
        let mut d = Self { mode, entries: Vec::new(), selected: None, name: sanitize(default_name), scroll: 0, test_root: Some(root) };
        d.refresh();
        d
    }

    /// Re-reads the save files, newest first.
    pub fn refresh(&mut self) {
        let mut entries = Vec::new();
        #[cfg(test)]
        let directories =
            self.test_root.as_deref().map_or_else(|| vec![std::path::Path::new(DIR), std::path::Path::new(".")], |root| vec![root]);
        #[cfg(not(test))]
        let directories = [DIR, "."];
        for dir in directories {
            let Ok(read) = std::fs::read_dir(dir) else { continue };
            for e in read.flatten() {
                let path = e.path();
                if path.extension().and_then(|x| x.to_str()) != Some(EXT) || !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else { continue };
                let modified = e.metadata().ok().and_then(|m| m.modified().ok());
                // `./save.aoww` reads better as `save.aoww`.
                let path = path.strip_prefix(".").map(PathBuf::from).unwrap_or(path);
                entries.push(Entry { path, name, modified });
            }
        }
        entries.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
        self.entries = entries;
        self.selected = None;
        self.scroll = 0;
    }

    /// The file a save with the typed name would write.
    pub fn target(&self) -> Option<PathBuf> {
        let name = sanitize(&self.name);
        #[cfg(test)]
        if let Some(root) = &self.test_root {
            return (!name.is_empty()).then(|| root.join(format!("{name}.{EXT}")));
        }
        (!name.is_empty()).then(|| PathBuf::from(DIR).join(format!("{name}.{EXT}")))
    }

    /// Whether saving now would replace an existing file.
    pub fn overwrites(&self) -> bool {
        self.target().is_some_and(|t| self.entries.iter().any(|e| e.path == t))
    }

    pub fn type_text(&mut self, text: &str) {
        if self.mode != Mode::Save {
            return;
        }
        for ch in text.chars().filter(|c| allowed(*c)) {
            if self.name.chars().count() < NAME_MAX {
                self.name.push(ch);
            }
        }
    }

    pub fn backspace(&mut self) {
        if self.mode == Mode::Save {
            self.name.pop();
        }
    }

    /// Enter, or the confirm button.
    pub fn confirm(&self) -> Outcome {
        match self.mode {
            Mode::Save => match self.target() {
                Some(path) => Outcome::Save(path),
                None => Outcome::BadName,
            },
            Mode::Load => self.selected.and_then(|i| self.entries.get(i)).map_or(Outcome::None, |e| Outcome::Load(e.path.clone())),
        }
    }

    pub fn click(&mut self, button: &str) -> Outcome {
        match button {
            "savedlg_cancel" => Outcome::Cancel,
            "savedlg_confirm" => self.confirm(),
            "savedlg_prev" => {
                self.scroll = self.scroll.saturating_sub(ROWS);
                Outcome::None
            }
            "savedlg_next" => {
                if self.scroll + ROWS < self.entries.len() {
                    self.scroll += ROWS;
                }
                Outcome::None
            }
            b => {
                if let Some(i) = b.strip_prefix("savedlg_row_").and_then(|s| s.parse::<usize>().ok()) {
                    let index = self.scroll + i;
                    if let Some(entry) = self.entries.get(index) {
                        self.selected = Some(index);
                        if self.mode == Mode::Save {
                            self.name = sanitize(&entry.name);
                        }
                    }
                }
                Outcome::None
            }
        }
    }
}

fn allowed(c: char) -> bool {
    !c.is_control() && !"/\\:*?\"<>|§£[]$".contains(c)
}

/// A file name made of the allowed characters, without edge spaces or dots.
pub fn sanitize(name: &str) -> String {
    let s: String = name.chars().filter(|c| allowed(*c)).take(NAME_MAX).collect();
    s.trim_matches(|c: char| c == ' ' || c == '.').to_owned()
}

/// "3 minutes ago", from the engine's texts.
fn age_text(ui: &Ui, modified: Option<SystemTime>) -> String {
    let Some(secs) = modified.and_then(|m| SystemTime::now().duration_since(m).ok()).map(|d| d.as_secs()) else { return String::new() };
    let (key, n) = match secs {
        0..=59 => ("ENGINE_SAVEDLG_AGO_NOW", 0),
        60..=3599 => ("ENGINE_SAVEDLG_AGO_MIN", secs / 60),
        3600..=86_399 => ("ENGINE_SAVEDLG_AGO_HOUR", secs / 3600),
        _ => ("ENGINE_SAVEDLG_AGO_DAY", secs / 86_400),
    };
    ui.loc.template(key, &[("N", &n.to_string())])
}

fn button(ui: &mut Ui, canvas: &mut Image, name: &str, label: &str, r: Rect, selected: bool) {
    let hovered = ui.hovered.as_deref() == Some(name);
    ui.draw_surface_sprite(canvas, "GFX_main_lobby_button", if selected || hovered { 2 } else { 1 }, r);
    let line_h = ui.font("hoi_18mbs").map_or(16, |f| f.line_height) as f32;
    ui.draw_text(canvas, "hoi_18mbs", label, Rect { x: r.x, y: r.y + (r.h - line_h) / 2.0, w: r.w, h: line_h }, TextAlign::Centre, false);
    ui.hits.push(Hit { name: name.to_owned(), rect: r });
}

/// Draws the dialog over the screen; only its own controls take clicks.
pub fn draw(ui: &mut Ui, canvas: &mut Image, dlg: &SaveDialog) {
    let (w, h) = (540.0, 470.0);
    let win = Rect { x: (canvas.width as f32 - w) / 2.0, y: (canvas.height as f32 - h) / 2.0, w, h };
    ui.clear_controls();
    // Swallows clicks on the window's own empty parts.
    ui.hits.push(Hit { name: "savedlg_window".into(), rect: win });
    ui.draw_surface_sprite(canvas, "GFX_tiled_window", 1, win);

    let title = if dlg.mode == Mode::Save { "ENGINE_SAVEDLG_TITLE_SAVE" } else { "ENGINE_SAVEDLG_TITLE_LOAD" };
    ui.draw_text(canvas, "hoi_24header", title, Rect { x: win.x, y: win.y + 14.0, w, h: 30.0 }, TextAlign::Centre, false);

    let mut y = win.y + 56.0;
    if dlg.mode == Mode::Save {
        let field = Rect { x: win.x + 24.0, y, w: w - 48.0, h: 32.0 };
        ui.draw_surface_sprite(canvas, "GFX_mini_tooltip", 1, field);
        let label = ui.loc.text("ENGINE_SAVEDLG_NAME");
        let text = format!("{label}: {}_", dlg.name);
        ui.draw_text(
            canvas,
            "hoi_18mbs",
            &text,
            Rect { x: field.x + 10.0, y: field.y + 6.0, w: field.w - 20.0, h: 22.0 },
            TextAlign::Left,
            false,
        );
        y += 44.0;
    }

    let list = Rect { x: win.x + 24.0, y, w: w - 48.0, h: ROWS as f32 * 30.0 };
    if dlg.entries.is_empty() {
        ui.draw_text(
            canvas,
            "hoi_18mbs",
            "ENGINE_SAVEDLG_EMPTY",
            Rect { x: list.x, y: list.y + 20.0, w: list.w, h: 24.0 },
            TextAlign::Centre,
            false,
        );
    }
    for (i, entry) in dlg.entries.iter().skip(dlg.scroll).take(ROWS).enumerate() {
        let r = Rect { x: list.x, y: list.y + i as f32 * 30.0, w: list.w, h: 28.0 };
        let selected = dlg.selected == Some(dlg.scroll + i);
        button(ui, canvas, &format!("savedlg_row_{i}"), "", r, selected);
        ui.draw_text(canvas, "hoi_18mbs", &entry.name, Rect { x: r.x + 14.0, y: r.y + 5.0, w: r.w * 0.6, h: 20.0 }, TextAlign::Left, false);
        let age = age_text(ui, entry.modified);
        ui.draw_text(
            canvas,
            "hoi_18mbs",
            &age,
            Rect { x: r.x + r.w * 0.6, y: r.y + 5.0, w: r.w * 0.4 - 14.0, h: 20.0 },
            TextAlign::Right,
            false,
        );
    }

    // Page buttons under the list, then the actions at the bottom.
    let small = (120.0, 30.0);
    let pages_y = list.y + list.h + 8.0;
    if dlg.scroll > 0 {
        button(
            ui,
            canvas,
            "savedlg_prev",
            &ui.loc.text("ENGINE_SAVEDLG_PREV"),
            Rect { x: list.x, y: pages_y, w: small.0, h: small.1 },
            false,
        );
    }
    if dlg.scroll + ROWS < dlg.entries.len() {
        button(
            ui,
            canvas,
            "savedlg_next",
            &ui.loc.text("ENGINE_SAVEDLG_NEXT"),
            Rect { x: list.x + list.w - small.0, y: pages_y, w: small.0, h: small.1 },
            false,
        );
    }
    let by = win.y + h - 54.0;
    let confirm = match dlg.mode {
        Mode::Save if dlg.overwrites() => "ENGINE_SAVEDLG_OVERWRITE",
        Mode::Save => "ENGINE_SAVEDLG_SAVE",
        Mode::Load => "ENGINE_SAVEDLG_LOAD",
    };
    let bw = 200.0;
    button(ui, canvas, "savedlg_confirm", &ui.loc.text(confirm), Rect { x: win.x + w / 2.0 - bw - 10.0, y: by, w: bw, h: 36.0 }, false);
    button(
        ui,
        canvas,
        "savedlg_cancel",
        &ui.loc.text("ENGINE_SAVEDLG_CANCEL"),
        Rect { x: win.x + w / 2.0 + 10.0, y: by, w: bw, h: 36.0 },
        false,
    );
}

#[cfg(test)]
#[path = "save_ui_unit_tests.rs"]
mod tests;
