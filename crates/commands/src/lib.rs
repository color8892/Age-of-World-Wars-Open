//! Player commands shared by the simulation and read-only preflight queries.
#![forbid(unsafe_code)]
use aoww_country::pools::ConscriptionLaw;
use aoww_economy::equipment_market::LicenseSource;
use aoww_logistics::{equipment_types::EquipmentType, lend_lease::LendLeaseLine};
use aoww_sim_intel::{cryptology::CipherAction, raids};
use aoww_sim_naval_air::sea_refuel::SeaRefuelQuote;
use aoww_types::CountryId;
pub use aoww_types::command_error::{CommandBatchOutcome, CommandError, RejectionKind};
impl From<AutonomyChangeError> for CommandError {
    fn from(error: AutonomyChangeError) -> Self {
        let kind = match error {
            AutonomyChangeError::NotSubject | AutonomyChangeError::NoAdjacentTier => RejectionKind::Invalid,
            AutonomyChangeError::ScriptCondition | AutonomyChangeError::FreedomScore | AutonomyChangeError::Cooldown(_) => {
                RejectionKind::Forbidden
            }
            AutonomyChangeError::PoliticalPower { .. } => RejectionKind::Insufficient,
        };
        CommandError::Detailed { kind, reason: format!("cannot change autonomy: {error:?}") }
    }
}

use aoww_world::state::{army_abilities::ArmyAbilityScope, battle_plan::LineKind, division_template::DivisionTemplate, peace::PeaceAction};
use aoww_world::types::{AirMission, AirWingType, ArmyPlan, NavalMission, TacticalDirective};

mod army;
pub use army::*;
mod country;
pub use country::*;
mod economy;
pub use economy::*;
mod diplomacy;
pub use diplomacy::*;
mod intel_ops;
pub use intel_ops::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutonomyChangeError {
    NotSubject,
    NoAdjacentTier,
    ScriptCondition,
    FreedomScore,
    Cooldown(u16),
    PoliticalPower { required: i32, available: i32 },
}

/// A player command, applied at the start of the next simulated day so that
/// runs stay reproducible. Some commands are not sent by the front end yet (only by tests).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Command {
    Army(ArmyCommand),
    Country(CountryCommand),
    Intelligence(IntelligenceCommand),
    Economy(EconomyCommand),
    Diplomacy(DiplomacyCommand),
    BattlePlan(BattlePlanCommand),
    Peace(PeaceCommand),
    Operations(OperationsCommand),
    AirNavy(AirNavyCommand),
    ExileAir(ExileAirCommand),
    SeaRefuel(SeaRefuelCommand),
    Paradrop(ParadropCommand),
    NavalInvasion(NavalInvasionCommand),
    OperativeMission(OperativeMissionCommand),
}

impl Command {
    /// Bounded diagnostic context for a rejected command. Formatting stops at the
    /// limit, so large division lists and templates are never fully serialized.
    /// This is runtime feedback, not a stable representation or save schema.
    pub fn failure_context(&self) -> String {
        use std::fmt::Write;

        struct Context(String);
        impl std::fmt::Write for Context {
            fn write_str(&mut self, value: &str) -> std::fmt::Result {
                // Reserve three bytes for the truncation marker.
                const LIMIT: usize = 253;
                let remaining = LIMIT.saturating_sub(self.0.len());
                if value.len() <= remaining {
                    self.0.push_str(value);
                    return Ok(());
                }
                let mut end = remaining;
                while !value.is_char_boundary(end) {
                    end -= 1;
                }
                self.0.push_str(&value[..end]);
                Err(std::fmt::Error)
            }
        }

        let domain = match self {
            Self::Army(_) => "Army",
            Self::Country(_) => "Country",
            Self::Intelligence(_) => "Intelligence",
            Self::Economy(_) => "Economy",
            Self::Diplomacy(_) => "Diplomacy",
            Self::BattlePlan(_) => "BattlePlan",
            Self::Peace(_) => "Peace",
            Self::Operations(_) => "Operations",
            Self::AirNavy(_) => "AirNavy",
            Self::ExileAir(_) => "ExileAir",
            Self::SeaRefuel(_) => "SeaRefuel",
            Self::Paradrop(_) => "Paradrop",
            Self::NavalInvasion(_) => "NavalInvasion",
            Self::OperativeMission(_) => "OperativeMission",
        };
        let mut context = Context(String::with_capacity(256));
        if write!(&mut context, "{domain}::{self:?}").is_err() {
            context.0.push_str("...");
        }
        context.0
    }
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Army(command) => std::fmt::Debug::fmt(command, f),
            Self::Country(command) => std::fmt::Debug::fmt(command, f),
            Self::Intelligence(command) => std::fmt::Debug::fmt(command, f),
            Self::Economy(command) => std::fmt::Debug::fmt(command, f),
            Self::Diplomacy(command) => std::fmt::Debug::fmt(command, f),
            Self::BattlePlan(command) => std::fmt::Debug::fmt(command, f),
            Self::Peace(command) => std::fmt::Debug::fmt(command, f),
            Self::Operations(command) => std::fmt::Debug::fmt(command, f),
            Self::AirNavy(command) => std::fmt::Debug::fmt(command, f),
            Self::ExileAir(command) => std::fmt::Debug::fmt(command, f),
            Self::SeaRefuel(command) => std::fmt::Debug::fmt(command, f),
            Self::Paradrop(command) => std::fmt::Debug::fmt(command, f),
            Self::NavalInvasion(command) => std::fmt::Debug::fmt(command, f),
            Self::OperativeMission(command) => std::fmt::Debug::fmt(command, f),
        }
    }
}

#[cfg(test)]
#[path = "commands_diagnostic_tests.rs"]
mod diagnostic_tests;
