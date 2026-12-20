//! What the player is told when a save or load fails, and the quit that waits for saves.
//!
//! A short notice is easy to miss, above all for an autosave nobody asked for, so a failure
//! stays on screen until the player closes it or a later save or load puts it right.
use super::*;
use crate::assets::loc::Loc;
use crate::runner::{FileFailure, FileFeedback};
use crate::save::{SaveError, SaveOperation};
use std::io::ErrorKind;

const AUTOSAVE: &str = "autosave.aoww";
const PREVIOUS: &str = "autosave.previous.aoww";
const FONT: &str = "hoi_16mbs";
/// A quit does not wait longer than this for the simulation to answer.
const QUIT_WAIT: Duration = Duration::from_secs(60);

pub(super) struct FileAlert {
    pub(super) text: String,
    /// Only the next autosave clears an autosave failure, and no autosave clears another one.
    autosave: bool,
    /// The game on screen is not on disk, so a quit stops here once.
    save_lost: bool,
    /// The failure stopped a quit; asking again leaves without the save.
    quit_held: bool,
}

pub(super) struct Quitting {
    /// Every save asked for before the quit has finished once this ticket has.
    ticket: u64,
    since: Instant,
}

impl FileAlert {
    pub(super) fn save_failed(failure: &FileFailure, loc: &Loc) -> FileAlert {
        let autosave = is_autosave(&failure.path);
        let key = if autosave { "ENGINE_AUTOSAVE_FAILED" } else { "ENGINE_SAVE_FAILED" };
        let mut text = loc.template(key, &[("ERROR", &reason(failure, loc))]);
        if Path::new(&failure.path).is_file() {
            add_line(&mut text, &loc.text("ENGINE_SAVE_KEPT"));
        }
        FileAlert { text, autosave, save_lost: true, quit_held: false }
    }

    fn backup_not_updated(failure: &FileFailure, loc: &Loc) -> FileAlert {
        let text = loc.template("ENGINE_SAVE_BACKUP_FAILED", &[("ERROR", &reason(failure, loc))]);
        FileAlert { text, autosave: true, save_lost: false, quit_held: false }
    }

    fn load_failed(failure: &FileFailure, loc: &Loc) -> FileAlert {
        let mut text = loc.template("ENGINE_LOAD_FAILED", &[("ERROR", &reason(failure, loc))]);
        add_line(&mut text, &loc.text("ENGINE_LOAD_KEPT"));
        let previous = Path::new(&failure.path).with_file_name(PREVIOUS);
        if is_autosave(&failure.path) && previous.is_file() {
            add_line(&mut text, &loc.template("ENGINE_LOAD_PREVIOUS", &[("PATH", &previous.display().to_string())]));
        }
        FileAlert { text, autosave: false, save_lost: false, quit_held: false }
    }

    /// Whether the player should hear about this failure before leaving; true once.
    fn hold_quit(&mut self, loc: &Loc) -> bool {
        let hold = self.save_lost && !self.quit_held;
        if hold {
            self.quit_held = true;
            add_line(&mut self.text, &loc.text("ENGINE_SAVE_QUIT_HELD"));
        }
        hold
    }
}

/// The alert to show after `feedback`. A failed save also calls off a waiting quit.
pub(super) fn after(current: Option<FileAlert>, feedback: &FileFeedback, quitting: &mut Option<Quitting>, loc: &Loc) -> Option<FileAlert> {
    match feedback {
        FileFeedback::Saved(_) | FileFeedback::Loaded(_) => None,
        FileFeedback::Autosaved(_) => current.filter(|alert| !alert.autosave),
        FileFeedback::BackupWarning(failure) => Some(FileAlert::backup_not_updated(failure, loc)),
        FileFeedback::LoadFailed(failure) => Some(FileAlert::load_failed(failure, loc)),
        FileFeedback::SaveFailed(failure) => {
            let mut alert = FileAlert::save_failed(failure, loc);
            if quitting.take().is_some() {
                alert.hold_quit(loc);
            }
            Some(alert)
        }
    }
}

fn is_autosave(path: &str) -> bool {
    Path::new(path).file_name().is_some_and(|name| name == AUTOSAVE)
}

fn add_line(text: &mut String, line: &str) {
    text.push('\n');
    text.push_str(line);
}

