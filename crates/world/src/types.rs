use aoww_data::characters::{CharacterData, skill_attack_bonus, skill_defense_bonus};
use aoww_data::map::MapData;
pub use aoww_data::resources as res;
use aoww_logistics::equipment_types::{BASIC_KINDS, EquipmentType};
use aoww_logistics::lots::KINDS;
pub use aoww_navy::NavalForce;
use aoww_save::{Bin, Saveable};
use aoww_types::CountryId;

macro_rules! serde_saveable {
    ($($t:ty),+ $(,)?) => {
        $(impl Saveable for $t {
            fn state(&mut self, b: &mut Bin) { b.serde_inline(self) }
        })+
    };
}
pub(crate) use serde_saveable;

/// A full kit holding only the basic slots, in `EquipmentType` order.
pub fn kit_from_basic(basic: [i64; BASIC_KINDS]) -> [i64; KINDS] {
    let mut kit = [0; KINDS];
    kit[..BASIC_KINDS].copy_from_slice(&basic);
    kit
}

pub const FULL: i32 = 1000;
pub const NO_HOP: u32 = u32::MAX;
pub const NO_SLOT: u16 = u16::MAX;
/// Flow-field value for provinces with no reachable front.
pub const UNREACHED: u16 = u16::MAX;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlobalFlag {
    pub set_day: u32,
    pub expires: Option<u32>,
    pub value: f64,
}

