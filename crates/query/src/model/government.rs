//! Government projections over visible snapshots and live ownership.
use crate::view::{Snapshot, government::*, presentation::CountryAppearance};
use aoww_world::{NONE, World};
use std::collections::HashMap;
#[derive(Clone, Copy)]
pub struct OccupationRules {
    pub appearance: fn(&World, u16) -> Option<CountryAppearance>,
}

pub fn country_tag(w: &World, country: u16) -> Option<String> {
    w.st.tags.get(country as usize).cloned()
}

pub fn politics_from_snapshot(
    snap: &Snapshot,
    player: u16,
    ideas: &aoww_data::ideas_data::IdeaData,
    characters: &aoww_data::characters::CharacterData,
) -> PoliticsView {
    let held_ideas = snap.ideas.get(player as usize).cloned().unwrap_or_default();
    let spirits = held_ideas.iter().filter(|id| ideas.ideas.get(*id).is_some_and(|x| x.category == "country")).cloned().collect();
    let slot = snap.advisor_slots.iter().find(|(s, _, _)| s == "political_advisor");
    let advisor_holders = (0..aoww_data::characters::CharacterData::seat_count("political_advisor") as usize)
        .map(|seat| {
            slot.and_then(|(_, h, _)| h.get(seat))
                .and_then(|&ci| characters.characters.get(ci as usize))
                .map(|ch| (ch.name.clone(), ch.portrait.clone()))
        })
        .collect();
    let advisor_candidates = slot
        .into_iter()
        .flat_map(|(_, _, c)| c)
        .enumerate()
        .filter_map(|(source_index, &(ci, ai))| {
            let ch = characters.characters.get(ci as usize)?;
            let advisor = ch.advisors.get(ai as usize)?;
            Some(PoliticalAdvisorView {
                source_index,
                character: ci,
                advisor: ai,
                name_key: ch.name.clone(),
                portrait: ch.portrait.clone(),
                cost: snap.advisor_costs.get(&(ci, ai)).copied().unwrap_or(advisor.cost),
            })
        })
        .collect();
    let current_laws = snap
        .laws
        .iter()
        .map(|(group, _)| {
            (group.clone(), held_ideas.iter().find(|id| ideas.ideas.get(*id).is_some_and(|d| d.law && &d.category == group)).cloned())
        })
        .collect();
    let law_groups = snap
        .laws
        .iter()
        .map(|(key, options)| PoliticalLawGroupView {
            key: key.clone(),
            options: options
                .iter()
                .map(|(id, cost, enabled)| PoliticalLawOptionView {
                    key: id.clone(),
                    cost: *cost,
                    enabled: *enabled,
                    current: held_ideas.contains(id),
                })
                .collect(),
        })
        .collect();
    PoliticsView { spirits, advisor_holders, advisor_candidates, current_laws, law_groups }
}

pub fn politics_panel(w: &World, snap: &Snapshot, player: u16) -> PoliticsView {
    politics_from_snapshot(snap, player, &w.st.idea_data, &w.people.character_data)
}

pub fn advisor_offered(snap: &Snapshot, character: u32, advisor: u32, seat: u32) -> bool {
    seat < aoww_data::characters::CharacterData::seat_count("political_advisor")
        && snap
            .advisor_slots
            .iter()
            .find(|(slot, _, _)| slot == "political_advisor")
            .is_some_and(|(_, _, candidates)| candidates.contains(&(character, advisor)))
}

pub fn law_selection(snap: &Snapshot, owner: u16, idea: &str) -> (bool, bool) {
    let allowed = snap.laws.iter().flat_map(|(_, laws)| laws).any(|(id, _, allowed)| id == idea && *allowed);
    let current = snap.ideas.get(owner as usize).is_some_and(|ideas| ideas.iter().any(|id| id == idea));
    (allowed, current)
}

pub fn event_focus_key(w: &World, country: u16, focus: u16) -> String {
    w.focus
        .tree
        .get(country as usize)
        .copied()
        .flatten()
        .and_then(|t| w.st.focus.trees.get(t))
        .and_then(|t| t.focuses.get(focus as usize))
        .map(|f| f.id.clone())
        .unwrap_or_default()
}

pub fn event_tech_key(w: &World, tech: u16) -> String {
    w.st.tech.techs.get(tech as usize).map(|t| t.id.clone()).unwrap_or_default()
}

