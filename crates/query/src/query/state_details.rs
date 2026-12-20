//! Read-only state operations. GUI consumers receive data and validated actions,
//! rather than reaching into World to infer working levels or occupation rules.
use crate::view::state_details::*;
use aoww_country::ai::BuildingKind;
use aoww_types::NONE;
use aoww_world::World;

pub fn state_live_details(bindings: &crate::Bindings, w: &World, player: u16, province: u32) -> Option<StateLiveDetails> {
    w.st.map.defs.get(province as usize)?;
    if player as usize >= w.st.n_countries || !w.st.is_land(province as usize) {
        return None;
    }
    let state = w.st.states.iter().position(|s| s.provinces.contains(&province))?;
    let st = w.st.states.get(state)?;
    let index = u16::try_from(state).ok()?;
    let held = w.controller.get(st.capital as usize) == Some(&aoww_types::CountryId(player));
    let controlled: Vec<_> =
        st.provinces.iter().copied().filter(|&p| w.controller.get(p as usize) == Some(&aoww_types::CountryId(player))).collect();
    let mut rows = Vec::<BuildingCondition>::new();
    let mut add = |kind, working: u32, damaged: u32| {
        if working == 0 && damaged == 0 {
            return;
        }
        if let Some(row) = rows.iter_mut().find(|r| r.kind == kind) {
            row.working_thousandths += working;
            row.damaged_thousandths += damaged;
        } else {
            rows.push(BuildingCondition { kind, working_thousandths: working, damaged_thousandths: damaged, queued_repairs: 0 });
        }
    };
    if held {
        for (kind, working, damaged) in [
            (
                BuildingKind::CivilFactory,
                w.buildings.state_civ.get(state).copied().unwrap_or(0),
                w.buildings.state_civ_damage.get(state).copied().unwrap_or(0),
            ),
            (
                BuildingKind::MilitaryFactory,
                w.buildings.state_mil.get(state).copied().unwrap_or(0),
                w.buildings.state_mil_damage.get(state).copied().unwrap_or(0),
            ),
            (BuildingKind::Dockyard, w.buildings.state_dock.get(state).copied().unwrap_or(0), 0),
            (BuildingKind::Refinery, w.buildings.state_refinery.get(state).copied().unwrap_or(0), 0),
            (BuildingKind::AirBase, w.buildings.state_air_base.get(state).copied().unwrap_or(0) as i32, 0),
            (BuildingKind::AntiAir, w.buildings.state_anti_air.get(state).copied().unwrap_or(0) as i32, 0),
            (BuildingKind::Radar, w.buildings.state_radar.get(state).copied().unwrap_or(0) as i32, 0),
        ] {
            add(kind, aoww_types::cast::to_u32(working.max(0)) * 1000, aoww_types::cast::to_u32(damaged.max(0)) * 1000);
        }
        for reactor in w.strategic.nuclear_reactors.iter().filter(|r| r.state as usize == state) {
            let total = reactor.levels as u32 * 1000;
            let damaged = (reactor.damaged as u32 * 1000 + reactor.damage_fraction as u32).min(total);
            add(reactor.building(), reactor.working() as u32 * 1000, damaged);
        }
    }
    for &p in &controlled {
        let i = p as usize;
        let infra_dmg = w.buildings.infra_damage.get(i).copied().unwrap_or(0);
        let infra = (w.st.infra.get(i).copied().unwrap_or(0) + w.buildings.infra_bonus.get(i).copied().unwrap_or(0) as i32
            - infra_dmg as i32)
            .max(0);
        add(BuildingKind::Infrastructure, aoww_types::cast::to_u32(infra) * 1000, infra_dmg as u32 * 1000);
        add(
            BuildingKind::LandFort,
            w.buildings.land_forts.get(i).copied().unwrap_or(0) as u32 * 1000,
            w.buildings.land_fort_damage.get(i).copied().unwrap_or(0) as u32 * 1000,
        );
        add(BuildingKind::CoastalFort, w.buildings.coastal_forts.get(i).copied().unwrap_or(0) as u32 * 1000, 0);
        add(BuildingKind::NavalBase, aoww_world::naval_base_level(w, p) as u32 * 1000, 0);
        add(BuildingKind::SupplyHub, aoww_world::supply_hub_level(w, p) as u32 * 1000, 0);
    }
    for damage in w.strategic.nuclear_building_damage.iter().filter(|d| d.state as usize == state) {
        let visible = if damage.province == 0 { held } else { controlled.contains(&damage.province) };
        // Infrastructure's physical counter already includes this ledger.
        if visible && damage.kind != BuildingKind::Infrastructure {
            add(damage.kind, 0, damage.levels as u32 * 1000);
        }
    }
    for facility in w.strategic.special_projects.sp_facilities.iter().filter(|f| controlled.contains(&f.province)) {
        let kind =
            w.st.special_projects
                .facilities
                .iter()
                .find(|(_, specialization)| *specialization == facility.specialization)
                .and_then(|(id, _)| BuildingKind::facility_from_id(id));
        if let Some(kind) = kind {
            let damaged = facility.damage.min(1000) as u32;
            add(kind, if damaged == 0 { 1000 } else { 0 }, damaged);
        }
    }
    for &a in &controlled {
        for &b in w.st.map.neighbors(a as usize) {
            if a < b && w.controller.get(b as usize) == Some(&aoww_types::CountryId(player)) {
                add(
                    BuildingKind::Railway,
                    aoww_sim_economy::supply::railway::railway_edge_level(w, a, b) as u32 * 1000,
                    aoww_sim_economy::supply::railway::railway_edge_damage(w, a, b) as u32 * 1000,
                );
            }
        }
    }
    // Scope repair counts to the same physical locations as the visible rows.
    for project in w.production.build_queue.get(player as usize).into_iter().flatten().filter(|p| p.state as usize == state && p.repair) {
        let visible = if project.province == 0 { held } else { controlled.contains(&project.province) };
        if visible && let Some(row) = rows.iter_mut().find(|r| r.kind == project.kind) {
            row.queued_repairs += 1;
        }
    }
    rows.sort_by_key(|r| r.kind as u8);
    let occupied = aoww_world::inspection::resisting_country(w, state);
    let occupation = (held && occupied != NONE && (occupied as usize) < w.st.n_countries && occupied != player).then(|| {
        let law = w.st.occupation_laws.laws.get(aoww_sim_politics::occupation::occupation_law_for(w, player, occupied) as usize);
        StateOccupation {
            country: occupied,
            law_key: law.map_or(String::new(), |l| l.id.clone()),
            template_name: w
                .occupation
                .garrison_template
                .get(player as usize)
                .and_then(|&i| w.training_state.templates.get(player as usize).and_then(|t| t.get(i as usize)))
                .map(|t| t.name.clone()),
            compliance: w.occupation.state_compliance.get(state).copied().unwrap_or(0),
            resistance: w.occupation.state_resistance.get(state).copied().unwrap_or(0),
            resistance_target: w.occupation.state_resistance_target.get(state).copied().unwrap_or(0),
            garrison_coverage: w.occupation.state_garrison_coverage.get(state).copied().unwrap_or(0),
        }
    });
    // One authoritative Core query; a foreign viewer receives neither figures
    // nor diagnostics, including when its clicked province is locally controlled.
    let (recruitment, recruitment_error) = match (bindings.state_recruitment_report)(w, player, state) {
        Ok(report) if held => (report, None),
        Err(error) if held => (None, Some(error)),
        _ => (None, None),
    };
    Some(StateLiveDetails {
        state: index,
        id: st.id,
        province,
        state_controlled: held,
        weather: w.state_grid.weather.get(province as usize).copied(),
        buildings: (!controlled.is_empty()).then_some(rows),
        repair_error: (bindings.queue_state_repairs_check)(w, player, index).err(),
        occupation,
        recruitment,
        recruitment_error,
    })
}

