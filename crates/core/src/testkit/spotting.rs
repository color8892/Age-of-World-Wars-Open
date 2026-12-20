use crate::sim::World;
use crate::testkit::scenarios::tick_naval_search;
use aoww_navy::naval_search::{SearchSources, SearchTarget};
// The disabled oracle selects the original pre-change source expression before
// the unchanged SearchSources and contact consumers. Captures are actual inputs.
thread_local! {
    static NIGHT_ORACLE:std::cell::Cell<bool>=const {std::cell::Cell::new(true)};
    static NIGHT_TRACE:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
    static NAVY_SOURCES:std::cell::RefCell<Vec<(u16,u16,bool,u64,u64,u64)>>=const {std::cell::RefCell::new(Vec::new())};
}
pub(crate) fn night_oracle_enabled() -> bool {
    NIGHT_ORACLE.with(std::cell::Cell::get)
}
pub(crate) fn capture_enabled() -> bool {
    NIGHT_TRACE.with(std::cell::Cell::get)
}
pub(crate) fn capture_navy_source(owner: u16, zone: u16, sub: bool, id: u64, before: f64, after: f64) {
    if NIGHT_TRACE.with(std::cell::Cell::get) {
        NAVY_SOURCES.with(|r| r.borrow_mut().push((owner, zone, sub, id, before.to_bits(), after.to_bits())));
    }
}
pub fn traced_tick(w: &mut World, hour: u64, enabled: bool) -> Vec<(u16, u16, bool, u64, u64, u64)> {
    struct Reset(bool, bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            NIGHT_ORACLE.with(|v| v.set(self.0));
            NIGHT_TRACE.with(|v| v.set(self.1));
        }
    }
    let old = NIGHT_ORACLE.with(|v| v.replace(enabled));
    let trace = NIGHT_TRACE.with(|v| v.replace(true));
    let _guard = Reset(old, trace);
    NAVY_SOURCES.with(|v| v.borrow_mut().clear());
    tick_naval_search(w, hour);
    NAVY_SOURCES.with(|v| v.borrow().clone())
}
thread_local! {
    static SOURCE_PARTS:std::cell::RefCell<Vec<(u16,SearchTarget,SearchSources)>>=const {std::cell::RefCell::new(Vec::new())};
}
pub(crate) fn capture_source_parts(observer: u16, target: SearchTarget, sources: &SearchSources) {
    if NIGHT_TRACE.with(std::cell::Cell::get) {
        SOURCE_PARTS.with(|r| r.borrow_mut().push((observer, target, sources.clone())));
    }
}
pub fn source_rows(w: &mut World, hour: u64, enabled: bool) -> Vec<(u16, SearchTarget, SearchSources)> {
    SOURCE_PARTS.with(|v| v.borrow_mut().clear());
    traced_tick(w, hour, enabled);
    SOURCE_PARTS.with(|v| v.borrow().clone())
}
