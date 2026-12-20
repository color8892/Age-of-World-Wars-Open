//! Technology sharing: start memberships, the effects and trigger, the research bonus, and saves.
use aoww_core::testkit::steps::in_tech_sharing_group;
use aoww_core::testkit::steps::tech_sharing_bonus;
#[cfg(test)]
use aoww_sim_politics::tech_sharing::tech_sharing_groups_of;
use std::sync::Arc;

use aoww_core::sim::World;
use aoww_core::sim::{Command, CountryId, ResearchBonus, WarMode};
use aoww_core::tech::{TechData, Technology};
use aoww_sim_politics::tech_sharing::TechSharingData;

use aoww_core::testkit::script;

fn tech(id: &str, folder: &str, categories: &[&str]) -> Technology {
    Technology {
        tactics: Vec::new(),
        id: id.into(),
        folder: folder.into(),
        source_file: String::new(),
        sub_technology_parents: Vec::new(),
        x: 0,
        y: 0,
        start_year: 1936,
        research_cost: 1.0,
        prerequisites: Vec::new(),
        leads_to: Vec::new(),
        xor: Vec::new(),
        ai_weight: 1.0,
        categories: categories.iter().map(|c| (*c).to_owned()).collect(),
        ai_will_do: None,
        allow: None,
        research_speed: 0.0,
        factory_output: 0.0,
        civ_speed: 0.0,
        soft_attack: 0.0,
        hard_attack: 0.0,
        defense: 0.0,
        enables: Vec::new(),
        enables_subunits: Vec::new(),
        enables_modules: Vec::new(),
        enables_buildings: Vec::new(),
        refinery_rubber: 0,
        sub_unit_modifiers: Default::default(),
        country_modifiers: Default::default(),
        ideology_acceptance: Default::default(),
        special_project_speed_modifiers: Default::default(),
        special_project_specialization: Vec::new(),
    }
}

/// Groups parsed by the real loader from synthetic text (no game files).
const GROUPS: &str = r#"
technology_sharing_group = {
    id = all_research
    research_sharing_per_country_bonus = 0.1
}
technology_sharing_group = {
    id = radio_research
    research_sharing_per_country_bonus = 0.2
    categories = { radio }
}
technology_sharing_group = {
    id = guarded_research
    research_sharing_per_country_bonus = 0.1
    available = { has_country_flag = sharing_allowed }
}
technology_sharing_group = {
    id = unknown_research
    research_sharing_per_country_bonus = 0.1
    available = { completely_unsupported_trigger_xyz = yes }
}
technology_sharing_group = {
    id = scripted_research
    research_sharing_per_country_bonus = some_scripted_value
}
"#;

const TAGS: [&str; 6] = ["ENG", "CAN", "AST", "NZL", "SAF", "GER"];

/// Six countries; ENG, CAN and AST start in `all_research` (plus an undefined group that is
/// dropped). Technology 0 is a rifle (`infantry`), 1 a radio (`radio`).
fn sharing_world() -> World {
    // 18 columns: three per country, so every country owns a state and is alive.
    let mut data = aoww_core::testkit::grid_data(18, 6, &TAGS, 2, 2);
    let catalog = aoww_core::technology_sharing::parse_source(std::path::Path::new("test.txt"), GROUPS).unwrap();
    data.tech_sharing = Arc::new(TechSharingData::from_catalog(&catalog));
    for country in &mut data.history[..3] {
        country.tech_sharing_groups = vec!["all_research".into(), "missing_research".into()];
    }
    let techs = vec![tech("rifle", "infantry_folder", &["infantry"]), tech("radio", "electronics_folder", &["radio"])];
    let id_to_index = techs.iter().enumerate().map(|(i, t)| (t.id.clone(), i as u16)).collect();
    data.tech = TechData { techs, id_to_index };
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    for r in &mut w.research.researched {
        r.clear();
        r.resize(2, false);
    }
    w
}

/// Country modifiers are f32, so a share like 0.1 widens with an error near 1e-8.
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn start_memberships_come_from_history_and_drop_undefined_groups() {
    let w = sharing_world();
    for c in 0..3u16 {
        assert_eq!(tech_sharing_groups_of(&w, c), vec!["all_research"]);
    }
    assert!(tech_sharing_groups_of(&w, 3).is_empty());
    assert!(w.st.tech_sharing.get("all_research").is_some());
    assert_eq!(w.st.tech_sharing.get("scripted_research").unwrap().bonus, None, "an expression is not guessed");
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_in_tech_sharing_group = all_research"), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_in_tech_sharing_group = all_research"), 3), Some(false));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("is_in_tech_sharing_group = All_Research"), 0),
        Some(false),
        "group ids keep their case"
    );
}

