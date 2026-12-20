//! Pure automatic resistance-identity selector.
//!
//! This selects a fresh identity; it does not repair/preserve persisted identity,
//! run history, or perform the subsequent normalization of the return value.
//! Country IDs represent physical country slots, so self comparison is exact.

use aoww_types::NONE;
use aoww_types::slice::Pairs;

/// Select using current ownership, core membership and, when known, core order.
///
/// `core_membership` must be sorted and unique; a supplied order must contain
/// exactly that membership, without duplicates. Callbacks are immutable queries:
/// original-tag normalization is ONE step; ownership means owning at least one
/// current state, not being alive; eligibility receives `(controller, occupied)`.
/// Missing normalization/ownership and ambiguous order return `Ok(None)`.
/// Eligibility errors propagate unchanged. `Ok(Some(NONE))` is known absence.
///
/// The empty-core branch intentionally returns the RAW controller after checking
/// its normalized identity. The initializer, not this selector, normalizes that
/// return. For nonempty cores, selected candidates are already normalized once.
pub fn select_initial_identity(
    controller: u16,
    legal_owner: u16,
    ordered_cores: Option<&[u16]>,
    core_membership: &[u16],
    mut original_tag: impl FnMut(u16) -> Option<u16>,
    mut owns_state: impl FnMut(u16) -> Option<bool>,
    mut eligible: impl FnMut(u16, u16) -> Result<bool, String>,
) -> Result<Option<u16>, String> {
    if core_membership.contains(&NONE) || core_membership.pairs().any(|w| w[0] >= w[1]) {
        return Err("core membership must be sorted, unique country IDs".into());
    }
    if let Some(order) = ordered_cores
        && (order.len() != core_membership.len()
            || order
                .iter()
                .enumerate()
                .any(|(i, c)| core_membership.binary_search(c).is_err() || order.iter().take(i).any(|earlier| earlier == c)))
    {
        return Err("ordered cores must match core membership without duplicates".into());
    }
    if controller == NONE {
        return Ok(None);
    }
    let normalize = |c: u16, original: &mut dyn FnMut(u16) -> Option<u16>| original(c).filter(|&candidate| candidate != NONE);
    if core_membership.is_empty() {
        let Some(candidate) = normalize(controller, &mut original_tag) else {
            return Ok(None);
        };
        return Ok(Some(if eligible(controller, candidate)? { controller } else { NONE }));
    }

    let mut fallback = NONE;
    if legal_owner != NONE {
        let Some(owner) = normalize(legal_owner, &mut original_tag) else {
            return Ok(None);
        };
        // Native membership compares the normalized OWNER against raw core IDs.
        // It does not normalize the entire membership before this test.
        if core_membership.binary_search(&owner).is_ok() {
            let Some(owns) = owns_state(owner) else {
                return Ok(None);
            };
            if owns && eligible(controller, owner)? {
                if owner != controller {
                    return Ok(Some(owner));
                }
                fallback = owner;
            }
        }
    }

    if let Some(order) = ordered_cores {
        for owning_tier in [true, false] {
            for &core in order {
                let Some(candidate) = normalize(core, &mut original_tag) else {
                    return Ok(None);
                };
                let Some(owns) = owns_state(candidate) else {
                    return Ok(None);
                };
                if owns == owning_tier && eligible(controller, candidate)? {
                    if candidate != controller {
                        return Ok(Some(candidate));
                    }
                    if fallback == NONE {
                        fallback = candidate;
                    }
                }
            }
        }
        return Ok(Some(fallback));
    }

    // Membership is only an unordered set here. Do not select its first element.
    // Resolve iff the first successful tier has one distinct non-self identity;
    // every permutation then chooses that identity. Self can only be fallback.
    let mut candidates = Vec::new();
    for &core in core_membership {
        let Some(candidate) = normalize(core, &mut original_tag) else {
            return Ok(None);
        };
        if candidates.iter().any(|&(c, _)| c == candidate) {
            continue;
        }
        let Some(owns) = owns_state(candidate) else {
            return Ok(None);
        };
        candidates.push((candidate, owns));
    }
    for owning_tier in [true, false] {
        let mut winner = NONE;
        for &(candidate, owns) in &candidates {
            if owns == owning_tier && eligible(controller, candidate)? {
                if candidate == controller {
                    if fallback == NONE {
                        fallback = candidate;
                    }
                } else if winner == NONE {
                    winner = candidate;
                } else if winner != candidate {
                    return Ok(None);
                }
            }
        }
        if winner != NONE {
            return Ok(Some(winner));
        }
    }
    Ok(Some(fallback))
}

#[cfg(test)]
#[path = "occupation_identity_unit_tests.rs"]
mod tests;
