//! Opt-in asset request log. The three-column TSV remains compatible with
//! f42b91e: `sprite` means a draw request, `image` means bytes were read.
//! Additional kinds describe results: sprite_missing, sprite_resolved,
//! image_success and image_error. Neither sprite_resolved nor image_success
//! claims that pixels reached the final displayed frame.
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

struct Log {
    file: File,
    seen: HashSet<(&'static str, String)>,
}

fn warn_once(message: impl std::fmt::Display) {
    static WARNED: AtomicBool = AtomicBool::new(false);
    if !WARNED.swap(true, Ordering::Relaxed) {
        eprintln!("AOWW_ASSET_LOG: {message}");
    }
}

fn log() -> Option<&'static Mutex<Log>> {
    static LOG: OnceLock<Option<Mutex<Log>>> = OnceLock::new();
    LOG.get_or_init(|| {
        let path = std::env::var_os("AOWW_ASSET_LOG")?;
        match OpenOptions::new().create(true).append(true).open(path) {
            Ok(file) => Some(Mutex::new(Log { file, seen: HashSet::new() })),
            Err(error) => {
                warn_once(error);
                None
            }
        }
    })
    .as_ref()
}

fn escape(value: &str) -> String {
    value.replace('\t', "\\t").replace('\r', "\\r").replace('\n', "\\n")
}

/// Records each (kind, name) once per process; the collector owns directory
/// creation and deterministic sorting/merging of logs from multiple runs.
pub fn record(kind: &'static str, name: &str, detail: &str) {
    if record_case(kind, name, detail) {
        return;
    }
    let Some(logger) = log() else { return };
    let Ok(mut logger) = logger.lock() else {
        warn_once("log mutex poisoned");
        return;
    };
    if logger.seen.contains(&(kind, name.to_owned())) {
        return;
    }
    match writeln!(logger.file, "{}\t{}\t{}", escape(kind), escape(name), escape(detail)) {
        Ok(()) => {
            logger.seen.insert((kind, name.to_owned()));
        }
        Err(error) => warn_once(error),
    }
}

// A case occupies a process-global scope. Any unexpected worker logger or
// outstanding image decode makes the case fail rather than silently miss data.
struct CaseLog {
    log: Log,
    error: Option<String>,
    owner: std::thread::ThreadId,
}
#[derive(Default)]
struct CaseState {
    case: Option<CaseLog>,
    active_images: usize,
}
fn case_state() -> &'static Mutex<CaseState> {
    static STATE: OnceLock<Mutex<CaseState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(CaseState::default()))
}
pub(crate) struct ImageIoGuard;
pub(crate) fn image_io_begin() -> ImageIoGuard {
    let mut state = case_state().lock().unwrap_or_else(|e| e.into_inner());
    state.active_images += 1;
    ImageIoGuard
}
impl Drop for ImageIoGuard {
    fn drop(&mut self) {
        let mut state = case_state().lock().unwrap_or_else(|e| e.into_inner());
        state.active_images -= 1;
    }
}
#[cfg(any(feature = "gui", test))]
pub fn begin_case(path: &std::path::Path) -> Result<(), String> {
    let mut state = case_state().lock().map_err(|e| e.to_string())?;
    if state.case.is_some() || state.active_images != 0 {
        return Err("asset IO active at case boundary".into());
    }
    let file = OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| e.to_string())?;
    state.case = Some(CaseLog { log: Log { file, seen: HashSet::new() }, error: None, owner: std::thread::current().id() });
    Ok(())
}
#[cfg(any(feature = "gui", test))]
pub fn finish_case() -> Result<(), String> {
    let mut state = case_state().lock().map_err(|e| e.to_string())?;
    let active = state.active_images;
    let case = state.case.as_mut().ok_or("no asset case")?;
    if case.owner != std::thread::current().id() {
        case.error = Some("asset case finished from unexpected worker".into());
        return Err("asset case finished from unexpected worker".into());
    }
    let mut case = state.case.take().ok_or("no asset case")?;
    if active > 0 {
        case.error = Some(format!("{active} image reads still active at case boundary"));
    }
    if let Err(e) = case.log.file.flush() {
        case.error.get_or_insert_with(|| e.to_string());
    }
    case.error.map_or(Ok(()), Err)
}
fn record_case(kind: &'static str, name: &str, detail: &str) -> bool {
    let mut state = case_state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(case) = state.case.as_mut() else {
        return false;
    };
    if case.owner != std::thread::current().id() {
        case.error = Some("asset logger called from unexpected worker".into());
    }
    if case.log.seen.insert((kind, name.to_owned()))
        && let Err(e) = writeln!(case.log.file, "{}\t{}\t{}", escape(kind), escape(name), escape(detail))
    {
        case.error = Some(e.to_string());
    }
    true
}
#[cfg(test)]
#[path = "usage_log_case_tests.rs"]
mod case_tests;