/// Global flags: set day, expiry and value after the flag's name.
impl aoww_save::MapValue for GlobalFlag {
    fn entry(&mut self, b: &mut Bin) {
        b.num(&mut self.set_day);
        b.item(&mut self.expires);
        b.num(&mut self.value);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarMode {
    None,
    /// The start date's wars from the country histories (`declare_war_on`); later wars come from
    /// the focuses, events and the country AI (in January 1936 Italy - Ethiopia).
    Historical,
    /// Every country is at war with every land neighbour. Stress test.
    Chaos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum DivisionKind {
    #[default]
    Infantry = 0,
    Armor = 1,
    Cavalry = 2,
    Motorized = 3,
    /// A railway gun: one heavy gun that moves only along railways (docs/land.md#railway-guns).
    RailwayGun = 4,
}

serde_saveable!(DivisionKind);

impl DivisionKind {
    pub fn name(self) -> &'static str {
        match self {
            DivisionKind::Infantry => "步兵師",
            DivisionKind::Armor => "裝甲師",
            DivisionKind::Cavalry => "騎兵師",
            DivisionKind::Motorized => "摩托化步兵师",
            DivisionKind::RailwayGun => "铁道炮",
        }
    }

    pub fn base_speed_m_h(self) -> i32 {
        match self {
            DivisionKind::Infantry => 4_000,
            DivisionKind::Armor => 10_000,
            DivisionKind::Cavalry => 6_400,
            DivisionKind::Motorized => 12_000,
            DivisionKind::RailwayGun => 4_000,
        }
    }

    pub fn combat_weight(self) -> i32 {
        match self {
            DivisionKind::Infantry => 100,
            DivisionKind::Armor => 200,
            DivisionKind::Cavalry => 120,
            DivisionKind::Motorized => 140,
            DivisionKind::RailwayGun => 40,
        }
    }

    // Fallbacks for divisions whose template is missing.

    /// Maximum entrenchment.
    pub fn max_entrench(self) -> u8 {
        match self {
            DivisionKind::Infantry => 25,
            DivisionKind::Cavalry => 20,
            DivisionKind::Armor => 15,
            DivisionKind::Motorized => 20,
            DivisionKind::RailwayGun => 5,
        }
    }

    /// Equipment of a full-strength division, by `EquipmentType`.
    pub fn equipment_costs(self) -> [i64; KINDS] {
        if self == DivisionKind::RailwayGun {
            let mut kit = [0; KINDS];
            if let Some(slot) = EquipmentType::RailwayGun.kit_slot()
                && let Some(dst) = kit.get_mut(slot)
            {
                *dst = 1;
            }
            return kit;
        }
        kit_from_basic(match self {
            DivisionKind::Armor => [410, 40, 24, 300, 200],
            DivisionKind::Cavalry => [620, 24, 0, 0, 0],
            DivisionKind::Infantry => [910, 40, 60, 0, 0],
            DivisionKind::Motorized => [920, 34, 24, 0, 450],
            DivisionKind::RailwayGun => [0; BASIC_KINDS],
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ProductionLine {
    pub id: u32,
    pub equipment_type: EquipmentType,
    pub factories: u32,
    pub efficiency: u16,
    /// IC (hundredths) put into the next, unfinished item.
    pub progress: i64,
    /// Output lost to missing resources, per mille (0..=500): it grows by
    /// 50 for every day the line waits for resources and recovers at the
    /// same rate (`PRODUCTION_RESOURCE_LACK_PENALTY = -0.05`).
    pub penalty: u16,
    /// Named design id, zero for the legacy category-based line.
    pub design_id: u32,
    pub remaining: Option<u32>,
}

serde_saveable!(ProductionLine);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum TacticalDirective {
    #[default]
    None = 0,
    ForceAttack = 1,
    LastStand = 2,
}

serde_saveable!(TacticalDirective);

impl TacticalDirective {
    pub fn name(self) -> &'static str {
        match self {
            TacticalDirective::None => "無",
            TacticalDirective::ForceAttack => "强攻突破",
            TacticalDirective::LastStand => "决死防守",
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Division {
    pub id: u32,
    pub owner: CountryId,
    pub loc: u32,
    pub strength: i32,
    pub org: i32,
    pub kind: DivisionKind,
    pub directive: TacticalDirective,
    pub directive_until_day: u32,
    pub progress_m: i32,
    /// Province the division is moving into, or `NO_HOP`. Routes are not
    /// stored: each hop is read off the owner's flow field (see `ai`), or off
    /// the distance field of its player order.
    pub next: u32,
    /// Under the player's command: the AI leaves it alone. With `order` set it
    /// marches there (attacking whatever enemy holds the way); without, it holds.
    pub manual: bool,
    /// Target province of the player's move order, or `NO_HOP`.
    pub order: u32,
    /// Index of the order's distance field in `World::order_fields` (rebuilt daily).
    pub order_slot: u16,
    /// Front line: the country whose border with `owner` this division holds
    /// and pushes (`NONE` if not on a front). Its `order` is re-assigned
    /// daily to a province on that border, so the line follows the fighting.
    pub front: CountryId,
    pub entrenchment: u8,
    /// The army it belongs to (`NONE` when it answers to no one).
    pub army: u16,
    /// Combat bonuses per mille from its army's commander, on attack and on
    /// defence (see `refresh_armies`; combat scales the profile with them).
    pub leader_attack: i16,
    pub leader_defense: i16,
    /// Index into the owner's `World::templates` (not `DivisionTemplate::id`).
    pub template_id: u8,
    /// Supply shortage, per mille: 0 fully supplied, 1000 none at all. It
    /// follows its province's supply ratio gradually (see `move_one`).
    pub supply_lack: u16,
    /// Hours of emergency rations left (SUPPLY_GRACE, default 72h).
    pub supply_grace_left: u16,
    /// Fractional out-of-supply strength loss, in millionths of a strength point.
    pub supply_attrition_carry: u32,
    /// Cold/hot acclimatization in 0..=1; follows this physical division.
    pub acclimatization: [f32; 2],
    /// Planning bonus per mille: grows while preparing stationary at a front,
    /// decays during movement/combat, and adds to attack (see `division_upkeep`).
    pub planning: i16,
    /// Experience in ten-thousandths (0..=10000): exercise, deployment
    /// training and combat raise it; `division_level` names the level.
    pub exp: u16,
    /// Engine rule (docs/land.md#railway-guns): the hour from which a railway gun may fire again; it is set
    /// `RAILWAY_GUN_SETUP_HOURS` after each move. Unused by other divisions.
    pub rail_ready_hour: u32,
}

impl Division {
    /// Strength in combat with the kind's fixed weight (see `power`).
    #[inline]
    pub fn combat_power(&self) -> i32 {
        self.power(self.kind.combat_weight())
    }

    /// Strength in combat when a full division is worth `weight` (100: the
    /// standard infantry division of 1936), scaled by men, organisation and
    /// tactical directive.
    #[inline]
    pub fn power(&self, weight: i32) -> i32 {
        let mut p = (self.strength * self.org / FULL) * weight / 100;
        if self.directive == TacticalDirective::ForceAttack {
            p = p * 125 / 100;
        } else if self.directive == TacticalDirective::LastStand {
            p = p * 140 / 100;
        }
        p
    }
}

impl Saveable for Division {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.num(&mut self.owner.0);
        b.num(&mut self.loc);
        b.num(&mut self.strength);
        b.num(&mut self.org);
        b.item(&mut self.kind);
        b.item(&mut self.directive);
        b.num(&mut self.directive_until_day);
        b.num(&mut self.progress_m);
        b.num(&mut self.next);
        b.boolean(&mut self.manual);
        b.num(&mut self.order);
        b.num(&mut self.order_slot);
        b.num(&mut self.front.0);
        b.num(&mut self.entrenchment);
        b.num(&mut self.army);
        b.num(&mut self.leader_attack);
        b.num(&mut self.leader_defense);
        b.num(&mut self.template_id);
        b.num(&mut self.supply_lack);
        b.num(&mut self.supply_grace_left);
        b.num(&mut self.supply_attrition_carry);
        if self.supply_attrition_carry >= 1_000_000 {
            b.fail("Invalid division supply attrition remainder");
        }
        b.num(&mut self.planning);
        b.num(&mut self.exp);
        b.num(&mut self.rail_ready_hour);
        for progress in &mut self.acclimatization {
            b.num(progress);
            if !progress.is_finite() || !(0.0..=1.0).contains(progress) {
                b.fail("Invalid division climate acclimatization");
            }
        }
    }
}

/// Which checks a covert naval air strike runs on its physical wing: when the operation is prepared,
/// when it launches, or before each flight.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CovertSourcePhase {
    Prepare,
    Launch,
    Flight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub enum AirMission {
    #[default]
    None,
    AirSuperiority,
    CloseAirSupport,
    StrategicBombing,
    Interception,
    LogisticsStrike,
    /// Transport planes flying supply into a region (`air_supply`, C4a).
    AirSupply,
    /// Bombers attacking enemy ships in port (`port_strike`, v141).
    PortStrike,
    /// Bombers attacking enemy ships at sea (`naval_strike`, v141).
    NavalStrike,
    /// Training flights: country air experience and more accidents (`training`, v141).
    Training,
    /// Camera reconnaissance generating country-sector intel (v154).
    Recon,
    /// Maritime search by capable physical aircraft (v155).
    NavalPatrol,
    /// Pilots committed to suicidal naval attacks after the country's rule unlock.
    NavalKamikaze,
    NavalMineLaying,
    NavalMineSweeping,
}

serde_saveable!(AirMission);

#[allow(dead_code, clippy::upper_case_acronyms)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub enum AirWingType {
    #[default]
    Fighter,
    CAS,
    StrategicBomber,
    /// Transport planes: no combat role; missions (paradrop, air supply) are not modelled yet.
    Transport,
    Scout,
}

serde_saveable!(AirWingType);

impl AirWing {
    /// What the wing fights as over its zone: fighters on air superiority or
    /// interception, CAS on close air support; `None` for other missions.
    pub fn combat_role(&self) -> Option<AirWingType> {
        match (self.wing_type, self.mission) {
            (AirWingType::Fighter, AirMission::AirSuperiority | AirMission::Interception) => Some(AirWingType::Fighter),
            (AirWingType::CAS, AirMission::CloseAirSupport) => Some(AirWingType::CAS),
            _ => None,
        }
    }

    /// A strategic bomber flying a bombing or logistics-strike mission: the
    /// bombers enemy fighters can intercept in `air_combat`.
    pub fn is_raiding_bomber(&self) -> bool {
        self.wing_type == AirWingType::StrategicBomber && matches!(self.mission, AirMission::StrategicBombing | AirMission::LogisticsStrike)
    }
}

impl From<AirWingType> for aoww_types::AirWingRole {
    fn from(role: AirWingType) -> Self {
        match role {
            AirWingType::Fighter => Self::Fighter,
            AirWingType::CAS => Self::CAS,
            AirWingType::StrategicBomber => Self::StrategicBomber,
            AirWingType::Transport => Self::Transport,
            AirWingType::Scout => Self::Scout,
        }
    }
}

impl AirWingType {
    pub fn default_mission(self) -> AirMission {
        match self {
            AirWingType::Fighter => AirMission::AirSuperiority,
            AirWingType::CAS => AirMission::CloseAirSupport,
            AirWingType::StrategicBomber => AirMission::StrategicBombing,
            AirWingType::Transport => AirMission::None,
            AirWingType::Scout => AirMission::Recon,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct AirWing {
    pub id: u32,
    pub owner: u16,
    pub base_state: u16,
    pub wing_type: AirWingType,
    pub count: u32,
    pub target_zone: Option<u16>,
    pub mission: AirMission,
    pub mission_efficiency: u8,
    /// Days the wing has flown its current target region: the game's
    /// region-change penalty decays with this (see `step_air`).
    pub days_in_zone: u16,
}

serde_saveable!(AirWing);

/// Where a repair or refit voyage is: sailing to the port, sitting docked, or sailing to rejoin.
/// Saved as the variant index, so a stored value outside these three is refused on load.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum VoyagePhase {
    /// Travelling to the repair or refit port.
    #[default]
    Outbound,
    /// Physically in port.
    Docked,
    /// Travelling to the rendezvous (rejoin) point.
    Returning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub enum NavalMission {
    #[default]
    Hold,
    Patrol,
    StrikeForce,
    ConvoyEscort,
    ConvoyRaiding,
    NavalInvasionSupport,
    /// Exercises at sea: country navy experience (v141).
    Training,
    MineLaying,
    MineSweeping,
}

serde_saveable!(NavalMission);

serde_saveable!(PlanKind, ArmyPlan, Operative, RunningOperation, Army, LeaderProgress, ResourceSabotage, ArmyGroup,);

/// What an army is tasked with. A front plan holds and pushes a border; a
/// move plan marches to a province. An executing plan issues its divisions
/// orders every day (fronts are spread along the border as it moves); a
/// paused one keeps them where they are without giving up command of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ArmyPlan {
    pub kind: PlanKind,
    /// The enemy a front plan holds against.
    pub enemy: u16,
    /// The province a move plan marches to.
    pub target: u32,
    pub executing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum PlanKind {
    /// Hold and push the border with `enemy` (the default once a general has
    /// an army to command).
    #[default]
    Front,
    /// March to and hold `target`.
    Move,
}

/// One operative.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Operative {
    /// The slot it fills (0 = the base slot, 1 = from the slot upgrade).
    pub slot: u8,
    pub days_left: u16,
    pub ready: bool,
    /// Held by this country's counter-intelligence: `days_left` counts down
    /// the captivity instead of the training.
    pub captured: Option<u16>,
    /// The `OperativeId` of its named identity in `World::recruitment`; `None` for an
    /// anonymous operative (recruited into an empty slot, or loaded from a save before v110).
    pub identity: Option<u64>,
}

/// An operation in preparation against a target country.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RunningOperation {
    /// Index into `IntelData::operations`.
    pub def: u16,
    pub target: u16,
    pub days_left: u32,
    pub operatives: Vec<u8>,
}

/// A player's army: a named group of divisions under one commander, with an
/// optional plan. Ids are stable across saves.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Army {
    pub id: u32,
    pub owner: u16,
    pub name: String,
    /// The character in command (an index into `CharacterData`), if any.
    pub general: Option<u32>,
    /// Member divisions, by division id.
    pub divisions: Vec<u32>,
    pub plan: Option<ArmyPlan>,
    /// Player ordered field exercise; an executing combat plan cancels it.
    pub exercising: bool,
}

impl Army {
    /// The army's attack bonus in per mille, from its commander's skill
    /// (the base plus the points earned in `progress`).
    pub fn attack_bonus(&self, characters: &CharacterData, progress: &[LeaderProgress]) -> i16 {
        self.general
            .and_then(|g| characters.characters.get(g as usize).and_then(|c| c.leader.as_ref()).map(|l| (g, l)))
            .map_or(0, |(g, l)| skill_attack_bonus(l.attack_skill.saturating_add(leader_extra(progress, g)[0])))
    }

    /// Its defence bonus, likewise.
    pub fn defense_bonus(&self, characters: &CharacterData, progress: &[LeaderProgress]) -> i16 {
        self.general
            .and_then(|g| characters.characters.get(g as usize).and_then(|c| c.leader.as_ref()).map(|l| (g, l)))
            .map_or(0, |(g, l)| skill_defense_bonus(l.defense_skill.saturating_add(leader_extra(progress, g)[1])))
    }
}

/// What a commander has earned in the field: experience toward the next level
/// (hundredths) and the stat points (attack, defence, planning, logistics)
/// gained on top of the character file's, by level ups.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct LeaderProgress {
    /// Index into `CharacterData::characters`.
    pub character: u32,
    pub xp: i32,
    pub ups: u8,
    pub extra: [u8; 4],
}

/// The extra stat points of `character` (attack, defence, planning, logistics).
pub fn leader_extra(progress: &[LeaderProgress], character: u32) -> [u8; 4] {
    progress.iter().find(|p| p.character == character).map_or([0; 4], |p| p.extra)
}

/// An army group: several armies under one field marshal (vanilla 集团军).
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ArmyGroup {
    pub id: u32,
    pub owner: u16,
    pub name: String,
    /// The field marshal in command (an index into `CharacterData`), if any.
    pub marshal: Option<u32>,
    /// Member armies, by army id.
    pub armies: Vec<u32>,
}

/// Output of one resource in one state cut by resistance sabotage until `until`.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ResourceSabotage {
    pub state: u32,
    /// Index into `res::NAMES`.
    pub res: u8,
    /// Units of output lost.
    pub amount: i16,
    pub until: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Fleet {
    pub id: u32,
    pub owner: u16,
    pub base_prov: u32,
    pub target_zone: Option<u16>,
    pub mission: NavalMission,
    pub capitals: u32,
    pub screens: u32,
    pub submarines: u32,
    pub mission_efficiency: u8,
}

serde_saveable!(Fleet);

/// The sim's aircraft kind for an airframe equipment id, as the history air wings count them
/// (`history_oob::count_aircraft`): small airframes are fighters, CAS and medium (tactical)
/// airframes ground attack, heavy fighters fighters, large airframes strategic bombers. Naval
/// bombers have no kind.
pub fn plane_kind(id: &str) -> Option<EquipmentType> {
    let id = id.strip_prefix("cv_").unwrap_or(id);
    if id.contains("scout_plane") {
        Some(EquipmentType::Scout)
    } else if id.contains("naval_bomber") {
        None
    } else if id.starts_with("small_plane_cas_airframe") || id.starts_with("medium_plane_airframe") || id.starts_with("CAS_equipment") {
        Some(EquipmentType::Cas)
    } else if id.starts_with("small_plane_airframe")
        || id.starts_with("medium_plane_fighter_airframe")
        || id.starts_with("fighter_equipment")
        || id.starts_with("heavy_fighter_equipment")
    {
        Some(EquipmentType::Fighter)
    } else if id.starts_with("large_plane_airframe") || id.starts_with("strat_bomber_equipment") {
        Some(EquipmentType::Bomber)
    } else if id.starts_with("transport_plane") {
        Some(EquipmentType::Transport)
    } else {
        None
    }
}

/// Aircraft and ships a country owns that are not in a wing or fleet.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Reserves {
    pub fighters: i32,
    pub cas: i32,
    pub bombers: i32,
    pub transports: i32,
    pub scouts: i32,
    pub ships: i32,
    pub submarines: i32,
}

/// Removes up to `n` planes from `wings`, in order.
pub fn take_planes<'a>(wings: impl Iterator<Item = &'a mut AirWing>, mut n: u32) {
    for w in wings {
        let take = n.min(w.count);
        w.count -= take;
        n -= take;
    }
}

/// States of `World::decision_state`.
pub mod decision_state {
    pub const READY: u8 = 0;
    pub const UNAVAILABLE: u8 = 1;
    pub const NO_POWER: u8 = 2;
    pub const ACTIVE: u8 = 3;
    pub const COOLDOWN: u8 = 4;
}

/// Flags of `World::diplo_status`.
pub mod diplo {
    pub const WAR: u8 = 1;
    pub const ALLY: u8 = 2;
    pub const WARGOAL: u8 = 4;
    pub const JUSTIFYING: u8 = 8;
    pub const TRUCE: u8 = 16;
    pub const CAN_JUSTIFY: u8 = 32;
    pub const CAN_DECLARE: u8 = 64;
}

/// An ongoing battle (see `World::battles`).
#[derive(Debug, Clone, Copy)]
pub struct Battle {
    pub province: u32,
    /// The attacking province with the most strength.
    pub from: u32,
    pub attacker: u16,
    pub defender: u16,
    /// Attack progress toward taking the province, 0..=1000.
    pub progress: u16,
}

#[derive(Clone)]
pub struct State {
    /// Source coal, read by tests only. Not feature-gated: Core builds this struct, and its
    /// `cfg` need not match this crate's.
    pub coal: i32,
    /// The game's state id (`history/states`).
    pub id: u32,
    pub category: String,
    /// State-level impassable flag loaded from `history/states`.
    pub impassable: bool,
    pub capital: u32,
    pub provinces: Vec<u32>,
    /// The countries that hold a core on this state at the scenario start.
    pub cores: Vec<u16>,
    pub infra: i32,
    pub manpower: i64,
    /// Starting factories; the live counts are `World::state_civ` / `state_mil`.
    pub civ: i32,
    pub mil: i32,
    pub dockyards: i32,
    pub extra_slots: i32,
    pub resources: [i32; res::N],
    pub synthetic_refinery: i32,
    pub air_base: u8,
}

pub fn build_state_neighbors(map: &MapData, states: &[State], land: &[bool]) -> Vec<Vec<aoww_types::StateId>> {
    let mut state_by_province = vec![aoww_types::StateId::NONE; map.num_provinces()];
    for (state_index, state) in states.iter().enumerate() {
        let id = aoww_types::StateId(aoww_types::cast::to_u32(state_index));
        for &province in &state.provinces {
            if let Some(index) = state_by_province.get_mut(province as usize) {
                *index = id;
            }
        }
    }

    let mut neighbors = vec![Vec::new(); states.len()];
    for (province, &from) in state_by_province.iter().enumerate() {
        if from.is_none() || land.get(province).copied() != Some(true) {
            continue;
        }
        for &other_province in map.neighbors(province) {
            let other_province = other_province as usize;
            let to = state_by_province.get(other_province).copied().unwrap_or(aoww_types::StateId::NONE);
            if !to.is_none()
                && to != from
                && land.get(other_province).copied() == Some(true)
                && let Some(list) = neighbors.get_mut(from.index())
            {
                list.push(to);
            }
        }
    }
    for adjacent in &mut neighbors {
        adjacent.sort_unstable();
        adjacent.dedup();
    }
    neighbors
}

pub fn resistance_after_daily_change(current: i32, target: i32, growth: i32, decay: i32, reenable_target: i32) -> i32 {
    if current == 0 && target <= reenable_target {
        return 0;
    }
    if current < target {
        (current + (target - current).min(growth)).clamp(0, 10_000)
    } else {
        (current - (current - target).min(decay)).clamp(0, 10_000)
    }
}

/// Base shared building slots granted by a state's category (common/state_category/*.txt).
pub fn category_slots(category: &str) -> i32 {
    match category {
        "megalopolis" => 12,
        "metropolis" => 10,
        "large_city" => 8,
        "city" => 6,
        "large_town" => 5,
        "town" => 4,
        "large_island" => 3,
        "rural" => 2,
        "pastoral" | "small_island" => 1,
        _ => 0,
    }
}

/// A division in training (the deployment queue): manpower is taken when
/// training starts, equipment is drawn from the stockpile as it trains, and
/// it deploys when both the training time is over and it is fully equipped.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Training {
    pub template_id: u8,
    pub days_left: u16,
    /// This conveyor's own supply priority (low/normal/high). Unlike the
    /// template priority, changing it does not reorder field reinforcements.
    pub priority: u8,
    /// Preferred state for deployment, or `u32::MAX` for automatic placement.
    pub deploy_state: u32,
    /// Manpower has been taken and training has started.
    pub started: bool,
    /// The queue owner's frozen exile veteran payment pool, independent of later politics.
    pub veteran_manpower: bool,
    /// Equipment drawn so far, per `EquipmentType` slot.
    pub equipment: [i64; KINDS],
    pub named_equipment: aoww_logistics::lots::EquipmentLots,
    /// A colonial division: the subject that pays part of its manpower, and how much it paid when
    /// training started (refunded to it if the run is cancelled).
    pub colonial_from: Option<u16>,
    pub subject_manpower: i64,
}

impl Training {
    /// One editable conveyor must use the same template, priority, deployment
    /// location and manpower source. Training progress may differ within it.
    pub fn same_run(&self, other: &Self) -> bool {
        self.template_id == other.template_id
            && self.priority == other.priority
            && self.deploy_state == other.deploy_state
            && self.colonial_from == other.colonial_from
            && self.veteran_manpower == other.veteran_manpower
    }
}

impl Saveable for Training {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.template_id);
        b.num(&mut self.days_left);
        b.boolean(&mut self.started);
        b.kit(&mut self.equipment);
        b.num(&mut self.priority);
        b.num(&mut self.deploy_state);
        b.item(&mut self.named_equipment);
        b.item(&mut self.colonial_from);
        b.num(&mut self.subject_manpower);
        #[cfg(feature = "layout-proofs")]
        let start = b.schema_position();
        b.boolean(&mut self.veteran_manpower);
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(start, "training veteran manpower source");
    }
}

