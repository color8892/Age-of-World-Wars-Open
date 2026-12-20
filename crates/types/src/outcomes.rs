//! Read-only outcomes shared by simulation rules and presentation.
use crate::TargetId;

/// Eligibility state of a technology for a country.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResearchEligibility {
    /// Fully eligible: not researched, not blocked by XOR, prerequisites met, allow conditions hold.
    Allowed,
    /// Already researched by this country.
    AlreadyResearched,
    /// One or more prerequisite technologies have not yet been researched.
    PrerequisiteMissing,
    /// Mutually exclusive (XOR) technology has already been researched.
    XorBlocked,
    /// `allow` script condition evaluated to `false`.
    AllowDenied,
    /// `allow` script condition contains unknown or unsupported triggers / targets.
    #[default]
    AllowUnknown,
    /// Invalid country index or technology index.
    Invalid,
}

/// Named reasons why a selectable mission cannot be completed manually.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissionCompletionError {
    InvalidCountry,
    InvalidMission,
    NotActive,
    NotSelectable,
    Cancelled,
    Expired,
    Unavailable,
    Unknown,
}

impl std::fmt::Display for MissionCompletionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidCountry => write!(f, "country does not exist or is not alive"),
            Self::InvalidMission => write!(f, "mission does not exist"),
            Self::NotActive => write!(f, "mission is not active"),
            Self::NotSelectable => write!(f, "mission is not selectable"),
            Self::Cancelled => write!(f, "mission cancellation trigger is active"),
            Self::Expired => write!(f, "mission has expired"),
            Self::Unavailable => write!(f, "mission available conditions are not met"),
            Self::Unknown => write!(f, "mission available conditions could not be evaluated"),
        }
    }
}

impl std::error::Error for MissionCompletionError {}

/// Why a non-aggression pact cannot be broken now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NapBreakRefusal {
    /// There is no pact between the two.
    NoPact,
    /// The pact is younger than `NAP_UNBREAKABLE_MONTHS`.
    Unbreakable { months_left: u32 },
    /// The countries share no border.
    NoCommonBorder,
    /// The forces on the common border are below the ratio the pact's age asks for.
    TooFewForces { own: i64, theirs: i64, needed: f32 },
}

/// Completeness of a `CandidateResolution`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolutionStatus {
    /// Every token of the static source resolved. Candidates may be empty
    /// when the source itself is empty; empty is not unknown.
    Complete,
    /// Some tokens resolved and some did not; the resolved candidates are
    /// kept, the failures are reported in `unresolved`/`diagnostics`.
    Partial,
    /// No candidate could be determined (dynamic source, missing table
    /// entry, rejected array, or every literal token failed to resolve).
    Unknown,
    /// The loader reported conflicting target sources; preserved as-is.
    Conflict,
}

/// How long an instance stays active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetedDuration {
    /// No active period (days 0): done at once.
    Immediate,
    /// Active for this many days.
    Days(u32),
    /// Permanent timer (`days_remove = -1`): ends through triggers only.
    Permanent,
    /// The duration could not be resolved; never treated as zero.
    Unknown,
}

/// One gating condition of a targeted decision, named for diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetedGate {
    Allowed,
    TargetRootTrigger,
    TargetTrigger,
    Visible,
    Available,
    CustomCostTrigger,
}

impl std::fmt::Display for TargetedGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            TargetedGate::Allowed => "allowed",
            TargetedGate::TargetRootTrigger => "target_root_trigger",
            TargetedGate::TargetTrigger => "target_trigger",
            TargetedGate::Visible => "visible",
            TargetedGate::Available => "available",
            TargetedGate::CustomCostTrigger => "custom_cost_trigger",
        };
        f.write_str(name)
    }
}

/// Why a target is not (yet) launchable, or what could not be evaluated.
/// Definitive failures and unknowns are distinguished so a GUI can separate
/// "not eligible" from "cannot tell".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetedIssue {
    /// The gate evaluated to explicitly false.
    GateFailed(TargetedGate),
    /// The gate could not be evaluated; not a pass.
    GateUnknown(TargetedGate),
    /// The target is already an active instance of this decision.
    AlreadyActive,
    /// The retained native instance or its input cannot be represented exactly.
    RuntimeUnknown(String),
    NotSelectable,
    /// The fire-only-once instance was already taken.
    FireOnlyOnceTaken,
    /// Re-launch is blocked until the day (cooldown from an earlier run).
    CooldownActive {
        end_day: u32,
    },
    /// The actor cannot pay the cost.
    InsufficientPower,
    /// Affordability itself could not be evaluated.
    PowerUnknown,
    /// The cost is a variable or block that resolved to nothing.
    CostUnknown,
    /// The duration (or the mission timeout) resolved to nothing.
    DurationUnknown,
    /// The re-enable cooldown resolved to nothing.
    CooldownUnknown,
    /// Whether the fire-only-once instance was taken could not be read.
    TakenUnknown,
    /// The target does not name a game object of this adapter (e.g. a pool
    /// candidate whose state id has no internal index).
    InvalidTarget,
    /// The candidate pool is not complete: `message` carries the layer's
    /// own diagnostic. Partial pools keep their known candidates; the flag
    /// only says the list must not be presented as complete.
    PoolIncomplete {
        status: ResolutionStatus,
        message: String,
    },
}

