use crate::view::client::{DivisionMotion, StateInspection};
use aoww_world::{NONE, World, state::division_template::DivisionTemplate, types::Division};

pub fn player_command_revision(w: &World) -> u64 {
    w.session.player_command_journal.revision
}

pub fn world_day(w: &World) -> u32 {
    w.day
}

pub fn game_rule_options(w: &World) -> Vec<(String, String, Vec<String>)> {
    w.st.game_rules
        .rules
        .iter()
        .map(|rule| {
            let selected = w
                .session
                .game_rules
                .iter()
                .find(|(key, _)| key == &rule.name)
                .map_or_else(|| rule.default.clone(), |(_, option)| option.clone());
            (rule.name.clone(), selected, rule.options.clone())
        })
        .collect()
}

pub fn fleet_management_targets(w: &World, owner: u16) -> Vec<(u32, u32)> {
    w.naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|fleet| fleet.owner == owner && w.naval.fleets.contains_key(&fleet.id))
        .map(|fleet| (fleet.id, fleet.base_prov))
        .collect()
}

/// Published, transient script reward diagnostics for this player's country.
pub fn script_reward_warnings(w: &World, owner: u16) -> Vec<String> {
    w.event_queue.script_reward_failures.iter().filter(|(country, _)| *country == owner).map(|(_, keyword)| keyword.clone()).collect()
}

pub fn state_count(w: &World) -> usize {
    w.st.states.len()
}

pub fn state_owner(w: &World, index: usize) -> u16 {
    w.state_owner.get(index).map_or(NONE, |c| c.raw())
}

pub fn state_scorched(w: &World, index: usize) -> bool {
    w.state_grid.state_scorched.get(index).copied().unwrap_or(false)
}

pub fn guarantees(w: &World, owner: u16, target: u16) -> bool {
    w.diplomacy.guarantees.get(owner as usize).is_some_and(|g| g.contains(&target))
}

pub fn original_province_owner(w: &World, province: usize) -> u16 {
    w.st.orig_owner.get(province).copied().unwrap_or(aoww_types::CountryId::NONE).raw()
}

/// The local supply model is known for held provinces and actual own forces.
pub fn province_supply_intel_inspection(w: &World, observer: u16, province: u32) -> Option<(i32, i32, u16)> {
    let p = province as usize;
    if w.alive.get(observer as usize) != Some(&true)
        || !w.st.is_land(p)
        || w.controller.get(p) != Some(&aoww_types::CountryId(observer))
            && !w.divisions.iter().any(|d| d.owner == observer && d.loc == province && d.strength > 0)
    {
        return None;
    }
    Some((*w.supply.get(p)?, *w.logistics.supply_demand.get(p)?, *w.logistics.supply_ratio.get(p)?))
}

pub fn state_inspection(w: &World, index: usize) -> Option<StateInspection> {
    let s = w.st.states.get(index)?;
    Some(StateInspection {
        index,
        id: s.id,
        owner: w.state_owner.get(index).map_or(NONE, |c| c.raw()),
        factories: [
            w.buildings.state_civ.get(index).copied().unwrap_or(0),
            w.buildings.state_mil.get(index).copied().unwrap_or(0),
            w.buildings.state_dock.get(index).copied().unwrap_or(0),
        ],
        capital: s.capital,
        provinces: s.provinces.clone(),
        scorched: w.state_grid.state_scorched.get(index).copied().unwrap_or(false),
    })
}

/// Full supported line/support counts, including non-aggregate layouts.
pub fn template_subunit_counts(template: &DivisionTemplate) -> Vec<(String, u32)> {
    template.sub_units().into_iter().filter(|(_, count)| *count > 0).map(|(name, count)| (name.into(), count)).collect()
}

pub fn template_can_garrison(template: &DivisionTemplate) -> bool {
    !template.mixed_armor()
}

/// Per-division motion is exposed only as copied diagnostic facts.
pub fn division_motion(d: &Division) -> DivisionMotion {
    DivisionMotion { next: d.next, progress_m: d.progress_m }
}

/// A single diagnostic province distance, without exposing the private flow-field buffer.
pub fn province_front_distance(w: &World, province: usize) -> u16 {
    w.combat.field.get(province).copied().unwrap_or(0)
}

pub fn next_province_front_distance(w: &World, province: usize) -> u16 {
    w.combat.field.get(province).copied().unwrap_or(0)
}

/// Evaluation's nine scalar columns retain their original integer summation rules.
pub fn evaluation_row(w: &World, c: u16) -> [i64; 9] {
    let provinces = aoww_types::cast::to_i64(w.controller.iter().filter(|&&p| p == c).count());
    let lost = aoww_types::cast::to_i64(
        (0..w.controller.len())
            .filter(|&p| {
                w.st.orig_owner.get(p).copied() == Some(aoww_types::CountryId(c))
                    && w.controller.get(p).copied() != Some(aoww_types::CountryId(c))
            })
            .count(),
    );
    let mine = || w.divisions.iter().filter(move |d| d.owner == c);
    let divisions = aoww_types::cast::to_i64(mine().count());
    let strength = mine().map(|d| d.strength.max(0) as i64).sum::<i64>() / 1000;
    let owned = |i: &usize| aoww_world::state_holder(w, *i) == c;
    let mil = (0..w.st.states.len()).filter(owned).map(|i| w.buildings.state_mil.get(i).copied().unwrap_or(0) as i64).sum();
    let civ = (0..w.st.states.len()).filter(owned).map(|i| w.buildings.state_civ.get(i).copied().unwrap_or(0) as i64).sum();
    let air = w.air.wings.iter().filter(|a| a.owner == c).map(|a| a.count as i64).sum();
    [
        provinces,
        lost,
        divisions,
        strength,
        mil,
        civ,
        w.pools.manpower.get(c as usize).copied().unwrap_or(0) / 1000,
        w.wars.count(c) as i64,
        air,
    ]
}

pub fn held_state_factory_counts(w: &World) -> Vec<(i32, i32)> {
    let mut counts = vec![(0, 0); w.st.n_countries];
    for i in 0..w.state_owner.len() {
        let o = aoww_world::state_holder(w, i);
        if o != NONE
            && let Some(slot) = counts.get_mut(o as usize)
        {
            slot.0 += w.buildings.state_civ.get(i).copied().unwrap_or(0);
            slot.1 += w.buildings.state_mil.get(i).copied().unwrap_or(0);
        }
    }
    counts
}

pub fn air_wing_order(w: &World, owner: u16, id: u32) -> Option<crate::view::client::AirWingOrderView> {
    let wing = w.air.wings.iter().find(|w| w.owner == owner && w.id == id)?;
    Some(crate::view::client::AirWingOrderView { wing_type: wing.wing_type, count: wing.count, target_zone: wing.target_zone })
}

pub fn fleet_order(w: &World, owner: u16, id: u32) -> Option<crate::view::client::FleetOrderView> {
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == owner && f.id == id)?;
    Some(crate::view::client::FleetOrderView { target_zone: fleet.target_zone })
}
