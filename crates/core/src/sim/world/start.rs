//! Starting forces and stockpiles per country when a world is created.
//!
//! Hand-set estimates keyed by country tag, read from the start tables (`start_tables.rs`; data, not code). Aircraft and ships are now read
//! from the OOB files in `history/units` (`history_oob::load_forces`); these
//! estimates remain for fuel, convoys and for data with no OOB files (tests).

use super::{
    AirMission, AirWing, AirWingType, Division, DivisionKind, DivisionTemplate, Fleet, GameData, MapData, NavalMission, ProductionLine,
    Static, is_armor_tech, kit_from_basic, production_shares, template_from_oob_with_units,
};

#[path = "start/diplomacy_and_stocks.rs"]
mod diplomacy_and_stocks;
pub(in crate::sim) use diplomacy_and_stocks::*;

pub(super) use aoww_sim_personnel::initialization::{aircraft, fleet, fuel};
/// Starting air bases (every country gets one at its capital if it has none)
/// and the wings the starting aircraft form, spread over its bases; and the
/// next free wing id.
pub(super) fn air_wings(
    st: &Static,
    data: &GameData,
    state_owner: &[u16],
    capital: &[u32],
    fighters: &[i32],
    cas: &[i32],
    bombers: &[i32],
    transports: &[i32],
    scouts: &[i32],
) -> (Vec<u8>, Vec<AirWing>, u32) {
    let nc = st.n_countries;
    let ns = st.states.len();
    let mut state_air_base: Vec<u8> = st.states.iter().map(|s| s.air_base).collect();
    for c in 0..nc {
        let has_base = (0..ns)
            .any(|s| state_owner.get(s).copied() == Some(aoww_types::cast::to_u16(c)) && state_air_base.get(s).copied().unwrap_or(0) > 0);
        if !has_base {
            let cap_p = capital.get(c).copied().unwrap_or(u32::MAX);
            if cap_p != u32::MAX
                && let Some(s_idx) = st.states.iter().position(|s| s.provinces.contains(&cap_p))
                && let Some(slot) = state_air_base.get_mut(s_idx)
            {
                *slot = 2;
            }
        }
    }

    let mut air_wings = Vec::new();
    let mut next_wing_id = 1u32;
    for c in 0..nc {
        let owned_base_states: Vec<usize> = (0..ns)
            .filter(|&s| {
                state_owner.get(s).copied() == Some(aoww_types::cast::to_u16(c)) && state_air_base.get(s).copied().unwrap_or(0) > 0
            })
            .collect();
        if owned_base_states.is_empty() {
            continue;
        }

        let wing_size = u32::try_from(data.defines.wing_size.max(1)).unwrap_or(1);
        let mut base_idx = 0usize;
        let mut f_rem = u32::try_from(fighters.get(c).copied().unwrap_or(0)).unwrap_or(0);
        while f_rem > 0 {
            let count = f_rem.min(wing_size);
            f_rem -= count;
            let Some(&base_s_usize) = owned_base_states.get(base_idx % owned_base_states.len()) else { break };
            let base_s = aoww_types::cast::to_u16(base_s_usize);
            base_idx += 1;
            let t_zone = st.state_air_zone.get(base_s as usize).copied().unwrap_or(0);
            air_wings.push(AirWing {
                id: next_wing_id,
                owner: aoww_types::cast::to_u16(c),
                base_state: base_s,
                wing_type: AirWingType::Fighter,
                count,
                target_zone: Some(t_zone),
                mission: AirMission::AirSuperiority,
                mission_efficiency: 100,
                days_in_zone: 90,
            });
            next_wing_id += 1;
        }

        let mut c_rem = u32::try_from(cas.get(c).copied().unwrap_or(0)).unwrap_or(0);
        while c_rem > 0 {
            let count = c_rem.min(wing_size);
            c_rem -= count;
            let Some(&base_s_usize) = owned_base_states.get(base_idx % owned_base_states.len()) else { break };
            let base_s = aoww_types::cast::to_u16(base_s_usize);
            base_idx += 1;
            let t_zone = st.state_air_zone.get(base_s as usize).copied().unwrap_or(0);
            air_wings.push(AirWing {
                id: next_wing_id,
                owner: aoww_types::cast::to_u16(c),
                base_state: base_s,
                wing_type: AirWingType::CAS,
                count,
                target_zone: Some(t_zone),
                mission: AirMission::CloseAirSupport,
                mission_efficiency: 100,
                days_in_zone: 90,
            });
            next_wing_id += 1;
        }

        let mut b_rem = u32::try_from(bombers.get(c).copied().unwrap_or(0)).unwrap_or(0);
        while b_rem > 0 {
            let count = b_rem.min(wing_size);
            b_rem -= count;
            let Some(&base_s_usize) = owned_base_states.get(base_idx % owned_base_states.len()) else { break };
            let base_s = aoww_types::cast::to_u16(base_s_usize);
            base_idx += 1;
            let t_zone = st.state_air_zone.get(base_s as usize).copied().unwrap_or(0);
            air_wings.push(AirWing {
                id: next_wing_id,
                owner: aoww_types::cast::to_u16(c),
                base_state: base_s,
                wing_type: AirWingType::StrategicBomber,
                count,
                target_zone: Some(t_zone),
                mission: AirMission::StrategicBombing,
                mission_efficiency: 100,
                days_in_zone: 90,
            });
            next_wing_id += 1;
        }

        let mut t_rem = u32::try_from(transports.get(c).copied().unwrap_or(0)).unwrap_or(0);
        while t_rem > 0 {
            let count = t_rem.min(wing_size);
            t_rem -= count;
            let Some(&base_s_usize) = owned_base_states.get(base_idx % owned_base_states.len()) else { break };
            let base_s = aoww_types::cast::to_u16(base_s_usize);
            base_idx += 1;
            let t_zone = st.state_air_zone.get(base_s as usize).copied().unwrap_or(0);
            air_wings.push(AirWing {
                id: next_wing_id,
                owner: aoww_types::cast::to_u16(c),
                base_state: base_s,
                wing_type: AirWingType::Transport,
                count,
                target_zone: Some(t_zone),
                mission: AirMission::None,
                mission_efficiency: 100,
                days_in_zone: 90,
            });
            next_wing_id += 1;
        }
    }
    for c in 0..nc {
        let bases: Vec<_> = (0..ns)
            .filter(|&s| {
                state_owner.get(s).copied() == Some(aoww_types::cast::to_u16(c)) && state_air_base.get(s).copied().unwrap_or(0) > 0
            })
            .collect();
        if bases.is_empty() {
            continue;
        }
        let wing_size = u32::try_from(data.defines.wing_size.max(1)).unwrap_or(1);
        let mut remaining = u32::try_from(scouts.get(c).copied().unwrap_or(0)).unwrap_or(0);
        let mut base_idx = 0usize;
        while remaining > 0 {
            let count = remaining.min(wing_size);
            remaining -= count;
            let Some(&base) = bases.get(base_idx % bases.len()) else { break };
            base_idx += 1;
            air_wings.push(AirWing {
                id: next_wing_id,
                owner: aoww_types::cast::to_u16(c),
                base_state: aoww_types::cast::to_u16(base),
                wing_type: AirWingType::Scout,
                count,
                target_zone: None,
                mission: AirMission::None,
                mission_efficiency: 100,
                days_in_zone: 90,
            });
            next_wing_id += 1;
        }
    }
    (state_air_base, air_wings, next_wing_id)
}

