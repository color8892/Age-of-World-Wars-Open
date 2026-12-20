use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GeneratedNavyLeader {
    pub id: String,
    pub name: String,
    pub origin: u16,
    pub portrait: Option<String>,
    pub skill: u8,
    pub stats: [u8; 4],
    pub traits: Vec<String>,
}

crate::serde_saveable!(GeneratedNavyLeader);

impl GeneratedNavyLeader {
    pub fn character(&self) -> aoww_data::characters::Character {
        aoww_data::characters::Character {
            id: self.id.clone(),
            name: self.name.clone(),
            portrait: self.portrait.clone(),
            navy_leader: Some(aoww_data::characters::Leader {
                rank: "navy_leader".into(),
                skill: self.skill,
                attack_skill: self.stats[0],
                defense_skill: self.stats[1],
                planning_skill: self.stats[2],
                logistics_skill: self.stats[3],
                traits: self.traits.clone(),
                visible: None,
            }),
            ..Default::default()
        }
    }
}
