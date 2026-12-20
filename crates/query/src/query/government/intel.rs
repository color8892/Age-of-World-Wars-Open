use super::{
    AgencyStatus, CipherView, Command, CoordinatedStrikeChoiceView, CoordinatedStrikeResultView, CoordinatedStrikeView, CountryId,
    CountryIntelView, CountryTradeAmounts, CryptoUpgradeView, IntelligenceOperationView, IntelligencePreparationView, IntelligenceView,
    NONE, OperationBlocker, OperativeCandidateView, OperativeDeathView, OperativeStatus, OperativeView, ReconCountryView, ReconShipView,
    Snapshot, World, country_appearance,
};

/// Player-facing counts contain only the information admitted by their category.
pub fn country_intel_row(bindings: &crate::Bindings, w: &World, observer: u16, target: u16) -> Option<CountryIntelView> {
    use aoww_intel::visibility::IntelCount;
    use aoww_intel::visibility::IntelCountKind as Count;
    if w.alive.get(observer as usize) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return None;
    }
    let intel = aoww_sim_intel::intel_visibility::country_intel(bindings.intel, w, observer, target);
    let rules = &w.st.intel_data.visibility;
    let count = |kind: Count, actual| {
        if observer == target {
            IntelCount::Exact(actual)
        } else if !intel.modifier_valid.get(kind.category().index()).copied().unwrap_or(false) {
            IntelCount::Unknown
        } else {
            rules.count(kind, intel.levels, actual)
        }
    };
    let mut factories = [0u64; 3];
    for i in 0..w.st.states.len() {
        if aoww_world::state_holder(w, i) == target {
            for (total, value) in factories.iter_mut().zip([
                w.buildings.state_civ.get(i).copied().unwrap_or(0),
                w.buildings.state_mil.get(i).copied().unwrap_or(0),
                w.buildings.state_dock.get(i).copied().unwrap_or(0),
            ]) {
                *total += aoww_types::cast::to_u64(value.max(0));
            }
        }
    }
    if let Some(offsite) = w.buildings.offsite_buildings.get(target as usize) {
        for (total, value) in factories.iter_mut().zip(offsite) {
            *total += aoww_types::cast::to_u64((*value).max(0));
        }
    }
    let capabilities = rules.capabilities(std::array::from_fn(|i| {
        if intel.modifier_valid.get(i).copied().unwrap_or(false) { intel.levels.get(i).copied().unwrap_or(f64::NAN) } else { f64::NAN }
    }));
    let own = observer == target;
    let trade_amounts = (own || capabilities.trade_amounts)
        .then(|| {
            Some(CountryTradeAmounts {
                imported: *w.commerce.trade.res_imported.get(target as usize)?,
                exported: *w.commerce.trade.res_exported.get(target as usize)?,
            })
        })
        .flatten();
    let anti_air_reduction = (own || capabilities.anti_air_reduction).then(|| {
        (0..w.st.states.len())
            .filter(|&s| aoww_world::state_holder(w, s) == target)
            .filter_map(|s| {
                w.st.states.get(s).map(|st| (st.id, 1.0 - aoww_sim_naval_air::air_defense::state_bombing_damage_multiplier(w, s)))
            })
            .collect()
    });
    Some(CountryIntelView {
        appearance: country_appearance(w, target)?,
        capabilities,
        factories: factories.map(|n| count(Count::Production, n)),
        fuel: count(Count::Fuel, aoww_types::cast::to_u64(w.pools.fuel.get(target as usize).copied().unwrap_or(0).max(0))),
        manpower: count(Count::Manpower, aoww_types::cast::to_u64(w.pools.manpower.get(target as usize).copied().unwrap_or(0).max(0))),
        convoys: count(Count::Convoys, aoww_types::cast::to_u64(w.pools.convoys.get(target as usize).copied().unwrap_or(0).max(0))),
        divisions: count(Count::Divisions, crate::query::intel_counts::deployed_divisions(w, target).count() as u64),
        ships: count(
            Count::Ships,
            aoww_types::cast::to_u64(w.pools.ships.get(target as usize).copied().unwrap_or(0).max(0))
                + aoww_types::cast::to_u64(w.pools.submarines.get(target as usize).copied().unwrap_or(0).max(0)),
        ),
        airwings: count(Count::Airwings, w.air.wings.iter().filter(|wing| wing.owner == target && wing.count > 0).count() as u64),
        counts: crate::query::intel_counts::counts(bindings, w, observer, target),
        trade_amounts,
        anti_air_reduction,
        navy_categories: crate::query::intel_counts::navy_categories(bindings, w, observer, target),
        raid_in_flight_warning: crate::query::intel_counts::raid_warning(bindings, w, observer, target),
        intel,
    })
}

