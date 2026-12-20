//! On-demand naval-invasion queries; no World clone or all-target route search.
use aoww_types::CountryId;

use crate::view::naval_invasion::*;
use aoww_commands::Command;
use aoww_world::World;

pub fn catalog(bindings: &crate::Bindings, w: &World, owner: u16) -> NavalInvasionCatalog {
    let divisions: Vec<_> = w
        .divisions
        .iter()
        .filter(|d| d.owner == owner)
        .map(|d| DivisionView {
            id: d.id,
            source: d.loc,
            template_name: w
                .training_state
                .templates
                .get(owner as usize)
                .and_then(|ts| ts.get(d.template_id as usize))
                .map(|t| t.name.clone())
                .unwrap_or_default(),
            strength: d.strength,
            org: d.org,
            eligibility: aoww_sim_naval_air::naval_invasion::naval_invasion_division_eligibility(w, CountryId(owner), d.id).err(),
        })
        .collect();
    let mut sources: Vec<_> = divisions
        .iter()
        .filter(|d| {
            d.strength > 0 && w.st.map.defs.get(d.source as usize).is_some_and(|p| p.kind == aoww_data::map::ProvKind::Land && p.coastal)
        })
        .map(|d| coast(w, d.source))
        .collect();
    sources.sort_by_key(|c| c.province);
    sources.dedup_by_key(|c| c.province);
    let targets = (0..aoww_types::cast::to_u32(w.st.map.defs.len()))
        .filter(|&p| {
            aoww_sim_naval_air::naval_invasion::naval_invasion_target_eligibility(w, bindings.naval_air, CountryId(owner), p).is_ok()
        })
        .map(|p| coast(w, p))
        .collect();
    NavalInvasionCatalog { sources, targets, divisions }
}

fn coast(w: &World, province: u32) -> CoastView {
    CoastView {
        province,
        controller: w.controller.get(province as usize).copied().unwrap_or(aoww_types::CountryId::NONE).raw(),
        port_level: aoww_world::naval_base_level(w, province),
    }
}

fn base_assessment(bindings: &crate::Bindings, w: &World, owner: u16, ids: &[u32], days_left: u16) -> NavalInvasionAssessment {
    let convoys_needed = ids
        .iter()
        .filter_map(|&id| {
            let d = w.divisions.iter().find(|d| d.id == id && d.owner == owner && d.strength > 0)?;
            let t = w.training_state.templates.get(owner as usize)?.get(d.template_id as usize)?;
            Some(aoww_sim_naval_air::naval_invasion::naval_invasion_convoys_for_template(w, CountryId(owner), t) as u64)
        })
        .sum();
    NavalInvasionAssessment {
        prepare_days: aoww_sim_naval_air::naval_invasion::naval_invasion_prepare_days_for(w, bindings.naval_air, CountryId(owner), ids),
        days_left,
        plan_count: aoww_types::cast::to_u32(w.naval.invasions.iter().filter(|p| p.owner == owner).count()),
        plan_cap: aoww_sim_naval_air::naval_invasion::naval_invasion_plan_cap(w, CountryId(owner)),
        division_count: aoww_types::cast::to_u32(ids.len()),
        division_cap: aoww_sim_naval_air::naval_invasion::naval_invasion_division_cap(w, CountryId(owner)),
        convoys_free: aoww_sim_naval_air::naval_invasion::naval_invasion_free_convoys(w, bindings.naval_air, CountryId(owner)),
        convoys_needed,
        ..Default::default()
    }
}

/// Creation verdict and eventual launch requirements for a normalized draft selection.
/// Preparation itself does not block creation and is reported separately.
pub fn assessment(bindings: &crate::Bindings, w: &World, owner: u16, target: u32, divisions: &[u32]) -> NavalInvasionAssessment {
    let mut ids = divisions.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let mut view = base_assessment(bindings, w, owner, &ids, 0);
    view.prepare_days =
        aoww_sim_naval_air::naval_invasion::naval_invasion_prepare_days_at_target(w, bindings.naval_air, CountryId(owner), &ids, target);
    view.days_left = view.prepare_days;
    view.create_error =
        aoww_sim_naval_air::naval_invasion::validate_naval_invasion_creation(w, bindings.naval_air, CountryId(owner), target, &ids).err();
    if view.create_error.is_none() {
        (view.execute_error, view.routes, view.crossing_days) =
            aoww_sim_naval_air::naval_invasion::naval_invasion_assess_launch(w, bindings.naval_air, CountryId(owner), target, &ids, 0);
        view.launch_error_after_prepare = view.execute_error;
    }
    view
}

