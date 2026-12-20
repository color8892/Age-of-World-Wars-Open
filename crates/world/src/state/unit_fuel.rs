use crate::state::division_template::DivisionTemplate;
use std::sync::Arc;

pub type FuelRepresentatives<'a> = std::collections::HashMap<(u16, &'a str), &'a str>;
use std::collections::BTreeMap;

#[derive(PartialEq, Eq, Hash)]
pub struct OwnedDesignFuelKey(pub Option<String>, pub u16, pub String, pub Option<String>);

pub struct BorrowedDesignFuelKey<'a>(pub Option<&'a str>, pub u16, pub &'a str, pub Option<&'a str>);

/// Design fuel use per (variant source, owner, hull, variant name); `None` for an unresolved design.
#[derive(Default)]
pub struct DesignFuel(pub std::collections::HashMap<OwnedDesignFuelKey, Option<f64>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub key: (u8, u16, u32),
    pub capacity: u64,
    pub refill: u64,
    pub consume: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FuelModelKey<'a> {
    Anonymous(u16, &'a str),
    Named(u16, u32),
}

pub const DIVISION_FUEL_CHUNK: usize = 256;

#[derive(Default)]
pub struct CachedOwnerDivState {
    pub epoch: u64,
    pub initialized: bool,
    pub named_stamp: Option<(usize, u64)>,
    pub army_fuel_consumption_bits: u32,
    pub researched: Vec<bool>,
    pub licenses: Vec<String>,
    pub templates: Vec<DivisionTemplate>,
    pub support_fuel_bits: Vec<Option<u32>>,
    pub rewards: Vec<(u64, String, Option<u64>)>,
    pub representatives: std::collections::HashMap<String, String>,
    pub anon_models: std::collections::HashMap<String, f64>,
    pub named_models: std::collections::HashMap<u32, f64>,
}

pub struct CachedDivisionFuel {
    pub owner: u16,
    pub template_id: u8,
    pub kind: u8,
    pub strength: i32,
    pub owner_epoch: u64,
    pub named_lots: Option<BTreeMap<u32, i64>>,
    pub deficit: Option<aoww_logistics::lots::EquipmentDeficit>,
    pub base: f64,
}

pub struct CachedFleetShip {
    pub id: u64,
    pub role: u8,
    pub available: bool,
    pub hull: String,
    pub variant: Option<(String, String)>,
    pub snapshot_fuel_bonus_bits: Option<u64>,
}

pub struct CachedFleetFuel {
    pub owner: u16,
    pub capitals: u32,
    pub screens: u32,
    pub submarines: u32,
    pub runtime_fleet: Option<u64>,
    pub navy_fuel_consumption_bits: u32,
    pub ships: Vec<CachedFleetShip>,
    pub base: f64,
}

#[derive(Default)]
pub struct NavalDesignFuelState {
    /// A static world can retain its address when its catalog is replaced.
    /// The weak handle also prevents address reuse after the old catalog is dropped.
    pub catalog: std::sync::Weak<aoww_navy::naval_ship_catalog::ShipCatalog>,
    /// (static data address, design stamp) the entries were resolved under.
    pub stamp: Option<(usize, (Option<u32>, usize, usize, usize))>,
    pub designs: DesignFuel,
}

/// Fuel use of each (variant source, owner, hull, variant) design, kept across hours and days while
/// the static data and the design set are unchanged. A cloned world starts with an empty table.
#[derive(Default)]
pub struct NavalDesignFuel(Arc<std::sync::Mutex<NavalDesignFuelState>>);

#[derive(Default)]
pub struct UnitFuelDayCache {
    pub st_ptr: usize,
    pub owner_states: Vec<CachedOwnerDivState>,
    pub div_bases: std::collections::HashMap<u32, CachedDivisionFuel>,
    /// Last branch-0 buffer index per roster slot. Only a hint, validated
    /// against both the current owner and stable division id before use.
    pub ratio_slots: Vec<usize>,
    /// (owner, template, kind, strength) -> (owner epoch, base fuel) for divisions without
    /// named equipment or deficits, used by the per-hour fuel-ratio table.
    pub ratio_bases: std::collections::HashMap<(u16, u8, u8, i32), (u64, f64)>,
    pub naval_catalog: std::sync::Weak<aoww_navy::naval_ship_catalog::ShipCatalog>,
    pub naval_designs_stamp: (Option<u32>, usize, usize, usize),
    pub fleet_bases: std::collections::HashMap<u32, CachedFleetFuel>,
}

impl Clone for NavalDesignFuel {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl NavalDesignFuel {
    pub fn handle(&self) -> Arc<std::sync::Mutex<NavalDesignFuelState>> {
        Arc::clone(&self.0)
    }
}

impl DesignFuel {
    pub fn new() -> Self {
        Self(std::collections::HashMap::new())
    }
}

impl NavalDesignFuelState {
    pub fn designs(&mut self) -> &mut DesignFuel {
        &mut self.designs
    }
}