/// Native operations/_documentation.md describes separate visible triggers.
/// Its fallback prose leaves the exact UI algorithm unspecified. The explicit
/// project interpretation below is tagged as an estimate in each view/JSON row:
/// low-requirement operations or half-funded networks, at most one extra agent.
pub fn operation_display_visibility(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    target: u16,
    op: &aoww_intel::data::OperationDef,
) -> Option<bool> {
    if owner == target || w.alive.get(owner as usize) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return Some(false);
    }
    if let Some(visible) = &op.visible {
        return (bindings.trigger_with_operation_countries)(w, visible, owner, target);
    }
    let threshold = w.st.intel_data.network_rules.number("INTEL_NETWORK_MIN_DEFAULT_FOR_SHOWING");
    if !threshold.is_finite() || threshold < 0.0 {
        return None;
    }
    let count = w.people.agency.get(owner as usize).and_then(Option::as_ref).filter(|a| a.created).map_or(0, |a| a.operatives.len());
    Some(
        ((op.network_strength as f64) < threshold
            || aoww_sim_intel::intel_networks::network_operation_strength_exact(w, CountryId(owner), target)
                >= op.network_strength as f64 / 2.0)
            && (op.operatives as usize) <= count.saturating_add(1),
    )
}

pub fn air_recon_rows(bindings: &crate::Bindings, w: &World, player: u16) -> Vec<ReconCountryView> {
    let hour = aoww_world::military_hour(w);
    let targets: std::collections::BTreeSet<_> = w
        .air
        .recon_intel
        .iter()
        .filter(|r| r.observer == player)
        .map(|r| r.target)
        .chain(w.air.recon_spots.iter().filter(|r| r.observer == player).map(|r| r.target))
        .chain(w.naval.air_recon_spots.iter().filter(|r| r.observer == player).map(|r| r.target))
        .collect();
    targets
        .into_iter()
        .filter(|&target| w.alive.get(target as usize) == Some(&true))
        .filter_map(|target| {
            let ships: Vec<_> = w
                .naval
                .air_recon_spots
                .iter()
                .filter(|r| {
                    r.observer == player
                        && r.target == target
                        && aoww_sim_naval_air::naval_air_recon::naval_recon_visible(w, bindings.naval_air, r, hour)
                })
                .map(|r| ReconShipView {
                    ship: r.ship,
                    zone: r.zone,
                    fleet: r.fleet,
                    observed_hour: r.observed_hour,
                    quality: aoww_sim_naval_air::naval_air_recon::naval_recon_quality(w, r, hour),
                })
                .collect();
            let mut fleets: std::collections::BTreeSet<_> = w
                .air
                .recon_spots
                .iter()
                .filter(|s| {
                    s.observer == player
                        && s.target == target
                        && s.naval
                        && aoww_sim_naval_air::air_recon::air_recon_fleet_quality(w, player, s.location) > 0.0
                })
                .map(|s| s.location)
                .collect();
            for r in &ships {
                if r.fleet != 0 && w.naval.fleet_registry.fleets.iter().any(|f| f.id == r.fleet && f.owner == target) {
                    fleets.insert(r.fleet);
                }
            }
            let row = ReconCountryView {
                appearance: country_appearance(w, target)?,
                levels: aoww_sim_naval_air::air_recon::air_recon_intel_levels(w, player, target),
                provinces: w
                    .air
                    .recon_spots
                    .iter()
                    .filter(|s| {
                        s.observer == player
                            && s.target == target
                            && !s.naval
                            && aoww_sim_naval_air::air_recon::air_recon_visible(w, player, s.location)
                    })
                    .map(|s| s.location)
                    .collect(),
                fleets: fleets.into_iter().collect(),
                ships,
            };
            (row.levels.iter().any(|&n| n > 0.0) || !row.provinces.is_empty() || !row.fleets.is_empty() || !row.ships.is_empty())
                .then_some(row)
        })
        .collect()
}

use crate::model::intel_network::idle_agency_slots;
#[cfg(any(test, feature = "test-support"))]
pub use crate::model::intel_network::idle_ready_slots;
pub use crate::model::intel_network::{
    agency_absent, agency_emblems, intelligence_network_slots, intelligence_network_view, intelligence_operation_assignment,
    intelligence_target_last_page, is_coordinated_strike_operation, operative_modifier_rows, operative_slot_upgrade, recruitment_days,
    snapshot_intelligence_target_allowed,
};
pub fn intelligence_quiet_network_command(w: &World, owner: u16, target: u16) -> Result<Command, String> {
    crate::model::intel_network::intelligence_quiet_network_command(w, owner, target)
        .map_err(|err| aoww_commands::CommandError::from(err).to_string())
}
pub fn intelligence_network_command(w: &World, owner: u16, target: u16, state: u16) -> Result<Command, String> {
    crate::model::intel_network::intelligence_network_command(w, owner, target, state)
        .map_err(|err| aoww_commands::CommandError::from(err).to_string())
}
pub fn intelligence_operation_command(
    bindings: &crate::Bindings,
    w: &World,
    snap: &Snapshot,
    owner: u16,
    target: u16,
    operation: usize,
) -> Result<aoww_commands::Command, String> {
    let operatives = intelligence_operation_assignment(w, snap, owner, operation);
    (bindings.can_prepare_operation)(w, CountryId(owner), operation, target, &operatives)?;
    Ok(aoww_commands::Command::Intelligence(aoww_commands::IntelligenceCommand::PrepareOperation {
        owner: CountryId(owner),
        operation,
        target,
        operatives,
    }))
}

