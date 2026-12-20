//! Construction quotes are evaluated by the host only for visible choices.
use aoww_sim_economy::catalog_buildings::{CatalogProject, catalog_existing_levels, catalog_project_cost, typed_catalog_kind};
use aoww_types::CountryId;
use aoww_world::World;

pub struct Rules {
    pub allocation: fn(&World, CountryId) -> Vec<i64>,
    pub allowed: fn(&World, u16, u32) -> bool,
    pub limit: fn(&World, usize, u32, &str, &aoww_data::buildings::BuildingDef) -> Option<i32>,
    pub error: fn(&World, CountryId, usize, u32, &str, bool) -> Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Panel {
    pub revision: u64,
    pub state_id: Option<u32>,
    pub province: Option<u32>,
    pub location_error: Option<String>,
    pub choices: Vec<Choice>,
    pub projects: Vec<Project>,
}
#[derive(Clone, Debug)]
pub struct Choice {
    pub id: String,
    pub state_id: u32,
    pub province: u32,
    pub levels: Option<i32>,
    pub damage_milli: Option<u32>,
    pub limit: Option<i32>,
    pub build_cost: Option<i64>,
    pub repair_cost: Option<i64>,
    pub build_error: Option<String>,
    pub repair_error: Option<String>,
}
#[derive(Clone, Debug)]
pub struct Project {
    pub index: u16,
    pub id: String,
    pub state_id: u32,
    pub province: u32,
    pub repair: bool,
    pub progress: i64,
    pub cost: Option<i64>,
    pub factories: i64,
}
pub fn assemble(w: &World, owner: u16, province: Option<u32>, include_choices: bool, rules: &Rules) -> Panel {
    let mut result = Panel { revision: w.session.player_command_journal.revision, province, ..Default::default() };
    if w.alive.get(owner as usize) != Some(&true) {
        result.location_error = Some("Construction requires a living player country".into());
        return result;
    }
    if w.buildings.catalog_construction.iter().any(|p| p.owner == owner) {
        let factories = (rules.allocation)(w, CountryId(owner));
        result.projects = w
            .buildings
            .catalog_construction
            .iter()
            .filter(|p| p.owner == owner)
            .enumerate()
            .filter_map(|(i, p)| {
                Some(Project {
                    index: u16::try_from(i).ok()?,
                    id: p.id.clone(),
                    state_id: w.st.states.get(p.state as usize)?.id,
                    province: p.province,
                    repair: p.repair,
                    progress: p.progress,
                    cost: catalog_project_cost(w, p),
                    factories: factories.get(i).copied().unwrap_or(0),
                })
            })
            .collect();
    }
    if !include_choices {
        return result;
    }
    let Some(province) = province else {
        return result;
    };
    let Some(state) = aoww_world::state_of_province(w, province) else {
        result.location_error = Some("Select a land province in a state".into());
        return result;
    };
    let state_id = w.st.states.get(state).map(|s| s.id);
    result.state_id = state_id;
    if !(rules.allowed)(w, owner, aoww_types::cast::to_u32(state)) {
        result.location_error = Some("Construction is not permitted in this state".into());
        return result;
    }
    let holder = aoww_world::state_holder(w, state) == owner;
    let mut ids =
        w.st.buildings
            .defs
            .iter()
            .filter(|(id, def)| typed_catalog_kind(id).is_none() && def.base_cost_known && def.base_cost > 0)
            .map(|(id, _)| id)
            .collect::<Vec<_>>();
    ids.sort();
    for id in ids {
        let Some(def) = w.st.buildings.defs.get(id) else {
            continue;
        };
        let at = if def.is_provincial { province } else { 0 };
        let can_see = holder && (at == 0 || w.controller.get(at as usize) == Some(&aoww_types::CountryId(owner)));
        let stock = can_see
            .then(|| w.buildings.catalog_buildings.iter().find(|r| r.state as usize == state && r.province == at && r.id == *id))
            .flatten();
        let prospective =
            CatalogProject { owner, state: aoww_types::cast::to_u32(state), province: at, id: id.clone(), repair: false, progress: 0 };
        let limit = holder.then(|| (rules.limit)(w, state, at, id, def)).flatten();
        result.choices.push(Choice {
            id: id.clone(),
            state_id: state_id.unwrap_or(0),
            province: at,
            levels: can_see.then(|| catalog_existing_levels(w, state, at, id)),
            damage_milli: can_see.then(|| stock.map_or(0, |r| r.damage_milli)),
            limit,
            build_cost: catalog_project_cost(w, &prospective),
            repair_cost: can_see.then(|| catalog_project_cost(w, &CatalogProject { repair: true, ..prospective })).flatten(),
            build_error: (rules.error)(w, CountryId(owner), state, at, id, false),
            repair_error: (rules.error)(w, CountryId(owner), state, at, id, true),
        });
    }
    result
}