pub fn event_title_key(w: &World, event: u32) -> String {
    w.st.events.events.get(event as usize).map(|e| e.title.clone()).unwrap_or_default()
}

pub fn province_center(w: &World, province: u32) -> Option<(f32, f32)> {
    w.st.map.centroid.get(province as usize).copied()
}

pub fn political_advisor_candidate_count(snap: &Snapshot) -> usize {
    snap.advisor_slots.iter().find(|(slot, _, _)| slot == "political_advisor").map_or(0, |(_, _, candidates)| candidates.len())
}

pub fn subjects(appearance: fn(&World, u16) -> Option<CountryAppearance>, w: &World, player: u16) -> Vec<SubjectView> {
    w.diplomacy
        .subjects
        .overlord
        .iter()
        .enumerate()
        .filter_map(|(c, master)| {
            if *master != Some(player) {
                return None;
            }
            Some(SubjectView {
                appearance: appearance(w, aoww_types::cast::to_u16(c))?,
                autonomy_state: w.diplomacy.subjects.autonomy_state.get(c)?.clone(),
                freedom: *w.diplomacy.subjects.autonomy_freedom.get(c)?,
            })
        })
        .collect()
}

pub fn occupation_panel(rules: OccupationRules, w: &World, snap: &Snapshot, player: u16) -> OccupationView {
    occupation_projection(
        rules,
        w,
        &snap.controller.iter().map(|&c| aoww_types::CountryId(c)).collect::<Vec<_>>(),
        &snap.state_compliance,
        &snap.state_resistance,
        player,
    )
}

/// Live command clients use the same projection as GUI without constructing a
/// complete world snapshot just to inspect their occupied states.
pub fn live_occupation_panel(rules: OccupationRules, w: &World, player: u16) -> OccupationView {
    occupation_projection(rules, w, &w.controller, &w.occupation.state_compliance, &w.occupation.state_resistance, player)
}

fn occupation_projection(
    rules: OccupationRules,
    w: &World,
    controllers: &[aoww_types::CountryId],
    compliance: &[u16],
    resistance: &[u16],
    player: u16,
) -> OccupationView {
    let mut groups = HashMap::<u16, Vec<OccupationStateView>>::new();
    for (s, st) in w.st.states.iter().enumerate() {
        let owner = aoww_world::inspection::resisting_country(w, s);
        if owner == NONE
            || owner as usize >= w.st.n_countries
            || owner == player
            || controllers.get(st.capital as usize).copied().unwrap_or(aoww_types::CountryId(NONE)) != player
        {
            continue;
        }
        groups.entry(owner).or_default().push(OccupationStateView {
            id: st.id,
            compliance: compliance.get(s).copied().unwrap_or(0),
            resistance: resistance.get(s).copied().unwrap_or(0),
            resistance_target: w.occupation.state_resistance_target.get(s).copied().unwrap_or(0),
            garrison_coverage: w.occupation.state_garrison_coverage.get(s).copied().unwrap_or(0),
        });
    }
    let mut entries: Vec<_> = groups
        .into_iter()
        .filter_map(|(c, mut states)| {
            states.sort_by_key(|s| std::cmp::Reverse(s.compliance));
            let law = w.st.occupation_laws.laws.get(aoww_sim_politics::occupation::occupation_law_for(w, player, c) as usize);
            Some(OccupationCountryView {
                appearance: (rules.appearance)(w, c)?,
                total: w.state_owner.iter().filter(|&&o| o == c).count(),
                states,
                law_key: law.map(|l| l.id.clone()).unwrap_or_default(),
                law_icon: law.map_or(1, |l| l.icon),
            })
        })
        .collect();
    entries.sort_by_key(|e| (std::cmp::Reverse(e.states.len()), e.appearance.country));
    let law = w.occupation.default_occupation_law.get(player as usize).and_then(|&l| w.st.occupation_laws.laws.get(l as usize));
    let template_name = w
        .training_state
        .templates
        .get(player as usize)
        .and_then(|ts| w.occupation.garrison_template.get(player as usize).and_then(|&t| ts.get(t as usize)))
        .map(|t| t.name.clone());
    let (covered, total) = w
        .occupation
        .state_garrison_coverage
        .iter()
        .zip(&w.st.states)
        .enumerate()
        .filter(|(i, (_, s))| {
            let occupied = aoww_world::inspection::resisting_country(w, *i);
            controllers.get(s.capital as usize).copied() == Some(aoww_types::CountryId(player))
                && occupied != NONE
                && (occupied as usize) < w.st.n_countries
                && occupied != player
        })
        .fold((0u64, 0u64), |(v, n), (_, (&ratio, _))| (v + ratio as u64, n + 1));
    OccupationView {
        entries,
        default_law_key: law.map(|l| l.id.clone()).unwrap_or_default(),
        default_law_icon: law.map_or(1, |l| l.icon),
        template_name,
        garrison_coverage: covered.checked_div(total).map_or(1000, |share| aoww_types::cast::to_u16(share)),
    }
}

