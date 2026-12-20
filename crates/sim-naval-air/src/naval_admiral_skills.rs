//! Ordinary parent-fleet commander skill effects on actual named task-force members.
use crate::NavalAirHost;
use aoww_navy::naval_ship_runtime::ShipId;
use aoww_types::CountryId;
use aoww_world::World;

pub use aoww_navy::naval_admiral::NavalAdmiralSkillModifiers;
/// None is missing source evidence, not a fabricated numeric row.
pub fn naval_parent_skill_modifiers(w: &World, _host: &dyn NavalAirHost, owner: CountryId, parent: u32) -> NavalAdmiralSkillModifiers {
    let Some(ch) = crate::naval_organization::naval_parent_fleets(w, owner)
        .into_iter()
        .find(|p| p.id == parent)
        .and_then(|p| p.admiral)
        .filter(|&ch| crate::naval_organization::parent_admiral_owned(w, owner, ch))
    else {
        return Default::default();
    };
    let Some(skills) = crate::navy_leader_progress::navy_leader_stats(w, ch) else {
        return Default::default();
    };
    let table = &w.people.character_data.navy_skills;
    NavalAdmiralSkillModifiers {
        damage: table.modifier("attack", skills[0], "naval_damage_factor"),
        defense: table.modifier("defense", skills[1], "naval_defense_factor"),
    }
}

pub fn naval_ship_parent(w: &World, _host: &dyn NavalAirHost, ship: u64) -> Option<(u16, u32)> {
    let s = w.naval.runtime.ship(ShipId(ship))?;
    let runtime = s.fleet?;
    let tf = w.naval.fleet_registry.fleets.iter().find(|tf| tf.owner == s.owner && w.naval.fleets.get(&tf.id) == Some(&runtime))?;
    Some((s.owner, crate::naval_organization::naval_taskforce_parent(w, tf.id)?))
}

pub fn naval_ship_admiral_modifiers(w: &World, host: &dyn NavalAirHost, ship: u64) -> NavalAdmiralSkillModifiers {
    let Some((owner, parent)) = naval_ship_parent(w, host, ship) else {
        return Default::default();
    };
    naval_parent_skill_modifiers(w, host, CountryId(owner), parent)
}
