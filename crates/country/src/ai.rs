//! Pure country AI construction, spoils sharing, war scoring, and tension models.

use crate::politics::Ideology;
use aoww_save::{Bin, Saveable, cast};

pub const TRUCE_CHECK_DAYS: u32 = 60;

pub const CIV_FACTORY_COST: i64 = 10_800;
pub const MIL_FACTORY_COST: i64 = 7_200;
pub const MAX_FACTORIES_PER_STATE: i32 = 20;
/// Share of civilian factories producing consumer goods, per mille, for
/// countries whose ideas set no economy law.
pub const CONSUMER_GOODS: i64 = 300;
pub const WAR_EVAL_DAYS: u32 = 7;
/// Minimum days between two wars a country starts.
pub const WAR_COOLDOWN_DAYS: u32 = 120;
/// Attacker power must exceed the defender's (with allies) by this, per mille.
pub const ATTACK_RATIO: i64 = 1_800;
pub const GUARANTEE_TENSION: i32 = 350;
/// World tension (of 1000) a war declared on a country in a civil war adds on top of the usual.
pub const CIVIL_WAR_INTERVENTION_TENSION: i32 = 30;
/// Map pixels: guarantors only defend countries this close to their capital.
pub const GUARANTEE_RANGE: f32 = 900.0;
/// Power per military factory, in the same unit as one full-strength division (1000).
pub const FACTORY_POWER: i64 = 800;
/// Justifying a war goal: political power (hundredths), days, and world
/// tension (per mille) it adds when started.
pub const JUSTIFY_PP: i32 = 5_000;
pub const JUSTIFY_DAYS: u32 = 120;
pub const JUSTIFY_TENSION_MAJOR: i32 = 15;
pub const JUSTIFY_TENSION_MINOR: i32 = 3;

/// `Project::province` of a factory project that converts a factory of the other kind in the
/// state instead of using a free building slot.
pub const CONVERT_PROVINCE: u32 = u32::MAX;

/// Share of the cost of the new factory that converting one costs (engine rule).
pub const CONVERSION_COST_SHARE: f64 = 0.5;

/// Civilian factories a project can use at most (as in the game).
pub const MAX_FACTORIES_PER_PROJECT: i64 = 15;

/// Territory `country` has taken; a country outside the table has taken nothing.
fn taken_of(taken: &[u32], country: u16) -> u32 {
    taken.get(country as usize).copied().unwrap_or(0)
}

/// Split integer spoils among `enemies` proportionally to `taken`, assigning exact remainder to `winner`.
pub fn train_spoils_shares(stock: i64, enemies: &[u16], taken: &[u32], winner: u16) -> Vec<(u16, i64)> {
    let total: i128 = enemies.iter().map(|&e| taken_of(taken, e) as i128).sum();
    let denominator = if total > 0 { total } else { enemies.len() as i128 };
    if denominator == 0 {
        return Vec::new();
    }
    let mut shares: Vec<_> = enemies
        .iter()
        .map(|&e| {
            let weight = if total > 0 { taken_of(taken, e) as i128 } else { 1 };
            (e, cast::to_i64(i128::from(stock) * weight / denominator))
        })
        .collect();
    let given: i64 = shares.iter().map(|(_, n)| *n).sum();
    if let Some((_, share)) = shares.iter_mut().find(|(e, _)| *e == winner) {
        *share += stock - given;
    }
    shares
}

/// Factories each queued project receives today (greedy order, capped per project).
pub fn build_queue_allocation(mut free_factories: i64, queue_len: usize) -> Vec<i64> {
    (0..queue_len)
        .map(|_| {
            let allocated = free_factories.min(MAX_FACTORIES_PER_PROJECT);
            free_factories -= allocated;
            allocated
        })
        .collect()
}

/// Inputs for [`war_candidate_score`].
#[derive(Clone, Copy, Debug)]
pub struct WarCandidateInput {
    pub mine: i64,
    pub defender_power: i64,
    pub badass: f64,
    pub defender_wars: usize,
    pub guarded_power: i64,
    pub same_ideology: bool,
    pub ideology: Ideology,
    pub eager: f64,
    pub world_tension: i32,
}

