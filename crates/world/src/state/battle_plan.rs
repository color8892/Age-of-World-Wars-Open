/// What a drawn line is (the game's front, offensive, spearhead and fallback
/// orders).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum LineKind {
    #[default]
    Front,
    Fallback,
    Offensive,
    Spearhead,
    AreaDefense,
}

/// One step of an advance forecast: the day it is expected to be reached and
/// the enemy provinces taken by then.
#[derive(Debug, Clone)]
pub struct ForecastStep {
    pub day: u32,
    pub provinces: Vec<u32>,
}

impl LineKind {
    pub fn is_advance(self) -> bool {
        matches!(self, LineKind::Offensive | LineKind::Spearhead)
    }

    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(code: u8) -> LineKind {
        match code {
            1 => LineKind::Fallback,
            2 => LineKind::Offensive,
            3 => LineKind::Spearhead,
            4 => LineKind::AreaDefense,
            _ => LineKind::Front,
        }
    }
}
