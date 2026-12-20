use super::{
    BTreeSet, Command, CountryId, DiplomacyRequestView, DiplomacyView, ExileView, MissileLendLeaseView, NONE, OccupationView, Snapshot,
    SubjectView, World, country_appearance, faction_sharing_command,
};
pub use crate::model::government::{air_wing_nationality, diplomacy_list_order, exile_count, reinstate_exile_check};

pub fn subjects(w: &World, player: u16) -> Vec<SubjectView> {
    crate::model::government::subjects(country_appearance, w, player)
}

/// The governments in exile `viewer` hosts, or `viewer` itself while it is in exile.
pub fn exiles(bindings: &crate::Bindings, w: &World, viewer: u16) -> Vec<ExileView> {
    crate::model::government::exiles(
        country_appearance,
        |w, v, c| equip_exile_check(bindings, w, v, c).is_ok(),
        |w, v, c| exile_air_recruitment_choices(bindings, w, v, c),
        w,
        viewer,
    )
}
pub fn exile_air_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    exile: u16,
    base_state: u16,
    wing_type: aoww_world::types::AirWingType,
    count: u32,
) -> Result<aoww_commands::Command, String> {
    aoww_sim_politics::exile_air::exile_air_deployment_check(w, bindings.politics, CountryId(owner), exile, base_state, wing_type, count)?;
    Ok(aoww_commands::Command::ExileAir(aoww_commands::ExileAirCommand::DeployExileAirWing {
        owner: CountryId(owner),
        exile: CountryId(exile),
        base_state,
        wing_type,
        count,
    }))
}

pub fn exile_air_recruitment_choices(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    exile: u16,
) -> Vec<crate::view::government::ExileAirRecruitmentChoice> {
    if aoww_sim_politics::exile::exile_host(w, exile) != Some(owner)
        || aoww_sim_politics::exile::legitimacy(w, exile) < w.st.defines.gie_air_recruitment_legitimacy as f64
        || w.people.exile.veteran_manpower.get(exile as usize).copied().unwrap_or(0) <= 0
    {
        return Vec::new();
    }
    let Some(reserves) = aoww_sim_naval_air::air_navy::reserves(w).get(owner as usize).copied() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (base, _) in crate::query::client::player_air_bases(bindings, w, owner) {
        let Some(base_state) = crate::query::client::state_index(w, base).and_then(|s| u16::try_from(s).ok()) else {
            continue;
        };
        for (wing_type, available) in [
            (aoww_world::types::AirWingType::Fighter, reserves.fighters),
            (aoww_world::types::AirWingType::CAS, reserves.cas),
            (aoww_world::types::AirWingType::StrategicBomber, reserves.bombers),
            (aoww_world::types::AirWingType::Transport, reserves.transports),
            (aoww_world::types::AirWingType::Scout, reserves.scouts),
        ] {
            for count in [1, 10, 50, 100] {
                if available >= count {
                    out.push(crate::view::government::ExileAirRecruitmentChoice {
                        base_state,
                        base_name: format!("State {base}"),
                        wing_type,
                        count: aoww_types::cast::to_u32(count.max(0)),
                    });
                }
            }
        }
    }
    out
}

/// Whether `viewer` may equip `exile` now.
pub fn equip_exile_check(
    bindings: &crate::Bindings,
    w: &World,
    viewer: u16,
    exile: u16,
) -> Result<(), aoww_sim_politics::exile::EquipExileError> {
    aoww_sim_politics::exile::check_equip_exile(w, bindings.politics, viewer, exile)
}

pub fn occupation_panel(w: &World, snap: &Snapshot, player: u16) -> OccupationView {
    crate::model::government::occupation_panel(occupation_rules(), w, snap, player)
}

pub fn live_occupation_panel(w: &World, player: u16) -> OccupationView {
    crate::model::government::live_occupation_panel(occupation_rules(), w, player)
}

