//! Subject state: each country's overlord and its autonomy tier, freedom score
//! and the sub-point remainder that lets small daily gains add up. Core runs the
//! daily autonomy tick and the tier changes, which read other domains; this
//! module owns the records, the score arithmetic and their save encoding.

use aoww_save::Bin;

/// Freedom is stored in whole points out of this full scale.
pub const FREEDOM_MAX: u16 = 10_000;
const MICRO: i64 = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubjectState {
    /// Per country: its overlord if it is a puppet, else None.
    pub overlord: Vec<Option<u16>>,
    /// Per country: current autonomous-state id (or `autonomy_free`).
    pub autonomy_state: Vec<String>,
    /// Per country freedom score, 0..=10000.
    pub autonomy_freedom: Vec<u16>,
    /// Sub-storage precision for autonomy score changes (millionths of one
    /// stored freedom point); preserves small daily gains across ticks.
    pub autonomy_freedom_remainder: Vec<i32>,
    /// Day of the last autonomy-tier change; `u32::MAX` means never changed.
    pub autonomy_level_changed_day: Vec<u32>,
}

impl SubjectState {
    /// Add autonomy-score points on a full scale of `total_score`, keeping the
    /// sub-point remainder; freedom clamps to 0..=10000 and a clamp drops the
    /// remainder. Unknown countries and non-finite scores change nothing.
    pub fn add_score(&mut self, country: u16, score: f64, total_score: i32) {
        let index = country as usize;
        let (Some(freedom_slot), Some(remainder_slot)) =
            (self.autonomy_freedom.get_mut(index), self.autonomy_freedom_remainder.get_mut(index))
        else {
            return;
        };
        let (freedom, remainder) = (*freedom_slot, *remainder_slot);
        if !score.is_finite() {
            return;
        }
        let micro_delta = aoww_types::cast::f64_to_i64((score * f64::from(FREEDOM_MAX) / total_score.max(1) as f64 * MICRO as f64).round());
        let accumulated = micro_delta.saturating_add(remainder as i64);
        let whole_delta =
            if accumulated >= 0 { accumulated.saturating_add(MICRO / 2) / MICRO } else { accumulated.saturating_sub(MICRO / 2) / MICRO };
        let next = freedom as i64 + whole_delta;
        if next <= 0 {
            *freedom_slot = 0;
            *remainder_slot = 0;
        } else if next >= i64::from(FREEDOM_MAX) {
            *freedom_slot = FREEDOM_MAX;
            *remainder_slot = 0;
        } else {
            *freedom_slot = aoww_types::cast::to_u16(next);
            *remainder_slot = aoww_types::cast::to_i32(accumulated - whole_delta * MICRO);
        }
    }

    /// The autonomy records have one row per country and their values are in
    /// range for a game on `day` (tier ids are checked by Core against data).
    pub fn is_consistent(&self, countries: usize, day: u32) -> bool {
        self.autonomy_state.len() == countries
            && self.autonomy_freedom.len() == countries
            && self.autonomy_freedom_remainder.len() == countries
            && self.autonomy_level_changed_day.len() == countries
            && self.autonomy_freedom.iter().all(|&freedom| freedom <= FREEDOM_MAX)
            && self.autonomy_freedom_remainder.iter().all(|&remainder| (-500_000..=500_000).contains(&remainder))
            && self.autonomy_level_changed_day.iter().all(|&changed| changed == u32::MAX || changed <= day)
    }

    /// Save format section, in the original field order.
    pub fn state(&mut self, b: &mut Bin, countries: usize) {
        b.vec_len(&mut self.overlord, countries);
        b.vec(&mut self.autonomy_state);
        b.vec(&mut self.autonomy_freedom);
        b.vec(&mut self.autonomy_freedom_remainder);
        b.vec(&mut self.autonomy_level_changed_day);
    }
}

#[cfg(test)]
#[path = "subjects_unit_tests.rs"]
mod tests;