/// Evaluate AI willingness score for starting a war against a neighbor.
pub fn war_candidate_score(input: WarCandidateInput) -> Option<i64> {
    let WarCandidateInput { mine, defender_power, badass, defender_wars, guarded_power, same_ideology, ideology, eager, world_tension } =
        input;
    let own = cast::f64_to_i64(defender_power as f64 * (1.0 + badass).max(0.1)) * 2 / (2 + cast::to_i64(defender_wars));
    let ratio = mine * 1000 / (own + guarded_power).max(1);
    if ratio < ATTACK_RATIO {
        return None;
    }
    let aggression = cast::f64_to_i64((ideology.aggression() as f64 * (1.0 + eager).max(0.0)).round());
    let score = aggression * ratio / 1000 * if same_ideology { 150 } else { 1000 } / 1000 * (500 + i64::from(world_tension)) / 1000;
    (score >= 1000).then_some(score)
}

/// Days required to justify a war goal given owner, target, and major-war modifiers.
pub fn justify_duration_days(own: f64, against: f64, major: f64) -> u32 {
    cast::f64_to_u32((f64::from(JUSTIFY_DAYS) * (1.0 + own + against + major).max(0.0)).round().max(1.0))
}

/// Deterministic daily hash deciding whether a hesitant AI calls an ally into war.
pub fn ai_calls_ally(day: u32, caller: u16, ally: u16, desire_factor_percent: f64) -> bool {
    let factor = desire_factor_percent / 100.0;
    if factor >= 0.0 {
        return true;
    }
    aoww_types::rng::chance(
        aoww_types::rng::Stream::AiCallAlly,
        &[u64::from(day), u64::from(caller), u64::from(ally)],
        (1.0 + factor).max(0.0),
    )
}

/// World tension added when a guarantor joins a war.
pub fn guarantee_join_tension(factor: f64) -> i32 {
    cast::f64_to_i32((20.0 * (1.0 + factor).max(0.0)).round())
}

/// World tension added by declaring war with defender resistance modifier.
pub fn declare_war_tension(base: i32, factor: f64) -> i32 {
    cast::f64_to_i32((f64::from(base) * (1.0 + factor).max(0.0)).round())
}

/// World tension added when starting a war goal justification.
pub fn justify_tension(base: i32, own: f64, against: f64) -> i32 {
    let factor = own + against;
    cast::f64_to_i32((f64::from(base) * (1.0 + factor).max(0.0)).round())
}

/// Snapshot of a state's buildable room for AI factory selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateBuildSlot {
    pub state: u32,
    pub free_slots: i32,
    pub has_core: bool,
    pub infra: i32,
}

/// Whether AI treats the strategic situation as threatened for factory/fort prioritization.
pub fn is_ai_threatened(at_war: bool, world_tension: i32, ideology: Ideology) -> bool {
    at_war || world_tension >= 500 || (matches!(ideology, Ideology::Fascism | Ideology::Communism) && world_tension >= 250)
}

/// Picks the best state with free slots (`(has_core, infra, Reverse(state))`) and factory kind (`CivilFactory` vs `MilitaryFactory`), decrementing its `free_slots` on success.
pub fn pick_factory_slot_and_kind(
    slots: &mut [StateBuildSlot],
    threatened: bool,
    civ: i64,
    mil: i64,
    queued_civ: i64,
    queued_mil: i64,
) -> Option<(u32, BuildingKind)> {
    let slot = slots.iter_mut().filter(|s| s.free_slots > 0).max_by_key(|s| (s.has_core, s.infra, std::cmp::Reverse(s.state)))?;
    let military = threatened || civ + queued_civ >= 2 * (mil + queued_mil).max(1) + 10;
    let kind = if military { BuildingKind::MilitaryFactory } else { BuildingKind::CivilFactory };
    slot.free_slots -= 1;
    Some((slot.state, kind))
}

