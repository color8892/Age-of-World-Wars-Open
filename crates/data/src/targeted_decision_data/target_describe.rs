use super::{StateTargetKind, TargetCandidate, TargetDescription, TargetKind, TargetedDecisionRecord, TargetsValue};

/// Computes static description of targets without World dependency.
pub fn describe_targets(record: &TargetedDecisionRecord) -> TargetDescription {
    let mut unresolved = Vec::new();
    let mut notes = Vec::new();
    let mut conflict_sources = Vec::new();
    let mut conflict_diagnostics = Vec::new();

    let has_targets = !matches!(record.targets, TargetsValue::None);
    let has_target_array = record.target_array.is_some();
    let has_state_target = !matches!(record.state_target, StateTargetKind::None);

    // Conflict 1: both targets and target_array specified
    if has_targets && has_target_array {
        conflict_sources.push("targets".to_string());
        conflict_sources.push("target_array".to_string());
        conflict_diagnostics.push("Both targets and target_array are defined simultaneously".to_string());
    }

    // Conflict 2: state_target is Yes or Filter, but targets has country tags
    if has_state_target
        && has_targets
        && let TargetsValue::List(list) = &record.targets
    {
        let has_tags = list.iter().any(|item| !item.chars().all(|c| c.is_ascii_digit()) && !is_dynamic_or_unresolved(item));
        if has_tags && matches!(record.state_target, StateTargetKind::Yes | StateTargetKind::Filter(_)) {
            conflict_sources.push("state_target".to_string());
            conflict_sources.push("targets".to_string());
            conflict_diagnostics.push("state_target specifies state targeting, but targets contains country tags".to_string());
        }
    }

    let has_conflict = !conflict_sources.is_empty();
    if has_conflict {
        return TargetDescription {
            candidate: TargetCandidate::Conflict { sources: conflict_sources, diagnostics: conflict_diagnostics },
            target_kind: TargetKind::Unknown,
            unresolved,
            has_conflict: true,
            dynamic_trigger_requires_runtime_scope: record.target_trigger.is_some() || record.target_root_trigger.is_some(),
            notes,
        };
    }

    let dynamic_trigger_requires_runtime_scope = record.target_trigger.is_some() || record.target_root_trigger.is_some();
    if dynamic_trigger_requires_runtime_scope {
        notes.push(
            "Target triggers require runtime scope evaluation (ROOT/FROM) by simulation engine; loader does not evaluate triggers statically."
                .to_string(),
        );
    }

    // Branch 1: targets field
    if has_targets {
        match &record.targets {
            TargetsValue::Scalar(s) => {
                if is_dynamic_or_unresolved(s) {
                    unresolved.push(s.clone());
                    return TargetDescription {
                        candidate: TargetCandidate::DynamicOrUnknown {
                            reason: "Target scalar is dynamic or unresolved scope".to_string(),
                            unresolved: unresolved.clone(),
                        },
                        target_kind: TargetKind::Unknown,
                        unresolved,
                        has_conflict: false,
                        dynamic_trigger_requires_runtime_scope,
                        notes,
                    };
                } else if let Ok(state_id) = s.parse::<u32>() {
                    return TargetDescription {
                        candidate: TargetCandidate::LiteralStateIds { state_ids: vec![state_id], unresolved: vec![] },
                        target_kind: TargetKind::State,
                        unresolved,
                        has_conflict: false,
                        dynamic_trigger_requires_runtime_scope,
                        notes,
                    };
                } else {
                    return TargetDescription {
                        candidate: TargetCandidate::LiteralCountryTags { tags: vec![s.clone()], unresolved: vec![] },
                        target_kind: TargetKind::Country,
                        unresolved,
                        has_conflict: false,
                        dynamic_trigger_requires_runtime_scope,
                        notes,
                    };
                }
            }
            TargetsValue::List(list) => {
                let mut state_ids = Vec::new();
                let mut tags = Vec::new();

                for item in list {
                    if is_dynamic_or_unresolved(item) {
                        unresolved.push(item.clone());
                    } else if let Ok(id) = item.parse::<u32>() {
                        state_ids.push(id);
                    } else {
                        tags.push(item.clone());
                    }
                }

                if !state_ids.is_empty() && tags.is_empty() {
                    return TargetDescription {
                        candidate: TargetCandidate::LiteralStateIds { state_ids, unresolved: unresolved.clone() },
                        target_kind: TargetKind::State,
                        unresolved,
                        has_conflict: false,
                        dynamic_trigger_requires_runtime_scope,
                        notes,
                    };
                } else if !tags.is_empty() && state_ids.is_empty() {
                    return TargetDescription {
                        candidate: TargetCandidate::LiteralCountryTags { tags, unresolved: unresolved.clone() },
                        target_kind: TargetKind::Country,
                        unresolved,
                        has_conflict: false,
                        dynamic_trigger_requires_runtime_scope,
                        notes,
                    };
                } else if !tags.is_empty() && !state_ids.is_empty() {
                    return TargetDescription {
                        candidate: TargetCandidate::DynamicOrUnknown {
                            reason: "Mixed state IDs and country tags in targets list".to_string(),
                            unresolved: unresolved.clone(),
                        },
                        target_kind: TargetKind::Unknown,
                        unresolved,
                        has_conflict: false,
                        dynamic_trigger_requires_runtime_scope,
                        notes,
                    };
                } else if !unresolved.is_empty() {
                    return TargetDescription {
                        candidate: TargetCandidate::DynamicOrUnknown {
                            reason: "All targets in list are dynamic scopes or variables".to_string(),
                            unresolved: unresolved.clone(),
                        },
                        target_kind: TargetKind::Unknown,
                        unresolved,
                        has_conflict: false,
                        dynamic_trigger_requires_runtime_scope,
                        notes,
                    };
                } else {
                    return TargetDescription {
                        candidate: TargetCandidate::DynamicOrUnknown { reason: "Empty targets list".to_string(), unresolved: vec![] },
                        target_kind: TargetKind::Unknown,
                        unresolved,
                        has_conflict: false,
                        dynamic_trigger_requires_runtime_scope,
                        notes,
                    };
                }
            }
            TargetsValue::Script(_) => {
                return TargetDescription {
                    candidate: TargetCandidate::DynamicOrUnknown {
                        reason: "Targets defined as script block".to_string(),
                        unresolved: vec![],
                    },
                    target_kind: TargetKind::Unknown,
                    unresolved,
                    has_conflict: false,
                    dynamic_trigger_requires_runtime_scope,
                    notes,
                };
            }
            TargetsValue::Invalid(err) => {
                return TargetDescription {
                    candidate: TargetCandidate::DynamicOrUnknown { reason: format!("Invalid targets syntax: {err}"), unresolved: vec![] },
                    target_kind: TargetKind::Unknown,
                    unresolved,
                    has_conflict: false,
                    dynamic_trigger_requires_runtime_scope,
                    notes,
                };
            }
            TargetsValue::None => unreachable!(),
        }
    }

    // Branch 2: target_array field
    if let Some(array_name) = &record.target_array {
        let kind = if matches!(record.state_target, StateTargetKind::Yes | StateTargetKind::Filter(_)) {
            TargetKind::State
        } else if matches!(record.state_target, StateTargetKind::No) {
            TargetKind::Country
        } else {
            TargetKind::Unknown
        };

        return TargetDescription {
            candidate: TargetCandidate::NamedArray { name: array_name.clone(), target_kind: kind },
            target_kind: kind,
            unresolved,
            has_conflict: false,
            dynamic_trigger_requires_runtime_scope,
            notes,
        };
    }

    // Branch 3: state_target field
    if has_state_target {
        match &record.state_target {
            StateTargetKind::Yes => {
                return TargetDescription {
                    candidate: TargetCandidate::StateScope { filter: None },
                    target_kind: TargetKind::State,
                    unresolved,
                    has_conflict: false,
                    dynamic_trigger_requires_runtime_scope,
                    notes,
                };
            }
            StateTargetKind::Filter(f) => {
                return TargetDescription {
                    candidate: TargetCandidate::StateScope { filter: Some(f.clone()) },
                    target_kind: TargetKind::State,
                    unresolved,
                    has_conflict: false,
                    dynamic_trigger_requires_runtime_scope,
                    notes,
                };
            }
            StateTargetKind::No => {
                return TargetDescription {
                    candidate: TargetCandidate::DynamicOrUnknown {
                        reason: "state_target is explicitly no (country targeting via triggers)".to_string(),
                        unresolved: vec![],
                    },
                    target_kind: TargetKind::Country,
                    unresolved,
                    has_conflict: false,
                    dynamic_trigger_requires_runtime_scope,
                    notes,
                };
            }
            StateTargetKind::Invalid(err) => {
                return TargetDescription {
                    candidate: TargetCandidate::DynamicOrUnknown {
                        reason: format!("Invalid state_target syntax: {err}"),
                        unresolved: vec![],
                    },
                    target_kind: TargetKind::Unknown,
                    unresolved,
                    has_conflict: false,
                    dynamic_trigger_requires_runtime_scope,
                    notes,
                };
            }
            StateTargetKind::None => unreachable!(),
        }
    }

    // Branch 4: purely target_trigger or target_root_trigger
    TargetDescription {
        candidate: TargetCandidate::DynamicOrUnknown {
            reason: "Targeting determined purely by dynamic triggers (target_trigger / target_root_trigger)".to_string(),
            unresolved: vec![],
        },
        target_kind: TargetKind::Unknown,
        unresolved,
        has_conflict: false,
        dynamic_trigger_requires_runtime_scope,
        notes,
    }
}

/// Checks whether a token represents a dynamic Clausewitz scope or unresolved variable.
pub fn is_dynamic_or_unresolved(token: &str) -> bool {
    let t = token.trim();
    if t.is_empty() {
        return true;
    }
    if t.eq_ignore_ascii_case("root") || t.eq_ignore_ascii_case("from") || t.eq_ignore_ascii_case("prev") || t.eq_ignore_ascii_case("this")
    {
        return true;
    }
    if t.starts_with('@')
        || t.starts_with("event_target:")
        || t.starts_with("var:")
        || t.starts_with("variable:")
        || t.starts_with("scope:")
    {
        return true;
    }
    if t.contains('.') || t.contains(':') {
        return true;
    }
    false
}