/// The fleets the starting ships form: a surface fleet and a submarine fleet
/// at each owner's first coastal province; and the next free fleet id.
pub(super) fn fleets(st: &Static, controller: &[aoww_types::CountryId], ships: &[i32], submarines: &[i32]) -> (Vec<Fleet>, u32) {
    let nc = st.n_countries;
    let n = controller.len();
    let mut fleets = Vec::new();
    let mut next_fleet_id = 1;
    for c in 0..nc {
        let shp = ships.get(c).copied().unwrap_or(0);
        let sub = submarines.get(c).copied().unwrap_or(0);
        if shp == 0 && sub == 0 {
            continue;
        }
        let coastal_port = (0..n).find(|&p| {
            st.map.defs.get(p).is_some_and(|d| d.coastal)
                && controller.get(p).copied() == Some(aoww_types::CountryId(aoww_types::cast::to_u16(c)))
        });
        if let Some(port_p) = coastal_port {
            let sz = st.coastal_sea_zone.get(port_p).copied().filter(|&z| z != u16::MAX).or(Some(0));
            let shp_u = u32::try_from(shp).unwrap_or(0);
            let caps = u32::try_from(shp / 4).unwrap_or(0).min(shp_u);
            let scrs = shp_u.saturating_sub(caps);
            if caps > 0 || scrs > 0 {
                fleets.push(Fleet {
                    id: next_fleet_id,
                    owner: aoww_types::cast::to_u16(c),
                    base_prov: aoww_types::cast::to_u32(port_p),
                    target_zone: sz,
                    mission: NavalMission::Patrol,
                    capitals: caps,
                    screens: scrs,
                    submarines: 0,
                    mission_efficiency: 100,
                });
                next_fleet_id += 1;
            }
            if sub > 0 {
                fleets.push(Fleet {
                    id: next_fleet_id,
                    owner: aoww_types::cast::to_u16(c),
                    base_prov: aoww_types::cast::to_u32(port_p),
                    target_zone: sz,
                    mission: NavalMission::ConvoyRaiding,
                    capitals: 0,
                    screens: 0,
                    submarines: aoww_types::cast::to_u32(sub),
                    mission_efficiency: 100,
                });
                next_fleet_id += 1;
            }
        }
    }
    (fleets, next_fleet_id)
}

