//! Synthetic real-identity command fixture shared through the test-support API.
use crate::sim::air_navy::new_wing;
use crate::sim::{
    AirWingType, ArmyAbilityScope, Command, CountryId, DivisionKind, DivisionTemplate, FULL, WarMode, WeatherCondition, World,
};
use crate::testkit::script;
use std::sync::Arc;

pub fn army_ability_world() -> (World, ArmyAbilityScope, ArmyAbilityScope, u32) {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.divisions.clear();
    w.army_command.armies.clear();
    w.army_command.army_groups.clear();
    w.air.wings.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w.countries.country_mods.fill(Default::default());
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.experience.command_power.fill(10_000);
    w.pools.fuel.fill(100_000);
    {
        let st = Arc::make_mut(&mut w.st);
        st.num_air_zones = 1;
        st.prov_air_zone.fill(0);
        st.state_air_zone.fill(0);
        let state_id = st.states[0].id;
        let map = Arc::get_mut(&mut st.map).expect("fresh synthetic map");
        map.air_bases.insert(state_id, crate::map::AirBaseLocation { province: 2, position: map.centroid[2] });
        let units = Arc::make_mut(&mut st.unit_data);
        // Retained synthetic start templates also need complete catalog entries for strict loads.
        for (name, group, is_support, equipment, amount) in [
            ("infantry", "infantry", false, "infantry_equipment", 100),
            ("cavalry", "mobile", false, "infantry_equipment", 100),
            ("motorized", "mobile", false, "motorized_equipment", 50),
            ("light_armor", "armor", false, "light_tank_equipment", 50),
            ("artillery_brigade", "combat_support", false, "artillery_equipment", 36),
            ("artillery", "support", true, "artillery_equipment", 12),
            ("engineer", "support", true, "support_equipment", 30),
            ("recon", "support", true, "support_equipment", 10),
        ] {
            let mut unit = crate::units_data::SubUnit {
                name: name.into(),
                group: group.into(),
                is_support,
                manpower: if is_support { 500 } else { 1_000 },
                weight: 1.0,
                need: [(equipment.into(), amount)].into(),
                ..Default::default()
            };
            if name == "motorized" {
                unit.need.insert("infantry_equipment".into(), 100);
            }
            units.sub_units.insert(name.into(), unit);
        }
        units.sub_units.insert(
            "paratrooper".into(),
            crate::units_data::SubUnit {
                name: "paratrooper".into(),
                can_be_parachuted: true,
                weight: 1.0,
                manpower: 2_000,
                max_strength: 25.0,
                max_organisation: 60.0,
                supply_consumption: 1.0,
                default_morale: 0.3,
                combat_width: 2.0,
                need: [("infantry_equipment".into(), 100)].into(),
                ..Default::default()
            },
        );
        let catalog = Arc::make_mut(&mut st.border_war_traits);
        catalog.traits.entry("actual_unlock".into()).or_default().enabled_abilities =
            ["glider_planes".into(), "faster_naval_invasion_planning".into()].into();
        catalog.traits.entry("wounded".into()).or_default().personal_modifiers = [("cannot_use_abilities".into(), 1.0)].into();
        catalog.abilities.insert(
            "glider_planes".into(),
            crate::sim::army_ability_data::ArmyAbilityDef {
                name: "ABILITY_GLIDER_PLANES".into(),
                allowed: script("has_ability = glider_planes is_border_war = no"),
                cost: 0.1,
                duration: 168,
                modifiers: [
                    ("paratrooper_weight_factor".into(), -0.1),
                    ("paradrop_organization_factor".into(), 2.0),
                    ("paratrooper_aa_defense".into(), 0.5),
                ]
                .into(),
                ..Default::default()
            },
        );
        catalog.abilities.insert(
            "faster_naval_invasion_planning".into(),
            crate::sim::army_ability_data::ArmyAbilityDef {
                name: "ABILITY_FASTER_NAVAL_INVASION_PLANNING".into(),
                allowed: script("has_ability = faster_naval_invasion_planning is_border_war = no"),
                cost: 0.1,
                duration: 168,
                modifiers: [("naval_invasion_prep_speed".into(), 0.5)].into(),
                ..Default::default()
            },
        );
    }
    let mut template = DivisionTemplate { name: "Paid actual battalions".into(), ..Default::default() };
    template.set_layout_cells(&[(0, 0, "paratrooper"), (0, 1, "paratrooper"), (0, 2, "paratrooper")], &w.st.unit_data).unwrap();
    w.training_state.templates[0].push(template);
    let tid = (w.training_state.templates[0].len() - 1) as u8;
    let mut d = crate::sim::world_recruitment::new_division(&mut w, CountryId(0), 4, DivisionKind::Infantry, tid);
    d.strength = FULL;
    d.org = FULL;
    let division = d.id;
    w.divisions.push(d);
    crate::sim::world_country::refresh_template_combat_of(&mut w, 0);
    w.buildings.state_air_base[0] = 10;
    let mut wing = new_wing(&mut w, CountryId(0), 0, AirWingType::Transport, 200);
    wing.days_in_zone = 30;
    wing.mission_efficiency = 100;
    w.air.wings.push(wing);
    w.pools.transports[0] = 300;
    let chars = Arc::make_mut(&mut w.people.character_data);
    for (id, rank) in [("actual_general", "corps_commander"), ("actual_marshal", "field_marshal")] {
        let ch = chars.characters.len() as u32;
        chars.by_id.insert(id.into(), ch);
        chars.characters.push(crate::characters::Character {
            id: id.into(),
            name: id.into(),
            leader: Some(crate::characters::Leader { rank: rank.into(), traits: vec!["actual_unlock".into()], ..Default::default() }),
            ..Default::default()
        });
        w.people.characters[0].insert(id.into());
    }
    Arc::make_mut(&mut w.st).character_data = w.people.character_data.clone();
    w.people.character_flags.resize(w.people.character_data.characters.len(), Default::default());
    let general = w.people.character_data.by_id["actual_general"];
    let marshal = w.people.character_data.by_id["actual_marshal"];
    crate::sim::world_commands::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(0), name: "Paid Army".into() }),
    );
    let army = w.army_command.armies.last().unwrap().id;
    crate::sim::world_commands::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::AddToArmy { owner: CountryId(0), army_id: army, divisions: vec![division] }),
    );
    crate::sim::world_commands::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(0), army_id: army, general: Some(general) }),
    );
    crate::sim::world_commands::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::CreateArmyGroup { owner: CountryId(0), name: "Paid Group".into() }),
    );
    let group = w.army_command.army_groups.last().unwrap().id;
    crate::sim::world_commands::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::SetGroupMarshal { owner: CountryId(0), group_id: group, marshal: Some(marshal) }),
    );
    crate::sim::world_commands::apply(
        &mut w,
        &Command::Army(crate::sim::ArmyCommand::AddArmiesToGroup { owner: CountryId(0), group_id: group, armies: vec![army] }),
    );
    assert_eq!(w.army_command.armies.last().unwrap().general, Some(general));
    assert_eq!(w.army_command.army_groups.last().unwrap().marshal, Some(marshal));
    (w, ArmyAbilityScope::Army(army), ArmyAbilityScope::Group(group), division)
}
