use super::{Duration, Static, WeatherCondition};

#[derive(Debug, Default, Clone, Copy)]
pub struct PhaseTimes {
    pub production: Duration,
    pub supply: Duration,
    pub hourly: Duration,
    pub ai: Duration,
    /// Country-level AI: construction, war declarations, capitulations.
    pub country: Duration,
    pub cleanup: Duration,
    /// Air and naval combat, fuel, command power, directives and entrenchment.
    pub military: Duration,
}

impl std::ops::AddAssign for PhaseTimes {
    fn add_assign(&mut self, o: Self) {
        self.production += o.production;
        self.supply += o.supply;
        self.hourly += o.hourly;
        self.ai += o.ai;
        self.country += o.country;
        self.cleanup += o.cleanup;
        self.military += o.military;
    }
}

impl PhaseTimes {
    pub fn total(&self) -> Duration {
        self.production + self.supply + self.hourly + self.ai + self.country + self.cleanup + self.military
    }
}

/// Whether a technology (by id and tech-tree folder) lets a country build tanks.
pub(super) fn is_armor_tech(id: &str, folder: &str) -> bool {
    id.contains("tank") || id.contains("armor") || folder == "armour_folder"
}

pub(super) fn terrain_mods(terrain: &str, data: &crate::terrain::TerrainData) -> (i32, i32) {
    let def = data.get(terrain);
    // returns (defence_pct, movement_pct) in 1–200 scale (100 = no change)
    let def_pct = (def.defense_bonus / 10).clamp(100, 200);
    let mov_pct = (def.movement_factor / 10).clamp(10, 100);
    (def_pct, mov_pct)
}

pub fn compute_weather(st: &Static, date: (u32, u32, u32), p: usize) -> WeatherCondition {
    let (_year, month, day) = date;
    let (_cx, cy) = st.map.centroid.get(p).copied().unwrap_or((0.0, 0.0));
    let lat_y = cy / st.map.height.max(1) as f32;
    let terrain = st.map.defs.get(p).map_or("", |d| d.terrain.as_str());

    // 1. Desert Heat in summer months
    if terrain == "desert" && (5..=9).contains(&month) {
        return WeatherCondition::DesertHeat;
    }

    // 2. Tropical Monsoon in summer months
    if (terrain == "jungle" || (lat_y > 0.50 && terrain == "marsh")) && (6..=9).contains(&month) {
        return WeatherCondition::MonsoonRain;
    }

    // 3. Severe Winter / Deep Snow / Blizzard:
    // High northern latitudes or winter in temperate north
    let is_winter = month == 12 || month == 1 || month == 2;
    if (is_winter && lat_y < 0.38)
        || (terrain == "mountain" && (month <= 3 || month >= 11) && lat_y < 0.45)
        || (lat_y < 0.22 && (month <= 4 || month >= 10))
    {
        return WeatherCondition::DeepSnow;
    }

    // 4. Mud / Rasputitsa in temperate plains/forests/marshes/hills in spring and autumn:
    let is_spring_mud = (month == 3 && day >= 15) || month == 4 || (month == 5 && day <= 15);
    let is_autumn_mud = (month == 10 && day >= 15) || month == 11;
    if (is_spring_mud || is_autumn_mud) && lat_y < 0.45 && !matches!(terrain, "desert" | "urban") {
        return WeatherCondition::Mud;
    }

    WeatherCondition::Clear
}
