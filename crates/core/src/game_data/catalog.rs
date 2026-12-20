use super::{
    GameData,
    history::{load_character_roles, load_history},
    load_countries,
};
use crate::pdx;
use aoww_data::world_data::{
    CountryHistory, StateDef, apply_country_state_demilitarization, load_army_hq_history, load_autonomy_states, load_cosmetic_colors,
    load_country_scorers, load_ideology_groups, load_wargoal_types, parse_state, script_files,
};
use rayon::prelude::*;

pub(super) fn parse_mounted(mounted: &crate::data_mount::MountedData) -> Result<GameData, String> {
    let game_dir = mounted.root.as_path();
    let installed_dlcs = mounted.enabled.clone();
    let legacy_compatibility = aoww_mount::ORIGINAL_DATA_ENABLED && !aoww_mount::data_mount::is_own_pack(game_dir)?;
    let start_tables = crate::start_tables::StartTables::load_with_fallback(game_dir, legacy_compatibility)?;

    let mut countries_out = None;
    let mut cosmetic_colors_out = None;
    let mut cosmetic_ui_colors_out = None;
    let mut autonomy_states_out = None;
    let mut focus_out = None;
    let mut regions_out = None;
    let mut intel_data_out = None;
    let mut tech_and_projects_out = None;
    let mut raids_out = None;
    let mut events_out = None;
    let mut operative_events_out = None;
    let mut defines_out = None;
    let mut terrain_out = None;
    let mut unit_data_out = None;
    let mut idea_and_chars_out = None;
    let mut occupation_laws_out = None;
    let mut decision_data_out = None;
    let mut aircraft_catalog_out = None;
    let mut targeted_decisions_out = None;
    let mut mio_out = None;
    let mut game_rules_out = None;
    let mut aces_out = None;
    let mut bop_out = None;
    let mut tech_sharing_out = None;
    let mut land_tactics_out = None;
    let mut naval_catalog_out = None;
    let mut doctrine_data_out = None;
    let mut equipment_out = None;
    let mut license_catalog_out = None;
    let mut border_war_traits_out = None;
    let mut buildings_out = None;
    let mut resource_data_out = None;
    let mut on_actions_out = None;
    let mut wargoal_types_out = None;
    let mut peace_rules_out = None;
    let mut ideology_groups_out = None;
    let mut tag_aliases_out = None;
    let mut country_scorers_out = None;
    let mut army_hq_history_out = None;
    let mut volunteer_rules_out = None;
    let mut faction_rule_defs_out = None;
    let mut leader_expiry_data_out = None;
    let mut unit_medals_out = None;

    rayon::scope(|s| {
        s.spawn(|_| {
            countries_out = Some(load_countries(game_dir));
            cosmetic_colors_out = Some(load_cosmetic_colors(game_dir, "color"));
            cosmetic_ui_colors_out = Some(load_cosmetic_colors(game_dir, "color_ui"));
            autonomy_states_out = Some(load_autonomy_states(game_dir));
        });
        s.spawn(|_| {
            focus_out = Some(crate::focus::load(game_dir));
            regions_out = Some(crate::strategic_regions::load(game_dir));
            intel_data_out = Some(crate::intelligence::load(game_dir).map(std::sync::Arc::new));
        });
        s.spawn(|_| {
            tech_and_projects_out = Some((|| -> Result<_, String> {
                let mut tech = crate::tech::load(game_dir)?;
                let special_projects = std::sync::Arc::new(crate::special_projects::load(game_dir, &installed_dlcs, &mut tech)?);
                Ok((tech, special_projects))
            })());
            raids_out = Some(crate::raids::RaidData::load(game_dir).map(std::sync::Arc::new));
        });
        s.spawn(|_| {
            events_out = Some(crate::events::load(game_dir));
            operative_events_out = Some(crate::events::load_operative_events(game_dir));
            defines_out = Some(crate::defines::load(&game_dir.join("common/defines")).map_err(|error| error.to_string()));
            terrain_out = Some(crate::terrain::load(&game_dir.join("common/terrain")));
            unit_data_out = Some(crate::units_data::load(&game_dir.join("common/units")));
        });
        s.spawn(|_| {
            let mut idea_data = crate::ideas_data::load(&game_dir.join("common/ideas"));
            let (characters, character_traits) = crate::characters::load(game_dir, &installed_dlcs);
            crate::characters::register_ideas(&characters, &character_traits, &mut idea_data);
            idea_and_chars_out = Some((idea_data, characters, character_traits));
        });
        s.spawn(|_| {
            let mut occupation_laws = crate::occupation_laws::load(&game_dir.join("common/occupation_laws"));
            occupation_laws.core_compliance =
                crate::occupation_laws::load_core_compliance(&game_dir.join("common/resistance_compliance_modifiers"));
            occupation_laws.resistance_compliance =
                crate::occupation_laws::load_resistance_compliance(&game_dir.join("common/resistance_compliance_modifiers"));
            occupation_laws_out = Some(occupation_laws);
            decision_data_out = Some(std::sync::Arc::new(crate::decisions::load(game_dir)));
            aircraft_catalog_out = Some(std::sync::Arc::new(crate::aircraft_catalog::AircraftCatalog::load(game_dir).ok()));
            targeted_decisions_out =
                Some(std::sync::Arc::new(crate::targeted_decision_data::TargetedDecisionData::load(game_dir).unwrap_or_default()));
        });
        s.spawn(|_| {
            mio_out = Some(std::sync::Arc::new(crate::mio::load(game_dir)));
            game_rules_out = Some(std::sync::Arc::new(crate::game_rules::load(game_dir)));
            aces_out = Some(std::sync::Arc::new(crate::aces::load(game_dir)));
            bop_out = Some(std::sync::Arc::new(crate::bop::load(game_dir)));
            tech_sharing_out = Some(if game_dir.join("common/technology_sharing").is_dir() {
                crate::technology_sharing::load(game_dir)
                    .map(|c| std::sync::Arc::new(aoww_data::technology_sharing_groups::TechSharingData::from_catalog(&c)))
                    .map_err(|e| format!("technology sharing: {e}"))
            } else {
                Ok(Default::default())
            });
            land_tactics_out = Some(
                crate::land_tactics_catalog::TacticCatalog::load_file(game_dir)
                    .map(std::sync::Arc::new)
                    .map_err(|e| format!("combat tactics: {e}")),
            );
        });
        s.spawn(|_| {
            naval_catalog_out = Some(crate::naval_ship_catalog::ShipCatalog::load(game_dir).map(std::sync::Arc::new));
            doctrine_data_out = Some(crate::doctrines::load(&game_dir.join("common/doctrines")));
            equipment_out = Some(crate::equipment::load(&game_dir.join("common/units/equipment")));
            license_catalog_out = Some(aoww_data::license_data::LicenseCatalog::load(game_dir));
            border_war_traits_out = Some(crate::sim::border_war::load_border_war_traits(game_dir).map(std::sync::Arc::new));
            buildings_out = Some(crate::buildings::load(&game_dir.join("common/buildings")));
            resource_data_out = Some(aoww_data::resources::parse_resources(
                &pdx::parse(&pdx::read_text(&game_dir.join("common/resources/00_resources.txt")).unwrap_or_default()).0,
            ));
        });
        s.spawn(|_| {
            on_actions_out = Some(crate::on_actions::load(game_dir));
            wargoal_types_out = Some(load_wargoal_types(game_dir).map(std::sync::Arc::new));
            peace_rules_out = Some(aoww_data::peace_data::PeaceRules::load(game_dir));
            ideology_groups_out = Some(std::sync::Arc::new(load_ideology_groups(game_dir)));
            tag_aliases_out = Some(std::sync::Arc::new(crate::tag_aliases::load(&game_dir.join("common/country_tag_aliases"))));
            country_scorers_out = Some(load_country_scorers(game_dir).map(std::sync::Arc::new));
            army_hq_history_out = Some(load_army_hq_history(game_dir));
            volunteer_rules_out = Some(crate::diplomacy::load_volunteer_rules(game_dir).map(std::sync::Arc::new));
            faction_rule_defs_out = Some(crate::faction_rules::load(game_dir).map(std::sync::Arc::new));
            leader_expiry_data_out = Some(crate::leader_expiry_data::load(game_dir, &installed_dlcs).map(std::sync::Arc::new));
            unit_medals_out = Some(crate::unit_medals::load(game_dir).map(std::sync::Arc::new));
        });
    });

    let (countries, tag_index) = countries_out.ok_or("missing countries")?;
    if countries.is_empty() {
        return Err("no country tags found".into());
    }
    let cosmetic_colors = cosmetic_colors_out.ok_or("missing cosmetic colors")?;
    let cosmetic_ui_colors = cosmetic_ui_colors_out.ok_or("missing cosmetic UI colors")?;
    let autonomy_states = autonomy_states_out.ok_or("missing autonomy states")??;
    let focus = focus_out.ok_or("missing focus")?;
    let regions = regions_out.ok_or("missing regions")?;
    let intel_data = intel_data_out.ok_or("missing intel data")??;
    let (tech, special_projects) = tech_and_projects_out.ok_or("missing tech and projects")??;
    let raids = raids_out.ok_or("missing raids")??;
    let events = events_out.ok_or("missing events")?;
    let operative_events = operative_events_out.ok_or("missing operative events")?;
    let defines = defines_out.ok_or("missing defines")??;
    let terrain = terrain_out.ok_or("missing terrain")??;
    let mut unit_data = unit_data_out.ok_or("missing unit data")?;
    unit_data.armor_vs_average = defines.armor_vs_average;
    unit_data.pen_vs_average = defines.pen_vs_average;
    let (idea_data, characters, character_traits) = idea_and_chars_out.ok_or("missing ideas and characters")?;
    let occupation_laws = occupation_laws_out.ok_or("missing occupation laws")?;
    let decision_data = decision_data_out.ok_or("missing decision data")?;
    let aircraft_catalog = aircraft_catalog_out.ok_or("missing aircraft catalog")?;
    let targeted_decisions = targeted_decisions_out.ok_or("missing targeted decisions")?;
    let mio = mio_out.ok_or("missing MIO")?;
    let game_rules = game_rules_out.ok_or("missing game rules")?;
    let aces = aces_out.ok_or("missing aces")?;
    let bop = bop_out.ok_or("missing BOP")?;
    let tech_sharing = tech_sharing_out.ok_or("missing tech sharing")??;
    let land_tactics = land_tactics_out.ok_or("missing land tactics")??;
    let naval_catalog = naval_catalog_out.ok_or("missing naval catalog")??;
    let doctrine_data = doctrine_data_out.ok_or("missing doctrine data")?;
    let equipment = equipment_out.ok_or("missing equipment")??;
    let license_catalog = license_catalog_out.ok_or("missing license catalog")??;
    let border_war_traits = border_war_traits_out.ok_or("missing border war traits")??;
    let buildings = buildings_out.ok_or("missing buildings")??;
    let resource_data = resource_data_out.ok_or("missing resource data")?;
    let on_actions = on_actions_out.ok_or("missing on actions")?;
    let wargoal_types = wargoal_types_out.ok_or("missing wargoal types")??;
    let peace_rules = peace_rules_out.ok_or("missing peace rules")??;
    let ideology_groups = ideology_groups_out.ok_or("missing ideology groups")?;
    let tag_aliases = tag_aliases_out.ok_or("missing tag aliases")?;
    let country_scorers = country_scorers_out.ok_or("missing country scorers")??;
    let army_hq_history = army_hq_history_out.ok_or("missing army HQ history")??;
    let volunteer_rules = volunteer_rules_out.ok_or("missing volunteer rules")??;
    let faction_rule_defs = faction_rule_defs_out.ok_or("missing faction rule defs")??;
    let leader_expiry_data = leader_expiry_data_out.ok_or("missing leader expiry data")??;
    let unit_medals = unit_medals_out.ok_or("missing unit medals")??;

    let mut states_out = None;
    let mut history_and_oob_out = None;
    let mut opinions_out = None;
    let mut character_roles_out = None;
    rayon::scope(|s| {
        s.spawn(|_| {
            states_out = Some((|| -> Result<Vec<StateDef>, String> {
                let mut states: Vec<StateDef> = script_files(&game_dir.join("history/states"))
                    .par_iter()
                    .map(|f| -> Result<Option<StateDef>, String> {
                        let Ok(text) = pdx::read_text(f) else { return Ok(None) };
                        let (root, _) = pdx::parse(&text);
                        parse_state(&root, &tag_index)
                    })
                    .collect::<Result<Vec<_>, String>>()?
                    .into_iter()
                    .flatten()
                    .collect();
                states.sort_by_key(|s| s.id);
                apply_country_state_demilitarization(game_dir, &mut states);
                for state in &states {
                    for (name, level, fallback) in [("anti_air_building", state.anti_air, 5), ("radar_station", state.radar, 6)] {
                        let cap = buildings.defs.get(name).map_or(fallback, |d| d.state_max);
                        if level as i32 > cap {
                            return Err(format!("state {}: {name} level {level} exceeds source cap {cap}", state.id));
                        }
                    }
                }
                Ok(states)
            })());
        });
        s.spawn(|_| {
            history_and_oob_out = Some((|| -> Result<_, String> {
                let history = load_history(game_dir, &countries, &installed_dlcs, &start_tables);
                let naval_oobs = history
                    .iter()
                    .map(|h| {
                        h.naval_oob.as_ref().and_then(|id| {
                            let path = game_dir.join("history/units").join(format!("{id}.txt"));
                            match crate::naval_ship_catalog::load_naval_oob_file(&path) {
                                Ok(oob) => Some(oob.oob),
                                Err(e) => {
                                    diag!("naval OOB {}: {e}", path.display());
                                    None
                                }
                            }
                        })
                    })
                    .collect();
                let wanted: Vec<(String, String)> =
                    countries.iter().zip(&history).filter_map(|(c, h)| Some((c.tag.clone(), h.oob.clone()?))).collect();
                let mut oob = crate::history_oob::load(&game_dir.join("history/units"), &wanted);
                let named = |pick: fn(&CountryHistory) -> Option<String>| -> Vec<(String, String)> {
                    countries.iter().zip(&history).filter_map(|(c, h)| Some((c.tag.clone(), pick(h)?))).collect()
                };
                crate::history_oob::load_forces(
                    &game_dir.join("history/units"),
                    &mut oob,
                    &named(|h| h.air_oob.clone()),
                    &named(|h| h.naval_oob.clone()),
                )?;
                Ok((history, naval_oobs, oob))
            })());
        });
        s.spawn(|_| {
            opinions_out = Some(crate::opinions::load_with_trust_bounds(
                &game_dir.join("common/opinion_modifiers"),
                defines.trust_min,
                defines.trust_max,
            ));
        });
        s.spawn(|_| {
            character_roles_out = Some(std::sync::Arc::new(load_character_roles(game_dir, &installed_dlcs, &ideology_groups)));
        });
    });

    let states = states_out.ok_or("missing states")??;
    let (history, naval_oobs, oob) = history_and_oob_out.ok_or("missing history and OOB")??;
    let (opinion_data, opinion_duration, opinion_extra) = opinions_out.ok_or("missing opinions")?;
    let (opinion_data, opinion_duration, opinion_extra) =
        (std::sync::Arc::new(opinion_data), std::sync::Arc::new(opinion_duration), std::sync::Arc::new(opinion_extra));
    let character_roles = character_roles_out.ok_or("missing character roles")?;
    Ok(GameData {
        wargoal_types,
        peace_rules,
        countries,
        tag_index,
        cosmetic_colors,
        cosmetic_ui_colors,
        states,
        history,
        autonomy_states,
        focus,
        opinion_data,
        opinion_duration,
        opinion_extra,
        leader_traits: std::sync::Arc::new(character_traits.traits),
        leader_trait_targeted_modifiers: std::sync::Arc::new(character_traits.targeted_modifiers),
        leader_acceptance: std::sync::Arc::new(character_traits.ideology_acceptance),
        ideology_groups,
        character_roles,
        tag_aliases,
        intel_data,
        regions,
        tech,
        events,
        operative_events,
        country_scorers,
        army_hq_history,
        volunteer_rules,
        faction_rule_defs,
        leader_expiry_data,
        unit_medals,
        defines,
        terrain,
        unit_data,
        idea_data,
        characters,
        occupation_laws,
        decision_data,
        mio,
        game_rules,
        start_tables: std::sync::Arc::new(start_tables),
        aces,
        bop,
        special_projects,
        raids,
        targeted_decisions,
        tech_sharing,
        aircraft_catalog,
        doctrine_data,
        land_tactics,
        naval_catalog,
        naval_oobs,
        equipment,
        license_catalog,
        border_war_traits,
        buildings,
        resource_data,
        oob,
        on_actions,
        installed_dlcs,
        legacy_compatibility,
        data_fingerprint: mounted.fingerprint.clone(),
    })
}