pub fn diplomacy_panel(bindings: &crate::Bindings, w: &World, snap: &Snapshot, player: u16, target: u16) -> DiplomacyView {
    use aoww_diplomacy::requests::RequestKind;
    let folders = w.st.doctrine_data.nodes.values().map(|n| n.folder.clone()).collect::<BTreeSet<_>>();
    let faction_sharing = folders
        .iter()
        .map(|folder| {
            let enabled = aoww_sim_politics::faction_theaters::faction_doctrine_sharing_enabled(w, CountryId(player), folder);
            (folder.clone(), enabled, faction_sharing_command(w, player, folder, !enabled).err())
        })
        .collect();
    let faction_theaters = aoww_sim_politics::faction_theaters::faction_theater_rows(w, player)
        .into_iter()
        .map(|r| {
            let name =
                w.people.character_data.characters.get(r.commander as usize).map_or_else(|| r.commander.to_string(), |c| c.name.clone());
            (r.id, name)
        })
        .collect();
    let requests = [
        RequestKind::MilitaryAccess,
        RequestKind::NonAggression,
        RequestKind::FactionInvite,
        RequestKind::FactionJoin,
        RequestKind::WhitePeace,
        RequestKind::Attache,
        RequestKind::LendLease,
    ]
    .into_iter()
    .map(|kind| DiplomacyRequestView {
        kind,
        allowed: (bindings.can_request)(w, player, target, kind),
        feedback: w
            .diplomacy
            .diplomacy_outcomes
            .iter()
            .rev()
            .find(|o| o.from == player && o.to == target && o.kind == kind && w.day.saturating_sub(o.day) <= 30)
            .map(|o| o.accepted),
    })
    .collect();
    let candidate = air_volunteer_candidate(w, player, target);
    DiplomacyView {
        justification_error: (bindings.war_justification_check)(w, CountryId(player), target).err().map(str::to_owned),
        declaration_error: (bindings.war_declaration_check)(w, CountryId(player), target).err().map(str::to_owned),
        embargoed: aoww_sim_economy::market::is_embargoed_by(w, target, player),
        embargo_toggle: aoww_sim_economy::market::can_change_embargo(
            w,
            player,
            target,
            !aoww_sim_economy::market::is_embargoed_by(w, target, player),
        )
        .map_err(aoww_commands::CommandError::from)
        .map_err(|error| error.to_string()),
        embargo_cost_hundredths: if aoww_sim_economy::market::is_embargoed_by(w, target, player) {
            0
        } else {
            aoww_sim_economy::market::embargo_cost_hundredths(w, CountryId(player))
        },
        improving_relations: aoww_sim_politics::relations::is_improving_relations(w, player, target),
        improve_relations_toggle: if aoww_sim_politics::relations::is_improving_relations(w, player, target) {
            Ok(())
        } else {
            aoww_sim_politics::relations::can_start_improving_relations(w, player, target)
                .map_err(|e| format!("Cannot improve relations: {e:?}"))
        },
        improve_relations_cost_hundredths: if aoww_sim_politics::relations::is_improving_relations(w, player, target) {
            0
        } else {
            aoww_types::cast::f64_to_i32((w.st.defines.improve_relation_cost as f64 * 100.0).round())
        },
        improve_relations_daily_hundredths: aoww_sim_politics::relations::improve_relations_daily_cost(w, player, target),
        appearance: country_appearance(w, target),
        pact_until: aoww_world::inspection::non_aggression_until(w, player, target).map(aoww_world::date_of),
        pact_break: aoww_sim_politics::non_aggression::can_break_non_aggression(w, bindings.politics, player, target),
        requests,
        incoming: w.diplomacy.pending_diplomacy.iter().find(|r| r.to == player && r.from == target).map(|r| r.kind),
        release_states: aoww_world::inspection::releasable_states(w, CountryId(player), target).len(),
        attache_sent: aoww_world::inspection::has_attache_from(w, CountryId(target), CountryId(player)),
        volunteer_limit: aoww_sim_land::volunteers::volunteer_limit(w, CountryId(player), CountryId(target)),
        volunteers_send_allowed: w.divisions.iter().filter(|d| d.owner == player).any(|d| {
            aoww_sim_land::volunteers::can_send_volunteers(w, bindings.land, CountryId(player), CountryId(target), &[d.id])
                .map_err(aoww_commands::CommandError::from)
                .is_ok()
        }),
        volunteers_sent: w.army_command.volunteer_deployments.iter().any(|r| r.sender == player && r.receiver == target && r.phase != 2),
        air_volunteer_wing: candidate.map(|c| c.0),
        air_volunteer_planes: candidate.map(|c| c.1),
        air_volunteers_lent: aoww_sim_naval_air::air_volunteers::air_volunteer_rows(w, CountryId(player))
            .into_iter()
            .filter(|r| r.receiver == target)
            .map(|r| r.wing)
            .collect(),
        kick_faction: aoww_sim_politics::faction_membership::can_kick_faction(w, bindings.politics, player, target),
        faction_sharing,
        faction_theaters,
        lend_lease: aoww_sim_economy::lend_lease::can_lend_lease(w, aoww_types::CountryId(player), aoww_types::CountryId(target)),
        lend_leasing: aoww_sim_economy::lend_lease::is_lend_leasing(w, aoww_types::CountryId(player), aoww_types::CountryId(target)),
        missile_lend_lease: missile_lend_lease_rows(bindings, w, player, target),
        guarantee_allowed: snap.political_power.get(player as usize).copied().unwrap_or(0) >= 2_500
            && snap.diplo.get(target as usize).copied().unwrap_or(0) & aoww_world::types::diplo::WAR == 0,
        guaranteed: w.diplomacy.guarantees.get(player as usize).is_some_and(|g| g.contains(&target)),
        callable_enemy: w.wars.enemies(player).find(|&enemy| (bindings.call_ally_check)(w, CountryId(player), target, enemy).is_ok()),
        divisions: aoww_sim_intel::intel_visibility::country_intel_count(
            bindings.intel,
            w,
            player,
            target,
            aoww_intel::visibility::IntelCountKind::Divisions,
            snap.units.iter().filter(|d| d.owner == target).count() as u64,
        ),
        spirit_keys: snap
            .ideas
            .get(target as usize)
            .into_iter()
            .flatten()
            .filter(|id| w.st.idea_data.ideas.get(*id).is_some_and(|x| x.category == "country"))
            .cloned()
            .collect(),
    }
}

