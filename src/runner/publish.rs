//! Publication of the world to readers, the rollback checkpoint it doubles as, and the
//! recording of applied inputs.
use super::Published;
use crate::query::take_live_snapshot;
use crate::sim::World;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub(super) fn profile_runner() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("AOWW_RUNNER_PROFILE").as_deref() == Ok("1"))
}

/// The published copy doubles as a rollback checkpoint. After copying, the
/// only permitted change to the private world is draining delivered news.
/// Both construction and retirement of the snapshots stay outside the GUI lock.
pub(super) fn publish(
    published: &Mutex<Published>,
    world: &mut World,
    player: Option<u16>,
    recording: (&mut Option<crate::replay::Recorder>, &crate::player::Runtime),
    update: impl FnOnce(&mut Published, &mut Vec<crate::country_ai::Event>),
) {
    let profile = profile_runner();
    let start = profile.then(Instant::now);
    let queued = world.event_queue.events.len();
    let snap = Arc::new(take_live_snapshot(world, player));
    // The snapshot refreshes saved projections, so a recording replays every publication.
    record_step(
        recording.0,
        queued,
        || crate::replay::Input::Publish { owner: player },
        crate::replay::Outcome::Accepted(true),
        world,
        recording.1,
    );
    let snapshot_done = profile.then(Instant::now);
    let copy = Arc::new(world.clone());
    let copy_done = profile.then(Instant::now);
    let replaced = {
        let mut p = published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let replaced = (std::mem::replace(&mut p.snap, snap), std::mem::replace(&mut p.world, copy));
        p.date = aoww_core::sim::world_day::date(world);
        p.divisions = world.divisions.len();
        p.version += 1;
        update(&mut p, &mut world.event_queue.events);
        replaced
    };
    let swapped = profile.then(Instant::now);
    drop(replaced);
    if let (Some(start), Some(snapshot), Some(copy), Some(swap)) = (start, snapshot_done, copy_done, swapped) {
        eprintln!(
            "runner_publish day={} snapshot_us={} clone_us={} lock_and_swap_us={} release_us={}",
            world.day,
            (snapshot - start).as_micros(),
            (copy - snapshot).as_micros(),
            (swap - copy).as_micros(),
            swap.elapsed().as_micros()
        );
    }
}

/// Only the simulation thread replaces the published world. While it runs a
/// clean day the previous publication stays available, even if the GUI has
/// consumed its notifications. Hold the lock only to acquire the Arc.
pub(super) fn restore_published(published: &Mutex<Published>, undelivered: usize) -> World {
    let checkpoint = Arc::clone(&published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world);
    let mut restored = (*checkpoint).clone();
    // A command publication copies the news before delivering it. The initial
    // publication, in contrast, may still contain undelivered startup news.
    restored.event_queue.events.truncate(undelivered);
    restored
}

/// Appends one applied input to the recording. A recording that fails stops; the game goes on.
pub(super) fn record_step(
    recorder: &mut Option<crate::replay::Recorder>,
    queued: usize,
    input: impl FnOnce() -> crate::replay::Input,
    outcome: crate::replay::Outcome,
    world: &World,
    runtime: &crate::player::Runtime,
) {
    let Some(active) = recorder.as_mut() else { return };
    if let Err(error) = active.step(queued, input(), outcome, world, runtime) {
        eprintln!("命令流記錄已停止：{error}");
        *recorder = None;
    }
}

/// Starts a recording segment from `world`, which is replaced by its reloaded snapshot.
pub(super) fn begin_segment(
    recorder: &mut Option<crate::replay::Recorder>,
    world: &mut World,
    base: &World,
    runtime: &crate::player::Runtime,
    start: crate::replay::SegmentStart,
) {
    let Some(active) = recorder.as_mut() else { return };
    if let Err(error) = active.begin(world, base, runtime, start) {
        eprintln!("命令流記錄已停止：{error}");
        *recorder = None;
    }
}
