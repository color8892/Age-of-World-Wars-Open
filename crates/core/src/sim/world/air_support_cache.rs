//! Batch-local aircraft support projections. Inputs retain wing order and exact
//! reach/payload/night bits; stored mission efficiency is never reassessed.
#[cfg(feature = "test-support")]
use super::aircraft_designs::AircraftBatchReach;
#[cfg(feature = "test-support")]
use super::{AirMission, AirWing, AirWingType};
use super::{
    Arc, BTreeMap, BTreeSet, DivisionKind, HashMap, TemplateCombat, World, army_hq, equipment_inventory, equipment_readiness, hot_profile,
    world_hourly_prep,
};
#[cfg(feature = "test-support")]
use crate::sim::CountryId;
#[cfg(feature = "test-support")]
use crate::sim::air_hour_runtime::air_batch_mission_completion;
#[cfg(feature = "test-support")]
use crate::sim::air_hour_runtime::air_cas_attack_allowed;
#[cfg(feature = "test-support")]
use crate::sim::air_hour_runtime::air_hour_wing_combat_allowed;
#[cfg(feature = "test-support")]
use crate::sim::aircraft_designs::aircraft_batch_mission_supported;
#[cfg(feature = "test-support")]
use crate::sim::aircraft_designs::aircraft_batch_payload;
#[cfg(feature = "test-support")]
use crate::sim::aircraft_designs::aircraft_batch_reach_input;
#[cfg(feature = "test-support")]
use crate::sim::aircraft_designs::aircraft_cas_night_effect;
#[cfg(feature = "test-support")]
use crate::sim::aircraft_designs::aircraft_design_profile;
#[cfg(feature = "test-support")]
use crate::sim::aircraft_designs::aircraft_ground_support_daylight;
#[cfg(feature = "test-support")]
use crate::sim::aircraft_designs::aircraft_ground_support_night;
#[cfg(feature = "test-support")]
use crate::sim::aircraft_designs::aircraft_sorties_at;
#[cfg(feature = "test-support")]
use crate::sim::aircraft_designs::aircraft_wing_batches;
use crate::sim::world_hourly_prep::land_reinforce_rate_table_from_static;
use crate::sim::world_hourly_prep::land_reinforce_static_parts;
#[cfg(feature = "test-support")]
use aoww_sim_naval_air::air_hour_runtime::air_mission_completion;

#[cfg(feature = "test-support")]
pub type DaySupport = BTreeMap<(u32, u16), (f32, f32, f32)>;
#[cfg(feature = "test-support")]
pub type NightSupport = BTreeMap<(u32, u16), (f32, f32)>;

#[cfg(feature = "test-support")]
#[derive(PartialEq, Eq)]
struct BatchInput {
    model: Option<u32>,
    count: u32,
    supported: bool,
    profile: bool,
    reach: AircraftBatchReach,
    payload: u64,
    completion: u64,
}
#[cfg(feature = "test-support")]
#[derive(PartialEq, Eq)]
struct WingInput {
    wing: AirWing,
    batches: Vec<BatchInput>,
    supported: Option<bool>,
    night: Option<u64>,
    combat_allowed: bool,
    completion: u64,
}

pub struct NamedDivisionCombatCache {
    named_divisions: BTreeMap<u32, equipment_inventory::AssignedEquipment>,
    deficits: BTreeMap<u32, equipment_readiness::EquipmentDeficit>,
    div_snapshots: Vec<(u32, u16, u8, DivisionKind, i32)>,
    country_mods: Vec<crate::modifiers::CountryMods>,
    designs: Vec<Vec<aoww_economy::equipment_designs::EquipmentDesign>>,
    template_combat: Vec<Vec<Option<TemplateCombat>>>,
    templates: Vec<Vec<aoww_world::state::division_template::DivisionTemplate>>,
    researched: Vec<Vec<bool>>,
    grand_doctrines: Vec<Vec<String>>,
    doctrine_progress: Vec<Vec<aoww_country::doctrines::DoctrineProgress>>,
    rewards: Vec<aoww_economy::equipment_rewards::EquipmentReward>,
    out: Arc<HashMap<u32, TemplateCombat>>,
}