/// Starting research state per country: technologies the history grants,
/// research slots, and the summed technology bonuses.
pub(super) struct StartResearch {
    pub researched: Vec<Vec<bool>>,
    pub research_slots: Vec<u8>,
    pub current_research: Vec<Vec<Option<(u16, u32, u32)>>>,
    pub tech_research_speed: Vec<f32>,
    pub tech_factory_output: Vec<f32>,
    pub tech_civ_speed: Vec<f32>,
    pub tech_soft_attack: Vec<f32>,
    pub tech_hard_attack: Vec<f32>,
    pub tech_defense: Vec<f32>,
}

pub(super) fn research(data: &GameData) -> StartResearch {
    let nc = data.countries.len();
    let n_techs = data.tech.techs.len();
    let mut researched = vec![vec![false; n_techs]; nc];
    let mut research_slots = vec![3u8; nc];
    let mut current_research = Vec::with_capacity(nc);
    let mut tech_research_speed = vec![0.0f32; nc];
    let mut tech_factory_output = vec![0.0f32; nc];
    let mut tech_civ_speed = vec![0.0f32; nc];
    let mut tech_soft_attack = vec![0.0f32; nc];
    let mut tech_hard_attack = vec![0.0f32; nc];
    let mut tech_defense = vec![0.0f32; nc];

    for (c, h) in data.history.iter().enumerate().take(nc) {
        if let Some(slot) = research_slots.get_mut(c) {
            *slot = h.research_slots;
        }
        current_research.push(vec![None; h.research_slots as usize]);
        if let Some(res_row) = researched.get_mut(c) {
            for tname in &h.technologies {
                if let Some(idx) = data.tech.index(tname)
                    && let Some(slot) = res_row.get_mut(idx as usize)
                {
                    *slot = true;
                }
            }
            let bonuses = data.tech.researched_bonuses(res_row);
            if let Some(slot) = tech_research_speed.get_mut(c) {
                *slot = bonuses.research_speed;
            }
            if let Some(slot) = tech_factory_output.get_mut(c) {
                *slot = bonuses.factory_output;
            }
            if let Some(slot) = tech_civ_speed.get_mut(c) {
                *slot = bonuses.civ_speed;
            }
            if let Some(slot) = tech_soft_attack.get_mut(c) {
                *slot = bonuses.soft_attack;
            }
            if let Some(slot) = tech_hard_attack.get_mut(c) {
                *slot = bonuses.hard_attack;
            }
            if let Some(slot) = tech_defense.get_mut(c) {
                *slot = bonuses.defense;
            }
        }
    }
    StartResearch {
        researched,
        research_slots,
        current_research,
        tech_research_speed,
        tech_factory_output,
        tech_civ_speed,
        tech_soft_attack,
        tech_hard_attack,
        tech_defense,
    }
}