#[test]
fn effects_join_leave_and_change_the_bonus() {
    let mut w = sharing_world();
    let nzl = 3;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_to_tech_sharing_group = radio_research"), nzl);
    assert!(in_tech_sharing_group(&w, nzl, "radio_research"));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_to_tech_sharing_group = radio_research"), nzl);
    assert_eq!(tech_sharing_groups_of(&w, nzl), vec!["radio_research"], "joining twice changes nothing");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("modify_tech_sharing_bonus = { id = radio_research bonus = 0.05 }"),
        nzl,
    );
    assert_eq!(w.statecraft.tech_sharing.tech_sharing_changes[nzl as usize].get("radio_research"), Some(&0.05));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_from_tech_sharing_group = radio_research"), nzl);
    assert!(!in_tech_sharing_group(&w, nzl, "radio_research"));
    assert_eq!(
        w.statecraft.tech_sharing.tech_sharing_changes[nzl as usize].get("radio_research"),
        Some(&0.05),
        "the change stays with the country"
    );
    // Undefined groups, malformed blocks and state scope change nothing.
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_to_tech_sharing_group = missing_research"), nzl);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("modify_tech_sharing_bonus = { id = missing_research bonus = 0.05 }"),
        nzl,
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("modify_tech_sharing_bonus = { id = radio_research bonus = 0.05 extra = 1 }"),
        nzl,
    );
    let state = (0..w.st.states.len()).find(|&i| w.state_owner[i] == nzl).unwrap();
    let __s = script(&format!("{} = {{ add_to_tech_sharing_group = all_research }}", w.st.states[state].id));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &__s, nzl);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(!in_tech_sharing_group(&w, nzl, "all_research"));
    // A change back to zero removes the entry.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("modify_tech_sharing_bonus = { id = radio_research bonus = -0.05 }"),
        nzl,
    );
    assert!(w.statecraft.tech_sharing.tech_sharing_changes[nzl as usize].is_empty());
}

#[test]
fn each_other_member_with_the_technology_adds_its_share() {
    let mut w = sharing_world();
    let (eng, can, ast, nzl) = (0u16, 1u16, 2u16, 3u16);
    assert_eq!(tech_sharing_bonus(&w, eng, 0), 0.0, "nobody has it yet");
    w.research.researched[can as usize][0] = true;
    assert!(close(tech_sharing_bonus(&w, eng, 0), 0.1));
    w.research.researched[ast as usize][0] = true;
    assert!(close(tech_sharing_bonus(&w, eng, 0), 0.2));
    // Non-members and the country itself do not count; a dead member does not either.
    w.research.researched[nzl as usize][0] = true;
    w.research.researched[eng as usize][0] = true;
    assert!(close(tech_sharing_bonus(&w, can, 0), 0.2), "ENG and AST count for CAN, NZL does not");
    w.alive[ast as usize] = false;
    assert!(close(tech_sharing_bonus(&w, can, 0), 0.1), "a dead member does not share");
    w.alive[ast as usize] = true;
    // A country outside every group gets nothing.
    assert_eq!(tech_sharing_bonus(&w, nzl, 0), 0.0);
    // `modify_tech_sharing_bonus` raises this country's own share.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("modify_tech_sharing_bonus = { id = all_research bonus = 0.05 }"), can);
    assert!(close(tech_sharing_bonus(&w, can, 0), 0.3), "two sharers at 0.15: {}", tech_sharing_bonus(&w, can, 0));
    assert!(close(tech_sharing_bonus(&w, ast, 0), 0.2), "AST's share is unchanged");
}

#[test]
fn categories_availability_and_unresolved_values_limit_the_bonus() {
    let mut w = sharing_world();
    let (eng, can) = (0u16, 1u16);
    for c in [eng, can] {
        for g in ["radio_research", "guarded_research", "unknown_research", "scripted_research"] {
            assert!(aoww_core::testkit::steps::join_tech_sharing_group(&mut w, c, g));
        }
    }
    w.research.researched[can as usize] = vec![true, true];
    // Rifle: all_research 0.1; guarded is closed; unknown availability and scripted value give nothing.
    assert!(close(tech_sharing_bonus(&w, eng, 0), 0.1));
    // Radio: all_research 0.1 + radio_research 0.2.
    assert!(close(tech_sharing_bonus(&w, eng, 1), 0.3));
    w.script_vars.flags[eng as usize].insert("sharing_allowed".into());
    assert!(close(tech_sharing_bonus(&w, eng, 0), 0.2), "available now holds for ENG");
}

