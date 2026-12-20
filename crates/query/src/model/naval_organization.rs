//! Owner-only parent organization view; physical task-force identity is independent.
use aoww_types::CountryId;
use aoww_world::World;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParentFleetRow {
    pub id: u32,
    pub name: String,
    pub admiral: Option<u32>,
    pub taskforces: Vec<u32>,
    pub damage_bonus: Option<String>,
    pub defense_bonus: Option<String>,
    /// Applied normal trait rows, unresolved normal keys/unknown trait IDs.
    pub trait_status: Option<(usize, usize)>,
    pub trait_bonuses: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct ParentFleetPanel {
    /// False means the historical parent roster is unknown, not that it is empty.
    pub hierarchy_known: bool,
    pub parents: Vec<ParentFleetRow>,
    /// Physical Fleet/taskforce IDs and owner-visible labels, never parent IDs.
    pub taskforces: Vec<(u32, String)>,
    pub admirals: Vec<(u32, String)>,
}

pub struct Rules {
    pub naval_parent_skill_modifiers: fn(&World, CountryId, u32) -> aoww_sim_naval_air::naval_admiral_skills::NavalAdmiralSkillModifiers,
    pub naval_parent_trait_modifiers:
        fn(&World, CountryId, u32) -> Option<aoww_sim_naval_air::naval_admiral_traits::NavalAdmiralTraitModifiers>,
    pub naval_parent_admiral_candidates: fn(&World, CountryId) -> Vec<u32>,
}

pub fn assemble(w: &World, owner: u16, rules: &Rules) -> ParentFleetPanel {
    ParentFleetPanel {
        hierarchy_known: aoww_sim_naval_air::naval_organization::naval_parent_hierarchy_known(w, CountryId(owner)),
        parents: aoww_sim_naval_air::naval_organization::naval_parent_fleets(w, CountryId(owner))
            .into_iter()
            .map(|p| {
                let skills = (rules.naval_parent_skill_modifiers)(w, CountryId(owner), p.id);
                let traits = (rules.naval_parent_trait_modifiers)(w, CountryId(owner), p.id);
                ParentFleetRow {
                    id: p.id,
                    name: p.name.clone(),
                    admiral: p.admiral,
                    taskforces: p.taskforces.clone(),
                    damage_bonus: skills.damage.map(|x| format!("{:+.1}%", x * 100.0)),
                    defense_bonus: skills.defense.map(|x| format!("{:+.1}%", x * 100.0)),
                    trait_status: traits.as_ref().map(|t| (t.applied_traits.len(), t.unsupported.len() + t.unknown_traits.len())),
                    trait_bonuses: traits
                        .map(|t| t.modifiers.into_iter().map(|(k, v)| (k, format!("{:+.1}%", v * 100.0))).collect())
                        .unwrap_or_default(),
                }
            })
            .collect(),
        taskforces: w.naval.fleet_registry.fleets.iter().filter(|f| f.owner == owner).map(|f| (f.id, format!("#{}", f.id))).collect(),
        admirals: (rules.naval_parent_admiral_candidates)(w, CountryId(owner))
            .into_iter()
            .filter_map(|id| {
                let c = w.people.character_data.characters.get(id as usize)?;
                Some((id, c.name.clone()))
            })
            .collect(),
    }
}
