//! Daily intelligence and resistance queries.
use super::{Agency, BTreeSet, HashMap, ResearchBonus, RunningOperation, World};
use crate::country_ai::diplomacy_war::player_declare;
use crate::sim::CountryId;
use crate::sim::intel_host::CORE_INTEL_HOST;
use crate::sim::intel_networks::complete_operation_tokens;
use crate::sim::intel_networks::tick_intel_networks;
use crate::sim::intel_operation_effects::cancel_coordinated_selection;
use crate::sim::intel_operation_effects::grant_cipher_intel;
use crate::sim::intel_operation_effects::intel_effect_completion;
use crate::sim::intel_operation_effects::launch_coordinated_strike;
use crate::sim::intel_operation_effects::reconcile_coordinated_selections;
use crate::sim::intel_preparation::finish_intel_preparation;
use crate::sim::intel_preparation::tick_intel_preparation;
use crate::sim::intelligence_coup::execute_intelligence_coup;
use crate::sim::operative_events::operative_operation_completed;
use crate::sim::operative_events::operative_operation_detected;
use crate::sim::operative_lifecycle::complete_operative_experience;
use crate::sim::operative_lifecycle::tick_operative_candidates;
use crate::sim::operative_lifecycle::tick_operative_captivity;
use crate::sim::operative_lifecycle::tick_operative_mission_experience;
use crate::sim::operative_missions::tick_operative_missions;
use crate::sim::operative_recruitment::operative_operation_reward_factor;
use aoww_sim_intel::agency;

