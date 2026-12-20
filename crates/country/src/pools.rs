//! Country pools: aircraft, ships, convoys, manpower and fuel, and the
//! conscription laws that set recruitable manpower.

use aoww_save::{Bin, Saveable};

pub mod ledger;
pub use ledger::Asset;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum ConscriptionLaw {
    #[default]
    DisarmedNation = 0,
    VolunteerOnly = 1,
    LimitedConscription = 2,
    ExtensiveConscription = 3,
    ServiceByRequirement = 4,
    AllAdultsServe = 5,
    ScrapingTheBarrel = 6,
}

impl ConscriptionLaw {
    pub fn recruitable_ratio(self) -> f64 {
        match self {
            ConscriptionLaw::DisarmedNation => 0.010,
            ConscriptionLaw::VolunteerOnly => 0.015,
            ConscriptionLaw::LimitedConscription => 0.025,
            ConscriptionLaw::ExtensiveConscription => 0.050,
            ConscriptionLaw::ServiceByRequirement => 0.100,
            ConscriptionLaw::AllAdultsServe => 0.200,
            ConscriptionLaw::ScrapingTheBarrel => 0.250,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ConscriptionLaw::DisarmedNation => "解除武装国家",
            ConscriptionLaw::VolunteerOnly => "志愿兵制",
            ConscriptionLaw::LimitedConscription => "受限征兵制",
            ConscriptionLaw::ExtensiveConscription => "广泛征兵制",
            ConscriptionLaw::ServiceByRequirement => "强制服役制",
            ConscriptionLaw::AllAdultsServe => "全员服役制",
            ConscriptionLaw::ScrapingTheBarrel => "刮地三尺",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            ConscriptionLaw::DisarmedNation => "disarmed_nation",
            ConscriptionLaw::VolunteerOnly => "volunteer_only",
            ConscriptionLaw::LimitedConscription => "limited_conscription",
            ConscriptionLaw::ExtensiveConscription => "extensive_conscription",
            ConscriptionLaw::ServiceByRequirement => "service_by_requirement",
            ConscriptionLaw::AllAdultsServe => "all_adults_serve",
            ConscriptionLaw::ScrapingTheBarrel => "scraping_the_barrel",
        }
    }

    pub fn from_id(s: &str) -> Option<ConscriptionLaw> {
        match s {
            "disarmed_nation" => Some(ConscriptionLaw::DisarmedNation),
            "volunteer_only" => Some(ConscriptionLaw::VolunteerOnly),
            "limited_conscription" => Some(ConscriptionLaw::LimitedConscription),
            "extensive_conscription" => Some(ConscriptionLaw::ExtensiveConscription),
            "service_by_requirement" => Some(ConscriptionLaw::ServiceByRequirement),
            "all_adults_serve" => Some(ConscriptionLaw::AllAdultsServe),
            "scraping_the_barrel" => Some(ConscriptionLaw::ScrapingTheBarrel),
            _ => None,
        }
    }

    pub fn next(self) -> Option<ConscriptionLaw> {
        match self {
            ConscriptionLaw::DisarmedNation => Some(ConscriptionLaw::VolunteerOnly),
            ConscriptionLaw::VolunteerOnly => Some(ConscriptionLaw::LimitedConscription),
            ConscriptionLaw::LimitedConscription => Some(ConscriptionLaw::ExtensiveConscription),
            ConscriptionLaw::ExtensiveConscription => Some(ConscriptionLaw::ServiceByRequirement),
            ConscriptionLaw::ServiceByRequirement => Some(ConscriptionLaw::AllAdultsServe),
            ConscriptionLaw::AllAdultsServe => Some(ConscriptionLaw::ScrapingTheBarrel),
            ConscriptionLaw::ScrapingTheBarrel => None,
        }
    }
}

impl Saveable for ConscriptionLaw {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PoolState {
    /// Operational aircraft per country: fighters (air superiority) and close air support (CAS).
    pub fighters: Vec<i32>,
    pub cas: Vec<i32>,
    /// Strategic bombers each country owns (in wings or in reserve).
    pub bombers: Vec<i32>,
    /// Transport planes each country owns (in wings or in reserve).
    pub transports: Vec<i32>,
    pub scouts: Vec<i32>,
    /// Naval forces and merchant shipping: capital/surface warships, submarines, and convoys.
    pub ships: Vec<i32>,
    pub submarines: Vec<i32>,
    pub convoys: Vec<i32>,
    /// Available reserve manpower per country (men ready for deployment or reinforcement).
    pub manpower: Vec<i64>,
    /// Current conscription law per country.
    pub conscription_law: Vec<ConscriptionLaw>,
    /// Strategic fuel reserves and max capacity per country (units of fuel).
    pub fuel: Vec<i64>,
    pub max_fuel: Vec<i64>,
}

#[cfg(test)]
#[path = "pools_unit_tests.rs"]
mod tests;
