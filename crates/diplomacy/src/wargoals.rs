//! Typed war goal terms, generator validation, and save-compatible bookkeeping.

use aoww_save::{Bin, Saveable};
use std::collections::BTreeSet;

const NONE_COUNTRY: u16 = u16::MAX;

/// One persisted war goal beyond the bare target set in `World::wargoals`: the
/// vanilla type id (`common/wargoals`), the absolute day the goal lapses, and
/// any native state ids supplied to `create_wargoal.generator`.
/// `expire_day` is `None` for types without an `expire` — and for types the
/// loaded table does not know, which must not invent a deadline. Entries are
/// unique per (target, kind) and kept sorted by (target, kind), so saves
/// round-trip byte-stable. `generator` distinguishes an omitted field from an
/// explicitly empty state list; state ids are strictly increasing, unique and
/// nonzero. See docs/country.md#wargoal-sources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WargoalEntry {
    pub target: u16,
    pub kind: String,
    pub expire_day: Option<u32>,
    pub generator: Option<Vec<u32>>,
}

impl Default for WargoalEntry {
    fn default() -> Self {
        Self { target: NONE_COUNTRY, kind: String::new(), expire_day: None, generator: None }
    }
}

impl WargoalEntry {
    pub fn generator_valid(generator: &Option<Vec<u32>>) -> bool {
        generator.as_ref().is_none_or(|states| states.iter().all(|&state| state != 0) && states.is_sorted_by(|a, b| a < b))
    }
}

impl Saveable for WargoalEntry {
    fn state(&mut self, b: &mut Bin) {
        if b.writing() {
            if !Self::generator_valid(&self.generator) {
                b.fail("invalid war goal generator state ids");
                return;
            }
            b.num(&mut self.target);
            b.item(&mut self.kind);
            b.item(&mut self.expire_day);
            b.item(&mut self.generator);
            return;
        }

        // Stage reads so malformed generator ids and truncated payloads do
        // not partially replace an existing entry.
        let mut target = self.target;
        let mut kind = self.kind.clone();
        let mut expire_day = self.expire_day;
        let mut generator = None;
        b.num(&mut target);
        b.item(&mut kind);
        b.item(&mut expire_day);
        b.item(&mut generator);
        if b.is_err() {
            return;
        }
        if !Self::generator_valid(&generator) {
            b.fail("invalid war goal generator state ids");
            return;
        }
        self.target = target;
        self.kind = kind;
        self.expire_day = expire_day;
        self.generator = generator;
    }
}

/// Computes the expiry deadline given a goal type's resolved `expire_days`.
pub fn wargoal_expire_day_for_duration(expire_days: Option<u32>, kind: &str, day: u32) -> Result<Option<u32>, String> {
    let Some(duration) = expire_days else {
        return Ok(None);
    };
    if duration == 0 {
        return Err(format!("war goal type {kind} has a zero expiry duration"));
    }
    day.checked_add(duration).map(Some).ok_or_else(|| format!("war goal type {kind} expiry exceeds the day range"))
}

/// Per-country typed terms and explicit permanent untyped rights. A legacy
/// target has no recoverable type/acquisition day and remains permanent at
/// the World layer. When a typed grant must coexist with that bare target,
/// register_untyped records its permanent right explicitly. The untyped right
/// survives subsequent typed expiry or typed removal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WargoalBook {
    pub rows: Vec<Vec<WargoalEntry>>,
    pub untyped: Vec<BTreeSet<u16>>,
}

impl WargoalBook {
    pub fn new(countries: usize) -> Self {
        Self { rows: vec![Vec::new(); countries], untyped: vec![BTreeSet::new(); countries] }
    }

    /// Registers the (target, kind) pair with its resolved expiry day. The
    /// first entry of a pair wins: a repeated registration is ignored, and a
    /// re-acquired goal starts a fresh term only after the old one expired or
    /// was consumed. This refresh policy is an engine approximation. False
    /// for invalid country/shape, NONE target, empty kind or zero deadline.
    pub fn register(&mut self, country: usize, target: u16, kind: &str, expire_day: Option<u32>) -> bool {
        self.register_with_generator(country, target, kind, expire_day, None)
    }

    /// Registers a typed right with the native state ids supplied through
    /// `create_wargoal.generator`. A repeated (target, kind) keeps its first
    /// deadline and generator, matching `register`'s first-registration
    /// policy. A present generator must already be sorted, unique and nonzero;
    /// callers resolve and canonicalize script inputs before registering.
    pub fn register_with_generator(
        &mut self,
        country: usize,
        target: u16,
        kind: &str,
        expire_day: Option<u32>,
        generator: Option<&[u32]>,
    ) -> bool {
        if target == NONE_COUNTRY || kind.is_empty() || expire_day == Some(0) || self.rows.len() != self.untyped.len() {
            return false;
        }
        let generator = generator.map(|states| states.to_vec());
        if !WargoalEntry::generator_valid(&generator) {
            return false;
        }
        let Some(row) = self.rows.get_mut(country) else { return false };
        if row.iter().any(|e| e.target == target && e.kind == kind) {
            return true;
        }
        let pos = row.partition_point(|e| (e.target, e.kind.as_str()) < (target, kind));
        row.insert(pos, WargoalEntry { target, kind: kind.to_owned(), expire_day, generator });
        true
    }

    /// Adds a permanent right whose original kind/date is unknown.
    pub fn register_untyped(&mut self, country: usize, target: u16) -> bool {
        if target == NONE_COUNTRY || self.rows.len() != self.untyped.len() {
            return false;
        }
        let Some(row) = self.untyped.get_mut(country) else { return false };
        row.insert(target);
        true
    }