/// One day of intelligence: creation, upgrades and recruitment tick
/// down; a prepared operation ticks toward its execution, and executing
/// it lands its effect — the resistance-contacts chain grants its token,
/// the boost operation raises the target's resistance.
pub(super) fn tick_intel(w: &mut World) {
    reconcile_coordinated_selections(w);
    let intel = std::sync::Arc::clone(&w.st.intel_data);
    let creation_days = w.st.defines.agency_creation_days;
    let upgrade_days_of = agency::upgrade_durations(w);
    for c in 0..w.people.agency.len() {
        if w.alive.get(c) == Some(&true) {
            tick_operative_captivity(w, CountryId(aoww_types::cast::to_u16(c)));
            tick_operative_candidates(w, CountryId(aoww_types::cast::to_u16(c)));
        }
    }
    // The resisting state each operation target holds, read once.
    let mut targets: Vec<u16> = w.people.agency.iter().flatten().flat_map(|a| a.operations.iter().map(|op| op.target)).collect();
    targets.sort_unstable();
    targets.dedup();
    let resisting: HashMap<u16, Option<usize>> = targets.into_iter().map(|t| (t, resisting_state(w, t))).collect();
    let mut declare: Vec<(u16, RunningOperation)> = Vec::new();
    for c in 0..w.people.agency.len() {
        if !w.alive.get(c).copied().unwrap_or(false) {
            continue;
        }
        let upgrade_days = upgrade_days_of.get(c).copied().unwrap_or(u16::MAX);
        if !agency::advance_agency(&CORE_INTEL_HOST, w, c, creation_days, upgrade_days) {
            continue;
        }
        tick_operative_mission_experience(w, CountryId(aoww_types::cast::to_u16(c)));
        tick_intel_preparation(w, CountryId(aoww_types::cast::to_u16(c)));
        if w.people.agency.get(c).and_then(Option::as_ref).is_none_or(|a| a.operations.is_empty()) {
            continue;
        }
        let prepared: BTreeSet<_> = w
            .people
            .agency
            .get(c)
            .and_then(Option::as_ref)
            .into_iter()
            .flat_map(|a| &a.operations)
            .filter(|op| {
                crate::sim::intel_preparation::intel_operation_is_prepared(w, CountryId(aoww_types::cast::to_u16(c)), op.def, op.target)
            })
            .map(|op| (op.def, op.target))
            .collect();
        let chances: Vec<_> = w
            .people
            .agency
            .get(c)
            .and_then(Option::as_ref)
            .into_iter()
            .flat_map(|a| &a.operations)
            .filter_map(|op| {
                intel.operations.get(op.def as usize).map(|def| {
                    (
                        (op.def, op.target),
                        (
                            crate::sim::operative_recruitment::operative_operation_chances(
                                w,
                                CountryId(aoww_types::cast::to_u16(c)),
                                op,
                                def,
                            ),
                            operative_operation_reward_factor(w, CountryId(aoww_types::cast::to_u16(c)), op, "target_sabotage_factor"),
                            operative_operation_reward_factor(w, CountryId(aoww_types::cast::to_u16(c)), op, "boost_resistance_factor"),
                        ),
                    )
                })
            })
            .collect();
        let selections: Vec<_> = w
            .intel
            .preparation
            .bills
            .iter()
            .filter(|b| b.owner == aoww_types::cast::to_u16(c))
            .map(|b| ((b.def, b.target), b.coup_state.and_then(|s| w.st.states.get(s as usize)).map(|s| s.id)))
            .collect();
        let completion_ids = w
            .people
            .agency
            .get(c)
            .and_then(Option::as_ref)
            .into_iter()
            .flat_map(|a| &a.operations)
            .map(|op| ((op.def, op.target), intel_effect_completion(w, CountryId(aoww_types::cast::to_u16(c)), op.def, op.target)))
            .collect::<Vec<_>>();
        let Some(a) = w.people.agency.get_mut(c).and_then(Option::as_mut) else { continue };
        // Geographic networks tick through their real posted anchors below.
        let mut completed = Vec::new();
        let mut executed = Vec::new();
        let mut detected = Vec::new();
        let mut collaboration_awards = Vec::new();
        let mut cipher_awards = Vec::new();
        a.operations.retain_mut(|op| {
            if op.def == u16::MAX {
                return true;
            }
            let Some(def) = intel.operations.get(op.def as usize) else {
                return false;
            };
            if !prepared.contains(&(op.def, op.target)) {
                return true;
            }
            op.days_left = op.days_left.saturating_sub(1);
            if op.days_left > 0 {
                return true;
            }
            // A detected operation follows the native operative on_action
            // after the agency borrow ends; its script chooses the outcome.
            let owner = CountryId(aoww_types::cast::to_u16(c));
            let roll = operation_roll(w.day, OperationRoll::Risk, op.def, op.target, owner);
            let ((risk, bonus), sabotage_factor, resistance_factor) = chances
                .iter()
                .find(|(key, _)| *key == (op.def, op.target))
                .map_or(((def.risk_chance, def.extra_chance), 1.0, 1.0), |(_, values)| *values);
            executed.push(op.clone());
            if roll < risk as f64 {
                detected.push(op.clone());
                return false;
            }
            // The outcome the data defines: tokens used up and granted, then
            // what the operation does in the world.
            completed.push(op.clone());
            let extra = operation_roll(w.day, OperationRoll::Extra, op.def, op.target, owner) < bonus as f64;
            let held_resisting = resisting.get(&op.target).copied().flatten();
            match def.id.as_str() {
                "operation_boost_resistance" => {
                    // A state the target holds that resists gets easier to
                    // stir: +10 percentage points of target, and a quarter
                    // of the time (`outcome_extra_chance`) 20 more.
                    // Stored in hundredths of a percentage point.
                    if let Some(i) = held_resisting
                        && let Some(boost) = w.occupation.state_resistance_boost.get_mut(i)
                    {
                        let add = aoww_types::cast::f64_to_u16(
                            ((if extra { 3000.0 } else { 1000.0 }) * resistance_factor).round().clamp(0.0, 10_000.0),
                        );
                        *boost = boost.saturating_add(add).min(10_000);
                    }
                }
                "operation_infiltrate_civilian" => {
                    // The bonus outcome pays 25 political power.
                    if extra && let Some(pp) = w.politics.political_power.get_mut(c) {
                        *pp += 2500;
                    }
                }
                // The data raises the target's `targeted_sabotage_industry`
                // by 5 (8 more on the bonus outcome); its resistance
                // activity then hits industry harder and more often
                // (see `tick_resistance_activity`).
                "operation_targeted_sabotage_industry"
                | "operation_targeted_sabotage_infrastructure"
                | "operation_targeted_sabotage_resources"
                    if resisting.get(&op.target).is_some_and(|s| s.is_some()) =>
                {
                    let add = (if extra { 13.0 } else { 5.0 }) * sabotage_factor;
                    let var = def.id.replace("operation_", "");
                    if let Some(vars) = w.script_vars.country_vars.get_mut(op.target as usize) {
                        *vars.entry(var).or_default() += add;
                    }
                }
                // The thief gets a triple-speed bonus for one technology the
                // target has researched and the thief has not.
                id if id.starts_with("operation_steal_tech_") => {
                    let folders = crate::intelligence::stolen_folders(id);
                    let target_res = w.research.researched.get(op.target as usize);
                    let thief_res = w.research.researched.get(c);
                    let known: Vec<usize> =
                        w.st.tech
                            .techs
                            .iter()
                            .enumerate()
                            .filter(|&(t, tech)| {
                                folders.contains(&tech.folder.as_str())
                                    && target_res.and_then(|r| r.get(t)).copied().unwrap_or(false)
                                    && !thief_res.and_then(|r| r.get(t)).copied().unwrap_or(false)
                            })
                            .map(|(t, _)| t)
                            .collect();
                    if !known.is_empty() {
                        let pick = aoww_types::cast::f64_to_usize(
                            operation_roll(w.day, OperationRoll::StolenTech, op.def, op.target, owner) * known.len() as f64,
                        );
                        if let Some(tech) = known.get(pick.min(known.len() - 1)).and_then(|&t| w.st.tech.techs.get(t))
                            && let Some(bonuses) = w.research.research_bonuses.get_mut(c)
                        {
                            bonuses.push(ResearchBonus {
                                bonus: 3.0,
                                uses: 1,
                                technologies: vec![tech.id.clone()],
                                categories: Vec::new(),
                            });
                        }
                    }
                }
                // Collaboration: 30 points, 45 on the bonus outcome; at the
                // target's capitulation it eases the surrender and the compliance.
                "operation_collaboration_government" => collaboration_awards.push((op.target, if extra { 45_000 } else { 30_000 })),
                // The strike declares the war its war goal allows (the data's
                // extra attacks use the selected paid physical air mission).
                "operation_coordinated_strike" => declare.push((aoww_types::cast::to_u16(c), op.clone())),
                // Cipher-breaking: 30 points, 50 on the bonus outcome (the
                // native weighted extra tree also grants direct intelligence receipts).
                "operation_capture_cipher" => {
                    let result = if extra {
                        super::intel_operation_effects::cipher_extra(def, w.day, CountryId(aoww_types::cast::to_u16(c)), op.target)
                    } else {
                        Some((0.3, [0.0; 4]))
                    };
                    if let Some((ratio, levels)) = result {
                        Agency::add_ratio(&mut a.decryption, op.target, ratio);
                        cipher_awards.push((
                            op.clone(),
                            completion_ids.iter().find(|(key, _)| *key == (op.def, op.target)).map_or(0, |(_, id)| *id),
                            levels,
                        ));
                    } else {
                        crate::script::audit_unsupported("effect", "capture_cipher_extra_outcome");
                    }
                }
                // Everyone of ours held by the target walks free.
                "operation_rescue_operative" => {
                    for o in a.operatives.iter_mut().filter(|o| o.captured == Some(op.target)) {
                        o.captured = None;
                        o.ready = true;
                        o.days_left = 0;
                    }
                }
                _ => {}
            }
            false
        });
        // Publish country-level awards after releasing the Agency borrow,
        // before the completion scripts observe the operation's outcome.
        for (op, completion, levels) in cipher_awards {
            grant_cipher_intel(w, CountryId(aoww_types::cast::to_u16(c)), &op, completion, levels);
        }
        for (target, raw) in collaboration_awards {
            if crate::sim::country_collaboration::add_country_collaboration_raw(w, aoww_types::cast::to_u16(c), target, raw).is_err() {
                crate::script::audit_unsupported("effect", "operation_collaboration_government");
            }
        }
        for op in detected {
            cancel_coordinated_selection(w, CountryId(aoww_types::cast::to_u16(c)), op.def, op.target);
            let selection = selections.iter().find(|(key, _)| *key == (op.def, op.target)).and_then(|(_, state)| *state);
            operative_operation_detected(w, CountryId(aoww_types::cast::to_u16(c)), &op, selection);
        }
        for op in completed {
            execute_intelligence_coup(w, CountryId(aoww_types::cast::to_u16(c)), &op);
            complete_operative_experience(w, CountryId(aoww_types::cast::to_u16(c)), &op);
            complete_operation_tokens(w, CountryId(aoww_types::cast::to_u16(c)), &op);
            let selection = selections.iter().find(|(key, _)| *key == (op.def, op.target)).and_then(|(_, state)| *state);
            operative_operation_completed(w, CountryId(aoww_types::cast::to_u16(c)), &op, selection);
        }
        for op in executed {
            finish_intel_preparation(w, CountryId(aoww_types::cast::to_u16(c)), op.def, op.target, true);
        }
    }
    for (owner, op) in declare {
        player_declare(w, CountryId(owner), op.target);
        launch_coordinated_strike(w, CountryId(owner), &op);
    }
    tick_intel_networks(w);
    tick_operative_missions(w);
}

pub use aoww_world::inspection::resisting_state;

/// Which outcome of a finishing intel operation a draw decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationRoll {
    /// Below the risk chance, the operation is detected.
    Risk,
    /// Below the extra chance, the operation gets its bonus outcome.
    Extra,
    /// Which known technology a stolen-blueprint operation takes.
    StolenTech,
}

/// The `[0, 1)` draw for `kind` when `owner`'s operation `def` against `target` finishes on `day`.
/// The tags 0 and 1 of the stream are planning and effect draws in `aoww-sim-intel`.
pub fn operation_roll(day: u32, kind: OperationRoll, def: u16, target: u16, owner: CountryId) -> f64 {
    let tag = match kind {
        OperationRoll::Risk => 2,
        OperationRoll::Extra => 3,
        OperationRoll::StolenTech => 4,
    };
    let keys = [tag, u64::from(day), u64::from(def), u64::from(target), u64::from(owner.raw())];
    aoww_types::rng::unit(aoww_types::rng::Stream::IntelOperations, &keys)
}
