use super::super::{Arc, GameData, MapData, Static, build_state_neighbors, is_armor_tech, start, terrain_mods, zones};
use crate::sim::{CountryId, State};
use aoww_world_init::geography::{
    naval_base_provinces, province_combat_widths, province_land_terrains, rail_graph, state_for_province, supply_hubs,
};
#[cfg(any(test, feature = "test-support"))]
use std::time::Instant;

pub(super) struct StaticSeed {
    pub(super) map: Arc<MapData>,
    pub(super) land: Vec<bool>,
    pub(super) states: Vec<State>,
    pub(super) infra: Vec<i32>,
    pub(super) vp: Vec<i32>,
    pub(super) start_vp: Vec<i32>,
    pub(super) major: Vec<bool>,
}

impl StaticSeed {
    pub(super) fn build(
        self,
        data: &GameData,
        controller: &[CountryId],
        #[cfg(any(test, feature = "test-support"))] clock: &mut Instant,
    ) -> Arc<Static> {
        let Self { map, land, states, infra, vp, start_vp, major } = self;
        let n = map.num_provinces();
        let nc = data.countries.len();
        let mods: Vec<(i32, i32)> = map.defs.iter().map(|d| terrain_mods(&d.terrain, &data.terrain)).collect();
        let (rail_start, rail_adj, rail_level) = rail_graph(&map);
        let hub = supply_hubs(&map);

        let (land_forts, coastal_forts, naval_bases) = start::fortifications(data, n);
        let naval_base_provinces = naval_base_provinces(&map, &naval_bases);

        let zones::Zones {
            num_air_zones,
            state_air_zone,
            prov_air_zone,
            num_sea_zones,
            prov_sea_zone,
            sea_zone_air_zone,
            coastal_sea_zone,
        } = zones::build(&map, data, &states);

        // The raw terrain penalty per province; supply applies infrastructure
        // to it at run time (see `World::refresh_infra`), so building infra
        // during the game eases the flow.
        let prov_supply_penalty: Vec<i32> =
            map.defs.iter().take(n).map(|d| 1000 + data.terrain.get(&d.terrain).supply_flow_penalty).collect();
        let prov_vp: Vec<i32> = vp.clone();
        let prov_terrain = province_land_terrains(&map);
        let state_neighbors = build_state_neighbors(&map, &states, &land);
        let state_for_province = state_for_province(&states, n);
        let prov_width = province_combat_widths(&map, &data.terrain);
        #[cfg(any(test, feature = "test-support"))]
        {
            *clock = crate::testkit::record_initialization_phase("preparation", *clock);
        }
        let terrain_enemy_air_superiority =
            map.defs.iter().map(|d| data.terrain.get(&d.terrain).enemy_army_bonus_air_superiority_factor).collect();
        Arc::new(Static {
            legacy_compatibility: data.legacy_compatibility,
            data_fingerprint: data.data_fingerprint.clone(),
            rail_start,
            rail_adj,
            rail_level,
            state_neighbors,
            state_for_province,
            hub,
            focus: Arc::new(data.focus.clone()),
            opinion_data: data.opinion_data.clone(),
            opinion_duration: data.opinion_duration.clone(),
            opinion_extra: data.opinion_extra.clone(),
            tag_aliases: data.tag_aliases.clone(),
            leader_traits: data.leader_traits.clone(),
            leader_trait_targeted_modifiers: data.leader_trait_targeted_modifiers.clone(),
            leader_acceptance: data.leader_acceptance.clone(),
            ideology_groups: data.ideology_groups.clone(),
            character_roles: data.character_roles.clone(),
            land_tactics: data.land_tactics.clone(),
            intel_data: Arc::clone(&data.intel_data),
            // Live defaults are selected after the country state exists.
            focus_tree: vec![None; nc],
            focus_selection_errors: vec![None; nc],
            tech: Arc::new(data.tech.clone()),
            armor_techs: data
                .tech
                .techs
                .iter()
                .enumerate()
                .filter(|(_, tech)| is_armor_tech(&tech.id, &tech.folder))
                .map(|(t, _)| aoww_types::cast::to_u16(t))
                .collect(),
            tags: data.countries.iter().map(|c| c.tag.clone()).collect(),
            initial_elections: data.history.iter().map(|h| h.elections.clone()).collect(),
            wargoal_types: data.wargoal_types.clone(),
            cosmetic_colors: data.cosmetic_colors.clone(),
            cosmetic_ui_colors: data.cosmetic_ui_colors.clone(),
            country_ui_color: data.countries.iter().map(|c| c.ui_color.unwrap_or(c.color)).collect(),
            tag_lookup: data.countries.iter().enumerate().rev().map(|(i, c)| (c.tag.clone(), aoww_types::cast::to_u16(i))).collect(),
            events: Arc::new(data.events.clone()),
            operative_events: Arc::new(data.operative_events.clone()),
            country_scorers: Arc::clone(&data.country_scorers),
            volunteer_rules: Arc::clone(&data.volunteer_rules),
            faction_rule_defs: Arc::clone(&data.faction_rule_defs),
            leader_expiry_data: Arc::clone(&data.leader_expiry_data),
            unit_medals: Arc::clone(&data.unit_medals),
            state_dam_energy_modifiers: data
                .states
                .iter()
                .map(|s| {
                    s.dams.iter().try_fold(0.0, |sum, (_, id, levels)| {
                        Some(
                            sum + data
                                .buildings
                                .defs
                                .get(id)?
                                .state_modifiers
                                .get("local_factory_energy_consumption")
                                .copied()
                                .unwrap_or(0.0)
                                * *levels as f64,
                        )
                    })
                })
                .collect(),
            map,
            n_countries: nc,
            country_color: data.countries.iter().map(|c| c.color).collect(),
            land,
            terrain_defense: mods.iter().map(|m| m.0).collect(),
            prov_terrain,
            terrain_building_limits: data
                .terrain
                .categories
                .iter()
                .map(|(name, def)| (name.clone(), def.buildings_max_level.clone()))
                .collect(),
            prov_width,
            terrain_speed: mods.iter().map(|m| m.1).collect(),
            terrain_enemy_air_superiority,
            prov_supply_penalty,
            prov_vp,
            infra,
            orig_owner: controller.to_vec(),
            ai_legacy: vec![0; nc],
            vp,
            start_vp,
            major,
            states,
            land_forts,
            coastal_forts,
            naval_bases,
            naval_base_provinces,
            prov_air_zone: prov_air_zone.into(),
            state_air_zone,
            num_air_zones,
            region_ids: data.regions.regions.iter().map(|r| r.id).collect(),
            prov_sea_zone: prov_sea_zone.into(),
            coastal_sea_zone,
            sea_zone_air_zone,
            num_sea_zones,
            defines: Arc::new(data.defines.clone()),
            buildings: Arc::new(data.buildings.clone()),
            peace_rules: data.peace_rules.clone(),
            unit_data: Arc::new(data.unit_data.clone()),
            idea_data: Arc::new(data.idea_data.clone()),
            occupation_laws: Arc::new(data.occupation_laws.clone()),
            decision_data: data.decision_data.clone(),
            mio: data.mio.clone(),
            license_catalog: data.license_catalog.clone(),
            border_war_traits: data.border_war_traits.clone(),
            game_rules: data.game_rules.clone(),
            aces: data.aces.clone(),
            bop: data.bop.clone(),
            special_projects: data.special_projects.clone(),
            raids: data.raids.clone(),
            targeted_decisions: data.targeted_decisions.clone(),
            tech_sharing: data.tech_sharing.clone(),
            history_tech_sharing: data.history.iter().map(|h| h.tech_sharing_groups.clone()).collect(),
            aircraft_catalog: data.aircraft_catalog.clone(),
            naval_catalog: data.naval_catalog.clone(),
            doctrine_data: Arc::new(data.doctrine_data.clone()),
            equipment: Arc::new(data.equipment.clone()),
            character_data: Arc::new(data.characters.clone()),
            history_operatives: data.history.iter().map(|h| h.operative_leaders.clone()).collect(),
            character_names: data
                .characters
                .characters
                .iter()
                .map(|c| c.id.to_ascii_lowercase())
                .chain(data.history.iter().flat_map(|h| h.recruited_characters.iter().map(|n| n.to_ascii_lowercase())))
                .collect(),
            resource_data: data.resource_data,
            installed_dlcs: data.installed_dlcs.clone(),
            autonomy_states: data.autonomy_states.clone(),
            on_actions: Arc::new(data.on_actions.clone()),
        })
    }
}