pub fn occupation_options(bindings: &crate::Bindings, w: &World, player: u16, target: Option<u16>) -> Option<OccupationOptions> {
    if player as usize >= w.st.n_countries {
        return None;
    }
    if let Some(target) = target {
        if target == NONE || target == player || target as usize >= w.st.n_countries {
            return None;
        }
        if !w.st.states.iter().enumerate().any(|(state, s)| {
            aoww_world::inspection::resisting_country(w, state) == target
                && w.controller.get(s.capital as usize) == Some(&aoww_types::CountryId(player))
        }) {
            return None;
        }
    }
    let laws = crate::query::app::occupation_law_choices(bindings, w, player, target)
        .into_iter()
        .filter_map(|l| Some(LawChoice { index: u16::try_from(l.index).ok()?, name_key: l.name_key, selected: l.selected, error: l.error }))
        .collect();
    let templates = w
        .training_state
        .templates
        .get(player as usize)?
        .iter()
        .enumerate()
        .filter_map(|(i, template)| {
            Some(GarrisonChoice {
                index: u8::try_from(i).ok()?,
                template_id: template.id,
                name: template.name.clone(),
                selected: w.occupation.garrison_template.get(player as usize) == Some(&aoww_types::cast::to_u8(i)),
                error: (!crate::query::client::template_can_garrison(template))
                    .then(|| "mixed armor cannot be used as the garrison template".into()),
            })
        })
        .collect();
    Some(OccupationOptions { target, target_tag: target.and_then(|c| w.st.tags.get(c as usize).cloned()), laws, templates })
}

pub use crate::model::preflight::garrison_command;
pub use crate::model::preflight::law_command;
pub use crate::model::preflight::state_repair_command;
