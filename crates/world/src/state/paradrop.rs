use crate::types::NO_HOP;
use aoww_data::defines;
use aoww_save::{Bin, Saveable};

/// A recently dropped division: its penalties last until `drop_day` plus the windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ParaDrop {
    pub division: u32,
    pub drop_day: u32,
    /// Organisation at the last daily check: the regain penalty scales what was gained since.
    pub org_mark: i32,
    /// Absolute hour of the drop. Old saves migrate to drop_day * 24.
    pub drop_hour: u32,
    /// A contested landing province, or NO_HOP once the assault is over.
    pub target: u32,
    /// Extra airborne supply grace frozen at the actual arrival, not renewed
    /// by subsequent national/commander modifier changes (v159).
    pub supply_grace_until_hour: u32,
}

impl Default for ParaDrop {
    fn default() -> Self {
        Self { division: 0, drop_day: 0, org_mark: 0, drop_hour: 0, target: NO_HOP, supply_grace_until_hour: 0 }
    }
}

/// A transport wing busy flying a drop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Lift {
    pub wing: u32,
    pub until_day: u32,
}

crate::serde_saveable!(ParaDrop, Lift, AirPreparationClock);

/// An airborne invasion plan (C4b): divisions paradropped together on `target` once the
/// preparation (`AIR_INVASION_PREPARE_DAYS`) is over.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AirInvasion {
    pub id: u32,
    pub owner: u16,
    pub target: u32,
    pub divisions: Vec<u32>,
    /// Preparation days still to go; the plan can be launched at 0.
    pub days_left: u16,
    /// Completed unmodified preparation hours in millionths, with an explicit hour clock.
    pub clock: AirPreparationClock,
    /// Empty means automatic selection. Explicit ids are never silently
    /// substituted by other transport wings (v165).
    pub selected_wings: Vec<u32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirPreparationClock {
    pub last_hour: u64,
    pub work: u64,
}

impl Saveable for AirInvasion {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.num(&mut self.owner);
        b.num(&mut self.target);
        b.vec(&mut self.divisions);
        b.num(&mut self.days_left);
        b.item(&mut self.clock);
        #[cfg(feature = "layout-proofs")]
        let selected_at = b.schema_position();
        b.vec(&mut self.selected_wings);
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(selected_at, "designated airborne transports");
    }
}

impl ParaDrop {
    pub fn supply_grace_active_at_hour(&self, hour: u32) -> bool {
        hour >= self.drop_hour && hour < self.supply_grace_until_hour
    }

    /// Whether the combat penalty still applies on `day`.
    pub fn combat_penalty_active(&self, day: u32, d: &defines::Defines) -> bool {
        self.combat_penalty_active_at_hour(day.saturating_mul(24), d)
    }

    pub fn combat_penalty_active_at_hour(&self, hour: u32, d: &defines::Defines) -> bool {
        hour >= self.drop_hour && hour < self.drop_hour.saturating_add(d.paradrop_hours)
    }

    pub fn regain_multiplier(&self, hour: u32, d: &defines::Defines) -> f32 {
        if hour >= self.drop_hour && hour < self.drop_hour.saturating_add(d.parachute_regain_hours) {
            (1.0 + d.parachute_regain_mult).max(0.0)
        } else {
            1.0
        }
    }
}