fn missile_origins(w: &World, lots: &[aoww_logistics::shipments::MissileOriginLot]) -> Vec<MissileOriginView> {
    lots.iter()
        .map(|l| MissileOriginView {
            count: l.count,
            chain: l.chain.iter().map(|&c| w.st.tags.get(c as usize).cloned().unwrap_or_else(|| "?".into())).collect(),
        })
        .collect()
}

/// The observer's actual unallocated/loaded missile holdings; no foreign stock rows.
pub fn missile_lend_lease_inventory(w: &World, observer: u16) -> Vec<MissileHoldingView> {
    let Some(stock) = w.strategic.missile_stock.get(observer as usize) else {
        return Vec::new();
    };
    let mut rows: Vec<_> = stock
        .iter()
        .filter_map(|(&model, &count)| {
            let equipment = aoww_sim_economy::equipment_inventory::equipment_design_any(w, model)?.plan.equipment.clone();
            let origins = w
                .strategic
                .missile_lend_lease_origins
                .iter()
                .find(|p| p.owner == observer && p.model == model)
                .map_or_else(Vec::new, |p| missile_origins(w, &p.lots));
            Some(MissileHoldingView { model, equipment, count, launcher: None, origins })
        })
        .collect();
    rows.extend(w.strategic.missile_launchers.iter().filter(|l| l.owner == observer && l.count > 0).filter_map(|l| {
        Some(MissileHoldingView {
            model: l.model,
            equipment: aoww_sim_economy::equipment_inventory::equipment_design_any(w, l.model)?.plan.equipment.clone(),
            count: l.count,
            launcher: Some(l.id),
            origins: missile_origins(w, &l.origins),
        })
    }));
    rows
}

/// Only shipments the observer actually sent or receives. Quantities are departure cargo,
/// with the surviving convoy fraction shown separately until arrival settles the losses.
pub fn missile_lend_lease_shipments(w: &World, observer: u16) -> Vec<MissileShipmentView> {
    w.commerce
        .lend_lease
        .lend_lease_shipments
        .iter()
        .filter(|s| s.sender == observer || s.receiver == observer)
        .flat_map(|s| {
            s.missile_models.0.iter().filter_map(move |(&model, &count)| {
                Some(MissileShipmentView {
                    sender: s.sender,
                    receiver: s.receiver,
                    model,
                    equipment: aoww_sim_economy::equipment_inventory::equipment_design_any(w, model)?.plan.equipment.clone(),
                    count: u32::try_from(count).ok()?,
                    convoys: s.convoys,
                    sailed: s.sailed,
                    arrives: s.arrives,
                    origins: s.missile_origins.iter().find(|p| p.model == model).map_or_else(Vec::new, |p| missile_origins(w, &p.lots)),
                })
            })
        })
        .collect()
}

pub fn is_subject(w: &World, overlord: u16, subject: u16) -> bool {
    w.diplomacy.subjects.overlord.get(subject as usize).copied().flatten() == Some(overlord)
}

/// Count live subjects without materializing their appearance and autonomy rows.
pub fn subject_count(w: &World, overlord: u16) -> usize {
    w.diplomacy.subjects.overlord.iter().filter(|&&master| master == Some(overlord)).count()
}