pub fn air_volunteer_candidate(w: &World, sender: u16, receiver: u16) -> Option<(u32, u32)> {
    aoww_sim_naval_air::air_volunteers::air_volunteer_candidate(w, CountryId(sender), CountryId(receiver))
}

pub fn air_volunteer_wings(w: &World, sender: u16, receiver: u16) -> Vec<u32> {
    aoww_sim_naval_air::air_volunteers::air_volunteer_rows(w, CountryId(sender))
        .into_iter()
        .filter(|r| r.receiver == receiver)
        .map(|r| r.wing)
        .collect()
}

/// Sender-owned stock and production only: this reveals no target reserve inventory.
pub fn missile_lend_lease_rows(bindings: &crate::Bindings, w: &World, sender: u16, receiver: u16) -> Vec<MissileLendLeaseView> {
    if sender as usize >= w.st.n_countries || receiver as usize >= w.st.n_countries {
        return Vec::new();
    }
    let mut ids: std::collections::BTreeSet<_> =
        w.strategic.missile_stock.get(sender as usize).into_iter().flat_map(|s| s.keys().copied()).collect();
    if let Some(designs) = w.equipment.equipment_designs.get(sender as usize) {
        ids.extend(designs.iter().filter(|d| aoww_sim_naval_air::missiles::missile_model_valid(w, bindings.naval_air, d.id)).map(|d| d.id));
    }
    if let Some(l) = aoww_sim_economy::lend_lease::lend_lease(w, aoww_types::CountryId(sender), aoww_types::CountryId(receiver)) {
        ids.extend(
            l.lines
                .iter()
                .filter(|l| l.model > 0 && aoww_logistics::equipment_types::EquipmentType::from_u8(l.kind).is_some_and(|k| k.is_missile()))
                .map(|l| l.model),
        );
    }
    ids.extend(
        w.commerce
            .lend_lease
            .lend_lease_shipments
            .iter()
            .filter(|s| s.sender == sender && s.receiver == receiver)
            .flat_map(|s| s.missile_models.0.keys().copied()),
    );
    ids.into_iter()
        .filter_map(|model| {
            let d = aoww_sim_economy::equipment_inventory::equipment_design_any(w, model)
                .filter(|_| aoww_sim_naval_air::missiles::missile_model_valid(w, bindings.naval_air, model))?;
            let blocked = aoww_sim_economy::lend_lease::can_lend_lease(w, aoww_types::CountryId(sender), aoww_types::CountryId(receiver))
                .err()
                .map(|e| e.message().to_owned())
                .or_else(|| {
                    (!aoww_sim_economy::lend_lease_missiles::missile_lend_lease_model_allowed(
                        w,
                        bindings.economy,
                        CountryId(sender),
                        CountryId(receiver),
                        model,
                    ))
                    .then(|| "native missile lend-lease condition is false, unknown or invalid".into())
                });
            Some(MissileLendLeaseView {
                model,
                name: d.name.clone(),
                equipment: d.plan.equipment.clone(),
                stock: aoww_sim_naval_air::missiles::missile_stock_count(w, CountryId(sender), model),
                producing: w
                    .production
                    .production_lines
                    .get(sender as usize)
                    .is_some_and(|lines| lines.iter().any(|l| l.design_id == model && l.factories > 0)),
                pending: aoww_sim_economy::lend_lease::lend_lease(w, aoww_types::CountryId(sender), aoww_types::CountryId(receiver))
                    .into_iter()
                    .flat_map(|l| &l.lines)
                    .filter(|l| l.model == model)
                    .map(|l| l.pending)
                    .fold(0u64, u64::saturating_add),
                sailing: w
                    .commerce
                    .lend_lease
                    .lend_lease_shipments
                    .iter()
                    .filter(|s| s.sender == sender && s.receiver == receiver)
                    .map(|s| aoww_types::cast::to_u64(s.missile_models.0.get(&model).copied().unwrap_or(0).max(0)))
                    .sum(),
                lend_lease_cost: w.st.equipment.equipment_lend_lease_cost(&d.plan.equipment),
                blocked,
            })
        })
        .collect()
}

