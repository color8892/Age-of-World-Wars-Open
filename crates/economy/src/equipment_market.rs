//! Equipment trade records: market offers, purchase contracts, equipment
//! subsidies and production licenses, with their save encoding. Core runs
//! pricing, payment, delivery and license effects.

use crate::equipment_designs::{AircraftDesignProfile, EquipmentDesign};
use crate::naval_designs::NavalDesign;
use aoww_save::{Bin, Saveable};

/// Equipment a country offers on the market (v133): `amount` units of `kind` (an `EquipmentType`
/// index) at price level `price` (0 low, 1 normal, 2 high).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MarketOffer {
    pub seller: u16,
    pub kind: u8,
    /// Zero is the category offer; nonzero identifies a physical LAND/AIR design.
    pub model: u32,
    pub amount: u32,
    pub price: u8,
    /// Drawn from the seller's captured land stock (v214).
    pub captured: bool,
}

impl MarketOffer {
    /// The sort and lookup key of `World::equipment_offers`.
    pub fn key(&self) -> (u16, u8, u32, bool) {
        (self.seller, self.kind, self.model, self.captured)
    }
}

impl Saveable for MarketOffer {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.seller);
        b.num(&mut self.kind);
        b.num(&mut self.amount);
        b.num(&mut self.price);
        b.num(&mut self.model);
        b.boolean(&mut self.captured);
    }
}

/// A purchase contract (v133): `remaining` units of `kind` at `unit_price` (hundredths of CIC),
/// paid by `factories` of the buyer's civilian factories and its subsidies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PurchaseContract {
    pub id: u32,
    pub seller: u16,
    pub buyer: u16,
    pub kind: u8,
    /// Immutable selected physical model; zero is the old category contract.
    pub model: u32,
    pub remaining: u32,
    pub unit_price: u32,
    pub factories: u8,
    /// CIC paid and not yet spent on delivered units (hundredths).
    pub paid: i64,
    pub next_delivery: u32,
    pub delivered: u64,
    pub since: u32,
    /// Units dispatched and sunk since the v165 accounting boundary. Old saves
    /// have no loss history; their existing delivered total is not fabricated.
    pub tracked_shipped: u64,
    pub tracked_sunk: u64,
    /// Sold from the seller's captured stock; the buyer receives captured stock (v214).
    pub captured: bool,
}

impl Saveable for PurchaseContract {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.num(&mut self.seller);
        b.num(&mut self.buyer);
        b.num(&mut self.kind);
        b.num(&mut self.remaining);
        b.num(&mut self.unit_price);
        b.num(&mut self.factories);
        b.num(&mut self.paid);
        b.num(&mut self.next_delivery);
        b.num(&mut self.delivered);
        b.num(&mut self.since);
        #[cfg(feature = "layout-proofs")]
        let start = b.schema_position();
        b.num(&mut self.tracked_shipped);
        b.num(&mut self.tracked_sunk);
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(start, "market cargo totals");
        b.num(&mut self.model);
        b.boolean(&mut self.captured);
    }
}

/// An equipment subsidy (`add_equipment_subsidy`, v133): `cic` (hundredths) that pays for the
/// country's purchases of `kinds` from `sellers` or from sellers meeting the scripted `trigger`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EquipmentSubsidy {
    pub country: u16,
    pub kinds: Vec<u8>,
    pub cic: i64,
    pub sellers: Vec<u16>,
    pub trigger: String,
}

impl Saveable for EquipmentSubsidy {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

/// A license from `licensor` to `licensee` for equipment model `equipment` (v130).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProductionLicense {
    pub licensor: u16,
    pub licensee: u16,
    pub equipment: String,
    /// `cost_factor` in thousandths (scripts mostly grant licenses free, 0).
    pub cost_factor: u32,
    pub since: u32,
}