/// One country's intelligence agency and everything attached to it.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Agency {
    /// Index into `IntelData::agencies`.
    pub def: u16,
    /// Days spent creating it, up to NOperatives.AGENCY_CREATION_DAYS.
    pub creation_days: u16,
    /// The agency exists once creation finished.
    pub created: bool,
    /// Finished levels per upgrade (index into `IntelData::upgrades`, levels).
    pub upgrades: Vec<(u16, u8)>,
    /// The upgrade currently being built (its index), with days done.
    pub building: Option<(u16, u16)>,
    /// Recruited operatives, then idle or on a mission.
    pub operatives: Vec<Operative>,
    /// Intel network strength per country targeted (0..=100).
    pub networks: Vec<(u16, u16)>,
    /// Operations in preparation.
    pub operations: Vec<RunningOperation>,
    /// Operation tokens held (`token_resistance_contacts`, ...).
    pub tokens: Vec<String>,
    /// Collaboration built in each target country, in thousandths (0..=1000).
    pub collaboration: Vec<(u16, u16)>,
    /// How much of each target's cipher is broken, in thousandths.
    pub decryption: Vec<(u16, u16)>,
    pub ciphers: Vec<crate::state::cryptology::CipherProgress>,
}

impl Agency {
    /// Adds to a per-target thousandths table, capped at 1.0.
    pub fn add_ratio(table: &mut Vec<(u16, u16)>, target: u16, ratio: f32) {
        let add = aoww_types::cast::f32_to_u16((ratio * 1000.0).round().max(0.0));
        match table.iter_mut().find(|(t, _)| *t == target) {
            Some((_, v)) => *v = (*v + add).min(1000),
            None => table.push((target, add.min(1000))),
        }
    }
}

