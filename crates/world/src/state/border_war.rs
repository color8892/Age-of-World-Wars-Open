use aoww_save::{Bin, Saveable};
use aoww_tactics::border_war::PLANNING_CARRY_POINT;
use aoww_tactics::land_tactics_runtime::BattleTacticState;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BorderInjuredUnit {
    pub division: u32,
    pub withdrawn_hour: u64,
}

crate::serde_saveable!(BorderInjuredUnit, BorderPlanningCarry);

/// One side of a border war: its state (index) and owner, and what the script set for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BorderWarSide {
    pub state: u32,
    pub country: u16,
    pub num_provinces: u32,
    pub on_win: String,
    pub on_lose: String,
    pub on_cancel: String,
    /// `modifier`, `dig_in_factor` and `terrain_factor`, in thousandths.
    pub modifier: i32,
    pub dig_in: i32,
    pub terrain: i32,
    /// Days in a row the side had no division in its state.
    pub empty_days: u32,
    /// Selected recruited corps commander (v136); no separate army is created.
    pub leader: Option<u32>,
    /// Frozen participating land provinces, sorted by province ID.
    /// Empty only for a genuine older-format battle with its original whole-state scope.
    pub battle_provinces: Vec<u32>,
    /// Organization exhaustion withdraws a real unit from this engagement.
    /// Encoded inside BorderWar's v165 extension, leaving old side layouts intact.
    pub injured: Vec<BorderInjuredUnit>,
}

impl Saveable for BorderWarSide {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.state);
        b.num(&mut self.country);
        b.num(&mut self.num_provinces);
        b.string(&mut self.on_win);
        b.string(&mut self.on_lose);
        b.string(&mut self.on_cancel);
        b.num(&mut self.modifier);
        b.num(&mut self.dig_in);
        b.num(&mut self.terrain);
        b.num(&mut self.empty_days);
        let mut leader = self.leader.unwrap_or(u32::MAX);
        b.num(&mut leader);
        if !b.writing() {
            self.leader = (leader != u32::MAX).then_some(leader);
        }
        b.vec(&mut self.battle_provinces);
    }
}

/// A border war (v132). `balance` runs from -1 000 000 (defender wins) to 1 000 000 (attacker).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BorderPlanningCarry {
    pub division: u32,
    pub micro: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BorderWar {
    pub attacker: BorderWarSide,
    pub defender: BorderWarSide,
    pub balance: i32,
    pub started: u32,
    pub min_days: u32,
    pub combat_width: u32,
    pub change_state: bool,
    /// This independent engagement's phase and tactic reselection clock.
    pub tactics: Option<BattleTacticState>,
    /// Authoritative hour cursor and fractional attrition budgets.
    pub last_resolved_hour: Option<u64>,
    pub org_damage_carry: [u32; 2],
    pub strength_damage_carry: [u32; 2],
    pub planning_carry: Vec<BorderPlanningCarry>,
}

impl Saveable for BorderWar {
    fn state(&mut self, b: &mut Bin) {
        self.attacker.state(b);
        self.defender.state(b);
        b.num(&mut self.balance);
        b.num(&mut self.started);
        b.num(&mut self.min_days);
        b.num(&mut self.combat_width);
        b.boolean(&mut self.change_state);
        b.item(&mut self.tactics);
        #[cfg(feature = "layout-proofs")]
        let start = b.schema_position();
        let mut last = self.last_resolved_hour.unwrap_or(u64::MAX);
        b.num(&mut last);
        if !b.writing() {
            self.last_resolved_hour = (last != u64::MAX).then_some(last);
        }
        for carry in self.org_damage_carry.iter_mut().chain(&mut self.strength_damage_carry) {
            b.num(carry);
        }
        b.vec(&mut self.planning_carry);
        b.vec(&mut self.attacker.injured);
        b.vec(&mut self.defender.injured);
        if self.planning_carry.windows(2).any(|r| matches!(r, [a, b] if a.division >= b.division))
            || self.planning_carry.iter().any(|r| r.micro == 0 || r.micro.unsigned_abs() >= aoww_types::cast::to_u32(PLANNING_CARRY_POINT))
        {
            b.fail("invalid border war planning carry");
        }
        if [&self.attacker, &self.defender].iter().any(|side| {
            side.injured.windows(2).any(|r| matches!(r, [a, b] if a.division >= b.division))
                || side.injured.iter().any(|r| {
                    self.last_resolved_hour.is_none_or(|last| r.withdrawn_hour > last) || r.withdrawn_hour < self.started as u64 * 24
                })
        }) {
            b.fail("invalid border war injured units");
        }
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(start, "border war hourly state");
    }
}