impl NamedDivisionCombatCache {
    fn same_inputs(&self, world: &World) -> bool {
        let named = &world.equipment.named_inventory.divisions;
        let deficits = &world.equipment.equipment_deficits;
        let profiling = hot_profile::runtime_enabled();
        let miss = |why: &'static str| {
            if profiling {
                drop(hot_profile::named(why));
            }
            false
        };
        if self.named_divisions.len() != named.len() {
            return miss("ndc miss: named len");
        }
        if self.deficits != *deficits {
            return miss("ndc miss: deficits");
        }
        if self.country_mods != world.countries.country_mods
            || self.designs != world.equipment.equipment_designs
            || self.template_combat != world.countries.template_combat
            || self.templates != world.training_state.templates
            || self.researched != world.research.researched
            || self.grand_doctrines != world.research.doctrines.grand_doctrines
            || self.doctrine_progress != world.research.doctrines.doctrine_progress
            || self.rewards != world.countries.equipment_rewards
        {
            return miss("ndc miss: country inputs");
        }
        for ((k1, v1), (k2, v2)) in self.named_divisions.iter().zip(named.iter()) {
            if k1 != k2 || v1.division != v2.division || v1.strength != v2.strength || v1.lots != v2.lots {
                return miss("ndc miss: named content");
            }
        }
        true
    }

    #[cfg(feature = "test-support")]
    pub fn matches(&self, world: &World) -> bool {
        self.same_inputs(world)
            && self.div_snapshots.len() == world.divisions.len()
            && self
                .div_snapshots
                .iter()
                .zip(&world.divisions)
                .all(|(row, d)| *row == (d.id, d.owner.raw(), d.template_id, d.kind, d.strength))
    }

    fn rebuild_divisions(&mut self, world: &World) {
        self.div_snapshots.clear();
        self.div_snapshots.extend(world.divisions.iter().map(|d| (d.id, d.owner.raw(), d.template_id, d.kind, d.strength)));
        self.out = Arc::new(crate::sim::equipment_combat::named_division_combat(world));
    }

    // The equipment and country inputs have already matched. An unchanged
    // roster lets us update just the divisions whose own inputs changed.
    fn refresh_divisions(&mut self, world: &World) {
        let _build = hot_profile::runtime_enabled().then(|| hot_profile::named("ndc update divisions"));
        if self.div_snapshots.len() != world.divisions.len() {
            return self.rebuild_divisions(world);
        }
        let mut changed = Vec::new();
        for (row, d) in self.div_snapshots.iter_mut().zip(&world.divisions) {
            if row.0 != d.id {
                return self.rebuild_divisions(world);
            }
            let next = (d.id, d.owner.raw(), d.template_id, d.kind, d.strength);
            if *row != next {
                *row = next;
                if self.named_divisions.contains_key(&d.id) || self.deficits.contains_key(&d.id) {
                    changed.push(d);
                }
            }
        }
        if !changed.is_empty() {
            let fresh = crate::sim::equipment_combat::named_division_combat_rows(world, &changed);
            let output = Arc::make_mut(&mut self.out);
            // A changed owner or template can also remove an override.
            for d in changed {
                output.remove(&d.id);
            }
            output.extend(fresh);
        }
    }

    pub fn build(world: &World) -> Self {
        let named = &world.equipment.named_inventory.divisions;
        let deficits = &world.equipment.equipment_deficits;
        let mut cache = Self {
            named_divisions: named.clone(),
            deficits: deficits.clone(),
            div_snapshots: Vec::new(),
            country_mods: world.countries.country_mods.clone(),
            designs: world.equipment.equipment_designs.clone(),
            template_combat: world.countries.template_combat.clone(),
            templates: world.training_state.templates.clone(),
            researched: world.research.researched.clone(),
            grand_doctrines: world.research.doctrines.grand_doctrines.clone(),
            doctrine_progress: world.research.doctrines.doctrine_progress.clone(),
            rewards: world.countries.equipment_rewards.clone(),
            out: Arc::default(),
        };
        cache.rebuild_divisions(world);
        cache
    }
}

pub struct LandReinforceCache {
    alive: Vec<bool>,
    characters: Arc<crate::characters::CharacterData>,
    removed: BTreeMap<String, Vec<String>>,
    timed: Vec<aoww_world::state::timed_leader_traits::TimedUnitLeaderTrait>,
    armies: Vec<(u32, u16, Option<u32>, Vec<u32>)>,
    army_groups: Vec<(u16, Option<u32>, Vec<u32>)>,
    captured_chars: Vec<u32>,
    traits_added: BTreeMap<String, Vec<String>>,
    people_chars: Vec<BTreeSet<String>>,
    hq_empty: bool,
    static_parts: world_hourly_prep::LandReinforceStatic,
}

