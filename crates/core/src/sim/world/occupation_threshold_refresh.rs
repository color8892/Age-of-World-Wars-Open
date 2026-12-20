//! In-place World occupation transitions. Unknown bootstrap history is never
//! reconstructed from today's values; lifecycle admission is a separate step.
use super::{Arc, World};
use crate::occupation_laws::ResistanceComplianceKind as Kind;
use crate::occupation_runtime::{ActivePair, CountryPair};
use crate::occupation_thresholds::{
    self as transitions, ActiveThresholds, ThresholdDefinition, ThresholdHooks, Transition, TransitionError,
};
use crate::script::occupation_thresholds::{OccupationScope, WorldThresholdHooks};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OccupationThresholdTarget {
    State { state: usize, countries: CountryPair },
    Core { countries: CountryPair },
}

impl OccupationThresholdTarget {
    fn countries(self) -> CountryPair {
        match self {
            Self::State { countries, .. } | Self::Core { countries } => countries,
        }
    }
    fn scope(self) -> OccupationScope {
        let CountryPair { occupier, occupied } = self.countries();
        match self {
            Self::State { state, .. } => OccupationScope::State { state, occupier, occupied },
            Self::Core { .. } => OccupationScope::Core { occupier, occupied },
        }
    }
    fn kinds(self) -> [Kind; 2] {
        match self {
            Self::State { .. } => [Kind::StateResistance, Kind::StateCompliance],
            Self::Core { .. } => [Kind::CoreResistance, Kind::CoreCompliance],
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum OccupationRefreshError {
    Context { target: OccupationThresholdTarget, message: &'static str },
    Catalog { target: OccupationThresholdTarget, message: String },
    Transition { target: OccupationThresholdTarget, kind: Kind, error: TransitionError },
    Reentrant { occupier: u16 },
}

thread_local! {
    // Addresses are identity tokens only, never dereferenced. No mutable World
    // borrow is held by this guard across a script call. Unwinding restores the
    // guard, not the already committed simulation state.
    static REFRESHING: std::cell::RefCell<Vec<(usize, u16)>> = const { std::cell::RefCell::new(Vec::new()) };
}
pub struct RefreshGuard(usize);
impl RefreshGuard {
    pub fn enter(world: &World, occupier: u16) -> Result<Self, OccupationRefreshError> {
        let key = (world as *const World as usize, occupier);
        REFRESHING.with_borrow_mut(|frames| {
            if frames.contains(&key) {
                return Err(OccupationRefreshError::Reentrant { occupier });
            }
            let depth = frames.len();
            frames.push(key);
            Ok(Self(depth))
        })
    }
}
impl Drop for RefreshGuard {
    fn drop(&mut self) {
        REFRESHING.with_borrow_mut(|frames| frames.truncate(self.0));
    }
}

fn occupation_pair_mut(w: &mut World, target: OccupationThresholdTarget) -> Result<&mut ActivePair, OccupationRefreshError> {
    let fail = |message| OccupationRefreshError::Context { target, message };
    let countries = target.countries();
    if countries.occupier as usize >= w.st.n_countries || countries.occupied as usize >= w.st.n_countries {
        return Err(fail("invalid occupation countries"));
    }
    match target {
        OccupationThresholdTarget::State { state, .. } => {
            if state >= w.st.states.len() || state >= w.occupation.state_resistance.len() || state >= w.occupation.state_compliance.len() {
                return Err(fail("invalid occupation state"));
            }
            let context = w
                .occupation
                .occupation_runtime
                .states
                .get_mut(state)
                .and_then(|row| row.thresholds.as_mut())
                .ok_or_else(|| fail("unresolved state threshold context"))?;
            if context.countries != Some(countries) {
                return Err(fail("state threshold context changed"));
            }
            Ok(&mut context.active)
        }
        OccupationThresholdTarget::Core { .. } => {
            let groups = w.occupation.occupation_runtime.groups.as_mut().ok_or_else(|| fail("unresolved occupation group book"))?;
            let group =
                groups.iter_mut().find(|group| group.countries == countries).ok_or_else(|| fail("occupation group no longer exists"))?;
            group.active.as_mut().ok_or_else(|| fail("unresolved core threshold membership"))
        }
    }
}

fn occupation_list_mut(
    w: &mut World,
    target: OccupationThresholdTarget,
    compliance: bool,
) -> Result<&mut ActiveThresholds, OccupationRefreshError> {
    let pair = occupation_pair_mut(w, target)?;
    Ok(if compliance { &mut pair.compliance } else { &mut pair.resistance })
}

fn check_occupation_pair(w: &mut World, target: OccupationThresholdTarget) -> Result<(), OccupationRefreshError> {
    let pair = occupation_pair_mut(w, target)?.clone();
    let [kind_r, kind_c] = target.kinds();
    for (list, kind) in [(&pair.resistance, kind_r), (&pair.compliance, kind_c)] {
        list.validate().map_err(|error| OccupationRefreshError::Transition { target, kind: kind.clone(), error })?;
        for entry in list.entries() {
            let matches = w.st.occupation_laws.resistance_compliance.get(&entry.id).is_some_and(|definition| {
                definition.kind.as_ref() == Some(&kind) && definition.threshold_raw == Some(entry.threshold_raw) && !definition.is_dynamic
            });
            if !matches {
                return Err(OccupationRefreshError::Catalog {
                    target,
                    message: format!("occupation membership catalog mismatch: {}", entry.id),
                });
            }
        }
    }
    Ok(())
}

/// Both lists remain installed while gates and effects inspect the World.
/// Values are this refresh's pre-growth snapshot in signed fixed /100000
/// percent units. Each category selects all removals before its callbacks;
/// both remove categories precede sequential additions.
/// Errors retain committed membership and effects. A subsequent invocation
/// is a new refresh, not resumption or replay of an interrupted callback.
pub(crate) fn refresh_occupation_threshold_pair(
    w: &mut World,
    target: OccupationThresholdTarget,
    resistance_raw: i64,
    compliance_raw: i64,
) -> Result<(), OccupationRefreshError> {
    let _guard = RefreshGuard::enter(w, target.countries().occupier)?;
    refresh_occupation_threshold_pair_inner(w, target, resistance_raw, compliance_raw)
}

fn refresh_occupation_threshold_pair_inner(
    w: &mut World,
    target: OccupationThresholdTarget,
    resistance_raw: i64,
    compliance_raw: i64,
) -> Result<(), OccupationRefreshError> {
    check_occupation_pair(w, target)?;
    let kinds = target.kinds();
    let [kind_r, kind_c] = &kinds;
    // The ID catalog cannot recover equal-T publication order. Resolve
    // both candidate lists before any transition rather than invent it.
    let occupation_laws = Arc::clone(&w.st.occupation_laws);
    let candidates = [occupation_laws.threshold_candidates_slice(kind_r), occupation_laws.threshold_candidates_slice(kind_c)];
    let [resistance, compliance] = candidates;
    let candidates = [
        resistance.map_err(|message| OccupationRefreshError::Catalog { target, message: message.to_owned() })?,
        compliance.map_err(|message| OccupationRefreshError::Catalog { target, message: message.to_owned() })?,
    ];
    let values = [resistance_raw, compliance_raw];
    let mut hooks = WorldThresholdHooks(target.scope());
    for (index, kind) in kinds.iter().enumerate() {
        let Some(&value) = values.get(index) else { continue };
        let snapshot = occupation_list_mut(w, target, index == 1)?.clone();
        let error = |error| OccupationRefreshError::Transition { target, kind: kind.clone(), error };
        let selected = transitions::select_removals(&snapshot, value, w, &mut hooks).map_err(error)?;
        for definition in selected {
            transitions::commit_removal(occupation_list_mut(w, target, index == 1)?, &definition).map_err(error)?;
            occupation_transition_effect(w, target, index == 1, &definition, Transition::Disable, &mut hooks)?;
        }
    }
    for (index, kind) in kinds.iter().enumerate() {
        let Some(&value) = values.get(index) else { continue };
        let Some(candidate_list) = candidates.get(index) else { continue };
        let error = |error| OccupationRefreshError::Transition { target, kind: kind.clone(), error };
        for definition in *candidate_list {
            let Some(threshold) = definition.threshold_raw else {
                continue;
            };
            if value < threshold {
                continue;
            }
            if occupation_list_mut(w, target, index == 1)?.entries().binary_search_by_key(&threshold, |entry| entry.threshold_raw).is_ok() {
                continue;
            }
            let known_gate =
                |value: Option<bool>, input| value.ok_or_else(|| error(TransitionError::Unknown { id: definition.id.clone(), input }));
            if !known_gate(hooks.visible(w, definition), "visible")? || !known_gate(hooks.enabled(w, definition), "enabled")? {
                continue;
            }
            if transitions::commit_addition(occupation_list_mut(w, target, index == 1)?, definition).map_err(error)? {
                occupation_transition_effect(w, target, index == 1, definition, Transition::Enable, &mut hooks)?;
            }
        }
    }
    Ok(())
}

fn occupation_transition_effect(
    w: &mut World,
    target: OccupationThresholdTarget,
    compliance: bool,
    definition: &ThresholdDefinition,
    transition: Transition,
    hooks: &mut WorldThresholdHooks,
) -> Result<(), OccupationRefreshError> {
    // A narrow diagnostic snapshot, not a detached runtime book. Re-resolve
    // target by stable identity after every callback; retain no Vec index.
    let active = occupation_list_mut(w, target, compliance)?.entries().to_vec();
    let [r_kind, c_kind] = target.kinds();
    let kind = if compliance { c_kind } else { r_kind };
    hooks.effect(w, transition, definition, &active).map_err(|message| OccupationRefreshError::Transition {
        target,
        kind,
        error: TransitionError::Effect { id: definition.id.clone(), transition, message },
    })?;
    check_occupation_pair(w, target)
}

/// Refresh a represented group in its persisted member order. Sample each
/// state's values immediately AFTER its own callbacks, not
/// in a second scan after every state's effects. Convert the engine's
/// hundredth-percent storage exactly; this does not restore missing native
/// sub-hundredth precision or infer constructor/history admission.
pub(crate) fn refresh_occupation_threshold_group(w: &mut World, countries: CountryPair) -> Result<(), OccupationRefreshError> {
    let target = OccupationThresholdTarget::Core { countries };
    let _guard = RefreshGuard::enter(w, countries.occupier)?;
    check_occupation_pair(w, target)?;
    let members = occupation_group_members(w, countries)?.to_vec();
    if members.is_empty() {
        return Err(OccupationRefreshError::Context { target, message: "empty group requires its distinct native clear operation" });
    }
    // Preflight membership and all known contexts before any callback.
    let mut seen = std::collections::BTreeSet::new();
    for &state in &members {
        if !seen.insert(state) {
            return Err(OccupationRefreshError::Context { target, message: "repeated occupation group member" });
        }
        check_occupation_pair(w, OccupationThresholdTarget::State { state: state as usize, countries })?;
    }
    let (mut resistance, mut compliance) = (0i64, 0i64);
    for &member in &members {
        let state = member as usize;
        let state_res = w.occupation.state_resistance.get(state).copied().unwrap_or(0);
        let state_comp = w.occupation.state_compliance.get(state).copied().unwrap_or(0);
        refresh_occupation_threshold_pair_inner(
            w,
            OccupationThresholdTarget::State { state, countries },
            i64::from(state_res) * 1000,
            i64::from(state_comp) * 1000,
        )?;
        if occupation_group_members(w, countries)? != members.as_slice() {
            return Err(OccupationRefreshError::Context { target, message: "occupation group members changed during refresh" });
        }
        // u16 values and u32-bounded state count fit in i64 exactly.
        resistance += i64::from(w.occupation.state_resistance.get(state).copied().unwrap_or(0)) * 1000;
        compliance += i64::from(w.occupation.state_compliance.get(state).copied().unwrap_or(0)) * 1000;
    }
    let count = aoww_types::cast::to_i64(members.len());
    refresh_occupation_threshold_pair_inner(w, target, resistance / count, compliance / count)
}

fn occupation_group_members(w: &World, countries: CountryPair) -> Result<&[u32], OccupationRefreshError> {
    let target = OccupationThresholdTarget::Core { countries };
    let group = w
        .occupation
        .occupation_runtime
        .groups
        .as_ref()
        .and_then(|groups| groups.iter().find(|group| group.countries == countries))
        .ok_or(OccupationRefreshError::Context { target, message: "occupation group no longer exists" })?;
    Ok(&group.members)
}
