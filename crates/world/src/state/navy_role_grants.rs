use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavyRoleGrant {
    pub character: u32,
    pub id: String,
    pub origin: u16,
    pub skill: u8,
    pub stats: [u8; 4],
    pub traits: Vec<String>,
    /// None: field omitted; Some(None): explicit -1; Some(Some(id)): explicit ID.
    /// Only static/current legacy-ID absence is admitted, so no overwrite rule is inferred.
    pub legacy_id: Option<Option<u32>>,
    /// Immutable army office existed; an explicit saved (character,0) removal
    /// must precede this grant. Never authorizes add to remove the army itself.
    pub requires_removed_army: bool,
}

impl Saveable for NavyRoleGrant {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.character);
        b.string(&mut self.id);
        b.num(&mut self.origin);
        b.num(&mut self.skill);
        b.item(&mut self.stats);
        b.vec(&mut self.traits);
        // Same bytes as Option<Option<u32>>, with strict tags.
        // Bin's generic bool accepts any nonzero byte; this provenance
        // intentionally rejects corrupt noncanonical tags instead.
        let mut present = self.legacy_id.is_some() as u8;
        b.num(&mut present);
        if present > 1 {
            b.fail("invalid naval legacy presence tag");
            return;
        }
        if present == 0 {
            if !b.writing() {
                self.legacy_id = None;
            }
        } else {
            let mut positive = self.legacy_id.flatten().is_some() as u8;
            b.num(&mut positive);
            if positive > 1 {
                b.fail("invalid naval legacy value tag");
                return;
            }
            let mut id = self.legacy_id.flatten().unwrap_or(0);
            if positive == 1 {
                b.num(&mut id);
            }
            if !b.writing() && !b.is_err() {
                self.legacy_id = Some((positive == 1).then_some(id));
            }
        }
        let mut removed = self.requires_removed_army as u8;
        b.num(&mut removed);
        if removed > 1 {
            b.fail("invalid naval removed-army provenance tag");
            return;
        }
        if !b.writing() && !b.is_err() {
            self.requires_removed_army = removed == 1;
        }
    }
}

/// Typed timer for a newly added navy office. It NEVER reclassifies an old
/// TimedUnitLeaderTrait or an unqualified army trait as naval history.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavyRoleGrantTimer {
    pub character: u32,
    pub name: String,
    pub due_hour: u64,
}

crate::serde_saveable!(NavyRoleGrantTimer);

impl NavyRoleGrant {
    pub fn role(&self) -> aoww_data::characters::Leader {
        aoww_data::characters::Leader {
            rank: "navy_leader".into(),
            skill: self.skill,
            attack_skill: self.stats[0],
            defense_skill: self.stats[1],
            planning_skill: self.stats[2],
            logistics_skill: self.stats[3],
            traits: self.traits.clone(),
            visible: None,
        }
    }
    pub fn matches(&self, role: &aoww_data::characters::Leader) -> bool {
        role.rank == "navy_leader"
            && role.skill == self.skill
            && [role.attack_skill, role.defense_skill, role.planning_skill, role.logistics_skill] == self.stats
            && role.traits == self.traits
            && role.visible.is_none()
    }
}
