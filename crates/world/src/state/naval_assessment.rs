use aoww_data::defines;
use aoww_navy::naval_search::{ContactQuality, SearchTarget};
use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NavalStrengthShip {
    pub ship: u64,
    pub heavy: bool,
    pub submarine: bool,
    pub hp: f64,
    pub effective_hp: f64,
    pub fire: [f64; 3],
    pub armor: f64,
    pub piercing: f64,
    pub sub_attack: f64,
}

crate::serde_saveable!(NavalStrengthShip);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavalStrengthObservation {
    pub observer: u16,
    pub target: u16,
    pub zone: u16,
    pub source: u8,
    pub key: SearchTarget,
    pub observed_hour: u64,
    pub quality: ContactQuality,
    pub ships: Vec<NavalStrengthShip>,
    pub convoys: u32,
}

impl Saveable for NavalStrengthObservation {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.observer);
        b.num(&mut self.target);
        b.num(&mut self.zone);
        b.num(&mut self.source);
        self.key.state_strength_key(b, self.source == 3);
        b.num(&mut self.observed_hour);
        b.item(&mut self.quality);
        b.vec(&mut self.ships);
        b.num(&mut self.convoys);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NavalEngagementAssessment {
    pub own: f64,
    pub enemy: Option<f64>,
    pub known_hunters: usize,
    #[cfg(feature = "layout-proofs")]
    pub own_convoys: u32,
    #[cfg(feature = "layout-proofs")]
    pub enemy_convoys: u32,
}

impl NavalStrengthObservation {
    pub fn order(&self) -> (u16, u16, u16, u8, SearchTarget) {
        (self.observer, self.target, self.zone, self.source, self.key)
    }
    pub fn quality_at(&self, hour: u64, d: &defines::Defines) -> ContactQuality {
        if hour < self.observed_hour {
            return ContactQuality::None;
        }
        let span = if matches!(self.source, 0 | 3) { d.naval_search.drop_hours } else { d.air_recon.naval_spot_drop_hours as u64 }.max(1);
        match (self.quality as u64).saturating_sub((hour - self.observed_hour) / span) {
            0 => ContactQuality::None,
            1 => ContactQuality::Low,
            2 => ContactQuality::Medium,
            _ => ContactQuality::Exact,
        }
    }
}