impl Saveable for ProductionLicense {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

/// A real source identity. Zero is never a guessed named-design ID.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LicenseSource {
    BaseEquipment { equipment: String },
    Equipment { design: u32 },
    Naval { hull: String, version: Option<String> },
}
impl Default for LicenseSource {
    fn default() -> Self {
        Self::BaseEquipment { equipment: String::new() }
    }
}
impl Saveable for LicenseSource {
    fn state(&mut self, b: &mut Bin) {
        let mut kind = match self {
            Self::BaseEquipment { .. } => 0u8,
            Self::Equipment { .. } => 1,
            Self::Naval { .. } => 2,
        };
        b.num(&mut kind);
        if !b.writing() {
            *self = match kind {
                0 => Self::default(),
                1 => Self::Equipment { design: 0 },
                2 => Self::Naval { hull: String::new(), version: None },
                _ => {
                    b.fail("invalid production license source");
                    return;
                }
            };
        }
        match self {
            Self::BaseEquipment { equipment } => b.string(equipment),
            Self::Equipment { design } => b.num(design),
            Self::Naval { hull, version } => {
                b.string(hull);
                b.item(version);
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LicenseAccess {
    pub seller: u16,
    pub buyer: u16,
}
#[derive(Clone, Debug, Default)]
pub struct LicenseRequest {
    pub id: u64,
    pub seller: u16,
    pub buyer: u16,
    pub day: u32,
    /// None is the separate production-access request.
    pub source: Option<LicenseSource>,
    pub source_epoch: u64,
    pub cost_factor: u32,
    pub scripted: bool,
}
impl Saveable for LicenseRequest {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.num(&mut self.seller);
        b.num(&mut self.buyer);
        b.num(&mut self.day);
        b.item(&mut self.source);
        b.num(&mut self.source_epoch);
        b.num(&mut self.cost_factor);
        b.boolean(&mut self.scripted);
    }
}
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct LicensedDerivative {
    pub owner: u16,
    pub design: u32,
    pub parent: u32,
    pub naval: bool,
    /// Explicit assignment to the buyer's live MIO, rather than inheritance
    /// of a foreign frozen team with the same catalog organization number.
    pub buyer_mio_bound: bool,
}
impl Saveable for LicenseAccess {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
impl Saveable for LicensedDerivative {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[derive(Clone, Debug)]
pub enum LicenseImportSnapshot {
    Equipment { design: Box<EquipmentDesign>, aircraft: Option<AircraftDesignProfile> },
    Naval { design: NavalDesign },
}
impl Default for LicenseImportSnapshot {
    fn default() -> Self {
        Self::Equipment { design: Default::default(), aircraft: None }
    }
}
impl LicenseImportSnapshot {
    pub fn equipment(&self) -> &str {
        match self {
            Self::Equipment { design, .. } => &design.plan.equipment,
            Self::Naval { design } => &design.hull,
        }
    }
    pub fn is_naval(&self) -> bool {
        matches!(self, Self::Naval { .. })
    }
    /// FNV-1a hash of the immutable identity and physical attributes, the
    /// request epoch a renewal or acceptance must still match.
    pub fn epoch(&self) -> Result<u64, String> {
        // Only immutable identity/physical attributes form the request epoch.
        let mut snapshot = self.clone();
        match &mut snapshot {
            Self::Equipment { design, aircraft } => {
                design.ready = false;
                design.allow_without_tech = false;
                design.obsolete = false;
                design.mark_older = false;
                design.retired = false;
                if let Some(p) = aircraft {
                    p.parent = 0;
                    p.xp_paid = 0;
                }
            }
            Self::Naval { design } => {
                design.obsolete = false;
                design.retired = false;
            }
        }
        let mut b = Bin::checksum_writer();
        b.item(&mut snapshot);
        Ok(b.written()?.into_iter().fold(0xcbf29ce484222325, |h, v| (h ^ v as u64).wrapping_mul(0x100000001b3)))
    }
}
impl Saveable for LicenseImportSnapshot {
    fn state(&mut self, b: &mut Bin) {
        let mut kind = u8::from(self.is_naval());
        b.num(&mut kind);
        if !b.writing() {
            *self = match kind {
                0 => Self::default(),
                1 => Self::Naval { design: Default::default() },
                _ => {
                    b.fail("invalid production license snapshot");
                    return;
                }
            };
        }
        // Boxing changes only the in-memory variant size. The disk snapshot
        // still contains the same complete design followed by its air profile.
        match self {
            Self::Equipment { design, aircraft } => {
                b.item(design.as_mut());
                b.item(aircraft);
            }
            Self::Naval { design } => b.item(design),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct NamedProductionLicense {
    pub id: u64,
    pub seller: u16,
    pub buyer: u16,
    pub source: LicenseSource,
    pub source_epoch: u64,
    pub snapshot: LicenseImportSnapshot,
    pub local_id: u32,
    pub cost_factor: u32,
    pub since: u32,
    pub active: bool,
}
impl Saveable for NamedProductionLicense {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.num(&mut self.seller);
        b.num(&mut self.buyer);
        b.item(&mut self.source);
        b.num(&mut self.source_epoch);
        b.item(&mut self.snapshot);
        b.num(&mut self.local_id);
        b.num(&mut self.cost_factor);
        b.num(&mut self.since);
        b.boolean(&mut self.active);
    }
}
#[derive(Clone, Debug)]
pub struct ProductionLicensingState {
    pub next_request: u64,
    pub access: Vec<LicenseAccess>,
    pub requests: Vec<LicenseRequest>,
    /// Inactive entries remain, preserving the physical model and unlicensed penalty.
    pub imports: Vec<NamedProductionLicense>,
    pub derivatives: Vec<LicensedDerivative>,
}
impl Default for ProductionLicensingState {
    fn default() -> Self {
        Self { next_request: 1, access: Vec::new(), requests: Vec::new(), imports: Vec::new(), derivatives: Vec::new() }
    }
}
impl Saveable for ProductionLicensingState {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.next_request);
        b.vec(&mut self.access);
        b.vec(&mut self.requests);
        b.vec(&mut self.imports);
        b.vec(&mut self.derivatives);
    }
}

#[derive(Clone, Debug)]
pub struct PreparedProductionLicense {
    pub request: LicenseRequest,
    pub snapshot: LicenseImportSnapshot,
    /// Renewal uses the existing immutable import and does not allocate another design.
    pub existing_license: Option<u64>,
    pub existing_import: Option<u32>,
}

#[cfg(test)]
#[path = "equipment_market_unit_tests.rs"]
mod tests;
