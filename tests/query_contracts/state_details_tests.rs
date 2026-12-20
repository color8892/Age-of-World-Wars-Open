use crate::query::state_details::{garrison_command, law_command, occupation_options, state_live_details, state_repair_command};
use crate::view::state_details::{GarrisonChoice, LawChoice, OccupationOptions, StateLiveDetails};
use aoww_commands::Command;
use aoww_core::country_ai::BuildingKind;
use aoww_core::sim::{CountryId, DivisionTemplate, WarMode, WeatherCondition};
use aoww_types::NONE;
use aoww_world::World;

fn setup() -> Option<(World, u16, usize, u32)> {
    let (w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let player = data.tag("GER").unwrap();
    let state = w.st.states.iter().position(|s| s.id == 64).unwrap();
    let province = w.st.states[state].capital;
    Some((w, player, state, province))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn state_live_weather_uses_selected_province_cache_and_never_mutates_world() {
    let Some((mut w, player, state, province)) = setup() else { return };
    let other = *w.st.states[state].provinces.iter().find(|&&p| p != province).unwrap();
    w.state_grid.weather[province as usize] = WeatherCondition::MonsoonRain;
    w.state_grid.weather[other as usize] = WeatherCondition::DeepSnow;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(state_live_details(&aoww::query::RULES, &w, player, province).unwrap().weather, Some(WeatherCondition::MonsoonRain));
    assert_eq!(state_live_details(&aoww::query::RULES, &w, player, other).unwrap().weather, Some(WeatherCondition::DeepSnow));
    assert!(state_live_details(&aoww::query::RULES, &w, player, u32::MAX).is_none());
    assert!(state_live_details(&aoww::query::RULES, &w, NONE, province).is_none());
    let sea = w.st.map.defs.iter().position(|d| d.kind == aoww_core::map::ProvKind::Sea).unwrap() as u32;
    assert!(state_live_details(&aoww::query::RULES, &w, player, sea).is_none());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn state_live_repairs_queue_only_the_selected_state_and_show_physical_damage() {
    let Some((mut w, player, state, province)) = setup() else { return };
    w.production.build_queue[player as usize].clear();
    let other = w.st.states.iter().enumerate().find(|(s, _)| *s != state && aoww_world::state_holder(&w, *s) == player).unwrap().0;
    w.buildings.state_civ[state] = 3;
    w.buildings.state_civ_damage[state] = 2;
    w.buildings.state_civ_damage[other] = 1;
    let view = state_live_details(&aoww::query::RULES, &w, player, province).unwrap();
    let row = view.buildings.as_ref().unwrap().iter().find(|r| r.kind == BuildingKind::CivilFactory).unwrap();
    assert_eq!((row.working_thousandths, row.damaged_thousandths, row.queued_repairs), (3000, 2000, 0));
    let command = state_repair_command(&view, player).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    let queued = state_live_details(&aoww::query::RULES, &w, player, province).unwrap();
    let row = queued.buildings.as_ref().unwrap().iter().find(|r| r.kind == BuildingKind::CivilFactory).unwrap();
    assert_eq!(row.queued_repairs, 2);
    assert_eq!(row.damaged_thousandths, 2000, "queued repairs are still physical damage");
    assert!(w.production.build_queue[player as usize].iter().all(|p| !p.repair || p.state as usize == state));
    assert!(queued.repair_error.is_some());
    assert!(state_repair_command(&queued, player).is_none());
    assert_eq!(w.buildings.state_civ_damage[other], 1);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn state_live_split_control_hides_foreign_factories_and_foreign_provincial_damage() {
    let Some((mut w, player, state, province)) = setup() else { return };
    let foreign = w.st.tags.iter().position(|t| t == "POL").unwrap() as u16;
    let local = *w.st.states[state].provinces.iter().find(|&&p| p != province).unwrap();
    for &p in &w.st.states[state].provinces {
        w.controller[p as usize] = aoww_types::CountryId(foreign);
    }
    w.controller[local as usize] = aoww_types::CountryId(player);
    w.buildings.state_civ_damage[state] = 7;
    w.buildings.land_forts[local as usize] = 1;
    w.buildings.land_fort_damage[local as usize] = 2;
    w.buildings.land_fort_damage[province as usize] = 9;
    let partial = state_live_details(&aoww::query::RULES, &w, player, local).unwrap();
    let rows = partial.buildings.unwrap();
    assert!(rows.iter().all(|r| r.kind != BuildingKind::CivilFactory));
    let fort = rows.iter().find(|r| r.kind == BuildingKind::LandFort).unwrap();
    assert_eq!((fort.working_thousandths, fort.damaged_thousandths), (1000, 2000));
    assert!(partial.occupation.is_none());
    w.controller[local as usize] = aoww_types::CountryId(foreign);
    let hidden = state_live_details(&aoww::query::RULES, &w, player, local).unwrap();
    assert!(hidden.buildings.is_none());
    assert!(hidden.repair_error.is_some());
    assert!(hidden.weather.is_some(), "map weather remains the actual cache value");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn state_live_infrastructure_damage_counter_and_ledger_are_not_counted_twice() {
    let Some((mut w, player, state, province)) = setup() else { return };
    for &p in &w.st.states[state].provinces {
        w.buildings.infra_damage[p as usize] = 0;
    }
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, province, BuildingKind::Infrastructure, 1);
    assert_eq!(w.buildings.infra_damage[province as usize], 1);
    let row = state_live_details(&aoww::query::RULES, &w, player, province)
        .unwrap()
        .buildings
        .unwrap()
        .into_iter()
        .find(|r| r.kind == BuildingKind::Infrastructure)
        .unwrap();
    assert_eq!(row.damaged_thousandths, 1000);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn state_live_legacy_infrastructure_counter_damage_is_queueable_without_nuclear_ledger() {
    let Some((mut w, player, state, province)) = setup() else { return };
    w.production.build_queue[player as usize].clear();
    for &p in &w.st.states[state].provinces {
        w.buildings.infra_damage[p as usize] = 0;
    }
    w.strategic.nuclear_building_damage.retain(|d| d.state as usize != state || d.kind != BuildingKind::Infrastructure);
    w.buildings.infra_damage[province as usize] = 2;
    let view = state_live_details(&aoww::query::RULES, &w, player, province).unwrap();
    assert!(view.repair_error.is_none());
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[state_repair_command(&view, player).unwrap()]);
    let projects: Vec<_> =
        w.production.build_queue[player as usize].iter().filter(|p| p.repair && p.kind == BuildingKind::Infrastructure).collect();
    assert_eq!(projects.len(), 2);
    assert!(projects.iter().all(|p| p.state as usize == state && p.province == province));
    let row = state_live_details(&aoww::query::RULES, &w, player, province)
        .unwrap()
        .buildings
        .unwrap()
        .into_iter()
        .find(|r| r.kind == BuildingKind::Infrastructure)
        .unwrap();
    assert_eq!((row.damaged_thousandths, row.queued_repairs), (2000, 2));
    assert_eq!(w.buildings.infra_damage[province as usize], 2, "queueing does not complete repairs");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn state_live_fractional_damage_respects_actual_facility_and_reactor_operation_gates() {
    let Some((mut w, player, state, province)) = setup() else { return };
    w.strategic.nuclear_reactors.retain(|r| r.state as usize != state);
    w.strategic.nuclear_reactors.push(Default::default());
    let reactor = w.strategic.nuclear_reactors.last_mut().unwrap();
    reactor.state = state as u32;
    reactor.kind = 0;
    reactor.levels = 2;
    reactor.damaged = 1;
    reactor.damage_fraction = 250;
    let provinces = w.st.states[state].provinces.clone();
    w.strategic.special_projects.sp_facilities.retain(|f| !provinces.contains(&f.province));
    let (id, specialization) =
        w.st.special_projects.facilities.iter().find(|(id, _)| BuildingKind::facility_from_id(id).is_some()).unwrap();
    let kind = BuildingKind::facility_from_id(id).unwrap();
    let specialization = *specialization;
    w.strategic.special_projects.sp_facilities.push(aoww_core::sim::special_projects::Facility {
        province,
        country: player,
        specialization,
        damage: 250,
        ..Default::default()
    });
    let rows = state_live_details(&aoww::query::RULES, &w, player, province).unwrap().buildings.unwrap();
    let reactor = rows.iter().find(|r| r.kind == BuildingKind::NuclearReactor).unwrap();
    assert_eq!(
        (reactor.working_thousandths, reactor.damaged_thousandths),
        (1000, 1250),
        "fractional reactor carry does not disable its remaining whole level"
    );
    let facility = rows.iter().find(|r| r.kind == kind).unwrap();
    assert_eq!((facility.working_thousandths, facility.damaged_thousandths), (0, 250), "any actual facility damage pauses research");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn state_live_occupation_lists_templates_after_mixed_armor_and_maps_law_target() {
    let Some((mut w, former_owner, state, province)) = setup() else { return };
    let player = w.st.tags.iter().position(|t| t == "POL").unwrap() as u16;
    for &p in &w.st.states[state].provinces {
        w.controller[p as usize] = aoww_types::CountryId(player);
    }
    let mut mixed = DivisionTemplate { name: "Mixed unavailable".into(), id: 700_001, ..Default::default() };
    mixed.set_layout_cells(&[(0, 0, "light_armor"), (1, 0, "medium_armor")], &w.st.unit_data).unwrap();
    assert!(mixed.mixed_armor());
    w.training_state.templates[player as usize].push(mixed);
    let blocked = w.training_state.templates[player as usize].len() as u8 - 1;
    let mut valid = DivisionTemplate::standard_infantry();
    valid.name = "Reachable after mixed".into();
    valid.id = 700_002;
    w.training_state.templates[player as usize].push(valid);
    w.training_state.next_template_id = w.training_state.next_template_id.max(700_003);
    let index = w.training_state.templates[player as usize].len() as u8 - 1;
    let before = aoww_core::sim::world_day::checksum(&w);
    let view = state_live_details(&aoww::query::RULES, &w, player, province).unwrap();
    assert_eq!(view.occupation.unwrap().country, former_owner);
    let options = occupation_options(&aoww::query::RULES, &w, player, Some(former_owner)).unwrap();
    assert_eq!(options.target_tag.as_deref(), Some("GER"));
    assert!(options.templates.iter().find(|t| t.index == blocked).unwrap().error.is_some());
    assert!(garrison_command(&options, player, blocked).is_none());
    assert_eq!(options.templates.iter().find(|t| t.index == index).unwrap().template_id, 700_002);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[garrison_command(&options, player, index).unwrap()]);
    assert_eq!(w.occupation.garrison_template[player as usize], index);
    let law = options.laws.iter().find(|l| !l.selected).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[law_command(&options, player, law.index).unwrap()]);
    let now = occupation_options(&aoww::query::RULES, &w, player, Some(former_owner)).unwrap();
    assert!(now.laws.iter().any(|l| l.index == law.index && l.selected));
    assert!(occupation_options(&aoww::query::RULES, &w, player, Some(player)).is_none());
    assert!(occupation_options(&aoww::query::RULES, &w, player, Some(NONE)).is_none());
}

#[test]
fn state_live_repair_command_uses_runtime_index_instead_of_original_state_id() {
    let mut view = StateLiveDetails {
        state: 7,
        id: 64,
        province: 123,
        state_controlled: true,
        weather: None,
        buildings: Some(vec![]),
        repair_error: None,
        occupation: None,
        recruitment: None,
        recruitment_error: None,
    };
    assert!(matches!(
        state_repair_command(&view, 2),
        Some(Command::Economy(aoww_commands::EconomyCommand::QueueStateRepairs { owner: CountryId(2), state: 7 }))
    ));
    view.repair_error = Some("already queued".into());
    assert!(state_repair_command(&view, 2).is_none());
}

#[test]
fn state_live_choice_commands_refuse_unknown_and_unavailable_indices() {
    let options = OccupationOptions {
        target: Some(3),
        target_tag: Some("POL".into()),
        laws: vec![
            LawChoice { index: 2, name_key: "civilian_oversight".into(), selected: false, error: None },
            LawChoice {
                index: 5,
                name_key: "special_law".into(),
                selected: false,
                error: Some("Availability could not be confirmed".into()),
            },
        ],
        templates: vec![GarrisonChoice {
            index: 4,
            template_id: 41,
            name: "Mixed".into(),
            selected: false,
            error: Some("mixed armor".into()),
        }],
    };
    assert!(matches!(
        law_command(&options, 1, 2),
        Some(Command::Country(aoww_commands::CountryCommand::SetOccupationLaw { owner: CountryId(1), target: Some(3), law: 2 }))
    ));
    assert!(law_command(&options, 1, 5).is_none(), "a visible law with an availability error must not produce a command");
    assert!(law_command(&options, 1, 99).is_none());
    assert!(garrison_command(&options, 1, 4).is_none());
    assert!(garrison_command(&options, 1, 99).is_none());
}

#[test]
fn state_recruitment_query_matches_authoritative_report_and_hides_foreign_split_control() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let state = 0;
    let capital = w.st.states[state].capital;
    let holder = w.controller[capital as usize];
    let foreign = (0..w.st.n_countries as u16).find(|&c| c != holder && w.alive[c as usize]).unwrap();
    let clicked = *w.st.states[state].provinces.iter().find(|&&p| p != capital).expect("split fixture needs a noncapital province");
    w.controller[clicked as usize] = aoww_types::CountryId(foreign);
    let expected = aoww_core::sim::state_recruitment::state_recruitment_report(&w, holder.raw(), state)
        .expect("known synthetic entitlement inputs")
        .expect("capital holder sees report");
    let before = aoww_core::testkit::world_bytes(&w);
    let own = state_live_details(&aoww::query::RULES, &w, holder.raw(), clicked).unwrap();
    assert_eq!(own.recruitment, Some(expected));
    assert!(own.recruitment_error.is_none());
    let other = state_live_details(&aoww::query::RULES, &w, foreign, clicked).unwrap();
    assert!(!other.state_controlled);
    assert!(other.recruitment.is_none() && other.recruitment_error.is_none());
    assert!(before == aoww_core::testkit::world_bytes(&w), "state report query must remain read-only");
}
#[test]
fn state_recruitment_query_preserves_owned_unknown_error_without_foreign_disclosure() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let state = 0;
    let capital = w.st.states[state].capital;
    let holder = w.controller[capital as usize];
    let foreign = (0..w.st.n_countries as u16).find(|&c| c != holder && w.alive[c as usize]).unwrap();
    let parse = |text: &str| aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("query_unknown_recruitment".into(), parse("enable={always=yes} local_non_core_manpower=unresolved_recruitment_source"));
    let id = w.st.states[state].id;
    let tag = w.st.tags[holder.index()].clone();
    // This local modifier applies only to non-core recruitment: establish that
    // premise through the real STATE effect, not an artificial error setter.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &parse(&format!("{id} = {{ remove_core_of = {tag} add_dynamic_modifier = {{ modifier = query_unknown_recruitment }} }}")),
        holder.raw(),
    );
    assert!(!aoww_world::state_has_core(&w, holder, state), "unknown local non-core source must actually be relevant");
    assert!(w.state_grid.state_dynamic_mods[state].contains("query_unknown_recruitment"), "formal STATE attachment must be present");
    let expected = aoww_core::sim::state_recruitment::state_recruitment_report(&w, holder.raw(), state)
        .expect_err("unknown active native key must not become zero");
    let before = aoww_core::testkit::world_bytes(&w);
    let own = state_live_details(&aoww::query::RULES, &w, holder.raw(), capital).unwrap();
    assert!(own.recruitment.is_none());
    assert_eq!(own.recruitment_error.as_deref(), Some(expected.as_str()));
    let other = state_live_details(&aoww::query::RULES, &w, foreign, capital).unwrap();
    assert!(other.recruitment.is_none() && other.recruitment_error.is_none());
    assert!(before == aoww_core::testkit::world_bytes(&w), "owned error/foreign privacy query may not alter simulation");
}
