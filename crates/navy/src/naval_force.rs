//! Aggregated sea-zone combat strength and daily attrition model.

/// Ships of one side in a sea zone battle.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NavalForce {
    pub capitals: u32,
    pub screens: u32,
    pub submarines: u32,
}

impl NavalForce {
    /// Whether this force has zero remaining combat ships.
    pub fn is_empty(self) -> bool {
        self.capitals + self.screens + self.submarines == 0
    }

    /// Ships this side loses in one day's battle against `enemy`. With three
    /// screens per capital ship the screens take the hits; otherwise the
    /// capital ships are exposed. Enemy screens hunt submarines.
    /// `hit_divisor` is firepower per hit (`Defines::naval_hit_divisor`).
    pub fn losses_against(self, enemy: NavalForce, hit_divisor: u32) -> NavalForce {
        let (caps, scrs, subs) = (self.capitals, self.screens, self.submarines);
        let enemy_fire = enemy.capitals * 8 + enemy.screens * 2 + enemy.submarines * 3;
        let hits = (enemy_fire / hit_divisor.max(1)).max(1).min(caps * 5 + scrs + subs);
        let hunted = subs > 0 && enemy.screens > 0;
        if scrs >= caps * 3 {
            let screens = hits.min(scrs);
            let capitals = ((hits - screens) / 3).min(caps);
            NavalForce { capitals, screens, submarines: if hunted { 1 } else { 0 } }
        } else {
            let capitals = (hits / 4).max(1).min(caps);
            let screens = (hits / 2).max(1).min(scrs);
            NavalForce { capitals, screens, submarines: if hunted { (enemy.screens / 10 + 1).min(subs) } else { 0 } }
        }
    }
}
