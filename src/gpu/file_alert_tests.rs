use super::*;

fn loc(folder: &str) -> Loc {
    Loc::load_with_overlay(Path::new("no-game-files"), folder, None)
}

fn failure(path: &str, error: SaveError) -> FileFailure {
    FileFailure { path: path.into(), error }
}

fn io(operation: SaveOperation, path: &str, kind: ErrorKind) -> SaveError {
    SaveError::Io { operation, path: path.into(), source: kind.into() }
}

fn denied(path: &str) -> FileFeedback {
    FileFeedback::SaveFailed(failure(path, io(SaveOperation::Write, path, ErrorKind::PermissionDenied)))
}

#[test]
fn each_failure_names_the_file_and_its_cause_in_the_players_language() {
    for language in ["simp_chinese", "english"] {
        let loc = loc(language);
        let cases = [
            io(SaveOperation::Write, "a.aoww", ErrorKind::PermissionDenied),
            io(SaveOperation::Write, "a.aoww", ErrorKind::StorageFull),
            io(SaveOperation::Write, "a.aoww", ErrorKind::NotFound),
            io(SaveOperation::Write, "a.aoww", ErrorKind::TimedOut),
            SaveError::Invalid("內部細節".into()),
            SaveError::Version { found: 1, expected: 2 },
            SaveError::GameDataMismatch("內部細節".into()),
        ];
        let texts: Vec<String> = cases.into_iter().map(|error| reason(&failure("a.aoww", error), &loc)).collect();
        for (i, text) in texts.iter().enumerate() {
            assert!(text.contains("a.aoww") && !text.contains('$') && !text.contains("ENGINE_"), "{text}");
            assert!(!text.contains("內部細節"), "{text}");
            assert!(!texts[..i].contains(text), "{text}");
            assert!(language != "english" || text.is_ascii(), "{text}");
        }
    }
}

#[test]
fn a_backup_failure_names_the_backup_and_does_not_call_the_save_failed() {
    let error = io(SaveOperation::PublishBackup, PREVIOUS, ErrorKind::PermissionDenied);
    let alert = after(None, &FileFeedback::BackupWarning(failure(AUTOSAVE, error)), &mut None, &loc("simp_chinese")).unwrap();
    assert!(alert.text.contains(PREVIOUS) && alert.text.contains("自動存檔已完成"), "{}", alert.text);
    assert!(!alert.text.contains("存檔失敗"), "{}", alert.text);
}

#[test]
fn an_alert_stays_until_its_own_kind_of_save_succeeds() {
    let loc = loc("english");
    let mut quitting = None;
    let manual = after(None, &denied("mine.aoww"), &mut quitting, &loc);
    let manual = after(manual, &FileFeedback::Autosaved(AUTOSAVE.into()), &mut quitting, &loc);
    assert!(manual.is_some(), "an autosave does not put the player's own save right");
    assert!(after(manual, &FileFeedback::Saved("mine.aoww".into()), &mut quitting, &loc).is_none());
    let auto = after(None, &denied(AUTOSAVE), &mut quitting, &loc);
    assert!(auto.as_ref().unwrap().text.starts_with("Autosave failed"));
    assert!(after(auto, &FileFeedback::Autosaved(AUTOSAVE.into()), &mut quitting, &loc).is_none());
}

#[test]
fn only_a_failed_save_calls_off_a_waiting_quit() {
    let loc = loc("english");
    let waiting = || Some(Quitting { ticket: 1, since: Instant::now() });
    let mut quitting = waiting();
    let alert = after(None, &denied("mine.aoww"), &mut quitting, &loc).unwrap();
    assert!(quitting.is_none() && alert.quit_held && alert.text.contains("Quit again"), "{}", alert.text);
    // The same for a failure that is already on screen, but only once.
    let mut shown = after(None, &denied("mine.aoww"), &mut None, &loc).unwrap();
    assert!(shown.hold_quit(&loc) && !shown.hold_quit(&loc) && shown.text.contains("Quit again"));
    let mut quitting = waiting();
    assert!(after(None, &FileFeedback::Saved("mine.aoww".into()), &mut quitting, &loc).is_none() && quitting.is_some());
    // The new save is on disk; only the older copy is stale.
    let error = io(SaveOperation::PublishBackup, PREVIOUS, ErrorKind::PermissionDenied);
    let mut stale = after(None, &FileFeedback::BackupWarning(failure(AUTOSAVE, error)), &mut quitting, &loc).unwrap();
    assert!(quitting.is_some() && !stale.hold_quit(&loc));
}

#[test]
fn a_damaged_autosave_points_to_the_previous_one_only_if_it_is_there() {
    let dir = std::env::temp_dir().join(format!("aoww-file-alert-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(AUTOSAVE).display().to_string();
    let load =
        || after(None, &FileFeedback::LoadFailed(failure(&path, SaveError::Invalid("x".into()))), &mut None, &loc("english")).unwrap().text;
    let without = load();
    assert!(without.contains("current game is unchanged") && !without.contains(PREVIOUS), "{without}");
    std::fs::write(dir.join(PREVIOUS), b"x").unwrap();
    assert!(load().contains(PREVIOUS));
    std::fs::remove_dir_all(dir).unwrap();
}
