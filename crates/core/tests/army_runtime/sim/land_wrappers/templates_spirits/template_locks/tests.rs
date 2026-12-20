//! Template scripts: deleting a template with its divisions (and disbanding them), locks against
//! the player's edits, activating an advisor, and saves.
use crate::sim::Command;
use crate::sim::WarMode;
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_sim_land::template_locks::template_locked;
use std::sync::Arc;

use crate::testkit::script;

fn world() -> (World, u16) {
    let data = crate::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    let w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    (w, 0)
}

#[test]
fn delete_unit_template_and_units_removes_both_and_disband_refunds() {
    let (mut w, ger) = world();
    let mut extra = w.training_state.templates[0][0].clone();
    extra.name = "Doomed".into();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(ger), template: extra })],
    );
    let index = w.training_state.templates[0].iter().position(|t| t.name == "Doomed").unwrap() as u8;
    for d in w.divisions.iter_mut().filter(|d| d.owner == ger).take(2) {
        d.template_id = index;
    }
    let doomed = w.divisions.iter().filter(|d| d.owner == ger && d.template_id == index).count();
    assert_eq!(doomed, 2);
    let before = (w.divisions.len(), w.pools.manpower[0], w.training_state.templates[0].len());
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("delete_unit_template_and_units = { division_template = \"Doomed\" disband = yes }"),
        ger,
    );
    assert_eq!(w.divisions.len(), before.0 - 2);
    assert_eq!(w.training_state.templates[0].len(), before.2 - 1);
    assert!(w.pools.manpower[0] > before.1, "disbanding returns manpower");
    // An unknown template is a no-op.
    crate::script::effect_dispatch::run_effects(&mut w, &script("delete_unit_template_and_units = { division_template = \"Nope\" }"), ger);
    assert_eq!(w.training_state.templates[0].len(), before.2 - 1);
}

#[test]
fn locked_templates_refuse_player_edits_until_unlocked() {
    let (mut w, ger) = world();
    let name = w.training_state.templates[0][0].name.clone();
    let mut copy = w.training_state.templates[0][0].clone();
    copy.name = "Spare".into();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(ger), template: copy })],
    );
    let spare = w.training_state.templates[0].iter().position(|t| t.name == "Spare").unwrap() as u8;
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_division_template_lock = { division_template = \"Spare\" }"), ger);
    assert!(template_locked(&w, CountryId(ger), spare) && !template_locked(&w, CountryId(ger), 0), "{name} stays free");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::DeleteTemplate { owner: CountryId(ger), index: spare })],
    );
    assert!(w.training_state.templates[0].iter().any(|t| t.name == "Spare"));
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_division_template_lock = { division_template = \"Spare\" is_locked = no }"),
        ger,
    );
    crate::script::effect_dispatch::run_effects(&mut w, &script("country_lock_all_division_template = yes"), ger);
    assert!(template_locked(&w, CountryId(ger), 0) && template_locked(&w, CountryId(ger), spare));
    crate::script::effect_dispatch::run_effects(&mut w, &script("country_lock_all_division_template = { is_locked = no }"), ger);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::DeleteTemplate { owner: CountryId(ger), index: spare })],
    );
    assert!(!w.training_state.templates[0].iter().any(|t| t.name == "Spare"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn activate_advisor_seats_a_real_advisor_for_free() {
    let Some((mut w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = w.st.tags.iter().position(|t| t == "GER").unwrap() as u16;
    let token = w
        .people
        .character_data
        .characters
        .iter()
        .flat_map(|c| &c.advisors)
        .find(|a| a.slot == "theorist" && a.token.starts_with("GER_"))
        .unwrap()
        .token
        .clone();
    let pp = w.politics.political_power[ger as usize];
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("activate_advisor = {token}")), ger);
    assert!(w.politics.ideas[ger as usize].contains(&token));
    assert_eq!(w.politics.political_power[ger as usize], pp);
}