/// Starting division templates (the four defaults, then the country's own
/// from its army file), equipment stockpiles and production lines per
/// country; and the next free line id. `mil` is each country's military
/// factories.
pub(super) fn templates_stocks_lines(
    st: &Static,
    data: &GameData,
    mut oob_templates: Vec<Vec<DivisionTemplate>>,
    mil_per_country: &[u32],
) -> (Vec<Vec<DivisionTemplate>>, Vec<[i64; crate::sim::KINDS]>, Vec<Vec<ProductionLine>>, u32) {
    let nc = data.countries.len();
    let mut templates = Vec::with_capacity(nc);
    let mut stockpiles = Vec::with_capacity(nc);
    let mut production_lines = Vec::with_capacity(nc);
    let mut next_line_id = 1u32;
    for c in 0..nc {
        let standard_infantry = DivisionTemplate::standard_infantry();
        let infantry = DivisionTemplate {
            name: standard_infantry.name.clone(),
            infantry_battalions: standard_infantry.infantry_battalions,
            ..DivisionTemplate::default()
        };
        let mut country_templates = vec![
            standard_infantry,
            DivisionTemplate {
                id: 1,
                name: "骑兵师编制".to_string(),
                kind: DivisionKind::Cavalry,
                cavalry_battalions: 6,
                infantry_battalions: 0,
                artillery_battalions: 0,
                tank_battalions: 0,
                motorized_battalions: 0,
                support_artillery: false,
                engineer: false,
                recon: true,
                ..Default::default()
            },
            DivisionTemplate {
                id: 2,
                name: "装甲师编制".to_string(),
                kind: DivisionKind::Armor,
                tank_battalions: 6,
                motorized_battalions: 4,
                infantry_battalions: 0,
                cavalry_battalions: 0,
                artillery_battalions: 0,
                support_artillery: true,
                engineer: true,
                recon: false,
                ..Default::default()
            },
            DivisionTemplate {
                id: 3,
                name: "摩托化步兵师编制".to_string(),
                kind: DivisionKind::Motorized,
                motorized_battalions: 9,
                infantry_battalions: 0,
                cavalry_battalions: 0,
                artillery_battalions: 0,
                tank_battalions: 0,
                support_artillery: true,
                engineer: false,
                recon: true,
                ..Default::default()
            },
        ];
        let valid =
            |template: &DivisionTemplate| template.layout_valid(&st.unit_data) && template.unit_requirements_error(&st.unit_data).is_none();
        let fallback = valid(&infantry).then_some(&infantry).or_else(|| oob_templates.get(c)?.iter().find(|template| valid(template)));
        if let Some(fallback) = fallback {
            for template in &mut country_templates {
                if !valid(template) {
                    // The reserved template IDs are also indices into the country row.
                    *template = DivisionTemplate { id: template.id, ..fallback.clone() };
                }
            }
        }
        if let Some(oob) = oob_templates.get_mut(c) {
            country_templates.append(oob);
        }
        templates.push(country_templates);

        let is_maj = st.major.get(c).copied().unwrap_or(false);
        let start_stocks = kit_from_basic(if is_maj { [15_000, 1_500, 800, 500, 500] } else { [5_000, 500, 200, 100, 100] });
        stockpiles.push(start_stocks);
        let mil = mil_per_country.get(c).copied().unwrap_or(0);
        let has_tanks = data.history.get(c).is_some_and(|h| h.technologies.iter().any(|t| is_armor_tech(t, "")));
        let mut lines = Vec::new();
        for (equipment_type, factories) in production_shares(is_maj || has_tanks, mil) {
            lines.push(ProductionLine {
                id: next_line_id,
                equipment_type,
                factories,
                efficiency: 500,
                progress: 0,
                penalty: 0,
                design_id: 0,
                remaining: None,
            });
            next_line_id += 1;
        }
        production_lines.push(lines);
    }
    (templates, stockpiles, production_lines, next_line_id)
}

/// The starting divisions, spread over each country's most valuable
/// provinces: a country with a starting army file fields its own templates
/// (returned, to follow the four default ones) and divisions, thinned or
/// repeated by `div_scale`; the others get an estimate sized by their
/// economy. Also the next free division id.
#[allow(clippy::too_many_arguments)]
pub(super) fn divisions(
    data: &GameData,
    map: &MapData,
    controller: &[aoww_types::CountryId],
    land: &[bool],
    vp: &[i32],
    per_country: &[(i64, i64, i64)],
    major: &[bool],
    div_scale: f64,
) -> (Vec<Division>, u32, Vec<Vec<DivisionTemplate>>) {
    aoww_sim_personnel::starting_armies::divisions(aoww_sim_personnel::starting_armies::StartingArmies {
        countries: data.countries.len(),
        controller,
        land,
        vp,
        pixels: &map.pixel_count,
        per_country,
        major,
        div_scale,
        oob: &|country| data.countries.get(country).and_then(|entry| data.oob.get(&entry.tag)),
        armor_researched: &|country| data.history.get(country).is_some_and(|h| h.technologies.iter().any(|t| is_armor_tech(t, ""))),
        template: &|t, id| template_from_oob_with_units(t, id, &data.unit_data),
    })
}
