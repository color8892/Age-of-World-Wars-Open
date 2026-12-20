//! Presentation-only worker, PCM mixer and playlist. No World access or shared RNG.
use super::audio_assets::{Catalog, Resolver, Song};
use super::audio_decode::{self, Clip, RATE};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Audio output: a cpal stream drained from a shared sample queue, or, with
/// `AOWW_AUDIO_DRIVER=dummy` (used by tests), a timed sink that consumes samples in real
/// time without opening a device.
struct Output {
    driver: String,
    shared: Arc<Mutex<VecDeque<f32>>>,
    dummy: Option<DummyClock>,
    _stream: Option<DeviceStream>,
}

#[cfg(windows)]
type DeviceStream = cpal::Stream;
/// Real audio output exists only on Windows (the only supported platform).
#[cfg(not(windows))]
type DeviceStream = ();

struct DummyClock {
    start: Instant,
    pushed: usize,
}

// Keep the mixer clock at RATE. A fractional source position survives
// callback boundaries, including when the device runs at 48 kHz.
#[cfg(any(windows, test))]
fn device_frames(queue: &mut VecDeque<f32>, out: &mut [f32], channels: usize, rate: u32, phase: &mut u64) {
    out.fill(0.0);
    if channels == 0 || rate == 0 {
        return;
    }
    let denominator = u64::from(rate);
    for frame in out.chunks_exact_mut(channels) {
        let (Some(&left), Some(&right)) = (queue.front(), queue.get(1)) else { break };
        let frac = *phase as f32 / rate as f32;
        let l = left + (queue.get(2).copied().unwrap_or(left) - left) * frac;
        let r = right + (queue.get(3).copied().unwrap_or(right) - right) * frac;
        match frame {
            [mono] => *mono = (l + r) * 0.5,
            [a, b, ..] => {
                *a = l;
                *b = r;
            }
            [] => {}
        }
        *phase += u64::from(RATE);
        while *phase >= denominator {
            queue.pop_front();
            queue.pop_front();
            *phase -= denominator;
        }
    }
}

impl Output {
    fn open() -> Result<Output, String> {
        let shared = Arc::new(Mutex::new(VecDeque::new()));
        if std::env::var("AOWW_AUDIO_DRIVER").as_deref() == Ok("dummy") {
            return Ok(Output {
                driver: "dummy".into(),
                shared,
                dummy: Some(DummyClock { start: Instant::now(), pushed: 0 }),
                _stream: None,
            });
        }
        #[cfg(windows)]
        {
            use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
            let host = cpal::default_host();
            let driver = host.id().name().to_owned();
            let device = host.default_output_device().ok_or("No audio output device")?;
            let default = device.default_output_config().ok();
            let config: cpal::StreamConfig = match default {
                Some(c) if c.sample_format() == cpal::SampleFormat::F32 => c.into(),
                _ => {
                    let range = device
                        .supported_output_configs()
                        .map_err(|e| format!("No audio output device: {e}"))?
                        .filter(|c| c.sample_format() == cpal::SampleFormat::F32 && c.channels() > 0)
                        .min_by_key(|c| (c.channels().abs_diff(2), RATE.abs_diff(RATE.clamp(c.min_sample_rate(), c.max_sample_rate()))))
                        .ok_or("Audio device does not support floating point PCM")?;
                    let rate = RATE.clamp(range.min_sample_rate(), range.max_sample_rate());
                    range.with_sample_rate(rate).into()
                }
            };
            let channels = usize::from(config.channels);
            let rate = config.sample_rate;
            let mut phase = 0;
            let source = Arc::clone(&shared);
            let stream = device
                .build_output_stream(
                    config,
                    move |out: &mut [f32], _| {
                        if let Ok(mut queue) = source.try_lock() {
                            device_frames(&mut queue, out, channels, rate, &mut phase);
                        } else {
                            out.fill(0.0);
                        }
                    },
                    |error| eprintln!("audio stream error: {error}"),
                    None,
                )
                .map_err(|e| format!("No audio output device: {e}"))?;
            stream.play().map_err(|e| format!("Audio device failed to start: {e}"))?;
            Ok(Output { driver, shared, dummy: None, _stream: Some(stream) })
        }
        #[cfg(not(windows))]
        {
            Err("audio output is only supported on Windows".into())
        }
    }

