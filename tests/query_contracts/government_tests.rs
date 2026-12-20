use crate::query::government::{colonial_recruitment_panel, diplomacy_panel};
use aoww_commands::Command;
use aoww_core::sim::WarMode;
use aoww_types::CountryId;
#[test]
fn diplomacy_toggle_previews_share_live_command_costs_and_free_cancellation() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.politics.political_power[0] = 0;
    let before = aoww_core::testkit::world_bytes(&w);
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &w);
    let p = diplomacy_panel(&aoww::query::RULES, &w, &snap, 0, 1);
    assert!(p.embargo_toggle.is_err());
    assert!(p.improve_relations_toggle.is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    w.politics.political_power[0] = 100_000;
    w.statecraft.world_tension.tension = 1000;
    let p = diplomacy_panel(&aoww::query::RULES, &w, &crate::query::take_snapshot(&aoww::query::RULES, &w), 0, 1);
    assert!(p.embargo_toggle.is_ok());
    assert!(p.improve_relations_toggle.is_ok());
    let starting = w.politics.political_power[0];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Diplomacy(aoww_commands::DiplomacyCommand::Embargo { owner: CountryId(0), target: 1, on: true }),
            Command::Diplomacy(aoww_commands::DiplomacyCommand::ImproveRelations { owner: CountryId(0), target: 1, on: true }),
        ],
    );
    assert_eq!(w.politics.political_power[0], starting - p.embargo_cost_hundredths - p.improve_relations_cost_hundredths);
    w.politics.political_power[0] = 0;
    let p = diplomacy_panel(&aoww::query::RULES, &w, &crate::query::take_snapshot(&aoww::query::RULES, &w), 0, 1);
    assert!(p.embargoed && p.improving_relations);
    assert!(p.embargo_toggle.is_ok() && p.improve_relations_toggle.is_ok());
    assert_eq!((p.embargo_cost_hundredths, p.improve_relations_cost_hundredths), (0, 0));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Diplomacy(aoww_commands::DiplomacyCommand::Embargo { owner: CountryId(0), target: 1, on: false }),
            Command::Diplomacy(aoww_commands::DiplomacyCommand::ImproveRelations { owner: CountryId(0), target: 1, on: false }),
        ],
    );
    assert!(!aoww_sim_economy::market::is_embargoed_by(&w, 1, 0) && !aoww_sim_politics::relations::is_improving_relations(&w, 0, 1));
    assert_eq!(w.politics.political_power[0], 0);
}
#[test]
fn colonial_template_projection_uses_owned_subject_tier_and_actual_source_ids() {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.diplomacy.subjects.overlord[1] = Some(0);
    w.diplomacy.subjects.autonomy_state[1] = "autonomy_puppet".into();
    std::sync::Arc::make_mut(&mut w.st).autonomy_states.iter_mut().find(|t| t.id == "autonomy_puppet").unwrap().manpower_share = 0.75;
    w.training_state.training[0].clear();
    let before = aoww_core::testkit::world_bytes(&w);
    let p = colonial_recruitment_panel(&w, 0);
    assert!(!p.choices.is_empty());
    assert_eq!(p.choices[0].subject, w.st.tags[1]);
    assert_eq!(p.choices[0].template_id, w.training_state.templates[1][0].id);
    assert_eq!(p.choices[0].manpower_share, 0.75);
    assert!(p.choices[0].blocked.is_none());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    w.training_state.training[0].resize(100, Default::default());
    assert!(colonial_recruitment_panel(&w, 0).choices.iter().all(|c| c.blocked.is_some()));
    w.diplomacy.subjects.overlord[1] = None;
    assert!(colonial_recruitment_panel(&w, 0).choices.is_empty());
}