pub fn missile_lend_lease_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    target: u16,
    model: u32,
    amount: u32,
    monthly: bool,
    percent: bool,
    daily: bool,
) -> Result<aoww_commands::Command, String> {
    aoww_sim_economy::lend_lease::add_missile_lend_lease_line(
        &mut w.clone(),
        bindings.economy,
        CountryId(owner),
        CountryId(target),
        model,
        amount,
        monthly,
        percent,
        daily,
    )
    .map_err(|e| e.message().to_owned())?;
    Ok(aoww_commands::Command::Operations(aoww_commands::OperationsCommand::AddMissileLendLease {
        owner: CountryId(owner),
        target,
        model,
        amount,
        monthly,
        percent,
        daily,
    }))
}

pub use crate::model::government::missile_lend_lease_inventory;

pub use crate::model::government::missile_lend_lease_shipments;

pub fn volunteer_send_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    target: u16,
    mut divisions: Vec<u32>,
) -> Result<Command, String> {
    divisions.sort_unstable();
    aoww_sim_land::volunteers::can_send_volunteers(w, bindings.land, CountryId(owner), CountryId(target), &divisions)
        .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::SendVolunteers { owner: CountryId(owner), target, divisions }))
}
/// Released countries keep their existing precedence over the relevant-first list.
pub fn diplomacy_countries(w: &World, snap: &Snapshot, player: u16) -> Vec<u16> {
    let mut order = diplomacy_list_order(snap, player, &w.st.major);
    let releasable = aoww_world::inspection::releasable_countries(w, CountryId(player));
    order.retain(|c| !releasable.contains(c));
    order.splice(0..0, releasable);
    order
}

