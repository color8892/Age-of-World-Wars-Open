//! Query/view-asserting tests extracted from `aoww-core` root, script, and politics test files.

use aoww_commands::{Command, CountryCommand};
use aoww_core::decisions::{Category, Decision, Mission};
use aoww_core::sim::{CountryId, WarMode, decision_state};
use aoww_core::testkit::{leader_sickness_world, real_world, script, world};
use std::collections::HashMap;
use std::sync::Arc;

#[test]
fn decision_variable_cost_and_duration_snapshot_are_live_and_unknown_is_not_free() {
    let (mut w, data) = world(WarMode::None);
    let c = data.tag("GER").unwrap();
    let defs = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().decision_data);
    let category = defs.categories.len() as u16;
    defs.categories.push(Category { id: "test_lifecycle".into(), ..Default::default() });
    let d = defs.decisions.len() as u16;
    defs.decisions.push(Decision {
        id: "test_lifecycle_decision".into(),
        category,
        cost: 10,
        days_remove: 5,
        cost_variable: Some("test_price".into()),
        remove_days_variable: Some("test_duration".into()),
        ..Default::default()
    });
    defs.missions.push(Mission { id: "test_lifecycle_mission".into(), category, ..Default::default() });
    for list in &mut w.statecraft.missions.mission_activation_seen {
        list.push(false);
    }
    for list in &mut w.statecraft.missions.mission_ever_activated {
        list.push(false);
    }
    w.politics.political_power[c as usize] = 10_000;
    assert_eq!(aoww_core::sim::world_decisions::decision_state(&w, CountryId(c), d), Some((decision_state::UNAVAILABLE, 0)));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_variable = { test_price = 25 } set_variable = { test_duration = 8 }"),
        c,
    );
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(c));
    assert_eq!(snap.decision_costs.get(&d), Some(&25));
    let pp = w.politics.political_power[c as usize];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(CountryCommand::TakeDecision { owner: CountryId(c), decision: d })],
    );
    assert_eq!(w.politics.political_power[c as usize], pp - 2_500);
    assert!(w.statecraft.decisions.decisions_active[c as usize].contains(&(d, 8)));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed all-DLC CHI history, geography and MIOs")]
fn native_chi_mio_query_projections_and_state_owner_match_world() {
    let (mut w, data) = real_world(WarMode::None).expect("native all-DLC history is mandatory, never skip");
    let owner = data.tag("CHI").unwrap();
    let native = [("CHI_shanghai_arsenal", 613u32), ("CHI_jinling_arsenal_organization", 1035u32)];
    let rows = crate::query::economy_ui::mio_organizations(&aoww::query::RULES, &w, owner);
    for (token, id) in native {
        let state = data.states.iter().position(|s| s.id == id).expect("native MIO location");
        assert_eq!(crate::query::client::state_owner(&w, state), owner);
        assert_eq!(aoww_world::state_holder(&w, state), owner);
        let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(owner), token)
            .expect("actual domestic native organization, not foreign fallback");
        assert_eq!(aoww_core::sim::mio::mio_country(&w, m), owner);
        assert!(aoww_core::sim::mio::mio_enabled(&w, m));
        assert!(rows.iter().any(|r| r.summary.token == token && r.summary.enabled));
    }
    let (organization, _location, m, line) = native
        .into_iter()
        .find_map(|(token, id)| {
            let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(owner), token)?;
            w.production.production_lines[owner as usize]
                .iter()
                .find(|l| aoww_core::sim::mio::can_assign_mio(&w, aoww_types::CountryId(owner), l.id, Some(m)).is_ok())
                .map(|l| (token, id, m, l.id))
        })
        .expect("neither real initial native organization has a compatible existing domestic line");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(CountryCommand::SetHumanCountry { owner: CountryId(owner) }),
            Command::Country(CountryCommand::ManualFocus { owner: CountryId(owner) }),
            Command::Economy(aoww_commands::EconomyCommand::AssignMio {
                owner: CountryId(owner),
                line_id: line,
                organization: Some(organization.into()),
            }),
        ],
    );
    assert!(w.production.mio.mios[m as usize].lines.contains(&line));
    let panel = crate::query::economy_ui::mio_line_panel(&aoww::query::RULES, &w, owner, None, Some(line));
    assert!(panel.assignments.iter().any(|r| r.organization.as_deref() == Some(organization) && r.selected && r.blocked.is_none()));
}

