use aoww_save::{Bin, Saveable};

/// One actual takeoff batch. This is transient: surviving aircraft remain in
/// the persistent service ledger, while `TransportSortie` caches the day's
/// aggregate outcome and prevents a second flight.
#[derive(Clone)]
pub struct TransportFlightBatch {
    pub model: Option<u32>,
    pub planes: u32,
    pub stats: crate::aircraft_data::AirStats,
    pub fighter_lost: u32,
    pub aa_lost: u32,
}

pub struct TransportFlight {
    pub outcome: TransportSortie,
    pub batches: Vec<TransportFlightBatch>,
}

/// One actual transport flight per wing and day. The cached outcome prevents
/// repeated supply calculations or a mission change from destroying planes twice.
/// Anonymous transport stocks remain anonymous; this is not a model assignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TransportSortie {
    pub wing: u32,
    pub owner: u16,
    pub day: u32,
    pub sorties: u32,
    pub survived: u32,
    /// Fraction of surviving planes prevented from delivering, in millionths.
    pub disruption: u32,
    /// Real static-AA losses after fighter interception; distinct source, same flight.
    pub aa_lost: u32,
}

crate::serde_saveable!(TransportSortie);
