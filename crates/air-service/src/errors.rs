use std::fmt;

// ---------------------------------------------------------------------------
// Roles and model attributes
// ---------------------------------------------------------------------------

/// The aircraft roles the ledger tracks. Transport batches participate in
/// actual air-supply and paradrop flights, outside ordinary air-combat groups.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ServiceRole {
    #[default]
    Fighter,
    Cas,
    Bomber,
    Scout,
    Transport,
}

impl ServiceRole {
    pub const ALL: [ServiceRole; 5] =
        [ServiceRole::Fighter, ServiceRole::Cas, ServiceRole::Bomber, ServiceRole::Scout, ServiceRole::Transport];

    pub fn name(self) -> &'static str {
        match self {
            ServiceRole::Fighter => "fighter",
            ServiceRole::Cas => "cas",
            ServiceRole::Bomber => "bomber",
            ServiceRole::Scout => "scout",
            ServiceRole::Transport => "transport",
        }
    }
}

impl fmt::Display for ServiceRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The four air-combat attributes of one model, as the adapter resolved them
/// from the design configuration (`air_attack`, `air_defence`, `air_agility`,
/// `maximum_speed`; `(base + 峉 add) ? (1 + 峉 multiply)` is the designer's rule,
/// already applied). Values are finite and clamped at zero, like
/// `aircraft_data::AirStats`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ServiceStats {
    pub attack: f32,
    pub defence: f32,
    pub agility: f32,
    pub speed: f32,
}

/// One resolved model. `creator` is the country that owns the design record
/// (the design source country); it is kept separate from the holder recorded
/// on every ledger entry. `attack_stated = false` means the configuration
/// states no `air_attack` anywhere ??the engine's documented no-gun rule
/// applies (`aircraft_data`: a modular CAS with bombs and rockets has attack 0
/// and the settlement skips such attackers); this is distinct from a missing
/// `air_defence` / `air_agility` / `maximum_speed`, which is a
/// [`ModelIssue::MissingStat`] refusal, never a default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelSpec {
    pub role: ServiceRole,
    pub creator: u16,
    pub stats: ServiceStats,
    pub attack_stated: bool,
}