impl LandReinforceCache {
    pub fn matches(&self, world: &World) -> bool {
        if self.alive != world.alive
            || self.hq_empty != world.army_command.army_hq_deployments.is_empty()
            || !Arc::ptr_eq(&self.characters, &world.people.character_data)
            || self.removed != world.people.traits_removed
            || self.timed != world.people.timed_unit_leader_traits
            || self.armies.len() != world.army_command.armies.len()
            || self.army_groups.len() != world.army_command.army_groups.len()
            || self.captured_chars.len() != world.people.captured_army_leaders.len()
            || self.people_chars != world.people.characters
            || self.traits_added != world.people.traits_added
        {
            return false;
        }
        for ((id, owner, general, divs), a) in self.armies.iter().zip(&world.army_command.armies) {
            if *id != a.id || *owner != a.owner || *general != a.general || *divs != a.divisions {
                return false;
            }
        }
        for ((owner, marshal, armies), g) in self.army_groups.iter().zip(&world.army_command.army_groups) {
            if *owner != g.owner || *marshal != g.marshal || *armies != g.armies {
                return false;
            }
        }
        for (&ch, cap) in self.captured_chars.iter().zip(&world.people.captured_army_leaders) {
            if ch != cap.character {
                return false;
            }
        }
        true
    }

    pub fn build(world: &World) -> Self {
        let static_parts = land_reinforce_static_parts(world);
        Self {
            alive: world.alive.clone(),
            characters: world.people.character_data.clone(),
            removed: world.people.traits_removed.clone(),
            timed: world.people.timed_unit_leader_traits.clone(),
            armies: world.army_command.armies.iter().map(|a| (a.id, a.owner, a.general, a.divisions.clone())).collect(),
            army_groups: world.army_command.army_groups.iter().map(|g| (g.owner, g.marshal, g.armies.clone())).collect(),
            captured_chars: world.people.captured_army_leaders.iter().map(|c| c.character).collect(),
            traits_added: world.people.traits_added.clone(),
            people_chars: world.people.characters.clone(),
            hq_empty: world.army_command.army_hq_deployments.is_empty(),
            static_parts,
        }
    }
}

/// Static is fixed for one hours() call. This cache must not be retained across
/// calls or loads: dynamic inputs are checked at each original batch boundary.
#[derive(Default)]
pub struct AirSupportCache {
    #[cfg(feature = "test-support")]
    input: Option<Vec<WingInput>>,
    #[cfg(feature = "test-support")]
    daylight: DaySupport,
    #[cfg(feature = "test-support")]
    night: NightSupport,
    named_combat: Option<NamedDivisionCombatCache>,
    empty_named_combat: Arc<HashMap<u32, TemplateCombat>>,
    reinforce: Option<LandReinforceCache>,
    #[cfg(feature = "test-support")]
    pub rebuilds: usize,
}
#[cfg(feature = "test-support")]
impl AirSupportCache {
    fn wing_fields(wing: &AirWing, world: &World) -> (Option<bool>, bool, bool, u64, Option<u64>) {
        let supported = crate::sim::aircraft_designs::aircraft_wing_mission_supported(world, wing);
        let cas = wing.mission == AirMission::CloseAirSupport && (wing.wing_type == AirWingType::CAS || supported == Some(true));
        let combat_allowed = air_hour_wing_combat_allowed(world, wing.id) && (!cas || air_cas_attack_allowed(world, wing.id));
        let completion = air_mission_completion(world, wing.id).to_bits();
        let night = cas.then(|| aircraft_cas_night_effect(world, wing).to_bits());
        (supported, cas, combat_allowed, completion, night)
    }

    fn batch_input(wing: &AirWing, cas: bool, model: Option<u32>, count: u32, world: &World) -> BatchInput {
        BatchInput {
            model,
            count,
            supported: aircraft_batch_mission_supported(world, wing, model),
            profile: model.is_some_and(|id| aircraft_design_profile(world, id).is_some()),
            reach: aircraft_batch_reach_input(world, wing, model),
            completion: air_batch_mission_completion(world, wing.id, model).to_bits(),
            payload: if cas { aircraft_batch_payload(world, wing, model, "air_ground_attack").to_bits() } else { 0 },
        }
    }

    fn matches_input(cached: &[WingInput], world: &World) -> bool {
        if cached.len() != world.air.wings.len() {
            return false;
        }
        for (prev, wing) in cached.iter().zip(&world.air.wings) {
            if prev.wing != *wing {
                return false;
            }
            let (supported, cas, combat_allowed, completion, night) = Self::wing_fields(wing, world);
            if prev.supported != supported || prev.combat_allowed != combat_allowed || prev.completion != completion || prev.night != night
            {
                return false;
            }
            let batches = aircraft_wing_batches(world, wing);
            if prev.batches.len() != batches.len() {
                return false;
            }
            for (prev_b, (model, count)) in prev.batches.iter().zip(batches) {
                if *prev_b != Self::batch_input(wing, cas, model, count, world) {
                    return false;
                }
            }
        }
        true
    }