impl TargetedIssue {
    /// Definitive failures (an explicit no) versus unknowns. A target with
    /// both is Rejected: the explicit no decides.
    pub fn is_definitive(&self) -> bool {
        match self {
            TargetedIssue::GateFailed(_)
            | TargetedIssue::NotSelectable
            | TargetedIssue::AlreadyActive
            | TargetedIssue::FireOnlyOnceTaken
            | TargetedIssue::CooldownActive { .. }
            | TargetedIssue::InsufficientPower => true,
            TargetedIssue::GateUnknown(_)
            | TargetedIssue::RuntimeUnknown(_)
            | TargetedIssue::PowerUnknown
            | TargetedIssue::CostUnknown
            | TargetedIssue::DurationUnknown
            | TargetedIssue::CooldownUnknown
            | TargetedIssue::TakenUnknown
            | TargetedIssue::PoolIncomplete { .. } => false,
            TargetedIssue::InvalidTarget => true,
        }
    }
}

impl std::fmt::Display for TargetedIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TargetedIssue::GateFailed(g) => write!(f, "{g} is false"),
            TargetedIssue::GateUnknown(g) => write!(f, "{g} could not be evaluated"),
            TargetedIssue::AlreadyActive => write!(f, "this target is already active"),
            TargetedIssue::RuntimeUnknown(reason) => write!(f, "targeted runtime unresolved: {reason}"),
            TargetedIssue::NotSelectable => write!(f, "this timed item has no manual selection route"),
            TargetedIssue::FireOnlyOnceTaken => write!(f, "fire_only_once instance already taken"),
            TargetedIssue::CooldownActive { end_day } => write!(f, "on cooldown until day {end_day}"),
            TargetedIssue::InsufficientPower => write!(f, "cost exceeds available political power"),
            TargetedIssue::PowerUnknown => write!(f, "affordability could not be evaluated"),
            TargetedIssue::CostUnknown => write!(f, "cost could not be resolved to a number"),
            TargetedIssue::DurationUnknown => write!(f, "duration could not be resolved to a number"),
            TargetedIssue::CooldownUnknown => write!(f, "re-enable days could not be resolved to a number"),
            TargetedIssue::TakenUnknown => write!(f, "whether the fire_only_once instance was taken is unknown"),
            TargetedIssue::InvalidTarget => write!(f, "target does not name a country or state of this game"),
            TargetedIssue::PoolIncomplete { status, message } => {
                write!(f, "candidate pool {status:?}: {message}")
            }
        }
    }
}

/// Three-valued verdict for one candidate target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetedVerdict {
    /// Every gate passed and every number resolved.
    Allowed,
    /// At least one gate is explicitly false or one requirement definitively
    /// unmet; the reasons are in `TargetedPreviewEntry::issues`.
    Rejected,
    /// At least one gate is unknown; nothing was guessed.
    Unknown,
}

/// Cost as resolved for the actor: known points, none, or unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolvedCost {
    None,
    Points(i32),
    Unknown,
}

#[derive(Clone, Debug)]
pub struct TargetedOffer {
    pub category: String,
    pub decision: String,
    pub day: u32,
    /// None is a visible decision with no resolved, visible target.
    pub target: Option<TargetId>,
    pub target_key: String,
    pub cost: ResolvedCost,
    pub duration: TargetedDuration,
    pub cooldown_days: Option<u32>,
    pub pool: ResolutionStatus,
    pub verdict: TargetedVerdict,
    pub issues: Vec<TargetedIssue>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarrierSortieModifiers {
    pub base_efficiency: f32,
    pub country_general: f32,
    pub country_fighter: f32,
    pub ship_experience: f32,
    pub admiral_general: f32,
    pub admiral_fighter: f32,
}
impl CarrierSortieModifiers {
    /// No early 100% cap: coverage/weather/crowding and actual paid-flight caps
    /// remain at their existing consumers. A negative total cannot create sorties.
    pub fn efficiency(self) -> f64 {
        let general = self.country_general + self.admiral_general;
        let fighter = self.country_fighter + self.ship_experience + self.admiral_fighter;
        self.base_efficiency as f64 * (1.0 + general as f64 + fighter as f64).max(0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirMissionBlock {
    Empty,
    Standby,
    InvalidMission,
    InvalidBase,
    InvalidTarget,
    OutOfRange,
    Reserved,
    MissingFuelData,
    NoFuel,
    FlightSettled,
    CarrierCombat,
}

impl AirMissionBlock {
    pub fn text(self) -> &'static str {
        match self {
            Self::Empty => "empty wing",
            Self::Standby => "standby / no target",
            Self::InvalidMission => "mission unavailable for this wing type",
            Self::InvalidBase => "base unavailable",
            Self::InvalidTarget => "invalid target region",
            Self::OutOfRange => "target outside range",
            Self::Reserved => "wing assigned to raid",
            Self::MissingFuelData => "aircraft fuel data unavailable",
            Self::NoFuel => "insufficient aircraft fuel",
            Self::FlightSettled => "today's flights already settled; new mission starts next day",
            Self::CarrierCombat => "carrier aircraft reserved for naval combat",
        }
    }
}
