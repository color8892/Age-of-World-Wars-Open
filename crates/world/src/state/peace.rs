use aoww_save::{Bin, Saveable};
use std::collections::BTreeSet;

/// The victim is a division index in this one joined battle batch, not a saved identity.
#[derive(Clone, Copy, Debug)]
pub struct LandEquipmentHourLoss {
    pub victim: u32,
    pub hour: u32,
    pub before: i32,
    pub after: i32,
}

pub const PEACE_DAYS: u32 = 30;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum PeaceAction {
    #[default]
    Take = 0,
    Puppet = 1,
    Liberate = 2,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct WarContribution {
    pub actor: u16,
    pub enemy: u16,
    pub score: f64,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct PeaceParticipant {
    pub country: u16,
    pub contribution: f64,
    pub allocation: f64,
    pub granted: f64,
    pub spent: f64,
    pub submitted: bool,
    pub done: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct PeaceBid {
    pub bidder: u16,
    pub state: u32,
    pub recipient: u16,
    pub action: PeaceAction,
    pub cost: f64,
    pub contests: u32,
    pub uncontested: u32,
    pub settled: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct PeacePending {
    pub defeated: u16,
    pub defeated_countries: Vec<u16>,
    pub winner: u16,
    pub deadline: u32,
    pub turn: u32,
    pub participants: Vec<PeaceParticipant>,
    pub states: Vec<u32>,
    pub bids: Vec<PeaceBid>,
    /// None preserves historical full surrender settlement. Some freezes only
    /// the canonical bilateral wars selected by a scripted limited conference.
    pub limited_pairs: Option<Vec<(u16, u16)>>,
    /// The observed generation of each limited pair; zero means a raw,
    /// independently unobserved relation at conference creation.
    pub limited_contexts: Vec<(u16, u16, u64)>,
}

/// Actual combat HP damage apportioned using the same attacks that dealt it.
#[derive(Debug, Clone, Copy)]
pub struct PeaceCombatCredit {
    /// Absolute actual battle hour; transient receipts never enter the save format.
    pub hour: u32,
    pub attacker: u16,
    pub defender: u16,
    pub victim: u32,
    pub hp: f64,
    pub strength_fraction: f64,
}

#[derive(Clone, Debug, Default)]
pub struct WarCoalitions {
    pub next_id: u64,
    pub rows: Vec<WarCoalition>,
}
#[derive(Clone, Debug, Default)]
pub struct WarCoalition {
    pub id: u64,
    pub sides: [Vec<u16>; 2],
    pub pairs: Vec<(u16, u16)>,
}
impl Saveable for WarCoalition {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.vec(&mut self.sides[0]);
        b.vec(&mut self.sides[1]);
        b.vec(&mut self.pairs);
    }
}

impl PeaceParticipant {
    pub fn available(&self) -> f64 {
        (self.granted - self.spent).max(0.)
    }
}

impl PeacePending {
    pub fn limited_pairs_valid(&self, nc: usize) -> bool {
        self.limited_pairs.as_ref().map_or(self.limited_contexts.is_empty(), |pairs| {
            !pairs.is_empty()
                && self.limited_contexts.len() == pairs.len()
                && self.limited_contexts.iter().zip(pairs).all(|(&(a, b, _), &pair)| (a, b) == pair)
                && pairs.windows(2).all(|p| matches!(p, [a, b] if a < b))
                && pairs.binary_search(&(self.winner.min(self.defeated), self.winner.max(self.defeated))).is_ok()
                && self.defeated_countries.windows(2).all(|p| matches!(p, [a, b] if a < b))
                && self.participants.windows(2).all(|p| matches!(p, [a, b] if a.country < b.country))
                && self.participants.iter().any(|p| p.country == self.winner)
                && self.defeated_countries.contains(&self.defeated)
                && self.participants.iter().all(|p| !self.defeated_countries.contains(&p.country))
                && self.participants.iter().all(|p| pairs.iter().any(|&(a, b)| a == p.country || b == p.country))
                && self.defeated_countries.iter().all(|&c| pairs.iter().any(|&(a, b)| a == c || b == c))
                && pairs.iter().all(|&(a, b)| {
                    a < b
                        && (b as usize) < nc
                        && ((self.participants.iter().any(|p| p.country == a) && self.defeated_countries.contains(&b))
                            || (self.participants.iter().any(|p| p.country == b) && self.defeated_countries.contains(&a)))
                })
        })
    }
}

impl Saveable for PeacePending {
    fn state(&mut self, b: &mut Bin) {
        let mut staged = self.clone();
        if b.writing() && !peace_limited_pairs_component_valid(&staged) {
            b.fail("invalid limited peace pairs");
            return;
        }
        b.serde(&mut staged);
        if !b.is_err() && !peace_limited_pairs_component_valid(&staged) {
            b.fail("invalid limited peace pairs");
        }
        if !b.is_err() && !b.writing() {
            *self = staged;
        }
    }
}

fn peace_limited_pairs_component_valid(p: &PeacePending) -> bool {
    p.limited_pairs_valid(u16::MAX as usize)
}

impl WarCoalitions {
    pub fn shape_valid(&self, n: usize) -> bool {
        let mut pairs = BTreeSet::new();
        self.rows.windows(2).all(|r| matches!(r, [a, b] if a.id < b.id))
            && self.rows.iter().all(|r| {
                r.id > 0
                    && r.id <= self.next_id
                    && !r.pairs.is_empty()
                    && r.sides
                        .iter()
                        .all(|s| !s.is_empty() && s.windows(2).all(|p| matches!(p, [a, b] if a < b)) && s.iter().all(|&c| (c as usize) < n))
                    && r.sides[0].iter().all(|c| !r.sides[1].contains(c))
                    && r.pairs.windows(2).all(|p| matches!(p, [a, b] if a < b))
                    && r.pairs.iter().all(|&(a, b)| {
                        a < b
                            && (b as usize) < n
                            && pairs.insert((a, b))
                            && ((r.sides[0].contains(&a) && r.sides[1].contains(&b))
                                || (r.sides[0].contains(&b) && r.sides[1].contains(&a)))
                    })
                    && r.sides.iter().flatten().all(|&c| r.pairs.iter().any(|&(a, b)| a == c || b == c))
            })
    }
    pub fn prune(&mut self, wars: &crate::Wars) {
        for row in &mut self.rows {
            row.pairs.retain(|&(a, b)| a as usize >= wars.len() || b as usize >= wars.len() || wars.at_war(a, b));
            for side in &mut row.sides {
                side.retain(|&c| row.pairs.iter().any(|&(a, b)| a == c || b == c));
            }
        }
        self.rows.retain(|row| !row.pairs.is_empty());
    }
    pub fn index(&self, a: u16, b: u16) -> Option<usize> {
        let pair = (a.min(b), a.max(b));
        self.rows.iter().position(|r| r.pairs.binary_search(&pair).is_ok())
    }
    pub fn seed(&mut self, a: u16, b: u16) -> Result<usize, String> {
        self.next_id = self.next_id.checked_add(1).ok_or("war coalition identity exhausted")?;
        self.rows.push(WarCoalition { id: self.next_id, sides: [vec![a], vec![b]], pairs: vec![(a.min(b), a.max(b))] });
        Ok(self.rows.len() - 1)
    }
    pub fn is_defender(&self, c: u16) -> bool {
        self.rows.iter().any(|r| r.sides[1].contains(&c))
    }
}