    pub fn maps<'a>(&'a mut self, world: &World) -> (&'a BTreeMap<(u32, u16), (f32, f32, f32)>, &'a BTreeMap<(u32, u16), (f32, f32)>) {
        if !self.input.as_deref().is_some_and(|cached| Self::matches_input(cached, world)) {
            let mut input = self.input.take().unwrap_or_default();
            input.clear();
            input.reserve(world.air.wings.len());
            for wing in &world.air.wings {
                let (supported, cas, combat_allowed, completion, night) = Self::wing_fields(wing, world);
                let batches = aircraft_wing_batches(world, wing)
                    .into_iter()
                    .map(|(model, count)| Self::batch_input(wing, cas, model, count, world))
                    .collect();
                input.push(WingInput { wing: *wing, batches, supported, night, combat_allowed, completion });
            }
            let mut daylight = BTreeMap::new();
            let mut night = BTreeMap::new();
            let mut forward_zones = BTreeSet::new();
            for wing in &world.air.wings {
                if let Some(zone) = wing.target_zone
                    && (wing.mission == AirMission::CloseAirSupport
                        || aircraft_wing_batches(world, wing)
                            .iter()
                            .any(|(id, _)| id.is_some_and(|id| aircraft_design_profile(world, id).is_some())))
                {
                    forward_zones.insert((zone, wing.owner));
                }
            }
            let mut fighter_sorties = BTreeMap::new();
            for w in &world.air.wings {
                if let Some(zone) = w.target_zone
                    && matches!(w.mission, AirMission::AirSuperiority | AirMission::Interception)
                    && forward_zones.contains(&(zone, w.owner))
                {
                    for &p in world.st.prov_air_zone.provinces(zone).iter().filter(|&&p| world.st.is_land(p)) {
                        let s = aircraft_sorties_at(world, w, p) as f64;
                        if s != 0.0 {
                            *fighter_sorties.entry((zone, w.owner, p)).or_insert(0.0) += s;
                        }
                    }
                }
            }
            for (zone, owner) in forward_zones {
                for &p in world.st.prov_air_zone.provinces(zone).iter().filter(|&&p| world.st.is_land(p)) {
                    let (planes, attack) = aircraft_ground_support_daylight(world, CountryId(owner), p);
                    night.insert((aoww_types::cast::to_u32(p), owner), aircraft_ground_support_night(world, CountryId(owner), p));
                    let fighters = fighter_sorties.get(&(zone, owner, p)).copied().unwrap_or(-0.0) as f32;
                    daylight.insert((aoww_types::cast::to_u32(p), owner), (planes, attack, fighters));
                }
            }
            self.daylight = daylight;
            self.night = night;
            self.input = Some(input);
            #[cfg(feature = "test-support")]
            {
                self.rebuilds += 1;
            }
        }
        (&self.daylight, &self.night)
    }
}

impl AirSupportCache {
    #[cfg(feature = "test-support")]
    pub fn named_division_combat(&mut self, world: &World) -> Arc<HashMap<u32, TemplateCombat>> {
        Self::division_overrides(&mut self.named_combat, &self.empty_named_combat, world)
    }

    fn division_overrides(
        slot: &mut Option<NamedDivisionCombatCache>,
        empty: &Arc<HashMap<u32, TemplateCombat>>,
        world: &World,
    ) -> Arc<HashMap<u32, TemplateCombat>> {
        if world.equipment.named_inventory.divisions.is_empty() && world.equipment.equipment_deficits.is_empty() {
            return Arc::clone(empty);
        }
        let cached = match slot {
            Some(cached) if cached.same_inputs(world) => {
                cached.refresh_divisions(world);
                cached
            }
            slot => {
                let _build = hot_profile::runtime_enabled().then(|| hot_profile::named("ndc build"));
                slot.insert(NamedDivisionCombatCache::build(world))
            }
        };
        Arc::clone(&cached.out)
    }

    pub fn land_combat_inputs(
        &mut self,
        world: &World,
        has_front: bool,
        hq: &army_hq::DeployedHqIndex,
        distances: &HashMap<u32, u32>,
    ) -> (Vec<(u32, Option<f32>)>, Arc<HashMap<u32, TemplateCombat>>) {
        // The two caches share only immutable world inputs. Leave room for
        // fuel and support work on small pools.
        let reinforce = &mut self.reinforce;
        let rates = || {
            if !has_front || world.divisions.is_empty() {
                return Vec::new();
            }
            let cached = match reinforce {
                Some(cached) if cached.matches(world) => cached,
                slot => slot.insert(LandReinforceCache::build(world)),
            };
            land_reinforce_rate_table_from_static(world, &cached.static_parts, hq, distances)
        };
        let mut combat = || Self::division_overrides(&mut self.named_combat, &self.empty_named_combat, world);
        if has_front
            && aoww_types::parallel::AIR_SUPPORT_CACHE_DIVISIONS.open(world.divisions.len())
            && crate::script::independent_modifier_reads()
            && rayon::current_num_threads() >= 4
        {
            rayon::join(rates, combat)
        } else {
            (rates(), combat())
        }
    }
}
