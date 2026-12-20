use super::{Command, CountryFindView, CountryId, FindView, Snapshot, StateFindView, World};
pub use crate::model::decisions::{
    decision_max_scroll, decision_rows, decision_scroll_limit, mission_selection, offer_cooldown_left, offer_status,
    targeted_completion_selection, targeted_launch_selection,
};

pub fn next_preferred_tactic(bindings: &crate::Bindings, w: &World, country: u16) -> Option<String> {
    let choices = aoww_sim_politics::country_overview::preferable_tactics(w, bindings.politics, CountryId(country));
    let current = aoww_sim_politics::country_overview::preferred_tactic(w, CountryId(country));
    match current.and_then(|c| choices.iter().position(|t| t == c)) {
        Some(i) => choices.get((i + 1) % choices.len()).cloned(),
        None => choices.first().cloned(),
    }
}

pub fn officer_tactic_info(bindings: &crate::Bindings, w: &World, country: u16) -> (Option<String>, i32) {
    (
        aoww_sim_politics::country_overview::preferred_tactic(w, CountryId(country)).map(str::to_owned),
        (bindings.preferred_tactic_cost)(w, CountryId(country)),
    )
}

pub fn allied_plans_visible(w: &World, country: u16) -> bool {
    aoww_sim_intel::intelligence_coordination::allied_plans_visible(w, CountryId(country))
}

pub fn plans_shared(w: &World, country: u16) -> bool {
    aoww_sim_intel::intelligence_coordination::plans_shared(w, CountryId(country))
}

pub use crate::model::government::country_tag;

pub use crate::model::government::politics_from_snapshot;

pub use crate::model::government::politics_panel;

pub fn faction_sharing_command(w: &World, owner: u16, folder: &str, enabled: bool) -> Result<Command, String> {
    let mut staged = w.clone();
    aoww_sim_politics::faction_theaters::set_faction_doctrine_sharing(&mut staged, CountryId(owner), folder, enabled)
        .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::SetFactionDoctrineSharing {
        owner: CountryId(owner),
        folder: folder.into(),
        enabled,
    }))
}
pub fn faction_sharing_toggle_command(w: &World, owner: u16, folder: &str) -> Result<Command, String> {
    faction_sharing_command(
        w,
        owner,
        folder,
        !aoww_sim_politics::faction_theaters::faction_doctrine_sharing_enabled(w, CountryId(owner), folder),
    )
}
pub fn faction_theater_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    theater: u32,
    commander: u32,
    mut members: Vec<u16>,
    mut regions: Vec<u16>,
) -> Result<Command, String> {
    members.sort_unstable();
    members.dedup();
    regions.sort_unstable();
    regions.dedup();
    let mut staged = w.clone();
    aoww_sim_politics::faction_theaters::set_faction_theater(
        &mut staged,
        bindings.politics,
        CountryId(owner),
        theater,
        commander,
        &members,
        &regions,
    )
    .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::SetFactionTheater {
        owner: CountryId(owner),
        theater,
        commander,
        members,
        regions,
    }))
}
pub fn faction_theater_remove_command(w: &World, owner: u16, theater: u32) -> Result<Command, String> {
    let mut staged = w.clone();
    aoww_sim_politics::faction_theaters::remove_faction_theater(&mut staged, CountryId(owner), theater)
        .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::RemoveFactionTheater { owner: CountryId(owner), theater }))
}

pub fn colonial_recruitment_panel(w: &World, owner: u16) -> crate::view::government::ColonialRecruitmentPanel {
    use crate::view::government::{ColonialRecruitmentChoice, ColonialRecruitmentPanel};
    let mut panel = ColonialRecruitmentPanel { country: owner, revision: w.session.player_command_journal.revision, choices: Vec::new() };
    let c = owner as usize;
    if c >= w.st.n_countries {
        return panel;
    }
    for s in 0..w.st.n_countries {
        if !w.alive.get(s).copied().unwrap_or(false) || w.diplomacy.subjects.overlord.get(s).copied().flatten() != Some(owner) {
            continue;
        }
        let Some(share) = crate::query::client::colonial_manpower_share(w, aoww_types::cast::to_u16(s)).filter(|share| *share > 0.0) else {
            continue;
        };
        let Some(subject_tag) = w.st.tags.get(s) else {
            continue;
        };
        let own_templates = w.training_state.templates.get(c).map(Vec::as_slice).unwrap_or(&[]);
        let own_training_len = w.training_state.training.get(c).map_or(0, Vec::len);
        for (index, source) in w.training_state.templates.get(s).into_iter().flatten().enumerate().take(256) {
            let name = format!("{} ({subject_tag})", source.name);
            let cached = own_templates.iter().find(|t| t.name == name);
            let t = cached.unwrap_or(source);
            let (sf, other) = t.special_forces_split(&w.st.unit_data);
            let blocked = if own_training_len >= 100 {
                Some("Training capacity reached".into())
            } else if cached.is_none()
                && (own_templates.len() >= 256
                    || w.training_state.next_template_id == u32::MAX
                    || w.training_state.templates.iter().flatten().any(|t| t.id == w.training_state.next_template_id))
            {
                Some("No room for a copied subject template".into())
            } else if !aoww_sim_politics::special_forces::special_forces_change_allowed(w, CountryId(owner), sf as i64, other as i64) {
                Some("Special forces capacity reached".into())
            } else {
                None
            };
            panel.choices.push(ColonialRecruitmentChoice {
                subject: subject_tag.clone(),
                template: aoww_types::cast::to_u8(index),
                template_id: source.id,
                name: source.name.clone(),
                manpower_share: share,
                manpower: t.manpower_cost_from(&w.st.unit_data),
                days: aoww_sim_land::division_template::country_training_days(w, c, t),
                blocked,
            });
        }
    }
    panel
}

pub use crate::model::government::advisor_offered;

pub fn advisor_error(bindings: &crate::Bindings, w: &World, owner: u16, character: u32, advisor: u32, seat: u32) -> Option<&'static str> {
    (bindings.advisor_error)(w, CountryId(owner), character, advisor, seat)
}

pub use crate::model::government::law_selection;

pub use crate::model::government::event_focus_key;

pub use crate::model::government::event_tech_key;

pub use crate::model::government::event_title_key;

pub fn find_candidates(w: &World, snap: &Snapshot, data: &dyn aoww_data::world_data::ScenarioCatalog) -> FindView {
    FindView {
        countries: data
            .countries()
            .iter()
            .enumerate()
            .map(|(index, country)| CountryFindView {
                tag: country.tag.clone(),
                capital: snap.capital.get(index).copied().filter(|&p| (p as usize) < w.st.map.num_provinces()),
            })
            .collect(),
        states: data
            .states()
            .iter()
            .enumerate()
            .map(|(index, state)| StateFindView { id: state.id, capital: w.st.states.get(index).map(|st| st.capital) })
            .collect(),
    }
}

pub use crate::model::government::province_center;

pub use crate::model::government::political_advisor_candidate_count;

/// Current military-spirit choices for the officer panel and offscreen shots.
/// Prices, eligibility and rejection reasons remain owned by Core's validator.
pub fn military_spirits(
    bindings: &crate::Bindings,
    world: &aoww_world::World,
    owner: u16,
) -> Vec<aoww_sim_land::military_spirits::MilitarySpiritOption> {
    aoww_sim_land::military_spirits::military_spirit_options(world, bindings.land, CountryId(owner))
}