/// A building kind the construction queue can raise. Costs and icon frames
/// come from `common/buildings/00_buildings.txt` (`base_cost` is already in
/// the engine's construction points: the vanilla civil factory costs 10800,
/// the military factory 7200). `tests::building_costs_match_the_game_data`
/// keeps these in step with the installed data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum BuildingKind {
    #[default]
    CivilFactory,
    MilitaryFactory,
    Dockyard,
    AirBase,
    Refinery,
    /// State-level: every province of the state gains a level of infra (max 5).
    Infrastructure,
    /// Province-level: one level of land fort (max 10). Building in a damaged
    /// province is how forts are repaired.
    LandFort,
    /// Province-level: one level of coastal fort (max 10).
    CoastalFort,
    /// One railway segment between adjacent land provinces (max from NSupply).
    Railway,
    /// State-level static anti-air; levels and defense are building data.
    AntiAir,
    /// State-level radar; technology unlocks its available level cap.
    Radar,
    LandFacility,
    AirFacility,
    NavalFacility,
    NuclearFacility,
    NuclearReactor,
    HeavyWaterReactor,
    CommercialReactor,
    NavalBase,
    SupplyHub,
    RocketSite,
    EnergyInfrastructure,
    IndustrialInfrastructure,
}

impl BuildingKind {
    /// The kind a vanilla building id names, if the construction queue can raise it.
    pub fn from_vanilla_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().chain([Self::AntiAir, Self::Radar]).find(|k| k.vanilla_id() == id)
    }

    /// The vanilla building id it comes from.
    pub fn vanilla_id(self) -> &'static str {
        match self {
            BuildingKind::CivilFactory => "industrial_complex",
            BuildingKind::MilitaryFactory => "arms_factory",
            BuildingKind::Dockyard => "dockyard",
            BuildingKind::AirBase => "air_base",
            BuildingKind::Refinery => "synthetic_refinery",
            BuildingKind::Infrastructure => "infrastructure",
            BuildingKind::LandFort => "bunker",
            BuildingKind::CoastalFort => "coastal_bunker",
            BuildingKind::Railway => "rail_way",
            BuildingKind::AntiAir => "anti_air_building",
            BuildingKind::Radar => "radar_station",
            BuildingKind::LandFacility => "land_facility",
            BuildingKind::AirFacility => "air_facility",
            BuildingKind::NavalFacility => "naval_facility",
            BuildingKind::NuclearFacility => "nuclear_facility",
            BuildingKind::NuclearReactor => "nuclear_reactor",
            BuildingKind::HeavyWaterReactor => "nuclear_reactor_heavy_water",
            BuildingKind::CommercialReactor => "commercial_nuclear_reactor",
            BuildingKind::NavalBase => "naval_base",
            BuildingKind::SupplyHub => "supply_node",
            BuildingKind::RocketSite => "rocket_site",
            BuildingKind::EnergyInfrastructure => "energy_infrastructure",
            BuildingKind::IndustrialInfrastructure => "industrial_infrastructure",
        }
    }

    /// Construction points to finish one.
    pub fn cost(self) -> i64 {
        match self {
            BuildingKind::CivilFactory => CIV_FACTORY_COST,
            BuildingKind::MilitaryFactory => MIL_FACTORY_COST,
            BuildingKind::Dockyard => 6_400,
            BuildingKind::AirBase => 1_250,
            BuildingKind::Refinery => 14_500,
            BuildingKind::Infrastructure => 6_000,
            BuildingKind::LandFort => 500,
            BuildingKind::CoastalFort => 500,
            BuildingKind::Railway => 170,
            BuildingKind::AntiAir => 2_500,
            BuildingKind::Radar => 3_375,
            BuildingKind::LandFacility | BuildingKind::AirFacility | BuildingKind::NavalFacility => 10_000,
            BuildingKind::NuclearFacility => 15_000,
            BuildingKind::NuclearReactor => 30_000,
            BuildingKind::HeavyWaterReactor => 25_000,
            BuildingKind::CommercialReactor => 35_000,
            BuildingKind::NavalBase => 5_000,
            BuildingKind::SupplyHub => 20_000,
            BuildingKind::RocketSite => 6_400,
            BuildingKind::EnergyInfrastructure => 12_000,
            BuildingKind::IndustrialInfrastructure => 12_000,
        }
    }

    /// Frame of `GFX_buildings_strip` (`icon_frame` in the game's data).
    pub fn icon_frame(self) -> u32 {
        match self {
            BuildingKind::CivilFactory => 1,
            BuildingKind::MilitaryFactory => 2,
            BuildingKind::Dockyard => 4,
            BuildingKind::AirBase => 5,
            BuildingKind::Refinery => 10,
            BuildingKind::Infrastructure => 3,
            BuildingKind::LandFort => 7,
            BuildingKind::CoastalFort => 8,
            BuildingKind::Railway => 16,
            BuildingKind::AntiAir => 9,
            BuildingKind::Radar => 11,
            BuildingKind::LandFacility => 19,
            BuildingKind::AirFacility => 17,
            BuildingKind::NavalFacility => 18,
            BuildingKind::NuclearFacility => 20,
            BuildingKind::NuclearReactor | BuildingKind::HeavyWaterReactor => 13,
            BuildingKind::CommercialReactor => 27,
            BuildingKind::NavalBase => 6,
            BuildingKind::SupplyHub => 15,
            BuildingKind::RocketSite => 12,
            BuildingKind::EnergyInfrastructure => 30,
            BuildingKind::IndustrialInfrastructure => 31,
        }
    }

    /// Whether the building takes one of a state's building slots (as in the
    /// game: factories, dockyards, air bases and refineries do; forts and
    /// infrastructure do not).
    pub fn takes_slot(self) -> bool {
        matches!(
            self,
            BuildingKind::CivilFactory
                | BuildingKind::MilitaryFactory
                | BuildingKind::Dockyard
                | BuildingKind::AirBase
                | BuildingKind::Refinery
                | BuildingKind::RocketSite
                | BuildingKind::EnergyInfrastructure
                | BuildingKind::IndustrialInfrastructure
        ) || self.reactor_index().is_some()
    }

    /// Whether it is built in one province (else in a whole state).
    pub fn is_provincial(self) -> bool {
        matches!(
            self,
            BuildingKind::LandFort | BuildingKind::CoastalFort | BuildingKind::Railway | BuildingKind::NavalBase | BuildingKind::SupplyHub
        ) || self.is_facility()
    }

    pub fn is_facility(self) -> bool {
        matches!(self, Self::LandFacility | Self::AirFacility | Self::NavalFacility | Self::NuclearFacility)
    }

    pub fn facility_from_id(id: &str) -> Option<Self> {
        match id {
            "land_facility" => Some(Self::LandFacility),
            "air_facility" => Some(Self::AirFacility),
            "naval_facility" => Some(Self::NavalFacility),
            "nuclear_facility" => Some(Self::NuclearFacility),
            _ => None,
        }
    }

    pub const REACTORS: [Self; 3] = [Self::NuclearReactor, Self::HeavyWaterReactor, Self::CommercialReactor];

    pub fn reactor_index(self) -> Option<u8> {
        Self::REACTORS.iter().position(|&kind| kind == self).map(cast::to_u8)
    }

    pub fn reactor_from_id(id: &str) -> Option<Self> {
        Self::REACTORS.into_iter().find(|kind| kind.vanilla_id() == id)
    }

    /// Every kind, in the picker's order.
    pub const ALL: [BuildingKind; 21] = [
        BuildingKind::CivilFactory,
        BuildingKind::MilitaryFactory,
        BuildingKind::Dockyard,
        BuildingKind::AirBase,
        BuildingKind::Refinery,
        BuildingKind::Infrastructure,
        BuildingKind::LandFort,
        BuildingKind::CoastalFort,
        BuildingKind::Railway,
        BuildingKind::NavalBase,
        BuildingKind::SupplyHub,
        BuildingKind::LandFacility,
        BuildingKind::AirFacility,
        BuildingKind::NavalFacility,
        BuildingKind::NuclearFacility,
        BuildingKind::NuclearReactor,
        BuildingKind::HeavyWaterReactor,
        BuildingKind::CommercialReactor,
        BuildingKind::RocketSite,
        BuildingKind::EnergyInfrastructure,
        BuildingKind::IndustrialInfrastructure,
    ];
}