/// Why a model could not be interpreted. New assignments of such a model are
/// refused with this diagnostic; existing batches keep flying but are never
/// re-resolved into guesses. (Not `Eq`: the diagnostic carries the offending
/// value as a float.)
#[derive(Clone, Debug, PartialEq)]
pub enum ModelIssue {
    /// A required combat stat (`air_defence`, `air_agility`, `maximum_speed`)
    /// is absent from the configuration. `air_attack` absence is *not* an
    /// issue: it is the legal no-gun case (`ModelSpec::attack_stated`).
    MissingStat(&'static str),
    /// A stat is present but not a usable number (non-finite or negative).
    BadStat { stat: &'static str, value: f64 },
    /// The design's equipment kind is not a tracked combat role
    /// (transport planes, naval bombers, carrier variants).
    RoleUnsupported { equipment: String },
    /// Adapter-specific failure (data missing, wrong owner, ??.
    Source(String),
}

impl fmt::Display for ModelIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModelIssue::MissingStat(stat) => write!(f, "model configuration lacks {stat}"),
            ModelIssue::BadStat { stat, value } => write!(f, "model {stat} is not usable: {value}"),
            ModelIssue::RoleUnsupported { equipment } => {
                write!(f, "equipment {equipment} is not a tracked air-combat role")
            }
            ModelIssue::Source(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for ModelIssue {}

/// What the world knows about models and totals. The integration implements
/// this over `World`; unknown answers are refused, never guessed.
pub trait ServiceModelSource {
    /// Resolve a stable model id (an `EquipmentDesign` id).
    /// `Ok(None)` = no such model; `Err(issue)` = exists but uninterpretable;
    /// `Ok(Some(spec))` = usable.
    fn resolve_model(&self, model: u32) -> Result<Option<ModelSpec>, ModelIssue>;

    /// The country's existing total for the role (deployed + reserve planes),
    /// the authority the ledger stays a subset of. `None` = unknown, which
    /// refuses every operation that would grow the role's ledger total.
    fn role_total(&self, owner: u16, role: ServiceRole) -> Option<i64>;

    /// The stats anonymous (unnamed) planes of `owner` fly with in `role`.
    /// The integration maps this to the tech representative model the engine
    /// flew before this module existed; `None` refuses anonymous sorties.
    fn anonymous_stats(&self, owner: u16, role: ServiceRole) -> Option<ServiceStats>;
}

impl<T: ServiceModelSource + ?Sized> ServiceModelSource for &T {
    fn resolve_model(&self, model: u32) -> Result<Option<ModelSpec>, ModelIssue> {
        (**self).resolve_model(model)
    }

    fn role_total(&self, owner: u16, role: ServiceRole) -> Option<i64> {
        (**self).role_total(owner, role)
    }

    fn anonymous_stats(&self, owner: u16, role: ServiceRole) -> Option<ServiceStats> {
        (**self).anonymous_stats(owner, role)
    }
}

impl<T: ServiceModelSource + ?Sized> ServiceModelSource for Box<T> {
    fn resolve_model(&self, model: u32) -> Result<Option<ModelSpec>, ModelIssue> {
        (**self).resolve_model(model)
    }

    fn role_total(&self, owner: u16, role: ServiceRole) -> Option<i64> {
        (**self).role_total(owner, role)
    }

    fn anonymous_stats(&self, owner: u16, role: ServiceRole) -> Option<ServiceStats> {
        (**self).anonymous_stats(owner, role)
    }
}

/// A model resolution that failed with the offending model id, for errors that
/// surface an adapter refusal met while reading the ledger itself.
pub type UnreadableModel = (u32, ModelIssue);

/// Clamps a resolved stat the way `aircraft_data::AirStats::from_array` does:
/// non-finite or negative is unusable, zero is legal.
pub fn usable_stat(stat: &'static str, value: f64) -> Result<f32, ModelIssue> {
    if !value.is_finite() || value < 0.0 {
        return Err(ModelIssue::BadStat { stat, value });
    }
    Ok(aoww_save::cast::f64_to_f32(value))
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Why intake was refused. Nothing was added.
#[derive(Clone, Debug, PartialEq)]
pub enum ReceiveError {
    CountZero,
    /// Country `u16::MAX` (`NONE`) is reserved.
    ReservedOwner,
    UnknownModel(u32),
    UnresolvableModel {
        model: u32,
        issue: ModelIssue,
    },
    /// A stocked model the adapter cannot resolve blocked the totals check.
    LedgerUnreadable(UnreadableModel),
    RoleMismatch {
        model: u32,
        model_role: ServiceRole,
        requested: ServiceRole,
    },
    RoleTotalUnknown {
        owner: u16,
        role: ServiceRole,
    },
    RoleTotalExceeded {
        owner: u16,
        role: ServiceRole,
        total: i64,
        ledger: i64,
        adding: u64,
    },
    StockOverflow {
        model: Option<u32>,
        count: u32,
    },
}

impl fmt::Display for ReceiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReceiveError::CountZero => write!(f, "cannot receive zero planes"),
            ReceiveError::ReservedOwner => write!(f, "country u16::MAX is reserved"),
            ReceiveError::UnknownModel(model) => write!(f, "unknown model {model}"),
            ReceiveError::UnresolvableModel { model, issue } => write!(f, "model {model} cannot be interpreted: {issue}"),
            ReceiveError::LedgerUnreadable((model, issue)) => write!(f, "stocked model {model} cannot be interpreted: {issue}"),
            ReceiveError::RoleMismatch { model, model_role, requested } => {
                write!(f, "model {model} is a {model_role}, not a {requested}")
            }
            ReceiveError::RoleTotalUnknown { owner, role } => {
                write!(f, "unknown {role} total for country {owner}; refusing to grow the ledger")
            }
            ReceiveError::RoleTotalExceeded { owner, role, total, ledger, adding } => write!(
                f,
                "country {owner} would hold {} ledger {role} planes ({ledger} now, {adding} more), above the {total} the engine reports",
                i128::from(*ledger) + i128::from(*adding)
            ),
            ReceiveError::StockOverflow { model, count } => write!(f, "stock of {model:?} overflows at {count}"),
        }
    }
}

impl std::error::Error for ReceiveError {}

/// Why an assignment (or a replenish commit) was refused. The ledger is
/// unchanged.
#[derive(Clone, Debug, PartialEq)]
pub enum AssignError {
    CountZero,
    EmptyRequest,
    ReservedOwner,
    UnknownWing(u32),
    /// The wing exists but belongs to another country.
    WingOwnerMismatch {
        wing: u32,
        owner: u16,
    },
    WingRoleMismatch {
        wing: u32,
        wing_role: ServiceRole,
        requested: ServiceRole,
    },
    UnknownModel(u32),
    UnresolvableModel {
        model: u32,
        issue: ModelIssue,
    },
    LedgerUnreadable(UnreadableModel),
    RoleMismatch {
        model: u32,
        model_role: ServiceRole,
        requested: ServiceRole,
    },
    /// The request names the same model (or anonymous) twice.
    DuplicateEntry {
        model: Option<u32>,
    },
    InsufficientStock {
        model: Option<u32>,
        have: u32,
        want: u32,
    },
    RoleTotalUnknown {
        owner: u16,
        role: ServiceRole,
    },
    RoleTotalExceeded {
        owner: u16,
        role: ServiceRole,
        total: i64,
        ledger: i64,
        adding: u64,
    },
}

impl fmt::Display for AssignError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AssignError::CountZero => write!(f, "cannot assign zero planes"),
            AssignError::EmptyRequest => write!(f, "empty assignment request"),
            AssignError::ReservedOwner => write!(f, "country u16::MAX is reserved"),
            AssignError::UnknownWing(wing) => write!(f, "unknown wing {wing}"),
            AssignError::WingOwnerMismatch { wing, owner } => write!(f, "wing {wing} does not belong to country {owner}"),
            AssignError::WingRoleMismatch { wing, wing_role, requested } => {
                write!(f, "wing {wing} flies {wing_role}, not {requested}")
            }
            AssignError::UnknownModel(model) => write!(f, "unknown model {model}"),
            AssignError::UnresolvableModel { model, issue } => write!(f, "model {model} cannot be interpreted: {issue}"),
            AssignError::LedgerUnreadable((model, issue)) => write!(f, "stocked model {model} cannot be interpreted: {issue}"),
            AssignError::RoleMismatch { model, model_role, requested } => {
                write!(f, "model {model} is a {model_role}, not a {requested}")
            }
            AssignError::DuplicateEntry { model } => write!(f, "model {model:?} appears twice in the request"),
            AssignError::InsufficientStock { model, have, want } => {
                write!(f, "stock of {model:?} holds {have}, assignment needs {want}")
            }
            AssignError::RoleTotalUnknown { owner, role } => {
                write!(f, "unknown {role} total for country {owner}; refusing to grow the ledger")
            }
            AssignError::RoleTotalExceeded { owner, role, total, ledger, adding } => write!(
                f,
                "country {owner} would hold {} ledger {role} planes ({ledger} now, {adding} more), above the {total} the engine reports",
                i128::from(*ledger) + i128::from(*adding)
            ),
        }
    }
}