#[test]
fn modifiers_subject_tiers_and_the_cap_apply() {
    let mut w = sharing_world();
    let (eng, saf) = (0u16, 4u16);
    for c in 1..5u16 {
        aoww_core::testkit::steps::join_tech_sharing_group(&mut w, c, "all_research");
        aoww_core::testkit::steps::join_tech_sharing_group(&mut w, c, "radio_research");
        w.research.researched[c as usize] = vec![true, true];
    }
    aoww_core::testkit::steps::join_tech_sharing_group(&mut w, eng, "radio_research");
    // Radio: four sharers in each group, 0.4 + 0.8, capped by the define.
    assert!(close(tech_sharing_bonus(&w, eng, 1), 0.5));
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().defines).max_tech_sharing_bonus = 2.0;
    assert!(close(tech_sharing_bonus(&w, eng, 1), 1.2));
    // Country modifiers: +0.1 per country in each group, then −50%.
    w.countries.country_mods[eng as usize].research_sharing_bonus = 0.1;
    w.countries.country_mods[eng as usize].research_sharing_factor = -0.5;
    assert!(close(tech_sharing_bonus(&w, eng, 1), (4.0 * 0.2 + 4.0 * 0.3) * 0.5));
    w.countries.country_mods[eng as usize] = Default::default();
    // A puppet gets its tier's factor; a free country with the same tier name does not.
    let tier = w.st.autonomy_states.iter().position(|t| t.id == "autonomy_puppet").unwrap();
    Arc::get_mut(&mut w.st).unwrap().autonomy_states[tier].research_sharing_factor = -0.5;
    w.diplomacy.subjects.autonomy_state[saf as usize] = "autonomy_puppet".into();
    w.research.researched[saf as usize] = vec![false, false];
    w.research.researched[eng as usize] = vec![true, true];
    let free = tech_sharing_bonus(&w, saf, 0);
    w.diplomacy.subjects.overlord[saf as usize] = Some(eng);
    assert!(close(tech_sharing_bonus(&w, saf, 0), free * 0.5), "puppet: {} vs free {free}", tech_sharing_bonus(&w, saf, 0));
}

#[test]
fn the_bonus_is_fixed_when_research_starts() {
    let mut w = sharing_world();
    let (eng, can, ast) = (0u16, 1u16, 2u16);
    let base = aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(eng), 0).unwrap();
    w.research.researched[can as usize][0] = true;
    w.research.researched[ast as usize][0] = true;
    let shared = aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(eng), 0).unwrap();
    assert_eq!(shared, aoww_core::testkit::steps::apply_research_bonus_days(base, 0.2));
    assert!(shared < base);
    assert_eq!(aoww_core::sim::research_eligibility::preview_research_bonus_desc(&w, CountryId(eng), 0).as_deref(), Some("+20%"));
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(eng), slot: 0, tech: 0 }),
    );
    assert_eq!(w.research.current_research[eng as usize][0], Some((0, 0, shared)));
    // Leaving the group later does not change the research already under way.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_from_tech_sharing_group = all_research"), eng);
    assert_eq!(w.research.current_research[eng as usize][0], Some((0, 0, shared)));
    assert_eq!(aoww_core::sim::research_eligibility::preview_research_bonus_desc(&w, CountryId(eng), 0), None);
    // A limited-use bonus adds to sharing.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_to_tech_sharing_group = all_research"), eng);
    w.research.research_bonuses[eng as usize].push(ResearchBonus {
        bonus: 0.5,
        uses: 1,
        technologies: vec!["rifle".into()],
        categories: Vec::new(),
    });
    assert_eq!(
        aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(eng), 0),
        Some(aoww_core::testkit::steps::apply_research_bonus_days(base, 0.7))
    );
    assert_eq!(aoww_core::sim::research_eligibility::preview_research_bonus_desc(&w, CountryId(eng), 0).as_deref(), Some("+70%"));
}

