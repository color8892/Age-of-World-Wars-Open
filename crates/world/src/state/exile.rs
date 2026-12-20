use crate::types::Division;
use aoww_logistics::lots::KINDS;
use aoww_save::{Bin, Saveable};

/// A division escaping to its government's host, off the map until `arrives`; it lands at the
/// host's capital short of `missing` equipment (v125).
#[derive(Clone, Default)]
pub struct EscapingDivision {
    pub division: Division,
    pub arrives: u32,
    pub missing: [i64; KINDS],
}

impl Saveable for EscapingDivision {
    fn state(&mut self, b: &mut Bin) {
        self.division.state(b);
        b.num(&mut self.arrives);
        b.kit(&mut self.missing);
    }
}

/// An army leader made in play: an exiled army leader (`GIE_EXILE_ARMY_LEADER_LEGITIMACY_LEVELS`),
/// a corps commander of `skill` in every stat, named from the exile's `common/names` (v125).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GeneratedLeader {
    pub id: String,
    pub name: String,
    /// The government in exile it came from.
    pub nationality: u16,
    pub skill: u8,
    /// Levels added to attack, defence, planning and logistics on top of `skill`
    /// (`army_leader_start_*_level` of the country that made it).
    pub bonus: [u8; 4],
}

crate::serde_saveable!(GeneratedLeader);

impl GeneratedLeader {
    pub fn character(&self) -> aoww_data::characters::Character {
        let skill = self.skill;
        aoww_data::characters::Character {
            id: self.id.clone(),
            name: self.name.clone(),
            leader: Some(aoww_data::characters::Leader {
                rank: "corps_commander".into(),
                skill,
                attack_skill: (skill + self.bonus[0]).min(aoww_data::characters::SKILL_MAX),
                defense_skill: (skill + self.bonus[1]).min(aoww_data::characters::SKILL_MAX),
                planning_skill: (skill + self.bonus[2]).min(aoww_data::characters::SKILL_MAX),
                logistics_skill: (skill + self.bonus[3]).min(aoww_data::characters::SKILL_MAX),
                traits: Vec::new(),
                visible: None,
            }),
            ..Default::default()
        }
    }
}