/// The governments in exile `viewer` hosts, or `viewer` itself while it is in exile.
pub fn exiles(
    country_appearance: fn(&World, u16) -> Option<CountryAppearance>,
    can_equip: impl Fn(&World, u16, u16) -> bool,
    exile_air_recruitment_choices: impl Fn(&World, u16, u16) -> Vec<ExileAirRecruitmentChoice>,
    w: &World,
    viewer: u16,
) -> Vec<ExileView> {
    let occupiers = aoww_sim_politics::exile::exile_occupiers(w);
    occupiers
        .iter()
        .filter_map(|(c, held)| {
            let host = aoww_sim_politics::exile::exile_host(w, *c)?;
            if host != viewer && *c != viewer {
                return None;
            }
            let legitimacy = aoww_sim_politics::exile::legitimacy(w, *c);
            Some(ExileView {
                appearance: country_appearance(w, *c)?,
                host,
                legitimacy,
                manpower: w.people.exile.veteran_manpower.get(*c as usize).copied().unwrap_or(0),
                capitulated: aoww_sim_politics::exile::exile_capitulated(w, *c),
                liberated: aoww_sim_politics::exile::exile_liberated(w, *c, host),
                occupiers: held.iter().filter_map(|&o| country_appearance(w, o)).collect(),
                can_reinstate: aoww_sim_politics::exile::check_reinstate_exile(w, viewer, *c).is_ok(),
                hosted_by_viewer: host == viewer,
                can_equip: can_equip(w, viewer, *c),
                divisions_unlocked: legitimacy >= w.st.defines.gie_troop_recruitment_legitimacy as f64,
                air_unlocked: legitimacy >= w.st.defines.gie_air_recruitment_legitimacy as f64,
                leaders_unlocked: w.st.defines.gie_army_leader_levels.iter().map(|&l| legitimacy >= l as f64).collect(),
                escaping_divisions: w.people.exile.escapes.iter().filter(|e| e.division.owner == *c).count(),
                air_recruitment: exile_air_recruitment_choices(w, viewer, *c),
            })
        })
        .collect()
}

pub fn air_wing_nationality(w: &World, owner: u16, wing: u32) -> Option<String> {
    w.air.wings.iter().find(|a| a.owner == owner && a.id == wing)?;
    aoww_sim_politics::exile_air::exile_air_nationality_tag(w, wing).map(str::to_owned)
}

/// Whether `viewer` may reinstate `exile` now, and the country hosting `exile`.
pub fn reinstate_exile_check(
    w: &World,
    viewer: u16,
    exile: u16,
) -> (Result<(), aoww_sim_politics::exile::ReinstateExileError>, Option<u16>) {
    (aoww_sim_politics::exile::check_reinstate_exile(w, viewer, exile), aoww_sim_politics::exile::exile_host(w, exile))
}

pub fn exile_count(w: &World, viewer: u16) -> usize {
    (0..aoww_types::cast::to_u16(w.st.n_countries))
        .filter(|&c| {
            w.alive.get(c as usize).copied().unwrap_or(false)
                && aoww_sim_politics::exile::exile_host(w, c).is_some_and(|h| h == viewer || c == viewer)
        })
        .count()
}

/// The same relevant-first ordering previously used by the diplomacy list.
pub fn diplomacy_list_order(snap: &Snapshot, player: u16, majors: &[bool]) -> Vec<u16> {
    use aoww_world::types::diplo;
    let n = snap.diplo.len();
    let mut divisions = vec![0u32; n];
    for u in &snap.units {
        if let Some(d) = divisions.get_mut(u.owner as usize) {
            *d += 1;
        }
    }
    let alive = |c: usize| snap.factories.get(c).is_some_and(|&(a, b)| a + b > 0) || divisions.get(c).copied().unwrap_or(0) > 0;
    let mut out: Vec<u16> = (0..aoww_types::cast::to_u16(n)).filter(|&c| c != player && alive(c as usize)).collect();
    out.sort_by_key(|&c| {
        let f = snap.diplo.get(c as usize).copied().unwrap_or(0);
        let rank = if f & diplo::WAR != 0 {
            0
        } else if f & diplo::ALLY != 0 {
            1
        } else if f & (diplo::WARGOAL | diplo::JUSTIFYING) != 0 {
            2
        } else if majors.get(c as usize).copied().unwrap_or(false) {
            3
        } else {
            4
        };
        (rank, std::cmp::Reverse(divisions.get(c as usize).copied().unwrap_or(0)), c)
    });
    out
}

#[cfg(test)]
#[path = "government_tests.rs"]
mod tests;