/// The command's live launch verdict, including the original preparation-first order.
pub fn plan_assessment(bindings: &crate::Bindings, w: &World, owner: u16, plan: u32) -> NavalInvasionAssessment {
    let Some(p) = w.naval.invasions.iter().find(|p| p.id == plan && p.owner == owner) else {
        let mut view = base_assessment(bindings, w, owner, &[], 0);
        view.execute_error = Some(NavalInvasionError::PlanNotFound);
        return view;
    };
    let days_left = aoww_sim_naval_air::naval_invasion::naval_invasion_plan_days_left(w, bindings.naval_air, p);
    let mut view = base_assessment(bindings, w, owner, &p.divisions, days_left);
    view.prepare_days = aoww_sim_naval_air::naval_invasion::naval_invasion_prepare_days_at_target(
        w,
        bindings.naval_air,
        CountryId(owner),
        &p.divisions,
        p.target,
    );
    (view.launch_error_after_prepare, view.routes, view.crossing_days) = aoww_sim_naval_air::naval_invasion::naval_invasion_assess_launch(
        w,
        bindings.naval_air,
        CountryId(owner),
        p.target,
        &p.divisions,
        0,
    );
    view.execute_error = if days_left > 0 { Some(NavalInvasionError::Preparing) } else { view.launch_error_after_prepare };
    view
}

/// Plans disappear on launch; sailings and landings are the existing independent live state.
/// Invoke on publication/selection changes while the panel is open, rather than each frame.
pub fn overview(bindings: &crate::Bindings, w: &World, owner: u16) -> NavalInvasionOverview {
    let mut plans: Vec<_> = w
        .naval
        .invasions
        .iter()
        .filter(|p| p.owner == owner)
        .map(|p| PlanView {
            id: p.id,
            target: p.target,
            divisions: p.divisions.clone(),
            assessment: plan_assessment(bindings, w, owner, p.id),
        })
        .collect();
    plans.sort_by_key(|p| p.id);
    let mut sailings: Vec<_> = w
        .logistics
        .transit
        .sailings
        .iter()
        .filter(|s| s.owner == owner)
        .map(|s| SailingView {
            division: s.division,
            source: w.divisions.iter().find(|d| d.id == s.division && d.owner == owner).map_or(s.target, |d| d.loc),
            target: s.target,
            arrive_day: s.arrive_day,
            days_left: s.arrive_day.saturating_sub(w.day),
            convoys: s.convoys,
            fighting_for_beach: w.day >= s.arrive_day,
        })
        .collect();
    sailings.sort_by_key(|s| s.division);
    let mut landings: Vec<_> = w
        .logistics
        .transit
        .landings
        .iter()
        .filter_map(|l| {
            let d = w.divisions.iter().find(|d| d.id == l.division && d.owner == owner && d.strength > 0)?;
            let progress = l.progress_with_country(
                w.day * 24,
                &w.st.defines,
                &aoww_sim_naval_air::naval_invasion::naval_landing_modifiers(w, bindings.naval_air, d),
            );
            let province = w.logistics.transit.sailings.iter().find(|s| s.division == d.id && s.owner == owner).map_or(d.loc, |s| s.target);
            (progress < 1.0).then_some(LandingView { division: l.division, province, progress, marines: l.marines })
        })
        .collect();
    landings.sort_by_key(|l| l.division);
    let mut units: Vec<_> = w
        .divisions
        .iter()
        .filter(|d| d.owner == owner)
        .map(|d| UnitLocationView { id: d.id, province: d.loc, alive: d.strength > 0 })
        .collect();
    units.sort_by_key(|d| d.id);
    NavalInvasionOverview { day: w.day, plans, sailings, landings, units }
}

/// Submission-time preflight over the exact published World, without cloning it.
/// Cancel preserves the existing idempotent command behavior for missing plans.
pub fn validate_command(bindings: &crate::Bindings, w: &World, command: &Command) -> Result<(), String> {
    let error = match command {
        Command::NavalInvasion(aoww_commands::NavalInvasionCommand::CreateNavalInvasion { owner: CountryId(owner), target, divisions }) => {
            aoww_sim_naval_air::naval_invasion::validate_naval_invasion_creation(
                w,
                bindings.naval_air,
                CountryId(*owner),
                *target,
                divisions,
            )
            .err()
        }
        Command::NavalInvasion(aoww_commands::NavalInvasionCommand::ExecuteNavalInvasion { owner: CountryId(owner), plan }) => {
            match w.naval.invasions.iter().find(|p| p.id == *plan && p.owner == *owner) {
                Some(p) => {
                    aoww_sim_naval_air::naval_invasion::naval_invasion_assess_launch(
                        w,
                        bindings.naval_air,
                        CountryId(*owner),
                        p.target,
                        &p.divisions,
                        aoww_sim_naval_air::naval_invasion::naval_invasion_plan_days_left(w, bindings.naval_air, p),
                    )
                    .0
                }
                None => Some(NavalInvasionError::PlanNotFound),
            }
        }
        _ => None,
    };
    error.map_or(Ok(()), |e| Err(e.command_message().to_owned()))
}
