//! Bilateral diplomacy requests, outcomes, and pure volunteer rule tables.

use aoww_save::{Bin, Saveable};

/// Original NDiplomacy volunteer limits and ideology permissions.
#[derive(Debug, Clone)]
pub struct VolunteerRules {
    pub army_per: f64,
    pub province_per: f64,
    pub minimum_armies: u32,
    pub transfer_days: u32,
    pub return_equipment: f64,
    pub opinion: f64,
    pub opinion_cap: f64,
    pub tension: f64,
    pub ideology_allow: [bool; 4],
    pub ideology_tension: [f64; 4],
}

impl Default for VolunteerRules {
    fn default() -> Self {
        Self {
            army_per: 0.05,
            province_per: 0.05,
            minimum_armies: 30,
            transfer_days: 14,
            return_equipment: 0.95,
            opinion: 3.0,
            opinion_cap: 30.0,
            tension: 0.2,
            ideology_allow: [false, true, true, false],
            ideology_tension: [0.5, 0.0, 0.0, 0.4],
        }
    }
}

impl VolunteerRules {
    pub fn apply_ndiplomacy_kv(&mut self, values: &std::collections::HashMap<String, String>) -> Result<(), String> {
        for (key, slot) in [
            ("VOLUNTEERS_PER_COUNTRY_ARMY", &mut self.army_per),
            ("VOLUNTEERS_PER_TARGET_PROVINCE", &mut self.province_per),
            ("VOLUNTEERS_RETURN_EQUIPMENT", &mut self.return_equipment),
            ("OPINION_PER_VOLUNTEER", &mut self.opinion),
            ("MAX_OPINION_FROM_VOLUNTEERS", &mut self.opinion_cap),
            ("TENSION_VOLUNTEER_FORCE_DIVISION", &mut self.tension),
        ] {
            if let Some(raw) = values.get(key) {
                *slot = raw.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0).ok_or_else(|| format!("invalid {key}"))?;
            }
        }
        for (key, slot) in
            [("VOLUNTEERS_DIVISIONS_REQUIRED", &mut self.minimum_armies), ("VOLUNTEERS_TRANSFER_SPEED", &mut self.transfer_days)]
        {
            if let Some(raw) = values.get(key) {
                *slot = raw.parse().map_err(|_| format!("invalid {key}"))?;
            }
        }
        if self.return_equipment > 1.0 {
            return Err("invalid VOLUNTEERS_RETURN_EQUIPMENT".into());
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.return_equipment > 1.0 {
            return Err("invalid VOLUNTEERS_RETURN_EQUIPMENT".into());
        }
        if self.ideology_tension.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Err("invalid ideology volunteer tension".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum RequestKind {
    #[default]
    MilitaryAccess = 0,
    NonAggression = 1,
    FactionInvite = 2,
    FactionJoin = 3,
    WhitePeace = 4,
    /// Send a military attaché to a country at war (v126; see `World::can_send_attache`).
    Attache = 5,
    /// Ask a country to lend-lease to us (v131): `from` receives, `to` sends.
    LendLease = 6,
}

impl RequestKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::MilitaryAccess => "军事通行",
            Self::NonAggression => "互不侵犯",
            Self::FactionInvite => "阵营邀请",
            Self::FactionJoin => "加入阵营",
            Self::WhitePeace => "无条件和平",
            Self::Attache => "军事顾问",
            Self::LendLease => "申请租借物资",
        }
    }

    pub fn from_byte(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::MilitaryAccess,
            1 => Self::NonAggression,
            2 => Self::FactionInvite,
            3 => Self::FactionJoin,
            4 => Self::WhitePeace,
            5 => Self::Attache,
            6 => Self::LendLease,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiplomaticRequest {
    pub from: u16,
    pub to: u16,
    pub kind: RequestKind,
    pub expires: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiplomaticOutcome {
    pub from: u16,
    pub to: u16,
    pub kind: RequestKind,
    pub accepted: bool,
    pub day: u32,
}

impl Saveable for DiplomaticRequest {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.from);
        b.num(&mut self.to);
        let mut kind = self.kind as u8;
        b.num(&mut kind);
        if let Some(k) = RequestKind::from_byte(kind) {
            self.kind = k;
        } else {
            b.fail("存档损坏：未知外交请求");
        }
        b.num(&mut self.expires);
    }
}

impl Saveable for DiplomaticOutcome {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.from);
        b.num(&mut self.to);
        let mut kind = self.kind as u8;
        b.num(&mut kind);
        if let Some(k) = RequestKind::from_byte(kind) {
            self.kind = k;
        } else {
            b.fail("存档损坏：未知外交结果");
        }
        b.boolean(&mut self.accepted);
        b.num(&mut self.day);
    }
}