pub fn intelligence_cancel_command(w: &World, owner: u16, target: u16, operation: usize) -> Result<aoww_commands::Command, String> {
    aoww_sim_intel::agency::can_cancel_operation(w, CountryId(owner), operation, target).map_err(aoww_commands::CommandError::from)?;
    Ok(aoww_commands::Command::Intelligence(aoww_commands::IntelligenceCommand::CancelOperation {
        owner: CountryId(owner),
        operation,
        target,
    }))
}

pub fn operative_recruit_command(w: &World, owner: u16, slot: u8) -> Result<aoww_commands::Command, String> {
    aoww_sim_intel::agency::can_recruit_operative(w, CountryId(owner), slot).map_err(aoww_commands::CommandError::from)?;
    Ok(aoww_commands::Command::Intelligence(aoww_commands::IntelligenceCommand::RecruitOperative { owner: CountryId(owner), slot }))
}
pub fn operative_hire_command(bindings: &crate::Bindings, w: &World, owner: u16, candidate: u64) -> Result<aoww_commands::Command, String> {
    (bindings.can_recruit_candidate)(w, CountryId(owner), candidate)?;
    Ok(aoww_commands::Command::Intelligence(aoww_commands::IntelligenceCommand::RecruitCandidate { owner: CountryId(owner), candidate }))
}
pub fn operative_retire_command(w: &World, owner: u16, slot: u8) -> Result<aoww_commands::Command, String> {
    aoww_sim_intel::agency::can_retire_operative(w, CountryId(owner), slot).map_err(aoww_commands::CommandError::from)?;
    Ok(aoww_commands::Command::Intelligence(aoww_commands::IntelligenceCommand::RetireOperative { owner: CountryId(owner), slot }))
}

pub fn candidate_name(w: &World, owner: u16, id: u64) -> String {
    w.intel
        .recruitment
        .pool()
        .get_candidate(owner, aoww_operatives::operative_recruitment_pool::CandidateId(id))
        .and_then(|k| k.spec.name.as_ref().cloned())
        .unwrap_or_default()
}