serde_saveable!(Agency);

/// A drawn battle plan (see `sim/battle_plan.rs`).
#[derive(Debug, Clone, Default)]
pub struct BattlePlan {
    pub id: u32,
    pub owner: u16,
    /// Front and fallback lines hold; offensive lines and spearheads advance.
    pub kind: crate::state::battle_plan::LineKind,
    /// The provinces of the line, in drawing order.
    pub path: Vec<u32>,
    /// No longer used (kept in the save format).
    pub target: Option<u32>,
    /// The line an advance hangs off (a front line, or the advance before it).
    pub parent: Option<u32>,
    /// The assigned divisions, by division id; only front and fallback lines
    /// hold any.
    pub divisions: Vec<u32>,
    /// Being executed: a front line deploys its divisions, an advance runs.
    pub active: bool,
}

impl BattlePlan {
    /// Whether this line advances into enemy land.
    pub fn offence(&self) -> bool {
        self.kind.is_advance()
    }
}

impl Saveable for BattlePlan {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.num(&mut self.owner);
        b.vec(&mut self.path);
        b.vec(&mut self.divisions);
        b.item(&mut self.target);
        let mut code = self.kind.code();
        b.num(&mut code);
        self.kind = crate::state::battle_plan::LineKind::from_code(code);
        b.item(&mut self.parent);
        b.boolean(&mut self.active);
    }
}