#[test]
fn event_from_state_roundtrips_encoded_state_ids() {
    assert_eq!(crate::query::event_from_state(0), None);
    let base = 0x8000u16;
    assert_eq!(crate::query::event_from_state(base | 3), Some(3));
}

#[test]
fn event_choices_query_filters_unavailable_options() {
    let (mut w, _) = world(WarMode::None);
    let (root, warnings) =
        aoww_core::pdx::parse("country_event = { id = query.choice option = { trigger = { has_country_flag = opt0 } } option = {} }");
    assert!(warnings.is_empty(), "{warnings:?}");
    let def = aoww_core::events::parse_event(root.get_block("country_event").unwrap(), &HashMap::new(), "country_event").unwrap();
    let defs = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().events);
    let id = defs.events.len() as u32;
    defs.index.insert("query.choice".into(), id);
    defs.events.push(def);
    assert_eq!(aoww_core::script::event_sources::player_event_choices(&mut w, id, aoww_types::CountryId(0), 1), vec![1]);
    w.script_vars.flags[0].insert("opt0".into());
    assert_eq!(aoww_core::script::event_sources::player_event_choices(&mut w, id, aoww_types::CountryId(0), 1), vec![0, 1]);
}

#[test]
fn state_transfer_updates_snapshot_and_political_map_colors() {
    let (mut w, _) = world(WarMode::None);
    let target_state = w.state_owner.iter().position(|&c| c == 1).unwrap();
    let state_id = w.st.states[target_state].id;
    let prov = w.st.states[target_state].provinces.iter().copied().find(|&p| w.st.is_land(p as usize)).unwrap() as usize;
    let zero_land = w.capital[0].index();
    let tag0 = w.st.tags[0].clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{state_id} = {{ set_state_owner = {tag0} set_state_controller = {tag0} }}")),
        0,
    );
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &w);
    let colors = crate::map_colors::province_colors(&w.st, &snap, crate::view::MapMode::Political);
    assert_eq!(colors[prov], colors[zero_land]);
}

