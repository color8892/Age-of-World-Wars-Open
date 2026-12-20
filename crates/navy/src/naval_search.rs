//! Persistent A2 contact identities, hourly progress and source quality clocks.
//! Final visibility/speed/crypto composition remains explicit caller input.
//! The curve, access gates, live sharing and quality steps are user policies
//! recorded in GPT-plan section 7, not claims about the closed native engine.
use aoww_save::{Bin, Saveable};
use aoww_types::slice::Pairs;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum SearchTarget {
    #[default]
    Invalid,
    SurfaceFleet(u32),
    AnonymousFleet(u32),
    SurfaceShip(u64),
    Submarine(u64),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchIdentity {
    pub target: SearchTarget,
    pub owner: u16,
    pub zone: u16,
    /// Sorted unique actual membership, including subs, for named fleets. This
    /// only invalidates a fleet contact; it never creates submarine contacts.
    /// Individual targets contain only their own ShipId; anonymous fleets empty.
    pub members: Vec<u64>,
    /// Caller-owned composition revision for an anonymous fleet. No synthetic
    /// ship identity or detection attribute is inferred from anonymous counts.
    pub anonymous_revision: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum ContactQuality {
    #[default]
    None,
    Low,
    Medium,
    Exact,
}
impl ContactQuality {
    fn drop_steps(self, steps: u64) -> Self {
        match (self as u64).saturating_sub(steps) {
            0 => Self::None,
            1 => Self::Low,
            2 => Self::Medium,
            _ => Self::Exact,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SearchObservation {
    pub hour: u64,
    pub quality: ContactQuality,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavalSearchContact {
    pub observer: u16,
    pub identity: SearchIdentity,
    /// Preserve binary f64 progress. Fixed-point rounding is not an approved
    /// gameplay rule and is deliberately not introduced by this draft.
    pub progress_percent: f64,
    pub last_progress_hour: u64,
    /// Ordinary and aviation observations retain separate 4h/12h clocks.
    pub observations: [Option<SearchObservation>; 2],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavalSearchRuntime {
    pub last_hour: Option<u64>,
    pub contacts: Vec<NavalSearchContact>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchRules {
    pub base: f64,
    pub radar_base: f64,
    pub navy_base: f64,
    pub air_base: f64,
    pub decryption_base: f64,
    pub navy_detection_factor: f64,
    pub air_detection_factor: f64,
    pub normalized_airwing_size: f64,
    pub minimum_hourly_progress: f64,
    pub low_threshold: f64,
    pub medium_threshold: f64,
    pub drop_hours: [u64; 2],
}
impl Default for SearchRules {
    fn default() -> Self {
        Self {
            base: 1.0,
            radar_base: 5.0,
            navy_base: 10.0,
            air_base: 20.0,
            decryption_base: 10.0,
            navy_detection_factor: 0.1,
            air_detection_factor: 0.025,
            normalized_airwing_size: 100.0,
            minimum_hourly_progress: 0.01,
            low_threshold: 10.0,
            medium_threshold: 70.0,
            drop_hours: [4, 12],
        }
    }
}
impl SearchRules {
    pub fn validate(&self) -> Result<(), &'static str> {
        let nonnegative = [
            self.base,
            self.radar_base,
            self.navy_base,
            self.air_base,
            self.decryption_base,
            self.navy_detection_factor,
            self.air_detection_factor,
        ];
        if nonnegative.iter().any(|v| !v.is_finite() || *v < 0.0)
            || !self.normalized_airwing_size.is_finite()
            || self.normalized_airwing_size <= 0.0
            || !self.minimum_hourly_progress.is_finite()
            || self.minimum_hourly_progress <= 0.0
            || !self.low_threshold.is_finite()
            || !self.medium_threshold.is_finite()
            || !(0.0..self.medium_threshold).contains(&self.low_threshold)
            || self.medium_threshold >= 100.0
            || self.drop_hours.contains(&0)
        {
            return Err("invalid naval search parameters");
        }
        Ok(())
    }
    pub fn quality_for_progress(&self, progress: f64) -> ContactQuality {
        if progress >= 100.0 {
            ContactQuality::Exact
        } else if progress > self.medium_threshold {
            ContactQuality::Medium
        } else if progress > self.low_threshold {
            ContactQuality::Low
        } else {
            ContactQuality::None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchSourceParts {
    pub base: f64,
    pub radar: f64,
    pub navy: f64,
    pub air: f64,
    pub decryption: f64,
}

/// Already-resolved real source attributes, supplied in stable identity order.
/// Plane entries include actual reachable/paid planes, equipment/MIO stats and
/// mission factors. No daily sorties are fabricated or charged by this module.
#[derive(Clone, Debug, Default)]
pub struct SearchSources {
    pub radar_fraction: f64,
    pub navy_detection: Vec<f64>,
    pub plane_detection: Vec<(u32, f64, f64)>, // planes, detection, mission factor
    /// Final signed bonus fraction from a separately chosen crypto rule. The
    /// native 5/40 endpoints do not disclose interpolation or saturation below 5.
    pub decryption_fraction: f64,
}

fn logistic(x: f64) -> f64 {
    2.0 / (1.0 + (-x).exp()) - 1.0
}

impl SearchRules {
    /// Compute [`SearchSourceParts`] directly from pre-summed navy and air detection totals.
    pub fn source_parts_from_sums(
        &self,
        radar_fraction: f64,
        navy: f64,
        air: f64,
        decryption_fraction: f64,
        validate_rules: bool,
    ) -> Result<SearchSourceParts, &'static str> {
        if validate_rules {
            self.validate()?;
        }
        if !radar_fraction.is_finite()
            || !(0.0..=1.0).contains(&radar_fraction)
            || !decryption_fraction.is_finite()
            || navy.is_nan()
            || navy < 0.0
            || air.is_nan()
            || air < 0.0
        {
            return Err("invalid naval search sources");
        }
        let parts = SearchSourceParts {
            base: self.base,
            radar: self.radar_base * radar_fraction,
            navy: self.navy_base * logistic(navy * self.navy_detection_factor),
            air: self.air_base * logistic(air * self.air_detection_factor),
            decryption: self.decryption_base * decryption_fraction,
        };
        if [navy, air, parts.radar, parts.navy, parts.air, parts.decryption].iter().any(|v| !v.is_finite()) {
            return Err("overflowed naval search sources");
        }
        Ok(parts)
    }
}

impl SearchSources {
    pub fn parts(&self, rules: &SearchRules, anonymous: bool) -> Result<SearchSourceParts, &'static str> {
        rules.validate()?;
        if !self.radar_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.radar_fraction)
            || !self.decryption_fraction.is_finite()
            || self.navy_detection.iter().any(|v| !v.is_finite() || *v < 0.0)
            || self.plane_detection.iter().any(|&(_, d, m)| !d.is_finite() || d < 0.0 || !m.is_finite() || m < 0.0)
        {
            return Err("invalid naval search sources");
        }
        if anonymous && !self.navy_detection.is_empty() {
            return Err("anonymous fleets cannot supply guessed detection");
        }
        let navy: f64 = self.navy_detection.iter().sum();
        let air: f64 = self.plane_detection.iter().map(|&(n, d, m)| n as f64 / rules.normalized_airwing_size * d * m).sum();
        rules.source_parts_from_sums(self.radar_fraction, navy, air, self.decryption_fraction, false)
    }
}

#[derive(Clone, Debug)]
pub struct SearchHourInput {
    pub observer: u16,
    pub identity: SearchIdentity,
    /// Complete final increment, AFTER the caller's explicitly selected
    /// visibility/speed/crypto combination and minimum progress treatment.
    pub hourly_progress_percent: f64,
    /// Successful new observations only. Progress alone never reveals a sub.
    pub observations: [Option<ContactQuality>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchAccess {
    NewNavalBattle,
    SeaAirStrike,
}

fn identity_valid(identity: &SearchIdentity) -> bool {
    if identity.members.pairs().any(|p| p[0] >= p[1]) {
        return false;
    }
    match identity.target {
        SearchTarget::Invalid => false,
        SearchTarget::SurfaceFleet(_) => !identity.members.is_empty() && identity.anonymous_revision == 0,
        SearchTarget::AnonymousFleet(_) => identity.members.is_empty(),
        SearchTarget::SurfaceShip(id) | SearchTarget::Submarine(id) => {
            identity.members.as_slice() == [id] && identity.anonymous_revision == 0
        }
    }
}

impl SearchTarget {
    // Convoy strength observations alone use Invalid as an explicit sentinel.
    pub fn state_strength_key(&mut self, b: &mut Bin, allow_invalid: bool) {
        let (mut kind, mut id) = match *self {
            Self::Invalid => (0u8, 0u64),
            Self::SurfaceFleet(id) => (1, id as u64),
            Self::AnonymousFleet(id) => (2, id as u64),
            Self::SurfaceShip(id) => (3, id),
            Self::Submarine(id) => (4, id),
        };
        b.num(&mut kind);
        b.num(&mut id);
        *self = match kind {
            0 if allow_invalid && id == 0 => Self::Invalid,
            1 if id <= u32::MAX as u64 => Self::SurfaceFleet(aoww_types::cast::to_u32(id)),
            2 if id <= u32::MAX as u64 => Self::AnonymousFleet(aoww_types::cast::to_u32(id)),
            3 => Self::SurfaceShip(id),
            4 => Self::Submarine(id),
            _ => {
                b.fail("invalid naval search target");
                Self::Invalid
            }
        };
    }
}
impl Saveable for SearchTarget {
    fn state(&mut self, b: &mut Bin) {
        self.state_strength_key(b, false);
    }
}
impl Saveable for SearchIdentity {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.target);
        b.num(&mut self.owner);
        b.num(&mut self.zone);
        b.vec(&mut self.members);
        b.num(&mut self.anonymous_revision);
    }
}
impl Saveable for ContactQuality {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
impl Saveable for SearchObservation {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
impl Saveable for NavalSearchContact {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.observer);
        b.item(&mut self.identity);
        b.num(&mut self.progress_percent);
        b.num(&mut self.last_progress_hour);
        for source in &mut self.observations {
            b.item(source);
        }
    }
}
impl Saveable for NavalSearchRuntime {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.last_hour);
        b.vec(&mut self.contacts);
    }
}

fn identity_matches(
    expected: &SearchIdentity,
    known_identities: Option<&std::collections::HashMap<SearchTarget, SearchIdentity>>,
    cached: &mut std::collections::HashMap<SearchTarget, Option<SearchIdentity>>,
    identity_now: &impl Fn(SearchTarget) -> Option<SearchIdentity>,
) -> bool {
    if let Some(found) = known_identities.and_then(|map| map.get(&expected.target)) {
        return found == expected;
    }
    cached.entry(expected.target).or_insert_with(|| identity_now(expected.target)).as_ref() == Some(expected)
}

fn scatter_by_observer(inputs: &[SearchHourInput], count: usize) -> Option<Vec<&SearchHourInput>> {
    let mut offsets = vec![0usize; count];
    for row in inputs {
        *offsets.get_mut(usize::from(row.observer))? += 1;
    }
    let mut next = 0;
    for slot in &mut offsets {
        let size = *slot;
        *slot = next;
        next += size;
    }
    let mut ordered = vec![inputs.first()?; inputs.len()];
    for row in inputs {
        let slot = offsets.get_mut(usize::from(row.observer))?;
        *ordered.get_mut(*slot)? = row;
        *slot += 1;
    }
    Some(ordered)
}

// The simulation emits target-major rows. A stable scatter by observer
// then gives exactly the same total order as sorting the compound key.
// Sparse identifiers and unordered external input use the general path.
fn ordered_inputs(inputs: &[SearchHourInput]) -> Vec<&SearchHourInput> {
    if inputs.len() >= 128 && inputs.is_sorted_by_key(|row| row.identity.target) {
        let count = inputs.iter().map(|row| usize::from(row.observer) + 1).max().unwrap_or(0);
        if count <= inputs.len()
            && let Some(ordered) = scatter_by_observer(inputs, count)
        {
            return ordered;
        }
    }
    let mut ordered: Vec<_> = inputs.iter().collect();
    ordered.sort_by_key(|r| (r.observer, r.identity.target));
    ordered
}

impl NavalSearchRuntime {
    /// Validate the entire batch before changing state. Stable sorting fixes
    /// iteration order; duplicate target inputs and duplicate hours are rejected.
    /// `identity_now` must resolve actual live membership/owner/sea zone, excluding
    /// sunk, reserve, raid-reserved and port targets. No World field is assumed.
    pub fn advance_hour(
        &mut self,
        hour: u64,
        rules: &SearchRules,
        inputs: &[SearchHourInput],
        identity_now: impl Fn(SearchTarget) -> Option<SearchIdentity>,
        hostile: impl Fn(u16, u16) -> bool,
    ) -> Result<bool, &'static str> {
        self.advance_hour_with_identity_map(hour, rules, inputs, None, identity_now, hostile)
    }

    /// Equivalent to [`Self::advance_hour`], reusing a caller-built map of current
    /// target identities before invoking `identity_now`.
    pub fn advance_hour_with_identity_map(
        &mut self,
        hour: u64,
        rules: &SearchRules,
        inputs: &[SearchHourInput],
        known_identities: Option<&std::collections::HashMap<SearchTarget, SearchIdentity>>,
        identity_now: impl Fn(SearchTarget) -> Option<SearchIdentity>,
        hostile: impl Fn(u16, u16) -> bool,
    ) -> Result<bool, &'static str> {
        rules.validate()?;
        if self.last_hour.is_some_and(|h| hour <= h) {
            return Ok(false);
        }
        let mut cached = std::collections::HashMap::new();
        if inputs.is_empty() {
            if !self.contacts.is_empty() {
                self.contacts.retain(|r| {
                    hostile(r.observer, r.identity.owner) && identity_matches(&r.identity, known_identities, &mut cached, &identity_now)
                });
            }
            return Ok(false);
        } // Empty worlds keep default state.
        let ordered = ordered_inputs(inputs);
        if ordered.pairs().any(|r| (r[0].observer, r[0].identity.target) == (r[1].observer, r[1].identity.target)) {
            return Err("duplicate hourly naval search target");
        }
        for input in &ordered {
            if !identity_valid(&input.identity)
                || !hostile(input.observer, input.identity.owner)
                || !identity_matches(&input.identity, known_identities, &mut cached, &identity_now)
                || !input.hourly_progress_percent.is_finite()
                || input.hourly_progress_percent < rules.minimum_hourly_progress
                || input.observations.iter().flatten().any(|q| *q == ContactQuality::None)
            {
                return Err("invalid hourly naval search target");
            }
        }
        if !self.contacts.is_empty() {
            self.contacts.retain(|r| {
                hostile(r.observer, r.identity.owner) && identity_matches(&r.identity, known_identities, &mut cached, &identity_now)
            });
        }
        let mut new_contacts = Vec::new();
        // Both sequences are sorted and unique after validation. Retain
        // unmatched rows and defer insertion so the cursor stays valid.
        let mut existing = self.contacts.iter_mut().peekable();
        for input in ordered {
            let key = (input.observer, input.identity.target);
            while existing.peek().is_some_and(|r| (r.observer, r.identity.target) < key) {
                existing.next();
            }
            let contact = if let Some(row) = existing.next_if(|r| (r.observer, r.identity.target) == key) {
                row
            } else {
                new_contacts.push(NavalSearchContact {
                    observer: input.observer,
                    identity: input.identity.clone(),
                    progress_percent: 0.0,
                    last_progress_hour: hour,
                    observations: [None; 2],
                });
                let Some(row) = new_contacts.last_mut() else { continue };
                row
            };
            contact.progress_percent = (contact.progress_percent + input.hourly_progress_percent).min(100.0);
            contact.last_progress_hour = hour;
            for (slot, quality) in contact.observations.iter_mut().zip(&input.observations) {
                if let Some(quality) = quality {
                    *slot = Some(SearchObservation { hour, quality: *quality });
                }
            }
        }
        if !new_contacts.is_empty() {
            self.contacts.extend(new_contacts);
            self.contacts.sort_by_key(|r| (r.observer, r.identity.target));
        }
        self.last_hour = Some(hour);
        Ok(true)
    }

    pub fn reconcile(&mut self, identity_now: impl Fn(SearchTarget) -> Option<SearchIdentity>, hostile: impl Fn(u16, u16) -> bool) {
        self.reconcile_where(|_| true, identity_now, hostile);
    }

    /// [`Self::reconcile`] for the contacts `check` selects; the others are kept as they are.
    pub fn reconcile_where(
        &mut self,
        check: impl Fn(&NavalSearchContact) -> bool,
        identity_now: impl Fn(SearchTarget) -> Option<SearchIdentity>,
        hostile: impl Fn(u16, u16) -> bool,
    ) {
        if self.contacts.is_empty() {
            return;
        }
        let mut cached = std::collections::HashMap::with_capacity(self.contacts.len().min(512));
        self.contacts.retain(|r| {
            !check(r) || (hostile(r.observer, r.identity.owner) && identity_matches(&r.identity, None, &mut cached, &identity_now))
        });
    }

    /// Invoke at every move/split/merge operation, including a split followed by
    /// a merge within one hour that restores the same final membership. Actual
    /// submarine contacts remain independent and are checked against their zone.
    pub fn invalidate_fleet(&mut self, fleet: u32) {
        self.contacts.retain(|r| {
            !matches!(r.identity.target,
            SearchTarget::SurfaceFleet(id) | SearchTarget::AnonymousFleet(id) if id==fleet)
        });
    }

    pub fn quality(&self, contact: &NavalSearchContact, hour: u64, rules: &SearchRules) -> ContactQuality {
        contact
            .observations
            .iter()
            .zip(rules.drop_hours)
            .filter_map(|(observation, drop_hours)| {
                let observation = observation.as_ref()?;
                if hour < observation.hour || drop_hours == 0 {
                    return None;
                }
                Some(observation.quality.drop_steps((hour - observation.hour) / drop_hours))
            })
            .max()
            .unwrap_or_default()
    }

    fn has_matching_contact(
        &self,
        beneficiary: u16,
        identity: &SearchIdentity,
        hour: u64,
        rules: &SearchRules,
        hostile: impl Fn(u16, u16) -> bool,
        same_faction: impl Fn(u16, u16) -> bool,
        direct_subject: impl Fn(u16, u16) -> bool,
        predicate: impl Fn(&NavalSearchContact) -> bool,
    ) -> bool {
        if self.contacts.is_empty() || !hostile(beneficiary, identity.owner) {
            return false;
        }
        if let Ok(idx) = self.contacts.binary_search_by_key(&(beneficiary, identity.target), |r| (r.observer, r.identity.target))
            && let Some(r) = self.contacts.get(idx)
            && predicate(r)
            && self.quality(r, hour, rules) != ContactQuality::None
            && r.identity == *identity
        {
            return true;
        }
        // Contacts are sorted by observer: walk one observer's run at a time.
        let mut rest = self.contacts.as_slice();
        while let Some(first) = rest.first() {
            let obs = first.observer;
            let (run, tail) = rest.split_at(rest.partition_point(|r| r.observer == obs));
            if obs != beneficiary
                && hostile(obs, identity.owner)
                && (same_faction(beneficiary, obs) || direct_subject(beneficiary, obs) || direct_subject(obs, beneficiary))
                && let Ok(rel_idx) = run.binary_search_by_key(&identity.target, |r| r.identity.target)
                && let Some(r) = run.get(rel_idx)
                && predicate(r)
                && self.quality(r, hour, rules) != ContactQuality::None
                && r.identity == *identity
            {
                return true;
            }
            rest = tail;
        }
        false
    }

    /// Relations are evaluated NOW. `same_faction` must exclude absent factions;
    /// `direct_subject` means direct parent/child, never transitive ancestry.
    /// No progress or observation is copied into a beneficiary's stored records.
    pub fn allows(
        &self,
        beneficiary: u16,
        identity: &SearchIdentity,
        hour: u64,
        access: SearchAccess,
        rules: &SearchRules,
        hostile: impl Fn(u16, u16) -> bool,
        same_faction: impl Fn(u16, u16) -> bool,
        direct_subject: impl Fn(u16, u16) -> bool,
    ) -> bool {
        self.has_matching_contact(beneficiary, identity, hour, rules, hostile, same_faction, direct_subject, |r| match access {
            SearchAccess::NewNavalBattle => r.progress_percent >= 100.0,
            SearchAccess::SeaAirStrike => r.progress_percent > rules.low_threshold,
        })
    }

    /// An independent per-ShipId observation check, used in addition to the
    /// fleet attack gate. A surface fleet record never satisfies this query.
    pub fn submarine_observed(
        &self,
        beneficiary: u16,
        identity: &SearchIdentity,
        hour: u64,
        rules: &SearchRules,
        hostile: impl Fn(u16, u16) -> bool,
        same_faction: impl Fn(u16, u16) -> bool,
        direct_subject: impl Fn(u16, u16) -> bool,
    ) -> bool {
        if !matches!(identity.target, SearchTarget::Submarine(_)) {
            return false;
        }
        self.has_matching_contact(beneficiary, identity, hour, rules, hostile, same_faction, direct_subject, |_| true)
    }

    /// Future production reader/writer may call this before committing a draft.
    /// Country/zone bounds and real identity resolution remain explicit inputs.
    pub fn validate(
        &self,
        hour_limit: u64,
        countries: usize,
        zones: usize,
        identity_now: impl Fn(SearchTarget) -> Option<SearchIdentity>,
    ) -> Result<(), &'static str> {
        if self.last_hour.is_some_and(|h| h > hour_limit)
            || self.contacts.pairs().any(|r| (r[0].observer, r[0].identity.target) >= (r[1].observer, r[1].identity.target))
        {
            return Err("invalid naval search clock or ordering");
        }
        for r in &self.contacts {
            if r.observer as usize >= countries
                || r.identity.owner as usize >= countries
                || r.observer == r.identity.owner
                || r.identity.zone as usize >= zones
                || !identity_valid(&r.identity)
                || identity_now(r.identity.target).as_ref() != Some(&r.identity)
                || !r.progress_percent.is_finite()
                || !(0.0..=100.0).contains(&r.progress_percent)
                || self.last_hour.is_none_or(|h| r.last_progress_hour > h)
                || r.observations.iter().flatten().any(|o| o.quality == ContactQuality::None || o.hour > r.last_progress_hour)
            {
                return Err("invalid naval search contact");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "naval_search_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "naval_search_search_target_codec_tests.rs"]
mod search_target_codec_tests;
