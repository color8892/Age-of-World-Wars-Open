//! Deterministic receipts from the real hourly battle frontage, reduced after the team joins.
use super::World;
use crate::sim::intel_sources::record_land_combat_intel;

pub(super) use super::combat::LandCombatIntelReceipt;

pub(super) fn settle_land_combat_intel(w: &mut World, mut receipts: Vec<LandCombatIntelReceipt>) {
    receipts.sort_by_key(|r| (r.hour, r.province, r.observer, r.target, r.observer_belligerent, r.target_belligerent));
    receipts.dedup_by_key(|r| (r.hour, r.province, r.observer, r.target, r.observer_belligerent, r.target_belligerent));
    for r in receipts {
        if w.wars.at_war(r.observer_belligerent, r.target_belligerent) {
            // Retreat and fighter participation require their own real receipts;
            // an unobserved channel does not create guessed source strength.
            record_land_combat_intel(w, r.observer, r.target, r.committed, r.reserve, 0, r.planes, r.recon);
        }
    }
}
