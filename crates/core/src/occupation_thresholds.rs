//! Fixed-point occupation threshold transitions, independent of World scheduling.
//!
//! The caller runs both categories' remove passes before their add passes.
//! All removals are selected before any disable effect runs; additions are
//! evaluated sequentially, so earlier enable effects can change later gates.
//! This module does not choose candidates or event scopes.

pub use crate::occupation_laws::ThresholdDefinition;
pub use aoww_world::occupation_thresholds::{ActiveThreshold, ActiveThresholds, Transition, TransitionError};

/// Gates return None for unresolved inputs. `definition` resolves saved active
/// IDs; candidate publication order is supplied separately to `add_pass`.
/// Effects receive already-updated membership and may mutate the context.
/// Effects cannot directly mutate this active list through the supplied slice.
pub trait ThresholdHooks<C> {
    fn definition(&mut self, context: &mut C, id: &str) -> Option<ThresholdDefinition>;
    fn visible(&mut self, context: &mut C, definition: &ThresholdDefinition) -> Option<bool>;
    fn enabled(&mut self, context: &mut C, definition: &ThresholdDefinition) -> Option<bool>;
    /// Called after visible/enabled only for dynamic active definitions.
    /// Implementors must resolve attachment rather than assume it is present.
    fn attached(&mut self, context: &mut C, definition: &ThresholdDefinition) -> Option<bool>;
    fn effect(
        &mut self,
        context: &mut C,
        transition: Transition,
        definition: &ThresholdDefinition,
        active: &[ActiveThreshold],
    ) -> Result<(), String>;
}

fn known<T>(value: Option<T>, id: &str, input: &'static str) -> Result<T, TransitionError> {
    value.ok_or_else(|| TransitionError::Unknown { id: id.into(), input })
}

/// Select one category's removals without committing membership or effects.
/// Hook/context changes are not rolled back on error. The caller may release
/// its World borrow before committing each selected definition and callback.
pub fn select_removals<C, H: ThresholdHooks<C>>(
    snapshot: &ActiveThresholds,
    value_raw: i64,
    context: &mut C,
    hooks: &mut H,
) -> Result<Vec<ThresholdDefinition>, TransitionError> {
    snapshot.validate()?;
    let mut selected = Vec::new();
    for entry in &snapshot.entries {
        let definition = known(hooks.definition(context, &entry.id), &entry.id, "definition")?;
        let threshold = known(definition.threshold_raw, &entry.id, "threshold")?;
        if definition.id != entry.id || threshold != entry.threshold_raw {
            return Err(TransitionError::DefinitionMismatch { id: entry.id.clone() });
        }
        let margin = known(definition.margin_raw, &entry.id, "margin")?;
        // Native signed subtraction beyond this representable domain has not
        // been assigned guessed overflow semantics.
        let removal = threshold.checked_sub(margin).ok_or_else(|| TransitionError::Arithmetic { id: entry.id.clone() })?.max(0);
        let remove = value_raw <= removal
            || !known(hooks.visible(context, &definition), &entry.id, "visible")?
            || !known(hooks.enabled(context, &definition), &entry.id, "enabled")?
            || (definition.is_dynamic && !known(hooks.attached(context, &definition), &entry.id, "attachment")?);
        if remove {
            selected.push(definition);
        }
    }
    Ok(selected)
}

/// Remove the exact selected identity, never a replacement at the same raw
/// threshold. A stale/missing selection returns an error without mutation.
pub fn commit_removal(active: &mut ActiveThresholds, definition: &ThresholdDefinition) -> Result<(), TransitionError> {
    active.validate()?;
    let threshold = known(definition.threshold_raw, &definition.id, "threshold")?;
    let index = active
        .entries
        .binary_search_by_key(&threshold, |e| e.threshold_raw)
        .map_err(|_| TransitionError::DefinitionMismatch { id: definition.id.clone() })?;
    if active.entries.get(index).is_none_or(|entry| entry.id != definition.id) {
        return Err(TransitionError::DefinitionMismatch { id: definition.id.clone() });
    }
    active.entries.remove(index);
    Ok(())
}

/// Commit an already-admitted candidate. An occupied raw threshold retains
/// its existing winner and returns false; a reused ID at another threshold
/// or an empty ID is an error. No gates or effects are evaluated here.
pub fn commit_addition(active: &mut ActiveThresholds, definition: &ThresholdDefinition) -> Result<bool, TransitionError> {
    active.validate()?;
    let threshold = known(definition.threshold_raw, &definition.id, "threshold")?;
    let index = match active.entries.binary_search_by_key(&threshold, |e| e.threshold_raw) {
        Ok(_) => return Ok(false),
        Err(index) => index,
    };
    if definition.id.is_empty() || active.entries.iter().any(|entry| entry.id == definition.id) {
        return Err(TransitionError::DefinitionMismatch { id: definition.id.clone() });
    }
    active.entries.insert(index, ActiveThreshold { id: definition.id.clone(), threshold_raw: threshold });
    Ok(true)
}

/// Select removals using the original membership, then remove and call each
/// disable effect in that order. A selection error performs no transitions;
/// hook/context changes are not rolled back. An effect error retains the
/// completed prefix, including the membership change preceding that error.
#[cfg(any(test, feature = "test-support"))]
pub fn remove_pass<C, H: ThresholdHooks<C>>(
    active: &mut ActiveThresholds,
    value_raw: i64,
    context: &mut C,
    hooks: &mut H,
) -> Result<usize, TransitionError> {
    let selected = select_removals(active, value_raw, context, hooks)?;
    let mut changed = 0;
    for definition in selected {
        commit_removal(active, &definition)?;
        changed += 1;
        hooks.effect(context, Transition::Disable, &definition, active.entries()).map_err(|message| TransitionError::Effect {
            id: definition.id,
            transition: Transition::Disable,
            message,
        })?;
    }
    Ok(changed)
}

/// Evaluate candidates in caller-provided publication order. An existing raw
/// threshold blocks every other ID at that threshold before gate evaluation.
/// Errors retain previous transitions: this is not a batch transaction.
/// A retry does not replay a committed enable solely because its effect failed.
#[cfg(any(test, feature = "test-support"))]
pub fn add_pass<C, H: ThresholdHooks<C>>(
    active: &mut ActiveThresholds,
    candidates: &[ThresholdDefinition],
    value_raw: i64,
    context: &mut C,
    hooks: &mut H,
) -> Result<usize, TransitionError> {
    active.validate()?;
    let mut changed = 0;
    for definition in candidates {
        let threshold = known(definition.threshold_raw, &definition.id, "threshold")?;
        if value_raw < threshold {
            continue;
        }
        if active.entries.binary_search_by_key(&threshold, |e| e.threshold_raw).is_ok() {
            continue;
        }
        if !known(hooks.visible(context, definition), &definition.id, "visible")?
            || !known(hooks.enabled(context, definition), &definition.id, "enabled")?
        {
            continue;
        }
        if !commit_addition(active, definition)? {
            continue;
        }
        changed += 1;
        hooks.effect(context, Transition::Enable, definition, active.entries()).map_err(|message| TransitionError::Effect {
            id: definition.id.clone(),
            transition: Transition::Enable,
            message,
        })?;
    }
    Ok(changed)
}