impl std::error::Error for AssignError {}

/// Why a withdrawal was refused. The ledger is unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WithdrawError {
    CountZero,
    UnknownWing(u32),
    WingOwnerMismatch { wing: u32, owner: u16 },
    UnknownBatch { model: Option<u32> },
    InsufficientBatch { model: Option<u32>, have: u32, want: u32 },
}

impl fmt::Display for WithdrawError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WithdrawError::CountZero => write!(f, "cannot withdraw zero planes"),
            WithdrawError::UnknownWing(wing) => write!(f, "unknown wing {wing}"),
            WithdrawError::WingOwnerMismatch { wing, owner } => write!(f, "wing {wing} does not belong to country {owner}"),
            WithdrawError::UnknownBatch { model } => write!(f, "wing has no batch of {model:?}"),
            WithdrawError::InsufficientBatch { model, have, want } => {
                write!(f, "wing batch {model:?} holds {have}, withdrawal needs {want}")
            }
        }
    }
}

impl std::error::Error for WithdrawError {}

/// Why a loss application was refused. Losses are never half-applied, so a
/// repeated submission (the batch no longer holds the planes) is refused and
/// the ledger is unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LossError {
    CountZero,
    UnknownWing(u32),
    WingOwnerMismatch { wing: u32, owner: u16 },
    UnknownBatch { model: Option<u32> },
    InsufficientBatch { model: Option<u32>, have: u32, want: u32 },
    DuplicateEntry { model: Option<u32> },
}