/// A building project in a player's construction queue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Project {
    pub state: u32,
    /// The province for provincial kinds; unused (0) otherwise.
    pub province: u32,
    /// Railway only: the other endpoint of this adjacent segment.
    pub target_province: u32,
    /// Railway only: the level used for its escalating construction cost.
    pub rail_level: u8,
    pub kind: BuildingKind,
    /// Restore one damaged level without consuming another building slot.
    pub repair: bool,
    /// Construction points put in so far.
    pub progress: i64,
}

impl Project {
    /// Whether this is a conversion between civilian and military factories (see `CONVERT_PROVINCE`).
    pub fn is_conversion(&self) -> bool {
        self.province == CONVERT_PROVINCE && matches!(self.kind, BuildingKind::CivilFactory | BuildingKind::MilitaryFactory)
    }

    pub fn cost(&self) -> i64 {
        if self.is_conversion() {
            return cast::f64_to_i64((self.kind.cost() as f64 * CONVERSION_COST_SHARE).round()).max(1);
        }
        let cost = if self.kind == BuildingKind::Railway {
            self.kind.cost() + 130 * i64::from(self.rail_level.saturating_sub(1))
        } else {
            self.kind.cost()
        };
        if self.repair { (cost / 2).max(1) } else { cost }
    }
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Construction {
    /// Construction points put into the current project.
    pub progress: i64,
    /// (state index, kind) being built.
    pub target: Option<(u32, BuildingKind)>,
    /// Day of the country's last war declaration, if any.
    pub last_war: Option<u32>,
}

#[derive(Clone, Debug)]
#[allow(clippy::enum_variant_names)]
pub enum Event {
    War {
        attacker: u16,
        defender: u16,
        day: u32,
    },
    /// A country started justifying a war goal against `target`.
    Justify {
        country: u16,
        target: u16,
        day: u32,
    },
    /// A guarantor entering an existing war against `attacker`.
    Guarantee {
        guarantor: u16,
        attacker: u16,
        defender: u16,
        day: u32,
    },
    /// An ally joining a war via faction or puppet obligation.
    CallToArms {
        caller: u16,
        ally: u16,
        enemy: u16,
        day: u32,
    },
    Capitulation {
        country: u16,
        annexed_by: u16,
        day: u32,
    },
    /// A stalemated war ended with both sides returning what they occupied.
    Peace {
        a: u16,
        b: u16,
        day: u32,
    },
    /// A national focus completed (index in the country's tree).
    Focus {
        country: u16,
        focus: u16,
        day: u32,
        id: Option<String>,
    },
    /// A technology completed (index in TechData.techs).
    Tech {
        country: u16,
        tech: u16,
        day: u32,
    },
    /// An event answered (the option taken, by index).
    EventAnswered {
        country: u16,
        event: u32,
        option: u16,
        day: u32,
    },
}

impl Default for Event {
    fn default() -> Self {
        Event::War { attacker: 0, defender: 0, day: 0 }
    }
}

macro_rules! impl_serde_saveable {
    ($($t:ty),+ $(,)?) => {
        $(impl Saveable for $t {
            fn state(&mut self, b: &mut Bin) { b.serde_inline(self) }
        })+
    };
}

impl_serde_saveable!(BuildingKind, Project, Construction, WarRecord);

impl Saveable for Event {
    fn state(&mut self, b: &mut Bin) {
        let mut tag = if b.writing() {
            match self {
                Event::War { .. } => 0,
                Event::Justify { .. } => 1,
                Event::Guarantee { .. } => 2,
                Event::CallToArms { .. } => 3,
                Event::Capitulation { .. } => 4,
                Event::Peace { .. } => 5,
                Event::Focus { .. } => 6,
                Event::Tech { .. } => 7,
                Event::EventAnswered { .. } => 8,
            }
        } else {
            0
        };
        b.num(&mut tag);
        if b.writing() {
            match self {
                Event::War { attacker, defender, day } => {
                    b.num(attacker);
                    b.num(defender);
                    b.num(day);
                }
                Event::Justify { country, target, day } => {
                    b.num(country);
                    b.num(target);
                    b.num(day);
                }
                Event::Guarantee { guarantor, attacker, defender, day } => {
                    b.num(guarantor);
                    b.num(attacker);
                    b.num(defender);
                    b.num(day);
                }
                Event::CallToArms { caller, ally, enemy, day } => {
                    b.num(caller);
                    b.num(ally);
                    b.num(enemy);
                    b.num(day);
                }
                Event::Capitulation { country, annexed_by, day } => {
                    b.num(country);
                    b.num(annexed_by);
                    b.num(day);
                }
                Event::Peace { a, b: other, day } => {
                    b.num(a);
                    b.num(other);
                    b.num(day);
                }
                Event::Focus { country, focus, day, id } => {
                    b.num(country);
                    b.num(focus);
                    b.num(day);
                    b.item(id);
                }
                Event::Tech { country, tech, day } => {
                    b.num(country);
                    b.num(tech);
                    b.num(day);
                }
                Event::EventAnswered { country, event, option, day } => {
                    b.num(country);
                    b.num(event);
                    b.num(option);
                    b.num(day);
                }
            }
        } else {
            let (mut u0, mut u1, mut u2) = (0u16, 0u16, 0u32);
            *self = match tag {
                0 => {
                    b.num(&mut u0);
                    b.num(&mut u1);
                    b.num(&mut u2);
                    Event::War { attacker: u0, defender: u1, day: u2 }
                }
                1 => {
                    b.num(&mut u0);
                    b.num(&mut u1);
                    b.num(&mut u2);
                    Event::Justify { country: u0, target: u1, day: u2 }
                }
                // `Guarantee` and `CallToArms` write two u16s, then `defender`/
                // `enemy` (u16), then `day` (u32): read the widths in that order.
                2 => {
                    b.num(&mut u0);
                    b.num(&mut u1);
                    let mut u3 = 0u16;
                    b.num(&mut u3);
                    b.num(&mut u2);
                    Event::Guarantee { guarantor: u0, attacker: u1, defender: u3, day: u2 }
                }
                3 => {
                    b.num(&mut u0);
                    b.num(&mut u1);
                    let mut u3 = 0u16;
                    b.num(&mut u3);
                    b.num(&mut u2);
                    Event::CallToArms { caller: u0, ally: u1, enemy: u3, day: u2 }
                }
                4 => {
                    b.num(&mut u0);
                    b.num(&mut u1);
                    b.num(&mut u2);
                    Event::Capitulation { country: u0, annexed_by: u1, day: u2 }
                }
                5 => {
                    b.num(&mut u0);
                    b.num(&mut u1);
                    b.num(&mut u2);
                    Event::Peace { a: u0, b: u1, day: u2 }
                }
                6 => {
                    b.num(&mut u0);
                    b.num(&mut u1);
                    b.num(&mut u2);
                    let mut id = None;
                    b.item(&mut id);
                    Event::Focus { country: u0, focus: u1, day: u2, id }
                }
                7 => {
                    b.num(&mut u0);
                    b.num(&mut u1);
                    b.num(&mut u2);
                    Event::Tech { country: u0, tech: u1, day: u2 }
                }
                8 => {
                    b.num(&mut u0);
                    let mut e = 0u32;
                    let mut o = 0u16;
                    b.num(&mut e);
                    b.num(&mut o);
                    b.num(&mut u2);
                    Event::EventAnswered { country: u0, event: e, option: o, day: u2 }
                }
                _ => {
                    b.fail("存档损坏：未知事件类型");
                    return;
                }
            };
        }
    }
}

/// One running war, for detecting stalemates.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct WarRecord {
    pub a: u16,
    pub b: u16,
    pub since: u32,
    /// Provinces of `b` held by `a` minus provinces of `a` held by `b`, at the last check.
    pub balance: i32,
}