/// Every group id the scripts join, leave or test (`*_tech_sharing_group`), with its file.
fn scripted_group_ids(game: &std::path::Path) -> Vec<(String, std::path::PathBuf)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out)
            } else if path.extension().is_some_and(|e| e == "txt") {
                out.push(path)
            }
        }
    }
    let mut files = Vec::new();
    for sub in ["common", "events", "history"] {
        walk(&game.join(sub), &mut files);
    }
    files.sort();
    let mut ids = Vec::new();
    for file in files {
        let Ok(text) = aoww_core::pdx::read_text(&file) else { continue };
        let words: Vec<&str> =
            text.split(|ch: char| ch.is_whitespace() || ch == '=' || ch == '{' || ch == '}').filter(|w| !w.is_empty()).collect();
        for pair in words.windows(2) {
            let key = pair[0].to_ascii_lowercase();
            if matches!(key.as_str(), "add_to_tech_sharing_group" | "remove_from_tech_sharing_group" | "is_in_tech_sharing_group") {
                ids.push((pair[1].trim_matches('"').to_owned(), file.clone()));
            }
        }
    }
    ids
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; set AOWW_DATA_DIR and AOWW_REQUIRE_DATA=1")]
fn real_commonwealth_sharing_follows_history_dlcs_and_availability() {
    let Some((w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    // Values read from the game files.
    assert_eq!(w.st.defines.max_tech_sharing_bonus, 0.5, "NTechnology.MAX_TECH_SHARING_BONUS");
    let tier = |id: &str| w.st.autonomy_states.iter().find(|t| t.id == id).unwrap().research_sharing_factor;
    assert_eq!(tier("autonomy_puppet"), -0.5);
    assert_eq!(tier("autonomy_dominion"), 0.0);
    let group = w.st.tech_sharing.get("commonwealth_research").expect("00_tech_sharing_groups.txt").clone();
    assert_eq!(group.bonus, Some(0.1));
    assert!(group.available.is_some());
    // History start memberships: Australia's is unconditional; Britain's, Canada's and several
    // others sit inside `has_dlc = "Together for Victory"`, which the game now ships in
    // `integrated_dlc/` as part of the base game.
    let tag = |t: &str| data.tag(t).unwrap();
    let tfv = data.installed_dlcs.contains("Together for Victory");
    if aoww_core::testkit::game_dir().unwrap().join("integrated_dlc/dlc018_together_for_victory").is_dir() {
        assert!(tfv, "an integrated DLC is part of the base game");
    }
    assert!(in_tech_sharing_group(&w, tag("AST"), "commonwealth_research"));
    for t in ["ENG", "CAN", "NZL", "SAF"] {
        assert_eq!(in_tech_sharing_group(&w, tag(t), "commonwealth_research"), tfv, "{t} with Together for Victory installed: {tfv}");
    }
    assert!(!in_tech_sharing_group(&w, tag("GER"), "commonwealth_research"));
    eprintln!(
        "start members: {:?}",
        (0..w.st.n_countries as u16)
            .filter(|&c| in_tech_sharing_group(&w, c, "commonwealth_research"))
            .map(|c| w.st.tags[c as usize].as_str())
            .collect::<Vec<_>>()
    );
    // Script references: all defined except one vanilla reference to an idea id.
    let game = aoww_core::testkit::game_dir().expect("game data");
    let undefined: std::collections::BTreeSet<String> =
        scripted_group_ids(&game).into_iter().filter(|(id, _)| w.st.tech_sharing.get(id).is_none()).map(|(id, _)| id).collect();
    assert_eq!(
        undefined.into_iter().collect::<Vec<_>>(),
        vec!["GER_mitteleuropa_customs_union_member".to_owned()],
        "GER_scripted_effects.txt joins a group named like its idea; the engine leaves membership unchanged"
    );
    // With both in the group (as the DLC history has it), Canada gets Britain's share on what
    // Britain has and it lacks whenever the group's `available` holds for Canada.
    let mut w = w;
    let (eng, can) = (tag("ENG"), tag("CAN"));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_to_tech_sharing_group = commonwealth_research"), eng);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_to_tech_sharing_group = commonwealth_research"), can);
    let available = aoww_core::script::conditions::trigger(&w, group.available.as_ref().unwrap(), can);
    assert!(available.is_some(), "the engine evaluates the Commonwealth availability");
    let shared: Vec<(u16, f64)> = (0..w.st.tech.techs.len() as u16)
        .filter(|&t| w.research.researched[eng as usize][t as usize] && !w.research.researched[can as usize][t as usize])
        .map(|t| (t, tech_sharing_bonus(&w, can, t)))
        .collect();
    assert!(!shared.is_empty(), "Britain starts with technologies Canada lacks");
    eprintln!(
        "CAN available: {available:?}; bonuses on {} technologies: {:?}",
        shared.len(),
        shared.iter().map(|&(t, b)| (w.st.tech.techs[t as usize].id.as_str(), b)).take(5).collect::<Vec<_>>()
    );
    assert!(shared.iter().all(|&(_, b)| (0.0..=0.5).contains(&b)));
    assert_eq!(shared.iter().any(|&(_, b)| b > 0.0), available == Some(true), "sharing follows availability");
}
