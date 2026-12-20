//! Opt-in test timings, including work installed on a Rayon pool.
use crate::sim::PhaseTimes;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default, serde::Serialize)]
struct Stage {
    calls: u64,
    seconds: f64,
    max_seconds: f64,
}

#[derive(Default)]
struct Profile {
    stages: BTreeMap<String, Stage>,
}

impl Profile {
    fn record(&mut self, name: &str, duration: Duration) {
        let seconds = duration.as_secs_f64();
        let stage = self.stages.entry(name.to_owned()).or_default();
        stage.calls += 1;
        stage.seconds += seconds;
        stage.max_seconds = stage.max_seconds.max(seconds);
    }
}

type Shared = Arc<Mutex<Profile>>;
std::thread_local! {
    static ACTIVE: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

struct Binding(Option<Shared>, std::marker::PhantomData<std::rc::Rc<()>>);

impl Binding {
    fn enter(profile: Option<Shared>) -> Self {
        Self(ACTIVE.with(|active| active.replace(profile)), std::marker::PhantomData)
    }
}

impl Drop for Binding {
    fn drop(&mut self) {
        ACTIVE.with(|active| *active.borrow_mut() = self.0.take());
    }
}

#[must_use]
pub struct TestProfile {
    name: &'static str,
    started: Instant,
    data: Option<Shared>,
    binding: Option<Binding>,
}

impl TestProfile {
    fn start(name: &'static str, enabled: bool) -> Self {
        let data = enabled.then(|| Arc::new(Mutex::new(Profile::default())));
        let binding = data.as_ref().map(|data| Binding::enter(Some(data.clone())));
        Self { name, started: Instant::now(), data, binding }
    }
}

pub fn profile_test(name: &'static str) -> TestProfile {
    TestProfile::start(name, std::env::var("AOWW_TEST_PROFILE").as_deref() == Ok("1"))
}

impl Drop for TestProfile {
    fn drop(&mut self) {
        self.binding.take();
        if let Some(data) = &self.data {
            let profile = data.lock().unwrap_or_else(|error| error.into_inner());
            println!(
                "AOWW_TEST_PROFILE {}",
                serde_json::json!({
                    "test": self.name, "seconds": self.started.elapsed().as_secs_f64(),
                    "panicked": std::thread::panicking(), "stages": profile.stages,
                    "stage_semantics": "inclusive; nested call, day and thread-run timings overlap"
                })
            );
        }
    }
}

pub struct ProfilePhase {
    name: &'static str,
    started: Instant,
    data: Shared,
}

pub fn profile_phase(name: &'static str) -> Option<ProfilePhase> {
    ACTIVE.with(|active| active.borrow().as_ref().map(|data| ProfilePhase { name, started: Instant::now(), data: data.clone() }))
}

impl Drop for ProfilePhase {
    fn drop(&mut self) {
        self.data.lock().unwrap_or_else(|error| error.into_inner()).record(self.name, self.started.elapsed());
    }
}

pub(crate) fn profile_initialization(name: &str, elapsed: Duration) {
    ACTIVE.with(|active| {
        if let Some(data) = active.borrow().as_ref() {
            data.lock().unwrap_or_else(|error| error.into_inner()).record(&format!("init.{name}"), elapsed);
        }
    });
}

pub(crate) fn profile_day(times: &PhaseTimes) {
    ACTIVE.with(|active| {
        if let Some(data) = active.borrow().as_ref() {
            let mut profile = data.lock().unwrap_or_else(|error| error.into_inner());
            for (name, elapsed) in [
                ("day.production", times.production),
                ("day.supply", times.supply),
                ("day.hourly", times.hourly),
                ("day.ai", times.ai),
                ("day.country", times.country),
                ("day.cleanup", times.cleanup),
                ("day.military", times.military),
            ] {
                profile.record(name, elapsed);
            }
        }
    });
}

pub fn profile_pool_install<T: Send>(pool: &rayon::ThreadPool, run: impl FnOnce() -> T + Send) -> T {
    let data = ACTIVE.with(|active| active.borrow().clone());
    pool.install(|| {
        let _binding = Binding::enter(data);
        run()
    })
}

/// Runs `run(threads)` for every thread count at the same time, one OS thread each, and
/// returns the results in the order of `counts`. Thread-count invariance tests compare
/// independent simulations, so running them side by side checks the same thing as running
/// them one after another, in the time of the slowest. Each run still installs its own pool.
pub fn per_thread_count<T: Send, const N: usize>(counts: [usize; N], run: impl Fn(usize) -> T + Sync) -> [T; N] {
    let data = ACTIVE.with(|active| active.borrow().clone());
    std::thread::scope(|scope| {
        let handles = counts.map(|threads| {
            let (data, run) = (data.clone(), &run);
            scope.spawn(move || {
                let _binding = Binding::enter(data);
                run(threads)
            })
        });
        handles.map(|handle| handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    })
}

pub fn profile_active() -> bool {
    ACTIVE.with(|active| active.borrow().is_some())
}
impl TestProfile {
    pub fn enabled_for_test(name: &'static str) -> Self {
        Self::start(name, true)
    }
    pub fn stage_calls(&self) -> BTreeMap<String, u64> {
        self.data.as_ref().unwrap().lock().unwrap().stages.iter().map(|(k, v)| (k.clone(), v.calls)).collect()
    }
}
