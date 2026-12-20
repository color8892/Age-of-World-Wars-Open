//! Explicit engine rendering quality, pure capability/geometry and frame scheduling.
use std::time::{Duration, Instant};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Graphics {
    pub samples: u32,
    pub texture: u8,
    pub full_map_res: bool,
    pub hq_shaders: bool,
    pub cities: bool,
    pub shadows: bool,
    pub water_reflections: bool,
}
impl Default for Graphics {
    fn default() -> Self {
        Self { samples: 1, texture: 0, full_map_res: false, hq_shaders: true, cities: true, shadows: false, water_reflections: true }
    }
}
impl Graphics {
    pub fn validate(self) -> Result<(), String> {
        if ![1, 2, 4, 8].contains(&self.samples) {
            return Err("MSAA must be 1/2/4/8 samples".into());
        }
        if self.texture > 2 {
            return Err("world texture minimum LOD must be 0/1/2".into());
        }
        Ok(())
    }
    pub fn step(self) -> u32 {
        if self.full_map_res { 1 } else { 4 }
    }
    pub fn uniform(self) -> [f32; 4] {
        [self.hq_shaders as u8 as f32, self.shadows as u8 as f32, self.water_reflections as u8 as f32, self.cities as u8 as f32]
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub cols: u32,
    pub rows: u32,
    pub strip_vertices: u32,
    pub three_wrap_invocations: u64,
}
pub fn geometry(size: (u32, u32), step: u32) -> Result<Geometry, String> {
    if size.0 == 0 || size.1 == 0 || ![1, 4].contains(&step) {
        return Err("invalid map grid dimensions/step".into());
    }
    // Native dimensions are divisible by 4; retain the original coarse floor.
    let cols = size.0 / step;
    let rows = size.1 / step;
    let strip_vertices = cols.checked_add(1).and_then(|v| v.checked_mul(2)).ok_or("map strip vertex index overflow")?;
    rows.checked_mul(3).ok_or("map instance index overflow")?;
    let three_wrap_invocations = strip_vertices as u64 * rows as u64 * 3;
    Ok(Geometry { cols, rows, strip_vertices, three_wrap_invocations })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoMode {
    pub size: (u32, u32),
    pub millihertz: u32,
    pub depth: u16,
}
pub fn video_mode(modes: &[VideoMode], size: (u32, u32), rate: u32) -> Result<usize, String> {
    modes
        .iter()
        .enumerate()
        .filter(|(_, m)| m.size == size && (rate == 0 || m.millihertz == rate))
        .max_by_key(|(_, m)| (m.millihertz, m.depth))
        .map(|(i, _)| i)
        .ok_or_else(|| format!("monitor has no exclusive {}x{} mode at {}mHz; choose an advertised mode", size.0, size.1, rate))
}
/// No simulation clock. Reserve the next deadline at request time. Completion
/// retains it, so FIFO wait is not followed by a second whole frame period.
#[derive(Default)]
pub struct FramePacer {
    next: Option<Instant>,
    rate: Option<u32>,
    requested: bool,
}
impl FramePacer {
    fn interval(rate: Option<u32>) -> Duration {
        rate.filter(|&r| r > 0)
            .map(|r| Duration::from_nanos((1_000_000_000_000u64 / r as u64).max(1)))
            .unwrap_or(Duration::from_millis(100))
    }
    pub fn schedule(&mut self, now: Instant, rate: Option<u32>) -> (bool, Option<Instant>) {
        if self.rate != rate {
            self.next = None;
            self.rate = rate;
            self.requested = false;
        }
        // Unknown monitor rate is a 100ms maintenance wake, not a claimed display
        // mode. It retries lost surfaces/polls while avoiding an unbounded redraw loop.
        let period = Self::interval(rate);
        if self.next.is_none_or(|d| now >= d) {
            self.next = now.checked_add(period);
            self.requested = true;
            (true, self.next)
        } else {
            (false, self.next)
        }
    }
    pub fn begin_frame(&mut self, now: Instant, rate: Option<u32>) -> bool {
        if self.rate != rate {
            self.next = None;
            self.rate = rate;
            self.requested = false;
        }
        if self.requested {
            self.requested = false;
            return true;
        }
        if self.next.is_none_or(|d| now >= d) {
            self.next = now.checked_add(Self::interval(rate));
            true
        } else {
            false
        }
    }
    pub fn completed(&mut self, now: Instant, rate: Option<u32>) {
        if self.rate != rate {
            self.next = None;
            self.rate = rate;
            self.requested = false;
        }
        if self.next.is_none() {
            self.next = now.checked_add(Self::interval(rate));
        }
    }
    pub fn reset(&mut self) {
        self.next = None;
        self.rate = None;
        self.requested = false;
    }
}
/// Config always stores the last OS-accepted tuple, never a pending request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoTuple {
    pub mode: super::config::WindowMode,
    pub size: (u32, u32),
    pub rate: u32,
}
impl VideoTuple {
    pub fn from_config(c: &super::config::Config) -> Self {
        Self { mode: c.mode, size: c.size, rate: c.refresh_millihertz }
    }
    pub fn write_config(self, c: &mut super::config::Config) {
        c.mode = self.mode;
        c.size = self.size;
        c.refresh_millihertz = self.rate;
    }
    pub fn matches(self, actual: VideoObservation) -> bool {
        self.mode == actual.mode
            && self.size == actual.size
            && (self.mode != super::config::WindowMode::Fullscreen || self.rate > 0 && actual.rate == Some(self.rate))
    }
}
#[derive(Clone, Copy, Debug)]
pub struct VideoObservation {
    pub mode: super::config::WindowMode,
    pub size: (u32, u32),
    pub rate: Option<u32>,
}
#[derive(Debug)]
pub struct RefreshPending {
    pub target: VideoTuple,
    pub deadline: Instant,
    pub recovering: bool,
    pub cause: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshObserved {
    Pending,
    Confirmed,
    Rejected,
}
impl RefreshPending {
    pub fn new(target: VideoTuple, now: Instant) -> Self {
        Self { target, deadline: now + Duration::from_secs(3), recovering: false, cause: None }
    }
    pub fn observe(&self, now: Instant, actual: Option<VideoObservation>) -> RefreshObserved {
        if actual.is_some_and(|actual| self.target.matches(actual)) {
            RefreshObserved::Confirmed
        } else if now >= self.deadline {
            RefreshObserved::Rejected
        } else {
            RefreshObserved::Pending
        }
    }
}
/// Winit executes native mutations synchronously only on its owner thread.
/// Unknown panic payloads are intentionally forgotten: their Drop is arbitrary.
/// This contains unwind-mode native failure, not process abort/device loss.
pub fn native_on_owner<T>(owner: std::thread::ThreadId, operation: impl FnOnce() -> T) -> Result<T, String> {
    if std::thread::current().id() != owner {
        return Err("顯示模式只能在建立視窗的event-loop thread套用".into());
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation)) {
        Ok(value) => Ok(value),
        Err(payload) => {
            let reason = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "native display panic".into());
            std::mem::forget(payload);
            Err(format!("原生顯示模式拒絕／panic: {reason}"))
        }
    }
}

#[cfg(test)]
#[path = "graphics_unit_tests.rs"]
mod tests;