fn reason(failure: &FileFailure, loc: &Loc) -> String {
    let path = failure.path.as_str();
    match &failure.error {
        SaveError::Io { operation, path: at, source } => {
            // A backup step fails on the backup file, not on the save the player knows.
            let backup = matches!(operation, SaveOperation::StageBackup | SaveOperation::PublishBackup);
            let at = if backup { at.display().to_string() } else { path.to_owned() };
            // Windows reports a file held open by another program as 32 or 33.
            let held = cfg!(windows) && matches!(source.raw_os_error(), Some(32 | 33));
            let key = match source.kind() {
                _ if held => "ENGINE_FILE_DENIED",
                ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem | ErrorKind::ResourceBusy => "ENGINE_FILE_DENIED",
                ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "ENGINE_FILE_FULL",
                ErrorKind::NotFound => "ENGINE_FILE_MISSING",
                _ => "ENGINE_FILE_IO",
            };
            loc.template(key, &[("PATH", &at), ("DETAIL", &source.to_string())])
        }
        SaveError::Invalid(_) => loc.template("ENGINE_FILE_DAMAGED", &[("PATH", path)]),
        SaveError::Version { .. } => loc.template("ENGINE_FILE_VERSION", &[("PATH", path)]),
        SaveError::GameDataMismatch(_) => loc.template("ENGINE_FILE_OTHER_DATA", &[("PATH", path)]),
        SaveError::Encode(detail) => loc.template("ENGINE_FILE_ENCODE", &[("DETAIL", detail)]),
    }
}

/// Above every panel and menu, at the top centre.
pub(super) fn draw(ui: &mut Ui, canvas: &mut Image, alert: &FileAlert) {
    let Some(font) = ui.font(FONT) else { return };
    let text = format!("{}\n{}", alert.text, ui.loc.text("ENGINE_FILE_ALERT_CLOSE"));
    let (width, lines) = hud_widgets::wrap_lines(&font, &text, 520.0);
    let (w, h) = (width + 28.0, lines as f32 * font.line_height.max(1) as f32 + 20.0);
    let rect = assets::ui::Rect { x: ((canvas.width as f32 - w) / 2.0).max(0.0), y: 96.0, w, h };
    ui.draw_surface_sprite(canvas, "GFX_mini_tooltip", 1, rect);
    let inner = assets::ui::Rect { x: rect.x + 14.0, y: rect.y + 10.0, w: width, h: h - 10.0 };
    ui.draw_text(canvas, FONT, &text, inner, assets::gui::TextAlign::Left, true);
    ui.hits.push(assets::ui::Hit { name: "file_alert_close".into(), rect });
}

impl App {
    /// The alert lies above everything else, so it takes the clicks on it.
    pub(super) fn file_alert_takes_mouse(&mut self, state: ElementState, button: MouseButton) -> bool {
        let dragging = self.press.is_some() || self.box_start.is_some() || self.ui_press.is_some() || self.minimap_drag;
        if button != MouseButton::Left
            || dragging
            || self.file_alert.is_none()
            || self.button_at_cursor().as_deref() != Some("file_alert_close")
        {
            return false;
        }
        if state == ElementState::Released {
            self.file_alert = None;
            self.overlay_dirty = true;
        }
        true
    }

    /// Leaves once the saves already asked for are on disk. If one fails the game stays open
    /// and says so; asking again leaves at once.
    pub(super) fn request_quit(&mut self) {
        let held = self.file_alert.as_ref().is_some_and(|alert| alert.quit_held);
        if held {
            self.quit = true;
        } else if self.file_alert.as_mut().is_some_and(|alert| alert.hold_quit(&self.ui.loc)) {
            self.overlay_dirty = true;
        } else if self.quitting.is_none() {
            self.sim.paused.store(true, Ordering::Relaxed);
            self.quitting = Some(Quitting { ticket: self.sim.barrier(), since: Instant::now() });
        }
    }

    pub(super) fn poll_quit(&mut self) {
        if self.quitting.is_none() {
            return;
        }
        // Collects the outcome of the saves, which may call the quit off.
        self.sync_simulation();
        let Some(quitting) = &self.quitting else { return };
        let published = self.sim.published.lock().unwrap_or_else(|e| e.into_inner());
        let answered = published.completed_ticket >= quitting.ticket && published.version == self.seen_version;
        self.quit = answered || published.failure.is_some() || quitting.since.elapsed() > QUIT_WAIT;
    }
}

#[cfg(test)]
#[path = "file_alert_tests.rs"]
mod tests;