pub fn intelligence_panel(bindings: &crate::Bindings, w: &World, snap: &Snapshot, player: u16, target: Option<u16>) -> IntelligenceView {
    let intel = &w.st.intel_data;
    let agency = snap.agencies.get(player as usize).and_then(Option::as_ref);
    let tag = w.st.tags.get(player as usize).cloned().unwrap_or_default();
    let def = agency.map(|a| a.def as usize).or_else(|| intel.default_by_tag.get(&tag).copied()).and_then(|i| intel.agencies.get(i));
    let free = aoww_sim_economy::trade::free_civ_factories(w, bindings.economy, player);
    let cap = aoww_sim_intel::operative_recruitment::operative_slot_capacity(w, player);
    let recruiting = w.intel.recruitment.in_flight_records(player);
    let mut recruitment_context = aoww_sim_intel::operative_recruitment::recruitment_context(w, player);
    recruitment_context.occupied_slots.extend(w.intel.recruitment.in_flight_slots(player));
    let slot_idx = intel.upgrades.iter().position(|u| u.id == "upgrade_training_centers");
    let slot_upgraded = agency.is_some_and(|a| a.upgrades.iter().any(|(u, n)| slot_idx == Some(*u as usize) && *n > 0));
    let slot_upgrade_factories = slot_idx.and_then(|i| intel.upgrades.get(i)).map_or(0, |u| u.factories_per_day.max(0) as i64);
    let recruiting_rows = &recruiting;
    let slots: std::collections::BTreeSet<u8> = (0..cap.min(256))
        .map(|s| aoww_types::cast::to_u8(s))
        .chain(agency.into_iter().flat_map(|a| a.operatives.iter().map(|o| o.slot)))
        .chain(recruiting.iter().map(|p| p.slot))
        .collect();
    let operative_slots = &slots;
    let operatives = agency
        .into_iter()
        .flat_map(|a| {
            operative_slots.iter().copied().map(move |slot| {
                let operative = a.operatives.iter().find(|o| o.slot == slot);
                let busy = a.operations.iter().find(|op| op.operatives.contains(&slot));
                let named = recruiting_rows.iter().find(|p| p.slot == slot);
                let status = match (operative, busy) {
                    (None, _) => match named {
                        Some(p) => OperativeStatus::Recruiting {
                            name: p.spec.name.as_ref().cloned().unwrap_or_else(|| "?".into()),
                            days_left: p.days_left,
                        },
                        None => OperativeStatus::Empty,
                    },
                    (Some(o), _) if o.captured.is_some() => {
                        OperativeStatus::Captured { captor: o.captured.and_then(|c| country_appearance(w, c)), days_left: o.days_left }
                    }
                    (Some(o), _) if !o.ready => OperativeStatus::Training(o.days_left),
                    (Some(_), Some(op)) if op.def == u16::MAX => OperativeStatus::Network,
                    (Some(_), Some(op)) => {
                        OperativeStatus::Operation(intel.operations.get(op.def as usize).map(|d| d.id.clone()).unwrap_or_default())
                    }
                    (Some(_), None) => aoww_sim_intel::operative_missions::operative_assigned_mission(w, CountryId(player), slot).map_or(
                        OperativeStatus::Ready,
                        |(key, target, anchor)| OperativeStatus::Mission { key: key.into(), target, anchor },
                    ),
                };
                OperativeView {
                    slot,
                    name: operative
                        .and_then(|o| aoww_sim_intel::operative_recruitment::operative_name(w, CountryId(player), o))
                        .map(str::to_owned),
                    status,
                    can_recruit: aoww_sim_intel::agency::can_recruit_operative(w, CountryId(player), slot).is_ok(),
                    can_retire: aoww_sim_intel::agency::can_retire_operative(w, CountryId(player), slot).is_ok(),
                    traits: aoww_sim_intel::operative_lifecycle::operative_traits(w, CountryId(player), slot),
                    nationalities: aoww_sim_intel::operative_lifecycle::operative_nationalities(w, CountryId(player), slot),
                    effects: operative_modifier_rows(w, &aoww_sim_intel::operative_lifecycle::operative_traits(w, CountryId(player), slot)),
                    diagnostics: intel.operative_trait_diagnostics(&aoww_sim_intel::operative_lifecycle::operative_traits(
                        w,
                        CountryId(player),
                        slot,
                    )),
                    xp_milli: aoww_sim_intel::operative_lifecycle::operative_progress(w, CountryId(player), slot).map_or(0, |p| p.xp_milli),
                    skill_level: aoww_sim_intel::operative_recruitment::operative_skill_level(w, CountryId(player), slot),
                    trait_progress: aoww_sim_intel::operative_lifecycle::operative_progress(w, CountryId(player), slot)
                        .into_iter()
                        .flat_map(|p| &p.trait_xp)
                        .filter_map(|p| {
                            intel
                                .operative_traits
                                .get(&p.trait_id)
                                .and_then(|t| t.cost_milli)
                                .map(|cost| (p.trait_id.clone(), p.xp_milli, cost))
                        })
                        .collect(),
                    refresh_days: w
                        .intel
                        .operative_lifecycle
                        .refresh
                        .iter()
                        .find(|r| r.owner == player && r.slot == slot)
                        .map(|r| r.days_left),
                }
            })
        })
        .collect();
    let candidates = w
        .intel
        .recruitment
        .pool()
        .list_candidates(player)
        .into_iter()
        .map(|k| OperativeCandidateView {
            id: k.id.0,
            name: k.spec.name.as_ref().cloned().unwrap_or_else(|| "?".into()),
            traits: k.spec.traits.as_ref().cloned().unwrap_or_default(),
            can_hire: w.intel.recruitment.pool().preview_recruit(player, k.id, &recruitment_context).is_ok(),
            recruitment_days: if aoww_sim_intel::operative_lifecycle::generated_operative_candidate(w, CountryId(player), k.id.0) {
                0
            } else {
                w.st.defines.operative_recruitment_days
            },
            nationalities: k.spec.nationalities.as_ref().cloned().unwrap_or_default(),
            effects: operative_modifier_rows(w, k.spec.traits.as_ref().map(Vec::as_slice).unwrap_or_default()),
            diagnostics: intel.operative_trait_diagnostics(k.spec.traits.as_ref().map(Vec::as_slice).unwrap_or_default()),
        })
        .collect();
    let operative_deaths = w
        .intel
        .operative_lifecycle
        .deaths
        .iter()
        .filter(|d| d.owner == player)
        .rev()
        .map(|d| OperativeDeathView {
            name: d
                .identity
                .and_then(|id| w.intel.recruitment.get_delivered(player, aoww_operatives::operative_recruitment_runtime::OperativeId(id)))
                .and_then(|id| id.spec.name.as_ref())
                .cloned(),
            slot: d.slot,
            captor: country_appearance(w, d.captor),
            date: aoww_world::date_of(d.day),
            suicide: d.cause == 1,
        })
        .collect();
    let target = target.filter(|&t| (t as usize) < w.st.tags.len() && t != player);
    let crypto_target = target.filter(|&t| w.alive.get(t as usize) == Some(&true));
    let idle = agency
        .map(idle_agency_slots)
        .unwrap_or_default()
        .into_iter()
        .filter(|&slot| !aoww_sim_intel::operative_missions::operative_mission_busy(w, CountryId(player), slot))
        .collect::<Vec<_>>();
    let network_details = target.and_then(|t| intelligence_network_view(w, player, t));
    let network = network_details.as_ref().map_or(0, |n| n.strength);
    let network_posted = agency.is_some_and(|a| a.operations.iter().any(|op| op.def == u16::MAX && Some(op.target) == target));
    let operations = target
        .into_iter()
        .flat_map(|t| {
            intel
                .operations
                .iter()
                .enumerate()
                .filter(|(_, op)| aoww_intel::data::supported(&op.id))
                .filter(move |(index, op)| {
                    // A running operation keeps its cancel entry even if its
                    // current display conditions have become false/unknown.
                    agency.is_some_and(|a| a.operations.iter().any(|r| r.def == aoww_types::cast::to_u16(*index) && r.target == t))
                        || op.id == "operation_coordinated_strike"
                            && w.intel.effects.strikes.iter().any(|r| r.owner == player && r.target == t)
                        || operation_display_visibility(bindings, w, player, t, op) == Some(true)
                })
                .map(move |(index, op)| {
                    let operative_slots = agency
                        .and_then(|a| {
                            a.operations.iter().find(|active| active.def == aoww_types::cast::to_u16(index) && active.target == t)
                        })
                        .map(|active| active.operatives.clone())
                        .unwrap_or_else(|| {
                            agency
                                .map(idle_agency_slots)
                                .unwrap_or_default()
                                .into_iter()
                                .filter(|&slot| !aoww_sim_intel::operative_missions::operative_mission_busy(w, CountryId(player), slot))
                                .take(op.operatives as usize)
                                .collect()
                        });
                    let preview = aoww_world::types::RunningOperation {
                        def: aoww_types::cast::to_u16(index),
                        target: t,
                        days_left: op.days,
                        operatives: operative_slots.clone(),
                    };
                    let (risk_chance, extra_chance) =
                        aoww_sim_intel::operative_recruitment::operative_operation_chances(w, CountryId(player), &preview, op);
                    let reason = (bindings.can_prepare_operation)(w, CountryId(player), index, t, &operative_slots)
                        .err()
                        .map(|error| error.to_string());
                    let preparation = aoww_sim_intel::intel_preparation::intel_preparation_preview(
                        bindings.intel,
                        w,
                        CountryId(player),
                        aoww_types::cast::to_u16(index),
                        t,
                        &operative_slots,
                    );
                    let preparation_error = preparation.as_ref().err().cloned();
                    let preparation = preparation.ok().map(|p| IntelligencePreparationView {
                        factor: p.factor,
                        phases: p.phases,
                        equipment: p.equipment,
                        factory_work: p.factory_work,
                        allocated_factories: p.allocated_factories,
                        started: p.started,
                        legacy_paid: p.legacy_paid,
                        refund_all_on_cancel: p.refund_all_on_cancel,
                        coup_ideology: p.coup_ideology,
                        coup_state: p.coup_state,
                    });
                    let days_left = agency
                        .and_then(|a| {
                            a.operations.iter().find(|active| active.def == aoww_types::cast::to_u16(index) && active.target == t)
                        })
                        .map(|active| active.days_left);
                    let blocker = op
                        .required_tokens
                        .iter()
                        .find(|token| !aoww_sim_intel::intel_networks::has_operation_token(w, CountryId(player), t, token))
                        .map(|token| OperationBlocker::Token(token.clone()))
                        .or_else(|| {
                            op.forbidden_tokens
                                .iter()
                                .find(|token| aoww_sim_intel::intel_networks::has_operation_token(w, CountryId(player), t, token))
                                .map(|token| OperationBlocker::AlreadyToken(token.clone()))
                        })
                        .or_else(|| {
                            (aoww_intel::data::needs_resistance(&op.id) && aoww_world::inspection::resisting_state(w, t).is_none())
                                .then_some(OperationBlocker::Resistance)
                        });
                    IntelligenceOperationView {
                        index,
                        key: op.id.clone(),
                        icon: op.icon.clone(),
                        network_required: op.network_strength,
                        visibility_rule: if op.visible.is_some() { "native_trigger" } else { "documented_default_estimate" },
                        operatives_required: op.operatives,
                        risk_chance,
                        extra_chance,
                        operative_slots,
                        can_cancel: aoww_sim_intel::agency::can_cancel_operation(w, CountryId(player), index, t).is_ok(),
                        reason: reason.clone(),
                        days: op.days,
                        days_left,
                        can_prepare: reason.is_none(),
                        blocker,
                        preparation,
                        preparation_error,
                    }
                })
        })
        .collect();
    let cipher = crypto_target.map(|t| {
        let progress = w.people.agency.get(player as usize).and_then(Option::as_ref).and_then(|a| a.ciphers.iter().find(|p| p.target == t));
        let threshold = aoww_sim_intel::cryptology::cipher_strength(w, t).saturating_mul(2);
        let points = progress.map_or(0, |p| p.points).min(threshold);
        let power = aoww_types::cast::f32_to_u64(
            (aoww_sim_intel::cryptology::agency_modifier(w, CountryId(player), "decryption_power")
                * (1.0 + aoww_sim_intel::cryptology::agency_modifier(w, CountryId(player), "decryption_factor")).max(0.0))
            .max(0.0)
            .round(),
        );
        CipherView {
            points,
            threshold,
            daily_half_points: power.saturating_mul(if w.wars.at_war(player, t) { 2 } else { 1 }),
            active_days: progress.map_or(0, |p| p.active_days),
            working: progress.is_some_and(|p| p.working),
            allowed: ["start", "stop", "activate"].map(|action| {
                aoww_sim_intel::cryptology::can_cipher_command(w, CountryId(player), t, action)
                    .map_err(aoww_commands::CommandError::from)
                    .is_ok()
                    && match action {
                        "start" => !progress.is_some_and(|p| p.working || p.active_days > 0) && points < threshold,
                        "stop" => progress.is_some_and(|p| p.working),
                        _ => true,
                    }
            }),
        }
    });
    let crypto_agency = w.people.agency.get(player as usize).and_then(Option::as_ref).filter(|a| a.created);
    let crypto_upgrades = intel
        .upgrades
        .iter()
        .enumerate()
        .filter(|(_, u)| {
            u.level_modifiers.iter().any(|m| {
                m.keys().any(|key| {
                    matches!(key.as_str(), "crypto_department_enabled" | "crypto_strength" | "decryption_power" | "decryption_factor")
                })
            })
        })
        .map(|(index, upgrade)| {
            let level = crypto_agency.and_then(|a| a.upgrades.iter().find(|(u, _)| *u as usize == index)).map_or(0, |(_, n)| *n as usize);
            CryptoUpgradeView {
                index,
                key: upgrade.id.clone(),
                level,
                levels: upgrade.new_operative_slots.len(),
                enabled: crypto_agency.is_some_and(|a| a.building.is_none())
                    && level < upgrade.new_operative_slots.len()
                    && free >= upgrade.factories_per_day.max(0) as i64
                    && upgrade.available.as_ref().is_none_or(|s| (bindings.trigger)(w, s, player) == Some(true)),
            }
        })
        .collect();
    let mut ordered = Vec::<u16>::new();
    let mut add = |c: u16| {
        if c != player && snap.country_alive.get(c as usize).copied().unwrap_or(false) && !ordered.contains(&c) {
            ordered.push(c);
        }
    };
    for (p, &controller) in snap.controller.iter().enumerate() {
        if snap.occupied_from.get(p).copied().unwrap_or(NONE) != NONE {
            add(controller);
        }
    }
    for (c, &major) in w.st.major.iter().enumerate() {
        if major {
            add(aoww_types::cast::to_u16(c));
        }
    }
    for c in 0..snap.country_alive.len() {
        add(aoww_types::cast::to_u16(c));
    }
    IntelligenceView {
        coordinated_strike: target.and_then(|target| coordinated_strike_view(bindings, w, snap, player, target)),
        coordination: intelligence_coordination(w, player),
        recon: air_recon_rows(bindings, w, player),
        country_intel: target.and_then(|t| country_intel_row(bindings, w, player, t)),
        foreign_research: target.and_then(|t| crate::query::client::foreign_research_intel(bindings, w, player, t)),
        agency_name: def.and_then(|d| d.names.first()).cloned(),
        agency_picture: aoww_sim_intel::intelligence_coordination::agency_emblem(w, CountryId(player))
            .map(str::to_owned)
            .or_else(|| def.map(|d| d.picture.clone()).filter(|s| !s.is_empty())),
        agency_status: match agency {
            None => AgencyStatus::Absent,
            Some(a) if !a.created => AgencyStatus::Creating(a.creation_days),
            Some(_) => AgencyStatus::Created,
        },
        free_factories: free,
        creation_factories: w.st.defines.agency_creation_factories as i64,
        creation_days: w.st.defines.agency_creation_days,
        can_create: (bindings.can_create_agency)(w, CountryId(player)).is_ok(),
        operative_count: agency.map_or(0, |a| a.operatives.len()),
        operative_capacity: cap,
        recruitment_days: w.st.defines.operative_recruitment_days,
        slot_upgrade: slot_idx,
        slot_upgraded,
        slot_upgrade_factories,
        slot_upgrade_allowed: !slot_upgraded && slot_idx.is_some() && free >= slot_upgrade_factories,
        upgrade_days: w.st.defines.agency_upgrade_days,
        upgrading_days: agency.and_then(|a| a.building).map(|(_, d)| d),
        operatives,
        candidates,
        operative_deaths,
        target: target.and_then(|t| country_appearance(w, t)),
        crypto_target: crypto_target.and_then(|t| country_appearance(w, t)),
        targets: ordered.into_iter().filter_map(|t| country_appearance(w, t)).collect(),
        idle_operatives: idle.len(),
        network,
        network_details,
        network_posted,
        can_assign_network: target.is_some_and(|t| {
            !intelligence_network_slots(w, player, t).is_empty()
                && (0..w.st.states.len())
                    .any(|s| aoww_sim_intel::intel_networks::network_anchor_eligible(w, CountryId(player), t, aoww_types::cast::to_u16(s)))
        }),
        operations,
        crypto_upgrading_days: crypto_agency.and_then(|a| a.building).map(|(_, d)| d),
        crypto_department: aoww_sim_intel::cryptology::agency_modifier(w, CountryId(player), "crypto_department_enabled") > 0.0,
        cipher,
        crypto_upgrades,
    }
}