/// The first country controlling any foreign state, used for a panel preview.
pub fn first_occupier(w: &World, snap: &Snapshot) -> Option<u16> {
    (0..aoww_types::cast::to_u16(snap.faction_leader.len())).find(|&c| {
        w.st.states.iter().enumerate().any(|(state, st)| {
            let occupied = aoww_world::inspection::resisting_country(w, state);
            occupied != NONE
                && (occupied as usize) < w.st.n_countries
                && occupied != c
                && snap.controller.get(st.capital as usize).copied() == Some(c)
        })
    })
}

pub use crate::model::preflight::guarantee_command;

pub fn release_country_command(w: &World, owner: u16, target: u16, puppet: bool) -> Option<aoww_commands::Command> {
    (!aoww_world::inspection::releasable_states(w, CountryId(owner), target).is_empty()).then_some(aoww_commands::Command::Diplomacy(
        aoww_commands::DiplomacyCommand::ReleaseCountry { owner: CountryId(owner), target, puppet },
    ))
}

pub fn call_ally_command(bindings: &crate::Bindings, w: &World, owner: u16, ally: u16) -> Option<aoww_commands::Command> {
    w.wars.enemies(owner).find(|&enemy| (bindings.call_ally_check)(w, CountryId(owner), ally, enemy).is_ok()).map(|enemy| {
        aoww_commands::Command::Diplomacy(aoww_commands::DiplomacyCommand::CallAlly {
            owner: CountryId(owner),
            ally: CountryId(ally),
            enemy: CountryId(enemy),
        })
    })
}

/// The diplomacy panel's lend-lease: `World::lend_lease_offer` for the player (each delivery,
/// `NAI.LENDLEASE_FRACTION_OF_STOCKPILE` of each land equipment in store). `None` when it may not
/// lend-lease or holds nothing.
pub fn lend_lease_command(w: &World, owner: u16, target: u16) -> Option<aoww_commands::Command> {
    aoww_sim_economy::lend_lease::can_lend_lease(w, aoww_types::CountryId(owner), aoww_types::CountryId(target)).ok()?;
    let lines = aoww_sim_economy::lend_lease_ai::lend_lease_offer(w, CountryId(owner), CountryId(target), false, false);
    (!lines.is_empty()).then_some(aoww_commands::Command::Diplomacy(aoww_commands::DiplomacyCommand::LendLease {
        owner: CountryId(owner),
        target,
        lines,
    }))
}

pub fn diplomatic_request_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    target: u16,
    kind: aoww_diplomacy::requests::RequestKind,
) -> Option<aoww_commands::Command> {
    (bindings.can_request)(w, owner, target, kind).then_some(aoww_commands::Command::Diplomacy(
        aoww_commands::DiplomacyCommand::SendDiplomaticRequest { owner: CountryId(owner), target, kind },
    ))
}

pub use crate::model::preflight::diplomatic_response_command;

pub fn non_aggression_break_permission(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    target: u16,
) -> Result<(), aoww_sim_politics::non_aggression::NapBreakRefusal> {
    aoww_sim_politics::non_aggression::can_break_non_aggression(w, bindings.politics, owner, target)
}

pub use crate::model::government::is_subject;

/// A read-only scope check; command execution still repeats it on the simulation owner.
pub fn subject_autonomy_change(
    bindings: &crate::Bindings,
    w: &World,
    overlord: u16,
    subject: u16,
    increase: bool,
) -> Result<(String, i32), aoww_commands::AutonomyChangeError> {
    (bindings.check_subject_autonomy_change)(w, CountryId(overlord), CountryId(subject), increase)
}

pub use crate::model::government::subject_count;

pub fn faction_kick_command(bindings: &crate::Bindings, w: &World, owner: u16, target: u16) -> Result<Command, String> {
    aoww_sim_politics::faction_membership::can_kick_faction(w, bindings.politics, owner, target)?;
    Ok(Command::Diplomacy(aoww_commands::DiplomacyCommand::KickFaction { owner: CountryId(owner), target }))
}

pub fn peace_take_allowed(w: &World, defeated: u16, state: u32) -> bool {
    aoww_sim_politics::peace::peace_takeable(w, defeated).contains(&(state as usize))
}

fn occupation_rules() -> crate::model::government::OccupationRules {
    crate::model::government::OccupationRules { appearance: country_appearance }
}