/// Deterministic proportional spoils distributor for capitulation stockpiles.
pub struct CapitulationSpoilsDistributor<'a> {
    enemies: &'a [u16],
    taken: &'a [u32],
    winner: u16,
    total_taken: i64,
    total_weight: i64,
}

impl<'a> CapitulationSpoilsDistributor<'a> {
    pub fn new(enemies: &'a [u16], taken: &'a [u32], winner: u16) -> Self {
        let total_taken: i64 = enemies.iter().map(|&e| i64::from(taken_of(taken, e))).sum();
        let total_weight = if total_taken > 0 { total_taken } else { cast::to_i64(enemies.len()) };
        Self { enemies, taken, winner, total_taken, total_weight }
    }

    fn weight(&self, enemy: u16) -> i64 {
        if self.total_taken > 0 { taken_of(self.taken, enemy) as i64 } else { 1 }
    }

    pub fn split(&self, stock: i64, enemy: u16) -> i64 {
        let share = stock * self.weight(enemy) / self.total_weight;
        if enemy == self.winner {
            let given: i64 = self.enemies.iter().map(|&o| stock * self.weight(o) / self.total_weight).sum();
            share + stock - given
        } else {
            share
        }
    }
}

#[cfg(test)]
#[path = "ai_unit_tests.rs"]
mod tests;