pub fn cipher_command_allowed(w: &World, owner: u16, target: u16, action: aoww_sim_intel::cryptology::CipherAction) -> bool {
    aoww_sim_intel::cryptology::can_cipher_command(w, CountryId(owner), target, action.as_str())
        .map_err(aoww_commands::CommandError::from)
        .is_ok()
}

pub fn coordinated_strike_view(
    bindings: &crate::Bindings,
    w: &World,
    snap: &Snapshot,
    owner: u16,
    target: u16,
) -> Option<CoordinatedStrikeView> {
    let operation = w.st.intel_data.operations.iter().position(|d| d.id == "operation_coordinated_strike")?;
    let slots = intelligence_operation_assignment(w, snap, owner, operation);
    let mut choices = w
        .air
        .wings
        .iter()
        .filter(|wing| {
            wing.owner == owner
                && matches!(wing.mission, aoww_world::types::AirMission::PortStrike | aoww_world::types::AirMission::NavalStrike)
        })
        .filter_map(|wing| {
            let region = wing.target_zone?;
            Some(CoordinatedStrikeChoiceView {
                region,
                wing: wing.id,
                mission: u8::from(wing.mission == aoww_world::types::AirMission::NavalStrike),
                planes: wing.count,
                reason: aoww_sim_intel::intel_operation_effects::can_prepare_coordinated_strike(
                    bindings.intel,
                    w,
                    CountryId(owner),
                    operation,
                    target,
                    &slots,
                    region,
                    wing.id,
                    wing.mission,
                )
                .map_err(aoww_commands::CommandError::from)
                .err()
                .map(|error| error.to_string()),
            })
        })
        .collect::<Vec<_>>();
    choices.sort_by_key(|r| (r.region, r.mission, r.wing));
    let results = w
        .intel
        .effects
        .strikes
        .iter()
        .rev()
        .filter(|r| r.owner == owner && r.target == target)
        .map(|r| CoordinatedStrikeResultView {
            region: r.strategic_region,
            wing: r.wing,
            mission: r.mission,
            remaining: r.remaining,
            attacks: r.attacks.len(),
            fuel_micro: r.attacks.iter().map(|r| r.fuel_micro).fold(0, u64::saturating_add),
            hull_damage: r.attacks.iter().map(|r| r.hull_damage).sum(),
            status: if !r.failure.is_empty() {
                3
            } else if r.finished {
                2
            } else if r.launched {
                1
            } else {
                0
            },
            failure: r.failure.clone(),
        })
        .collect();
    Some(CoordinatedStrikeView { operation, choices, results })
}
pub fn intelligence_coordinated_strike_command(
    bindings: &crate::Bindings,
    w: &World,
    snap: &Snapshot,
    owner: u16,
    target: u16,
    operation: usize,
    region: u16,
    wing: u32,
    mission: u8,
) -> Result<Command, String> {
    let order = match mission {
        0 => aoww_world::types::AirMission::PortStrike,
        1 => aoww_world::types::AirMission::NavalStrike,
        _ => return Err("select port strike or naval strike".into()),
    };
    let operatives = intelligence_operation_assignment(w, snap, owner, operation);
    aoww_sim_intel::intel_operation_effects::can_prepare_coordinated_strike(
        bindings.intel,
        w,
        CountryId(owner),
        operation,
        target,
        &operatives,
        region,
        wing,
        order,
    )
    .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Intelligence(aoww_commands::IntelligenceCommand::PrepareCoordinatedStrike {
        owner: CountryId(owner),
        operation,
        target,
        operatives,
        strategic_region: region,
        wing,
        mission: order,
    }))
}