#[test]
fn exiles_query_tracks_hosted_exiles_across_countries() {
    let data = aoww_core::testkit::grid_data(24, 6, &["GER", "FRA", "ENG", "USA"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let (fra, eng, usa) = (1u16, 2u16, 3u16);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("become_exiled_in = { target = ENG legitimacy = 80 }"), fra);
    let view = crate::query::government::exiles(&aoww::query::RULES, &w, eng);
    assert_eq!(view.len(), 1);
    assert_eq!((view[0].appearance.country, view[0].host), (fra, eng));
    assert!(view[0].hosted_by_viewer);
    assert_eq!(crate::query::government::exiles(&aoww::query::RULES, &w, fra).len(), 1);
    assert!(crate::query::government::exiles(&aoww::query::RULES, &w, usa).is_empty());
}

#[test]
fn army_panel_projects_sick_commander_health() {
    let (mut w, ch) = leader_sickness_world();
    aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    let view = crate::query::army_panel(&aoww::query::RULES, &w, 0);
    assert!(view.commanders.iter().find(|c| c.id == ch).unwrap().health.as_ref().unwrap().sick);
}

#[test]
fn occupation_rules_choices_hide_hidden_unknown_and_keep_visible_unavailable() {
    const LAWS: &str = r#"
        baseline = { default_law = yes gui_order = 10 }
        legacy_unknown_available = { gui_order = 20 available = { unknown_occupation_gate = yes } }
        hidden = { visible = { always = no } }
        scoped = {
            gui_order = 2 visible = { ROOT = { tag = GER } }
            available = { ROOT = { tag = GER } FROM = { tag = POL } has_country_flag = allow_occupation }
        }
        no_from_visible = { visible = { FROM = { always = yes } } }
        unknown_visible = { visible = { unknown_occupation_gate = yes } }
        visible_unavailable = { visible = { always = yes } available = { always = no } }
        malformed_visible = { visible = broken }
        repeated_visible = { visible = { always = yes } visible = { always = yes } }
        malformed_available = { available = broken }
        repeated_available = { available = { always = yes } available = { always = yes } }
        malformed_not_visible = { visible = { NOT = yes } }
        malformed_or_visible = { visible = { OR = yes } }
        malformed_and_visible = { visible = { AND > { always = yes } } }
        malformed_if_visible = { visible = { if = yes } }
        malformed_limit_visible = { visible = { if = { limit = yes } } }
        malformed_not_available = { available = { NOT = yes } }
        malformed_or_available = { available = { OR = yes } }
        malformed_and_available = { available = { AND > { always = yes } } }
        malformed_if_available = { available = { if = yes } }
        malformed_limit_available = { available = { if = { limit = yes } } }
    "#;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    struct Directory(std::path::PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let dir = Directory(std::env::temp_dir().join(format!(
        "aoww-query-occupation-rules-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )));
    std::fs::create_dir(&dir.0).unwrap();
    std::fs::write(dir.0.join("laws.txt"), LAWS).unwrap();
    let catalog = aoww_core::occupation_laws::load(&dir.0);
    let (mut w, data) = world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let default = catalog.default;
    Arc::make_mut(&mut w.st).occupation_laws = Arc::new(catalog);
    w.occupation.default_occupation_law.fill(default);
    let law = |id: &str| w.st.occupation_laws.laws.iter().position(|law| law.id == id).unwrap() as u16;
    let choices = crate::query::app::occupation_law_choices(&aoww::query::RULES, &w, ger, Some(pol));
    for id in ["hidden", "unknown_visible", "no_from_visible", "malformed_visible", "repeated_visible"] {
        assert!(!choices.iter().any(|choice| choice.index == law(id) as usize), "{id}");
    }
    let row = choices.iter().find(|choice| choice.index == law("visible_unavailable") as usize).unwrap();
    assert_eq!(row.error.as_deref(), Some("occupation law is not currently available"));
    let scoped = choices.iter().find(|choice| choice.index == law("scoped") as usize).unwrap();
    assert_eq!(scoped.error.as_deref(), Some("occupation law is not currently available"));
    assert!(choices.iter().any(|choice| choice.name_key == "baseline" && choice.selected && choice.error.is_none()));
    assert_eq!(
        aoww_core::sim::occupation_rules::occupation_law_check(&w, CountryId(ger), Some(pol), law("hidden")).map_err(|e| e.to_string()),
        Err("occupation law is not visible for this country".to_string())
    );
}

#[test]
fn special_projects_support_command_and_scientists_query_project_support_facility() {
    let (w, _) = world(WarMode::None);
    let _ = crate::query::special_projects::scientists(&aoww::query::RULES, &w, 0);
    let recall = crate::query::special_projects::support_command(&aoww::query::RULES, &w, 0, "test_scientist", None);
    let _ = recall;
}

#[test]
fn hq_hospital_designer_support_choice_toggles_hq_field_hospital() {
    let (w, _) = world(WarMode::None);
    let support = crate::query::designers::SUPPORT_NAMES.iter().position(|&s| s == "hq_field_hospital").unwrap();
    let mut draft = aoww_core::sim::DivisionTemplate::standard_infantry();
    draft.is_army_hq = true;
    assert!(crate::query::designers::division_toggle_support(&mut draft, support));
    assert!(draft.has_extra_support("hq_field_hospital"));
    let _ = crate::query::army_abilities::hq_root_command(&w, 0, aoww_core::sim::ArmyAbilityScope::Army(1), u32::MAX);
}