    /// Samples (both channels counted) still waiting to be played.
    fn queued_samples(&self) -> usize {
        match &self.dummy {
            Some(clock) => {
                let played = clock.start.elapsed().as_millis() * u128::from(RATE) * 2 / 1000;
                clock.pushed.saturating_sub(usize::try_from(played).unwrap_or(usize::MAX))
            }
            None => self.shared.lock().map_or(0, |queue| queue.len()),
        }
    }

    fn queue(&mut self, samples: &[f32]) -> Result<(), String> {
        match &mut self.dummy {
            Some(clock) => clock.pushed = clock.pushed.saturating_add(samples.len()),
            None => self.shared.lock().map_err(|_| "Audio queue failed: poisoned lock".to_string())?.extend(samples.iter().copied()),
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gains {
    pub master: f32,
    pub music: f32,
    pub effects: f32,
    pub events: bool,
}
pub fn volume(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && (0.0..=1.0).contains(&value) { value } else { fallback }
}
impl Default for Gains {
    fn default() -> Self {
        Self { master: 0.8, music: 0.5, effects: 0.7, events: true }
    }
}
impl Gains {
    pub fn normalized(self) -> Self {
        let d = Self::default();
        Self {
            master: volume(self.master, d.master),
            music: volume(self.music, d.music),
            effects: volume(self.effects, d.effects),
            events: self.events,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Context {
    pub menu: bool,
    pub war: bool,
    pub government: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub status: String,
    pub source: String,
    pub driver: String,
    pub tracks: Vec<(String, String)>,
    pub current: Option<String>,
    pub paused: bool,
    pub elapsed: f32,
    pub duration: f32,
    pub applied_gains: Gains,
    pub errors: Vec<String>,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            status: "Audio inactive: no native play window".into(),
            source: String::new(),
            driver: "none".into(),
            tracks: Vec::new(),
            current: None,
            paused: false,
            elapsed: 0.0,
            duration: 0.0,
            applied_gains: Gains::default(),
            errors: Vec::new(),
        }
    }
}
#[derive(Clone, Debug)]
pub enum Command {
    Gains(Gains),
    Context(Context),
    Effect(String),
    Pause,
    Next,
    Previous,
    Select(String),
    Station(String),
}

#[derive(Default)]
pub struct EventGate {
    seen: BTreeSet<String>,
    order: VecDeque<String>,
}
impl EventGate {
    pub fn first(&mut self, key: String) -> bool {
        if !self.seen.insert(key.clone()) {
            return false;
        }
        self.order.push_back(key);
        while self.order.len() > 512 {
            if let Some(key) = self.order.pop_front() {
                self.seen.remove(&key);
            }
        }
        true
    }
}
struct Voice {
    clip: Arc<Clip>,
    at: usize,
    gain: f32,
}
pub struct Mixer {
    music: Option<Voice>,
    effects: Vec<Voice>,
    pub paused: bool,
    target: Gains,
    current: Gains,
}
impl Mixer {
    pub fn new(gains: Gains) -> Self {
        let gains = gains.normalized();
        Self { music: None, effects: Vec::new(), paused: false, target: gains, current: gains }
    }
    pub fn gains(&mut self, gains: Gains) {
        self.target = gains.normalized();
    }
    pub fn music(&mut self, clip: Arc<Clip>, gain: f32) {
        self.music = Some(Voice { clip, at: 0, gain });
    }
    pub fn effect(&mut self, clip: Arc<Clip>, gain: f32) {
        if self.effects.len() >= 24 {
            self.effects.remove(0);
        }
        self.effects.push(Voice { clip, at: 0, gain });
    }
    pub fn block(&mut self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        for frame in 0..frames {
            let ramp = |x: f32, target: f32| x + (target - x).clamp(-0.002, 0.002);
            self.current.master = ramp(self.current.master, self.target.master);
            self.current.music = ramp(self.current.music, self.target.music);
            self.current.effects = ramp(self.current.effects, self.target.effects);
            for channel in 0..2 {
                let mut value = 0.0;
                if !self.paused
                    && let Some(v) = &self.music
                {
                    value += v.clip.samples.get(v.at + channel).copied().unwrap_or(0.0) * v.gain * self.current.music;
                }
                for v in &self.effects {
                    value += v.clip.samples.get(v.at + channel).copied().unwrap_or(0.0) * v.gain * self.current.effects;
                }
                if let Some(sample) = out.get_mut(frame * 2 + channel) {
                    *sample = (value * self.current.master).clamp(-1.0, 1.0);
                }
            }
            if !self.paused
                && let Some(v) = &mut self.music
            {
                v.at += 2;
            }
            for v in &mut self.effects {
                v.at += 2;
            }
        }
        self.effects.retain(|v| v.at < v.clip.samples.len());
        if self.music.as_ref().is_some_and(|v| v.at >= v.clip.samples.len()) {
            self.music = None;
        }
        out
    }
}

pub fn weight(song: &Song, context: &Context) -> f32 {
    if !song.automatic {
        return 0.0;
    }
    if song.rules.is_empty() {
        return 1.0;
    }
    song.rules
        .iter()
        .filter(|rule| rule.war.is_none_or(|war| war == context.war) && rule.government.as_ref().is_none_or(|g| g == &context.government))
        .map(|rule| rule.factor)
        .sum()
}
struct Player {
    catalog: Catalog,
    resolver: Resolver,
    mixer: Mixer,
    current: Option<usize>,
    station: Option<String>,
    context: Context,
    rng: u64,
    failed: BTreeSet<String>,
    cache: BTreeMap<String, Arc<Clip>>,
    cache_samples: usize,
    snapshot: Snapshot,
    wanted: bool,
    cancel: Arc<AtomicBool>,
}
impl Player {
    fn new(catalog: Catalog, resolver: Resolver, gains: Gains) -> Self {
        let snapshot = Snapshot {
            status: "Catalog loaded; opening audio device".into(),
            source: resolver.description.clone(),
            tracks: catalog.songs.iter().filter(|s| catalog.music.contains_key(&s.id)).map(|s| (s.id.clone(), s.station.clone())).collect(),
            errors: catalog.diagnostics.clone(),
            ..Snapshot::default()
        };
        Self {
            catalog,
            resolver,
            mixer: Mixer::new(gains),
            current: None,
            station: None,
            context: Context { menu: true, ..Context::default() },
            rng: 0x53a9_88e1_c7d2_439b,
            failed: BTreeSet::new(),
            cache: BTreeMap::new(),
            cache_samples: 0,
            snapshot,
            wanted: true,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
    fn error(&mut self, error: String) {
        self.snapshot.status = error.clone();
        self.snapshot.errors.push(error);
        if self.snapshot.errors.len() > 8 {
            self.snapshot.errors.remove(0);
        }
    }
    fn load(&self, path: &str) -> Result<Arc<Clip>, String> {
        if self.cancel.load(Ordering::Acquire) {
            return Err("Audio worker stopping".into());
        }
        audio_decode::decode(&self.resolver.read(path)?).map(Arc::new).map_err(|e| format!("{path}: {e}"))
    }
    fn select(&mut self, index: usize) {
        let Some(song) = self.catalog.songs.get(index) else {
            return;
        };
        let id = song.id.clone();
        let Some(asset) = self.catalog.music.get(&id).cloned() else {
            return;
        };
        match self.load(&asset.path) {
            Ok(clip) => {
                self.failed.remove(&id);
                self.mixer.music(clip, asset.gain);
                self.current = Some(index);
                self.snapshot.current = Some(id);
                self.snapshot.status = "Playing".into();
                self.wanted = true;
                self.mixer.paused = false;
            }
            Err(error) => {
                self.failed.insert(id);
                self.error(error);
            }
        }
    }
    fn next(&mut self, direction: i32) {
        let n = self.catalog.songs.len();
        if n == 0 {
            self.error("No music definitions/playlist found".into());
            self.wanted = false;
            return;
        }
        let start = self.current.unwrap_or(if direction > 0 { n - 1 } else { 0 });
        for offset in 1..=n {
            if self.cancel.load(Ordering::Acquire) {
                self.wanted = false;
                return;
            }
            let index = aoww_types::cast::to_usize(
                (aoww_types::cast::to_i64(start) + direction as i64 * aoww_types::cast::to_i64(offset))
                    .rem_euclid(aoww_types::cast::to_i64(n)),
            );
            let Some(song) = self.catalog.songs.get(index) else { continue };
            if self.failed.contains(&song.id)
                || !self.catalog.music.contains_key(&song.id)
                || self.station.as_ref().is_some_and(|s| s != &song.station)
            {
                continue;
            }
            self.select(index);
            if self.mixer.music.is_some() {
                return;
            }
        }
        self.wanted = false;
        self.error("No playable music in the selected station/context (see media/decode diagnostics)".into());
    }
    fn automatic_next(&mut self) {
        if self.current.is_none()
            && self.context.menu
            && let Some(index) = self.catalog.songs.iter().position(|s| s.id == "maintheme" && s.automatic && !self.failed.contains(&s.id))
        {
            self.select(index);
            if self.mixer.music.is_some() {
                return;
            }
        }
        for _ in 0..self.catalog.songs.len() {
            if self.cancel.load(Ordering::Acquire) {
                self.wanted = false;
                return;
            }
            let eligible: Vec<_> = self
                .catalog
                .songs
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    !self.failed.contains(&s.id)
                        && self.catalog.music.contains_key(&s.id)
                        && self.station.as_ref().is_none_or(|station| station == &s.station)
                })
                .map(|(i, s)| (i, weight(s, &self.context)))
                .filter(|(_, w)| *w > 0.0)
                .collect();
            let total: f32 = eligible.iter().map(|(_, w)| *w).sum();
            if total <= 0.0 {
                break;
            }
            // Local playlist RNG; simulation seeds/state are never read or changed.
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 7;
            self.rng ^= self.rng << 17;
            let mut pick = aoww_types::cast::f64_to_f32(self.rng as f64 / u64::MAX as f64) * total;
            let Some(&(mut selected, _)) = eligible.last() else {
                break;
            };
            for (index, w) in eligible {
                if pick < w {
                    selected = index;
                    break;
                }
                pick -= w;
            }
            self.select(selected);
            if self.mixer.music.is_some() {
                return;
            }
        }
        self.wanted = false;
        self.error("No playable automatic music: missing media, decoding errors or unmatched conditions".into());
    }
    fn effect(&mut self, id: &str) {
        let (names, effect_gain) =
            if let Some(e) = self.catalog.effects.get(id) { (e.sounds.clone(), e.gain) } else { (vec![id.to_owned()], 1.0) };
        if names.is_empty() {
            self.error(format!("Empty sound effect: {id}"));
            return;
        }
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let Some(name) = names.get(aoww_types::cast::to_usize(self.rng % (names.len() as u64))) else {
            return;
        };
        let Some(asset) = self.catalog.sounds.get(name).cloned() else {
            self.error(format!("Missing sound definition: {name}"));
            return;
        };
        let clip = if let Some(clip) = self.cache.get(&asset.path) {
            Arc::clone(clip)
        } else {
            match self.load(&asset.path) {
                Ok(clip) => {
                    if clip.samples.len() > RATE as usize * 2 * 30 {
                        self.error(format!("UI/event effect exceeds 30 seconds: {name}"));
                        return;
                    }
                    if self.cache_samples + clip.samples.len() > 8_000_000 {
                        self.cache.clear();
                        self.cache_samples = 0;
                    }
                    if clip.samples.len() <= 8_000_000 {
                        self.cache_samples += clip.samples.len();
                        self.cache.insert(asset.path.clone(), Arc::clone(&clip));
                    }
                    clip
                }
                Err(error) => {
                    self.error(error);
                    return;
                }
            }
        };
        self.mixer.effect(clip, effect_gain * asset.gain);
    }
    fn command(&mut self, command: Command) {
        match command {
            Command::Gains(g) => self.mixer.gains(g),
            Command::Context(c) => {
                if c != self.context {
                    self.context = c;
                    if self.mixer.music.is_none() {
                        self.wanted = true;
                    }
                }
            }
            Command::Effect(id) => self.effect(&id),
            Command::Pause => {
                self.mixer.paused = !self.mixer.paused;
                self.wanted = true;
            }
            Command::Next => {
                self.mixer.music = None;
                self.next(1);
            }
            Command::Previous => {
                self.mixer.music = None;
                self.next(-1);
            }
            Command::Select(id) => {
                if let Some(i) = self.catalog.songs.iter().position(|s| s.id == id) {
                    self.select(i);
                }
            }
            Command::Station(station) => {
                self.station = if station.is_empty() { None } else { Some(station) };
                self.mixer.music = None;
                self.next(1);
            }
        }
    }
    fn tick(&mut self) -> Vec<f32> {
        if self.wanted && !self.mixer.paused && self.mixer.music.is_none() {
            self.automatic_next();
        }
        let block = self.mixer.block(512);
        self.snapshot.paused = self.mixer.paused;
        if let Some(v) = &self.mixer.music {
            self.snapshot.elapsed = v.at as f32 / (RATE * 2) as f32;
            self.snapshot.duration = v.clip.samples.len() as f32 / (RATE * 2) as f32;
        }
        block
    }
}

#[derive(Default)]
pub struct Controller {
    tx: Option<mpsc::SyncSender<Command>>,
    status: Option<Arc<Mutex<Snapshot>>>,
    worker: Option<JoinHandle<()>>,
    #[cfg(test)]
    test_resolver: Option<Resolver>,
    pub snapshot: Snapshot,
    pub gate: EventGate,
    pub open: bool,
    pub page: usize,
    pub station_page: usize,
    pub context: Context,
    gains: Gains,
    latest_gains: Option<Arc<Mutex<Gains>>>,
    stop: Option<Arc<AtomicBool>>,
}
impl Controller {
    /// Called only after a real native play window was initialized. Constructor,
    /// CLI, capture and offscreen tests never call this method implicitly.
    pub fn start(&mut self, game: PathBuf, root: Option<PathBuf>, gains: Gains) {
        if self.worker.is_some() {
            return;
        }
        self.gains = gains.normalized();
        let context = self.context.clone();
        let latest_gains = Arc::new(Mutex::new(self.gains));
        self.latest_gains = Some(Arc::clone(&latest_gains));
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(Arc::clone(&stop));
        let (tx, commands) = mpsc::sync_channel(32);
        self.tx = Some(tx);
        self.snapshot.status = "Starting audio worker".into();
        let gains = self.gains;
        let status = Arc::new(Mutex::new(self.snapshot.clone()));
        self.status = Some(Arc::clone(&status));
        #[cfg(test)]
        let test_resolver = self.test_resolver.take();
        self.worker = Some(thread::spawn(move || {
            let run = || -> Result<(), String> {
                let production_sources = || -> Result<(Catalog, Resolver), String> {
                    let catalog = Catalog::load(&game, root.as_deref())?;
                    let resolver = Resolver::selected(&game, root.as_deref())?;
                    Ok((catalog, resolver))
                };
                #[cfg(test)]
                let (catalog, resolver) = match test_resolver {
                    Some(resolver) => (Catalog::test_from_resolver(&resolver)?, resolver),
                    None => production_sources()?,
                };
                #[cfg(not(test))]
                let (catalog, resolver) = production_sources()?;
                let mut player = Player::new(catalog, resolver, gains);
                player.context = context;
                player.cancel = Arc::clone(&stop);
                if let Ok(mut latest) = status.lock() {
                    *latest = player.snapshot.clone();
                }
                let mut output = Output::open()?;
                player.snapshot.driver = output.driver.clone();
                #[cfg(test)]
                if std::env::var("AOWW_AUDIO_DUMMY_TEST_CHILD").as_deref() == Ok("1") && output.driver != "dummy" {
                    return Err("dummy test refused a real audio driver before opening a device".into());
                }
                player.snapshot.status = "Audio device ready".into();
                let mut update = Instant::now();
                loop {
                    if stop.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    for _ in 0..32 {
                        if stop.load(Ordering::Acquire) {
                            return Ok(());
                        }
                        match commands.try_recv() {
                            Ok(command) => player.command(command),
                            Err(mpsc::TryRecvError::Empty) => break,
                            Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                        }
                    }
                    if let Ok(gains) = latest_gains.lock() {
                        player.mixer.gains(*gains);
                        player.snapshot.applied_gains = *gains;
                    }
                    if output.queued_samples() < RATE as usize * 2 / 10 {
                        output.queue(&player.tick())?;
                    }
                    if update.elapsed() >= Duration::from_millis(100) {
                        if let Ok(mut latest) = status.lock() {
                            *latest = player.snapshot.clone();
                        }
                        update = Instant::now();
                    }
                    thread::sleep(Duration::from_millis(5));
                }
            };
            if let Err(error) = run()
                && let Ok(mut latest) = status.lock()
            {
                latest.status = error.clone();
                latest.errors.push(error);
            }
        }));
    }
    pub fn poll(&mut self) -> bool {
        let latest =
            self.status.as_ref().and_then(|state| state.try_lock().ok().and_then(|value| (*value != self.snapshot).then(|| value.clone())));
        if let Some(latest) = latest
            && latest != self.snapshot
        {
            self.snapshot = latest;
            true
        } else {
            false
        }
    }
    pub fn send(&mut self, command: Command) {
        if let Some(tx) = &self.tx
            && let Err(error @ mpsc::TrySendError::Full(_)) = tx.try_send(command)
        {
            self.snapshot.status = format!("Audio command unavailable: {error}");
        }
    }
    pub fn gains(&mut self, gains: Gains) {
        self.gains = gains.normalized();
        if let Some(latest) = &self.latest_gains
            && let Ok(mut value) = latest.lock()
        {
            *value = self.gains;
        }
        self.send(Command::Gains(self.gains));
    }
    pub fn event(&mut self, key: String, id: &str) {
        if self.gains.events && self.gate.first(key) {
            self.send(Command::Effect(id.into()));
        }
    }
    pub fn started(&self) -> bool {
        self.worker.is_some()
    }
    /// Capture commands without opening an audio device, including in offscreen hosts.
    pub fn recording(gains: Gains) -> (Self, mpsc::Receiver<Command>) {
        let (tx, rx) = mpsc::sync_channel(32);
        let mut controller = Self::default();
        controller.tx = Some(tx);
        controller.gains = gains.normalized();
        (controller, rx)
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        if let Some(stop) = &self.stop {
            stop.store(true, Ordering::Release);
        }
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
#[path = "audio_engine_unit_tests.rs"]
mod tests;
