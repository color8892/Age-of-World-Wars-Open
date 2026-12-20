use crate::state::missiles;
use crate::types::{AirMission, Division};
use aoww_logistics::lots::{self as equipment_inventory, self as equipment_readiness};
use aoww_save::{Bin, Saveable};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RaidUnit {
    pub kind: u8,
    pub id: u32,
}

crate::serde_saveable!(RaidUnit, WingExperience, RaidTravel);

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct WingExperience {
    pub wing: u32,
    pub xp: u16,
}

#[derive(Clone, Debug, Default)]
pub struct RaidCargo {
    pub equipment: String,
    pub amount: u32,
    pub lots: equipment_inventory::EquipmentLots,
    /// A grounded wing reserves physical aircraft, including named models.
    pub wing: Option<u32>,
}

impl Saveable for RaidCargo {
    fn state(&mut self, b: &mut Bin) {
        b.string(&mut self.equipment);
        b.num(&mut self.amount);
        b.item(&mut self.lots);
        b.item(&mut self.wing);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RaidTravel {
    pub distance_km: f64,
    pub range_km: Option<f64>,
    pub speed_kmh: f64,
    pub hours: u32,
}

#[derive(Clone, Default)]
pub struct ActiveRaid {
    pub id: u32,
    pub actor: u16,
    pub victim: u16,
    pub raid_type: u16,
    pub target: u32,
    pub target_leader: Option<u32>,
    pub target_capture: Option<u64>,
    pub origin_ship: Option<u64>,
    pub missile: Option<missiles::MissileFlight>,
    pub return_enabled: bool,
    pub returning: bool,
    pub result: Option<u8>,
    pub return_started_hour: Option<u64>,
    pub return_destination: Option<u32>,
    pub return_blocked: bool,
    pub return_destroy: f64,
    pub source: u32,
    pub unit: RaidUnit,
    pub risk: u8,
    pub created: u32,
    pub preparation: u32,
    pub launched: Option<u32>,
    pub remaining_hours: u32,
    pub launched_hour: Option<u64>,
    /// Last absolute hour already charged to remaining_hours (not a daily counter).
    pub travel_hour: u64,
    /// Frozen launch assessment. Legacy flights retain their remaining time without guessed stats.
    pub travel: Option<RaidTravel>,
    pub route: Option<RaidRoute>,
    pub command_power: i32,
    pub cargo: Vec<RaidCargo>,
    pub previous_air_mission: AirMission,
    pub preparation_orders: Option<Division>,
    /// The raiding division leaves ordinary land combat during travel.
    pub division: Option<Division>,
    pub division_equipment: Option<equipment_inventory::AssignedEquipment>,
    pub division_deficit: Option<equipment_readiness::EquipmentDeficit>,
}

impl Saveable for ActiveRaid {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.num(&mut self.actor);
        b.num(&mut self.victim);
        b.num(&mut self.raid_type);
        b.num(&mut self.target);
        b.num(&mut self.source);
        b.item(&mut self.unit);
        b.num(&mut self.risk);
        b.num(&mut self.created);
        b.num(&mut self.preparation);
        b.item(&mut self.launched);
        b.num(&mut self.remaining_hours);
        b.num(&mut self.command_power);
        b.vec(&mut self.cargo);
        b.item(&mut self.previous_air_mission);
        b.item(&mut self.preparation_orders);
        b.item(&mut self.division);
        b.item(&mut self.division_equipment);
        b.item(&mut self.division_deficit);
        b.item(&mut self.launched_hour);
        b.num(&mut self.travel_hour);
        b.item(&mut self.travel);
        b.item(&mut self.route);
        b.item(&mut self.target_leader);
        b.item(&mut self.target_capture);
        b.item(&mut self.origin_ship);
        b.item(&mut self.return_enabled);
        b.item(&mut self.returning);
        b.item(&mut self.result);
        b.item(&mut self.return_started_hour);
        b.item(&mut self.return_destination);
        b.item(&mut self.return_blocked);
        b.num(&mut self.return_destroy);
        b.item(&mut self.missile);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaidHistory {
    pub id: u32,
    pub actor: u16,
    pub victim: u16,
    pub raid_type: u16,
    pub target: u32,
    pub source: u32,
    pub day: u32,
    pub outcome: u8,
    pub chances: [f64; 3],
    pub hour: u64,
    pub target_leader: Option<u32>,
    pub target_capture: Option<u64>,
    pub origin_ship: Option<u64>,
}

impl Saveable for RaidHistory {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.num(&mut self.actor);
        b.num(&mut self.victim);
        b.num(&mut self.raid_type);
        b.num(&mut self.target);
        b.num(&mut self.source);
        b.num(&mut self.day);
        b.num(&mut self.outcome);
        for chance in &mut self.chances {
            b.num(chance);
        }
        b.num(&mut self.hour);
        b.item(&mut self.target_leader);
        b.item(&mut self.target_capture);
        b.item(&mut self.origin_ship);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RaidRoute {
    pub mode: u8,
    pub provinces: Vec<u32>,
    pub distance_m: u64,
    pub leg: u32,
    pub progress_mm: u64,
    pub speed_mm_per_hour: u64,
}
impl RaidRoute {
    pub const LAND: u8 = 0;
    pub const SEA: u8 = 1;
    pub const AIR: u8 = 2;
    pub const BALLISTIC: u8 = 3;
    pub fn province(&self) -> Option<u32> {
        self.provinces.get(self.leg as usize).copied()
    }
}
crate::serde_saveable!(RaidRoute);

impl RaidUnit {
    pub const DIVISION: u8 = 0;
    pub const WING: u8 = 1;
    pub const MISSILE_LAUNCHER: u8 = 2;
}