    pub fn has_untyped(&self, country: usize, target: u16) -> bool {
        self.untyped.get(country).is_some_and(|row| row.contains(&target))
    }

    pub fn has_typed(&self, country: usize, target: u16) -> bool {
        self.rows.get(country).is_some_and(|row| row.iter().any(|e| e.target == target))
    }

    /// A target remains usable while either a typed or an untyped right remains.
    pub fn manages(&self, country: usize, target: u16) -> bool {
        self.has_typed(country, target) || self.has_untyped(country, target)
    }

    pub fn is_empty(&self) -> bool {
        self.rows.iter().all(Vec::is_empty) && self.untyped.iter().all(BTreeSet::is_empty)
    }

    /// Ends every right owned by this country, without touching other owners.
    pub fn clear_owner(&mut self, country: usize) -> bool {
        if self.rows.len() != self.untyped.len() || country >= self.rows.len() {
            return false;
        }
        let (Some(rows), Some(untyped)) = (self.rows.get_mut(country), self.untyped.get_mut(country)) else {
            return false;
        };
        let changed = !rows.is_empty() || !untyped.is_empty();
        rows.clear();
        untyped.clear();
        changed
    }

    /// Ends every right against a target (for death/recycling cleanup).
    pub fn remove_target_everywhere(&mut self, target: u16) -> bool {
        let mut changed = false;
        for row in &mut self.rows {
            let before = row.len();
            row.retain(|e| e.target != target);
            changed |= before != row.len();
        }
        for row in &mut self.untyped {
            changed |= row.remove(&target);
        }
        changed
    }

    /// Country recycling clears both the owner's rows and all incoming rights.
    pub fn clear_country(&mut self, country: usize) -> bool {
        if self.rows.len() != self.untyped.len() || country >= self.rows.len() {
            return false;
        }
        let mut changed = self.clear_owner(country);
        if let Ok(target) = u16::try_from(country) {
            changed |= self.remove_target_everywhere(target);
        }
        changed
    }

    /// Removes every entry of the target (the goal was used, cancelled or the
    /// pair's country ended). Returns whether anything was removed.
    pub fn remove_target(&mut self, country: usize, target: u16) -> bool {
        if self.rows.len() != self.untyped.len() || country >= self.rows.len() {
            return false;
        }
        let (Some(row), Some(untyped)) = (self.rows.get_mut(country), self.untyped.get_mut(country)) else {
            return false;
        };
        let before = row.len();
        row.retain(|e| e.target != target);
        untyped.remove(&target) || before != row.len()
    }

    /// Removes only the entries of one type; the target stays book-managed
    /// while other entries remain. Returns the removed kinds (empty when the
    /// pair had no entry of that type — including legacy targets, whose type
    /// is unknown and which the typed removal must not touch).
    pub fn remove_kind(&mut self, country: usize, target: u16, kind: &str) -> Vec<String> {
        let Some(row) = self.rows.get_mut(country) else { return Vec::new() };
        let mut removed = Vec::new();
        let mut kept = Vec::new();
        for e in row.drain(..) {
            if e.target == target && e.kind == kind {
                removed.push(e.kind);
            } else {
                kept.push(e);
            }
        }
        *row = kept;
        removed
    }

    /// Removes typed entries expiring at or before `day`, across all countries,
    /// and returns them as (country, target, kind) in stable (country, entry)
    /// order. Each entry is removed exactly once, so a later scan cannot
    /// re-fire it; re-registering a goal starts its own fresh term.
    /// Explicit untyped permanent rights are untouched by the expiry scan.
    pub fn expire_due(&mut self, day: u32) -> Vec<(usize, u16, String)> {
        let mut expired = Vec::new();
        for (country, row) in self.rows.iter_mut().enumerate() {
            let mut kept = Vec::new();
            for e in row.drain(..) {
                if e.expire_day.is_some_and(|at| at <= day) {
                    expired.push((country, e.target, e.kind));
                } else {
                    kept.push(e);
                }
            }
            *row = kept;
        }
        expired
    }
}

impl Saveable for WargoalBook {
    fn state(&mut self, b: &mut Bin) {
        // Local staging protects this book against structural/truncated-read
        // errors. Whole-stream errors (such as trailing bytes after this item)
        // remain the caller's responsibility; World::load_from stages World.
        let mut rows = if b.writing() { self.rows.clone() } else { Vec::new() };
        let mut untyped: Vec<Vec<u16>> =
            if b.writing() { self.untyped.iter().map(|row| row.iter().copied().collect()).collect() } else { Vec::new() };
        b.vec(&mut rows);
        b.vec(&mut untyped);
        if b.is_err() {
            return;
        }
        if rows.len() != untyped.len()
            || rows.iter().any(|row| !row.is_sorted_by(|a, b| (a.target, a.kind.as_str()) < (b.target, b.kind.as_str())))
            || rows.iter().flatten().any(|e| e.target == NONE_COUNTRY || e.kind.is_empty() || e.expire_day == Some(0))
            || untyped.iter().any(|row| !row.is_sorted_by(|a, b| a < b) || row.contains(&NONE_COUNTRY))
        {
            b.fail("invalid wargoal expiry book");
            return;
        }
        if !b.writing() {
            self.rows = rows;
            self.untyped = untyped.into_iter().map(|row| row.into_iter().collect()).collect();
        }
    }
}
