use super::*;
fn isolated(name: &str) -> bool {
    const MARKER: &str = "AOWW_ASSET_CASE_TEST_WORKER";
    if std::env::var(MARKER).as_deref() == Ok(name) {
        return true;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--test-threads=1", "--nocapture"])
        .env(MARKER, name)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && stdout.contains("1 passed"), "isolated {name}: {stdout} {stderr}");
    false
}
#[test]
fn unexpected_worker_fails_closed() {
    if !isolated("assets::usage_log::case_tests::unexpected_worker_fails_closed") {
        return;
    }
    let p = std::env::temp_dir().join(format!("aoww-worker-case-{}.tsv", std::process::id()));
    begin_case(&p).unwrap();
    std::thread::spawn(|| record("sprite", "worker", "unexpected")).join().unwrap();
    assert!(finish_case().unwrap_err().contains("worker"));
    std::fs::remove_file(p).unwrap();
}
#[test]
fn non_owner_finish_preserves_owner_scope() {
    if !isolated("assets::usage_log::case_tests::non_owner_finish_preserves_owner_scope") {
        return;
    }
    let p = std::env::temp_dir().join(format!("aoww-owner-case-{}.tsv", std::process::id()));
    begin_case(&p).unwrap();
    let result = std::thread::spawn(finish_case).join().unwrap();
    assert!(result.unwrap_err().contains("unexpected worker"));
    record("sprite", "owner-after-worker", "still scoped");
    assert!(finish_case().unwrap_err().contains("unexpected worker"));
    assert!(std::fs::read_to_string(&p).unwrap().contains("owner-after-worker"));
    begin_case(&p.with_extension("next.tsv")).unwrap();
    finish_case().unwrap();
    std::fs::remove_file(&p).unwrap();
    std::fs::remove_file(p.with_extension("next.tsv")).unwrap();
}
#[test]
fn panic_unwind_can_finish_owner_and_start_next_case() {
    if !isolated("assets::usage_log::case_tests::panic_unwind_can_finish_owner_and_start_next_case") {
        return;
    }
    let p = std::env::temp_dir().join(format!("aoww-unwind-case-{}.tsv", std::process::id()));
    begin_case(&p).unwrap();
    let panic = std::panic::catch_unwind(|| {
        let _io = image_io_begin();
        record("sprite", "before-panic", "yes");
        panic!("case witness");
    });
    assert!(panic.is_err());
    finish_case().unwrap();
    let next = p.with_extension("next.tsv");
    begin_case(&next).unwrap();
    finish_case().unwrap();
    std::fs::remove_file(p).unwrap();
    std::fs::remove_file(next).unwrap();
}
#[test]
fn active_image_fails_closed() {
    if !isolated("assets::usage_log::case_tests::active_image_fails_closed") {
        return;
    }
    let p = std::env::temp_dir().join(format!("aoww-inflight-case-{}.tsv", std::process::id()));
    begin_case(&p).unwrap();
    let guard = image_io_begin();
    assert!(finish_case().unwrap_err().contains("still active"));
    drop(guard);
    std::fs::remove_file(p).unwrap();
}