/// All eligibility errors originate from the command's core preflight.
pub fn intelligence_coordination(w: &World, owner: u16) -> crate::view::government::IntelligenceCoordinationView {
    use crate::view::government::{IntelligenceCoordinationView, SpymasterCandidateView};
    let leader = w.diplomacy.factions.leader.get(owner as usize).copied().flatten();
    let name = |c: u16| w.st.tags.get(c as usize).cloned().unwrap_or_default();
    let candidates = (0..w.st.n_countries)
        .filter(|&c| leader.is_some() && w.diplomacy.factions.leader.get(c) == Some(&leader) && w.alive.get(c) == Some(&true))
        .map(|c| {
            let country = aoww_types::cast::to_u16(c);
            let reason = aoww_sim_intel::intelligence_coordination::can_set_spymaster(w, CountryId(owner), CountryId(country))
                .map_err(aoww_commands::CommandError::from)
                .err()
                .map(|error| error.to_string());
            SpymasterCandidateView {
                country,
                name: name(country),
                upgrades: w.people.agency.get(c).and_then(Option::as_ref).map_or(0, |a| a.upgrades.iter().map(|(_, n)| *n as u32).sum()),
                available: reason.is_none(),
                reason,
            }
        })
        .collect();
    let (pp_cost, initiative_cost) =
        aoww_sim_intel::intelligence_coordination::spymaster_cost(w).map_or((None, None), |(p, i)| (Some(p), Some(i)));
    IntelligenceCoordinationView {
        spymaster: aoww_sim_intel::intelligence_coordination::faction_spymaster(w, owner),
        spymaster_name: aoww_sim_intel::intelligence_coordination::faction_spymaster(w, owner).map(name),
        cooldown_days: aoww_sim_intel::intelligence_coordination::spymaster_cooldown_left(w, owner),
        bonus_slots: aoww_sim_intel::intelligence_coordination::spymaster_extra_slots(w, CountryId(owner)),
        pp_cost,
        initiative_cost,
        candidates,
        emblems: aoww_sim_intel::intelligence_coordination::agency_emblems(w),
        selected_emblem: aoww_sim_intel::intelligence_coordination::agency_emblem(w, CountryId(owner)).map(str::to_owned),
        emblem_editable: w.people.agency.get(owner as usize).and_then(Option::as_ref).is_some_and(|a| a.created),
        share_plans: aoww_sim_intel::intelligence_coordination::plans_shared(w, CountryId(owner)),
        show_allied_plans: aoww_sim_intel::intelligence_coordination::allied_plans_visible(w, CountryId(owner)),
        shared_plan_count: crate::query::app::visible_battle_plan_lines(w, owner).iter().filter(|(c, _)| *c != owner).count(),
    }
}
pub fn intelligence_coordination_command(w: &World, owner: u16, command: aoww_commands::Command) -> Result<aoww_commands::Command, String> {
    use aoww_commands::Command;
    match &command {
        Command::Operations(aoww_commands::OperationsCommand::SetSpymaster { owner: CountryId(c), country }) if *c == owner => {
            aoww_sim_intel::intelligence_coordination::can_set_spymaster(w, CountryId(owner), CountryId(*country))
                .map_err(aoww_commands::CommandError::from)?
        }
        Command::Operations(aoww_commands::OperationsCommand::SetAgencyEmblem { owner: CountryId(c), picture }) if *c == owner => {
            aoww_sim_intel::intelligence_coordination::can_set_agency_emblem(w, CountryId(owner), picture)
                .map_err(aoww_commands::CommandError::from)?
        }
        Command::Operations(aoww_commands::OperationsCommand::SetPlanSharing { owner: CountryId(c), enabled }) if *c == owner => {
            aoww_sim_intel::intelligence_coordination::can_set_plan_sharing(w, CountryId(owner), *enabled)
                .map_err(aoww_commands::CommandError::from)?
        }
        Command::Operations(aoww_commands::OperationsCommand::SetAlliedPlansVisible { owner: CountryId(c), enabled }) if *c == owner => {
            aoww_sim_intel::intelligence_coordination::can_set_allied_plans_visible(w, CountryId(owner), *enabled)
                .map_err(aoww_commands::CommandError::from)?
        }
        _ => return Err("invalid intelligence coordination command owner or kind".into()),
    };
    Ok(command)
}