impl fmt::Display for LossError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LossError::CountZero => write!(f, "cannot apply zero losses"),
            LossError::UnknownWing(wing) => write!(f, "unknown wing {wing}: nothing of it flew, this is a repeated or foreign loss"),
            LossError::WingOwnerMismatch { wing, owner } => write!(f, "wing {wing} does not belong to country {owner}"),
            LossError::UnknownBatch { model } => write!(f, "wing flew no batch of {model:?}: not an actual sortie loss"),
            LossError::InsufficientBatch { model, have, want } => {
                write!(f, "wing batch {model:?} holds {have}, loss submission claims {want}")
            }
            LossError::DuplicateEntry { model } => write!(f, "model {model:?} appears twice in the loss submission"),
        }
    }
}

impl std::error::Error for LossError {}

/// Why a trim was refused. Trimming to the current or a higher count is a
/// no-op success; only unknown wings are errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrimError {
    UnknownWing(u32),
    WingOwnerMismatch { wing: u32, owner: u16 },
}

impl fmt::Display for TrimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrimError::UnknownWing(wing) => write!(f, "unknown wing {wing}"),
            TrimError::WingOwnerMismatch { wing, owner } => write!(f, "wing {wing} does not belong to country {owner}"),
        }
    }
}

impl std::error::Error for TrimError {}

/// Why a wing's sortie batches could not be built. Nothing flew from this
/// call; the caller may fall back to the engine's aggregate path.
#[derive(Clone, Debug, PartialEq)]
pub enum SortieError {
    UnknownWing(u32),
    WingOwnerMismatch {
        wing: u32,
        owner: u16,
    },
    UnresolvableModel {
        model: u32,
        issue: ModelIssue,
    },
    UnknownModel(u32),
    AnonymousStatsUnknown {
        owner: u16,
        role: ServiceRole,
    },
    /// The passed sortie count is not what the wing's batches and efficiency
    /// produce (`sortie_planes` of the batch total), so the caller and the
    /// ledger disagree about the wing.
    InconsistentSortie {
        sortie: u32,
        expected: u32,
    },
}

impl fmt::Display for SortieError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SortieError::UnknownWing(wing) => write!(f, "unknown wing {wing}"),
            SortieError::WingOwnerMismatch { wing, owner } => write!(f, "wing {wing} does not belong to country {owner}"),
            SortieError::UnresolvableModel { model, issue } => write!(f, "model {model} cannot be interpreted: {issue}"),
            SortieError::UnknownModel(model) => write!(f, "unknown model {model}"),
            SortieError::AnonymousStatsUnknown { owner, role } => {
                write!(f, "no stats for anonymous {role} planes of country {owner}")
            }
            SortieError::InconsistentSortie { sortie, expected } => {
                write!(f, "sortie count {sortie} contradicts the wing's batches (expected {expected})")
            }
        }
    }
}

impl std::error::Error for SortieError {}

/// Why a snapshot was refused. Nothing is restored on any error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreError {
    InvalidOrigins,
    InvalidProperties,
    /// Country `u16::MAX` (`NONE`) is reserved.
    ReservedOwner,
    /// A stored count is zero (empty entries must not be persisted).
    ZeroCount {
        owner: u16,
        what: &'static str,
    },
    /// The same (owner, model) named stock entry appears twice.
    DuplicateStock {
        owner: u16,
        model: u32,
    },
    /// The same (owner, role) anonymous stock entry appears twice.
    DuplicateAnonymousStock {
        owner: u16,
        role: ServiceRole,
    },
    /// The same wing id appears twice.
    DuplicateWing(u32),
    /// One wing assignment lists the same model batch (or anonymous) twice.
    DuplicateBatch {
        wing: u32,
        model: Option<u32>,
    },
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RestoreError::InvalidOrigins => write!(f, "invalid physical aircraft origins"),
            RestoreError::InvalidProperties => write!(f, "invalid correlated aircraft batch properties"),
            RestoreError::ReservedOwner => write!(f, "country u16::MAX is reserved"),
            RestoreError::ZeroCount { owner, what } => write!(f, "country {owner} has a zero count in {what}"),
            RestoreError::DuplicateStock { owner, model } => write!(f, "country {owner} names model {model} twice in stock"),
            RestoreError::DuplicateAnonymousStock { owner, role } => write!(f, "country {owner} names anonymous {role} stock twice"),
            RestoreError::DuplicateWing(wing) => write!(f, "wing {wing} appears twice"),
            RestoreError::DuplicateBatch { wing, model } => write!(f, "wing {wing} lists batch {model:?} twice"),
        }
    }
}

impl std::error::Error for RestoreError {}
