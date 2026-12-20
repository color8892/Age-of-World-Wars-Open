//! Persistent fractional logistics fairness within real source/path/node budgets.
//! This settlement order is a project rule, not a recovered native flow solver.
use aoww_world::{Bin, World};

pub fn state_supply_fairness(w: &mut World, b: &mut Bin) {
    let (mut econ, _) = crate::world_view::split(w);
    state_supply_fairness_in(&mut econ, b)
}

pub fn state_supply_fairness_in(econ: &mut crate::world_view::EconomyMut<'_>, b: &mut Bin) {
    let r = &mut econ.logistics.supply_fairness_runtime.0;
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    let mut hour = r.hour.unwrap_or(u64::MAX);
    b.num(&mut hour);
    if !b.writing() {
        r.hour = (hour != u64::MAX).then_some(hour);
        r.clear_cache();
    }
    b.vec(&mut r.baseline);
    b.vec(&mut r.carry);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "supply allocation fairness");
    if r.baseline.iter().chain(&r.carry).any(|r| r.micro == 0 || r.micro.unsigned_abs() >= 1_000_000) {
        b.fail("invalid logistics fractional carry");
    }
}

pub fn clear_supply_fairness_country(w: &mut World, c: u16) {
    let (mut econ, _) = crate::world_view::split(w);
    clear_supply_fairness_country_in(&mut econ, c)
}

pub fn clear_supply_fairness_country_in(econ: &mut crate::world_view::EconomyMut<'_>, c: u16) {
    let r = &mut econ.logistics.supply_fairness_runtime.0;
    r.baseline.retain(|row| row.owner != c);
    r.carry.retain(|row| row.owner != c);
    r.clear_cache();
}
