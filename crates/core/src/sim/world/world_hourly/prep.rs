//! Preparation phase for `World::hours_batch`: gathers read-only snapshots,
//! transport masks, and scratch buffers before the hourly loop.

use crate::script::note_reward_failure;
use crate::sim::CountryId;
use crate::sim::army_abilities::ability_combat_snapshot_with_distances;
use crate::sim::army_abilities::ability_march_snapshot;
use crate::sim::army_hq::army_hq_communications_snapshot;
use crate::sim::army_hq::army_hq_movement_modifiers_with_index;
use crate::sim::army_hq::deployed_hq_index;
use crate::sim::decision_lifecycle::try_active_targeted_combat_modifiers;
use crate::sim::direct_state_modifiers::direct_state_fort_effectiveness;
use crate::sim::leaders::province_modifier_values;
use crate::sim::occupation_threshold_schedule::controller_occupation_penalties;
use crate::sim::unit_fuel_ratios::land_division_fuel_ratios_cached;
use crate::sim::volunteers::volunteer_belligerent;
use crate::sim::world_hourly_prep::land_cas_damage_reduction;
use aoww_sim_economy::issued_ledger::{IssuedRow, land_issued_equipment};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize};

use aoww_types::cast::to_u16;

use crate::modifiers::CountryMods;
use crate::sim::air_support_cache::AirSupportCache;
use crate::sim::airborne_flight::division_in_airborne_transit;
use crate::sim::army_abilities::AbilityCombatModifiers;
use crate::sim::combat::cas::cas_window_sources;
use crate::sim::combat::cas::land_air_superiority_modifiers;
use crate::sim::combat::{AbilityMarch, CasDamage, CasRequest, CasSource, ControllerPenalty, LandAirSuperiorityModifiers};
use crate::sim::combat_intel::LandCombatIntelReceipt;
use crate::sim::hourly::LandDayLedger;
use crate::sim::land_anti_air::CasAaExposure;
use crate::sim::naval_invasion::sailing_route;
use crate::sim::naval_shore::NavalShoreSnapshot;
use crate::sim::naval_shore::naval_shore_snapshot_coastal;
use crate::sim::peace::PeaceCombatCredit;
use crate::sim::peace_equipment::LandEquipmentHourLoss;
use crate::sim::sea_access::convoy_route_open;
use crate::sim::{KINDS, Landing, NO_HOP, ParaDrop, Static, TemplateCombat, World, hot_profile, template_of};

pub(super) struct BatchPrep {
    pub(super) air_superiority_modifiers: Vec<LandAirSuperiorityModifiers>,
    #[allow(dead_code)]
    pub(super) hq_distances: HashMap<u32, u32>,
    pub(super) cas_damage_reduction: Vec<(u32, Option<f64>)>,
    pub(super) division_fuel: Vec<Option<u16>>,
    pub(super) issued_equipment: Arc<Vec<IssuedRow>>,
    pub(super) peace_combat_credit: RefCell<Vec<PeaceCombatCredit>>,
    pub(super) land_intel_credit: RefCell<Vec<LandCombatIntelReceipt>>,
    pub(super) land_retreat_credit: RefCell<Vec<(u32, u32, u16, u16, u16, u32)>>,
    pub(super) peace_capture_credit: RefCell<Vec<(u32, u16, u16, u32)>>,
    pub(super) targeted_combat: Vec<(u16, u16, f32, f32, f32)>,
    pub(super) exile_fighters: Vec<(u16, Vec<u16>)>,
    pub(super) province_defence: Vec<(u32, f32)>,
    pub(super) province_speed: Vec<(u32, f32)>,
    pub(super) hq_speed: Vec<(u32, f32)>,
    pub(super) ability_march: Vec<(u32, AbilityMarch)>,
    pub(super) province_attrition: Vec<(u32, f32)>,
    pub(super) controller_penalties: Vec<ControllerPenalty>,
    pub(super) fort_effectiveness: Vec<(u32, f32, f32)>,
    pub(super) attrition_hours: Vec<f64>,
    pub(super) combat_hours: Vec<u32>,
    pub(super) equipment_hours: Vec<[f64; KINDS]>,
    pub(super) named_equipment_hours: Vec<f64>,
    pub(super) active_ciphers: Vec<(u16, u16)>,
    pub(super) passage: Vec<bool>,
    pub(super) paradrops: Vec<ParaDrop>,
    pub(super) landings: Vec<Landing>,
    pub(super) airborne_mask: Vec<bool>,
    pub(super) sea_mask: Vec<bool>,
    pub(super) sea_targets: Vec<u32>,
    pub(super) sea_arrivals: Vec<(usize, u32)>,
    pub(super) sea_passage: Vec<bool>,
    pub(super) landing_modifiers: Vec<(u32, CountryMods)>,
    pub(super) has_front: bool,
    pub(super) reinforcement_modifiers: Vec<(u32, Option<f32>)>,
    pub(super) named_combat: Arc<HashMap<u32, TemplateCombat>>,
    pub(super) cas_sources: Vec<CasSource>,
    pub(super) cas_requests: RefCell<Vec<CasRequest>>,
    pub(super) cas_aa_exposures: RefCell<Vec<CasAaExposure>>,
    pub(super) st_handle: Arc<Static>,
    pub(super) ability_combat: Vec<(u32, AbilityCombatModifiers)>,
    pub(super) naval_shore: NavalShoreSnapshot,
    pub(super) volunteer_belligerents: Vec<(u32, u16)>,
    pub(super) soft_attack: Vec<f32>,
    pub(super) defense: Vec<f32>,
    pub(super) previous_front: Vec<u32>,
    pub(super) fort_siege_hours: Vec<(u32, f32)>,
    pub(super) landing_permitted: Vec<bool>,
    pub(super) adv_written: [Vec<u32>; 2],
    pub(super) front_len: AtomicUsize,
    pub(super) divs_moved: AtomicBool,
    pub(super) captured: Vec<(u32, u32)>,
    pub(super) cas_receipts: Vec<CasDamage>,
    pub(super) hq_deaths: Vec<(u32, u32, u32, u16)>,
    pub(super) land_equipment_losses: Vec<LandEquipmentHourLoss>,
    pub(super) combat_manpower: Vec<i64>,
    pub(super) engaged: Vec<u8>,
    pub(super) active_battles: Vec<u8>,
    pub(super) next_active_battles: Vec<u8>,
    pub(super) fought_hour: Vec<u32>,
    pub(super) fought_day: Vec<u32>,
    pub(super) lost_day: Vec<i32>,
    pub(super) trickle_rows: Vec<i64>,
}

#[derive(Default)]
struct BatchScratch {
    attrition_hours: Vec<f64>,
    combat_hours: Vec<u32>,
    equipment_hours: Vec<[f64; KINDS]>,
    named_equipment_hours: Vec<f64>,
    active_ciphers: Vec<(u16, u16)>,
    airborne_mask: Vec<bool>,
    sea_mask: Vec<bool>,
    sea_targets: Vec<u32>,
    sea_arrivals: Vec<(usize, u32)>,
    sea_passage: Vec<bool>,
    landing_modifiers: Vec<(u32, CountryMods)>,
    cas_requests: Vec<CasRequest>,
    volunteer_belligerents: Vec<(u32, u16)>,
    soft_attack: Vec<f32>,
    defense: Vec<f32>,
    previous_front: Vec<u32>,
    fort_siege_hours: Vec<(u32, f32)>,
    landing_permitted: Vec<bool>,
    adv_written: [Vec<u32>; 2],
    captured: Vec<(u32, u32)>,
    cas_receipts: Vec<CasDamage>,
    combat_manpower: Vec<i64>,
    engaged: Vec<u8>,
    active_battles: Vec<u8>,
    next_active_battles: Vec<u8>,
    fought_hour: Vec<u32>,
    fought_day: Vec<u32>,
    lost_day: Vec<i32>,
    trickle_rows: Vec<i64>,
}

thread_local! {
    static BATCH_SCRATCH: RefCell<Option<BatchScratch>> = const { RefCell::new(None) };
}

impl BatchScratch {
    // Only dimensions and diplomacy are read here. Landing and roster work
    // still owns the front indices and seeds the active battle flags later.
    fn reset_hour(&mut self, world: &World) -> Vec<bool> {
        let n_div = world.divisions.len();
        let n = world.controller.len();
        self.attrition_hours.clear();
        self.attrition_hours.resize(n_div, 0.0f64);
        self.combat_hours.clear();
        self.combat_hours.resize(n_div, 0u32);
        self.equipment_hours.clear();
        self.equipment_hours.resize(n_div, [0.0f64; KINDS]);
        self.named_equipment_hours.clear();
        self.named_equipment_hours.resize(n_div, 0.0f64);
        self.fort_siege_hours.clear();
        self.fort_siege_hours.resize(n, (0u32, 0.0f32));
        self.landing_permitted.clear();
        self.landing_permitted.resize(n_div, false);
        self.combat_manpower.clear();
        self.combat_manpower.resize(world.st.n_countries, 0);
        self.active_battles.clear();
        self.active_battles.resize(n, 0u8);
        self.next_active_battles.clear();
        self.next_active_battles.resize(n, 0u8);
        self.fought_hour.clear();
        self.fought_hour.resize(n_div, u32::MAX);
        self.fought_day.clear();
        self.fought_day.resize(n_div, u32::MAX);
        self.lost_day.clear();
        self.lost_day.resize(n_div, 0);
        self.trickle_rows.clear();
        self.trickle_rows.resize(world.st.n_countries, 0);
        self.active_ciphers.clear();
        self.active_ciphers.extend(world.people.agency.iter().enumerate().flat_map(|(c, a)| {
            a.iter().flat_map(move |a| a.ciphers.iter().filter(|p| p.active_days > 0).map(move |p| (to_u16(c), p.target)))
        }));
        crate::diplomacy::passage_table(world)
    }
}

pub(super) fn recycle_batch(prep: BatchPrep) {
    let scratch = BatchScratch {
        attrition_hours: prep.attrition_hours,
        combat_hours: prep.combat_hours,
        equipment_hours: prep.equipment_hours,
        named_equipment_hours: prep.named_equipment_hours,
        active_ciphers: prep.active_ciphers,
        airborne_mask: prep.airborne_mask,
        sea_mask: prep.sea_mask,
        sea_targets: prep.sea_targets,
        sea_arrivals: prep.sea_arrivals,
        sea_passage: prep.sea_passage,
        landing_modifiers: prep.landing_modifiers,
        cas_requests: prep.cas_requests.into_inner(),
        volunteer_belligerents: prep.volunteer_belligerents,
        soft_attack: prep.soft_attack,
        defense: prep.defense,
        previous_front: prep.previous_front,
        fort_siege_hours: prep.fort_siege_hours,
        landing_permitted: prep.landing_permitted,
        adv_written: prep.adv_written,
        captured: prep.captured,
        cas_receipts: prep.cas_receipts,
        combat_manpower: prep.combat_manpower,
        engaged: prep.engaged,
        active_battles: prep.active_battles,
        next_active_battles: prep.next_active_battles,
        fought_hour: prep.fought_hour,
        fought_day: prep.fought_day,
        lost_day: prep.lost_day,
        trickle_rows: prep.trickle_rows,
    };
    BATCH_SCRATCH.with(|cell| {
        *cell.borrow_mut() = Some(scratch);
    });
}

pub(super) fn prepare_batch(
    world: &mut World,
    start_hour: u32,
    ledger: &mut LandDayLedger,
    air_cache: &mut AirSupportCache,
    batch_profile_details: bool,
) -> Result<BatchPrep, String> {
    let mut scratch = BATCH_SCRATCH.with(|cell| cell.borrow_mut().take()).unwrap_or_default();
    let batch_profile = batch_profile_details.then(|| hot_profile::named("hours batch reserves air CAS"));
    if !world.army_command.land_reserve_front.is_empty() || !world.army_command.land_reserve_battles.is_empty() {
        crate::sim::land_reserves::reconcile_land_reserves(world);
    }
    // Take the physical map snapshot beside the country reads. The
    // following reward-failure writes affect diagnostics only. Finish
    // every reader before those writes and the next interpreter call.
    let air = || land_air_superiority_modifiers(world);
    let penalties = || {
        let _profile = batch_profile_details.then(|| hot_profile::named("hours batch occupation penalties"));
        controller_occupation_penalties(world)
    };
    let sites = || {
        let _profile = batch_profile_details.then(|| hot_profile::named("hours batch exile and forts"));
        (crate::sim::exile::exile_occupiers(world), direct_state_fort_effectiveness(world))
    };
    let cas_hour = world.day as u64 * 24 + start_hour as u64;
    let headquarters = |world: &World| {
        // One HQ membership index and one communications BFS per hour, shared by every consumer below.
        let hq_index = deployed_hq_index(world, cas_hour);
        let hq_distances = if world.army_command.army_hq_deployments.is_empty() || !world.st.installed_dlcs.contains("Thunder at Our Gates")
        {
            HashMap::new()
        } else {
            army_hq_communications_snapshot(world, cas_hour)
        };
        (hq_index, hq_distances)
    };
    let protection = || {
        let _profile = batch_profile_details.then(|| hot_profile::named("hours batch HQ and CAS protection"));
        let (hq, distances) = headquarters(world);
        let snapshot = aoww_sim_land::hourly_modifiers::project_cas_damage_reduction(world, crate::sim::land_rules(), &hq);
        (hq, distances, snapshot)
    };
    let mut reset = || scratch.reset_hour(world);
    let ((air_superiority_modifiers, (controller_penalties, (exile_fighters, fort_effectiveness))), (prepared, passage)) =
        if aoww_types::parallel::HOUR_PREP_STATES.open(world.st.states.len())
            && crate::script::independent_modifier_reads()
            && (2..=8).contains(&rayon::current_num_threads())
        {
            rayon::join(|| rayon::join(air, || rayon::join(penalties, sites)), || rayon::join(|| Some(protection()), reset))
        } else {
            ((air(), (penalties(), sites())), (None, reset()))
        };
    for (c, m) in air_superiority_modifiers.iter().enumerate() {
        if world.alive.get(c) != Some(&true) {
            continue;
        }
        if m.bonus.is_none() {
            note_reward_failure(world, CountryId(to_u16(c)), "army_bonus_air_superiority_factor");
        }
        if m.enemy_bonus.is_none() {
            note_reward_failure(world, CountryId(to_u16(c)), "enemy_army_bonus_air_superiority_factor");
        }
    }
    let (hq_index, hq_distances, cas_damage_reduction) = if let Some((hq, distances, snapshot)) = prepared {
        (hq, distances, snapshot.settle(world, crate::sim::land_rules()))
    } else {
        let (hq, distances) = headquarters(world);
        let rows = land_cas_damage_reduction(world, &hq);
        (hq, distances, rows)
    };
    drop(batch_profile);

    let peace_combat_credit = RefCell::new(Vec::<PeaceCombatCredit>::new());
    let land_intel_credit = RefCell::new(Vec::<LandCombatIntelReceipt>::new());
    let land_retreat_credit = RefCell::new(Vec::<(u32, u32, u16, u16, u16, u32)>::new());
    let peace_capture_credit = RefCell::new(Vec::<(u32, u16, u16, u32)>::new());

    let batch_profile = batch_profile_details.then(|| hot_profile::named("hours batch targeted combat"));
    let targeted_combat = collect_targeted_combat(world);
    drop(batch_profile);

    let batch_profile = batch_profile_details.then(|| hot_profile::named("hours batch province HQ march"));
    let province_defence = province_modifier_values(world, "army_defence_factor");
    let province_speed = province_modifier_values(world, "army_speed_factor");
    let hq_speed = army_hq_movement_modifiers_with_index(world, &hq_index);
    let ability_march = ability_march_snapshot(world, world.day as u64 * 24 + start_hour as u64);
    let province_attrition = province_modifier_values(world, "attrition");
    drop(batch_profile);

    let batch_profile = batch_profile_details.then(|| hot_profile::named("hours batch transport snapshots"));
    let n_div = world.divisions.len();
    let attrition_hours = scratch.attrition_hours;
    let combat_hours = scratch.combat_hours;
    let equipment_hours = scratch.equipment_hours;
    let named_equipment_hours = scratch.named_equipment_hours;
    let active_ciphers = scratch.active_ciphers;
    let paradrops = world.logistics.transit.paradrops.clone();
    let mut landings = world.logistics.transit.landings.clone();
    let today = world.day;
    scratch.airborne_mask.clear();
    if world.air.airborne_runtime.flights.is_empty() {
        scratch.airborne_mask.resize(n_div, false);
    } else {
        scratch.airborne_mask.extend(world.divisions.iter().map(|d| division_in_airborne_transit(world, d.id)));
    }
    let airborne_mask = scratch.airborne_mask;
    // Both transports exclude land combat; only actual sailings enter the sea-loss branch.
    scratch.sea_mask.clone_from(&airborne_mask);
    let mut sea_mask = scratch.sea_mask;
    scratch.sea_targets.clear();
    scratch.sea_targets.resize(n_div, NO_HOP);
    let mut sea_targets = scratch.sea_targets;
    scratch.sea_arrivals.clear();
    let mut sea_arrivals = scratch.sea_arrivals;
    for s in &world.logistics.transit.sailings {
        if let Some(i) = world.divisions.iter().position(|d| d.id == s.division && d.owner == s.owner) {
            if let Some(slot) = sea_mask.get_mut(i) {
                *slot = true;
            }
            if let Some(slot) = sea_targets.get_mut(i) {
                *slot = s.target;
            }
            // A policy can change between days or while loading a saved voyage.
            // Keep the division at sea, but do not let the hourly landing phase
            // fight or capture through a route the daily return check will reject.
            if s.arrive_day <= today
                && (s.target as usize) < world.controller.len()
                && sailing_route(world, s).is_some_and(|route| convoy_route_open(world, CountryId(s.owner), &route, true))
            {
                sea_arrivals.push((i, s.target));
                let marines = world
                    .divisions
                    .get(i)
                    .and_then(|d| template_of(&world.training_state.templates, d))
                    .is_some_and(|t| t.marines_only(&world.st.unit_data));
                if !landings.iter().any(|l| l.division == s.division) {
                    landings.push(Landing::new(s.division, s.arrive_day.saturating_mul(24), marines));
                }
                let p = s.target as usize;
                let active = world.combat.in_front.get_mut(p).ok_or_else(|| format!("landing target {p} outside province map"))?;
                if !*active {
                    let slot = world.combat.front.get_mut(world.combat.front_len).ok_or("landing exceeds front capacity")?;
                    *active = true;
                    *slot = s.target;
                    world.combat.front_len += 1;
                }
            }
        }
    }
    let mut sea_passage = scratch.sea_passage;
    landing_permissions(world, &sea_arrivals, &mut sea_passage);
    landings.sort_by_key(|l| l.division);
    scratch.landing_modifiers.clear();
    scratch.landing_modifiers.extend(landings.iter().filter_map(|l| {
        world.divisions.iter().find(|d| d.id == l.division).map(|d| (d.id, crate::sim::naval_invasion::naval_landing_modifiers(world, d)))
    }));
    let landing_modifiers = scratch.landing_modifiers;
    for l in &mut landings {
        if let Ok(i) = landing_modifiers.binary_search_by_key(&l.division, |x| x.0)
            && let Some((_, mods)) = landing_modifiers.get(i)
        {
            l.advance_to(today.saturating_mul(24).saturating_add(start_hour), &world.st.defines, mods);
        }
    }
    drop(batch_profile);

    let batch_profile = batch_profile_details.then(|| hot_profile::named("hours batch air support other prep"));
    let has_front = world.combat.front_len > 0;
    // The landing pass can extend the front but never changes issued
    // equipment or fuel. Use the post-landing snapshot for all three
    // readers. The ledger and the support cache have separate owners.
    let mut logistics = || {
        let mut fuel = || {
            let _profile = batch_profile_details.then(|| hot_profile::named("hours batch division fuel"));
            land_division_fuel_ratios_cached(world, &mut ledger.unit_fuel)
        };
        let mut issues = || {
            let _profile = batch_profile_details.then(|| hot_profile::named("hours batch named issued ledger"));
            land_issued_equipment(world, &mut ledger.issues)
        };
        if aoww_types::parallel::HOUR_PREP_FUEL_DIVISIONS.open(n_div)
            && crate::script::independent_modifier_reads()
            && rayon::current_num_threads() > 1
        {
            rayon::join(fuel, issues)
        } else {
            (fuel(), issues())
        }
    };
    let mut land = || air_cache.land_combat_inputs(world, has_front, &hq_index, &hq_distances);
    let current_front = world.combat.front.get(..world.combat.front_len).ok_or("invalid front length after landings")?;
    let support = || {
        if !has_front {
            return Default::default();
        }
        // Each domain already checks eligibility. In particular the shore
        // projection walks orders once and looks up the matching runtime
        // instead of rescanning the entire fleet registry per voyage.
        let cas = || {
            let _profile = batch_profile_details.then(|| hot_profile::named("hours batch CAS sources"));
            cas_window_sources(world, current_front, today * 24 + start_hour)
        };
        let shore = || {
            let _profile = batch_profile_details.then(|| hot_profile::named("hours batch shore snapshot"));
            naval_shore_snapshot_coastal(world, world.day as u64 * 24 + start_hour as u64)
        };
        if aoww_types::parallel::HOUR_PREP_SUPPORT_FLEETS.open(world.naval.fleet_registry.fleets.len())
            && aoww_types::parallel::HOUR_PREP_SUPPORT_WINGS.open(world.air.wings.len())
            && crate::script::independent_modifier_reads()
            && rayon::current_num_threads() > 1
        {
            rayon::join(cas, shore)
        } else {
            (cas(), shore())
        }
    };
    let ((reinforcement_modifiers, named_combat), ((division_fuel, issued_equipment), (cas_sources, naval_shore))) = if has_front
        && aoww_types::parallel::HOUR_PREP_DIVISIONS.open(world.divisions.len())
        && crate::script::independent_modifier_reads()
        && rayon::current_num_threads() > 1
    {
        rayon::join(land, || rayon::join(logistics, support))
    } else {
        (land(), (logistics(), support()))
    };
    scratch.cas_requests.clear();
    let cas_requests = RefCell::new(scratch.cas_requests);
    let cas_aa_exposures = RefCell::new(Vec::<CasAaExposure>::new());
    for (slot, &in_front) in world.combat.tactics.land_tactics.iter_mut().zip(&world.combat.in_front) {
        if !in_front && slot.is_some() {
            *slot = None;
        }
    }
    // An owned handle: the captured-hub settlement below needs `&mut self`.
    let st_handle = Arc::clone(&world.st);
    let ability_combat = if world.army_command.army_ability_activations.is_empty() {
        Vec::new()
    } else {
        ability_combat_snapshot_with_distances(world, world.day as u64 * 24 + start_hour as u64, Some(&hq_distances))
    };
    scratch.volunteer_belligerents.clear();
    if world.army_command.volunteer_deployments.iter().any(|r| r.phase == 1 && r.receiver != r.sender) {
        scratch.volunteer_belligerents.extend(world.divisions.iter().filter_map(|d| {
            let receiver = volunteer_belligerent(world, d);
            (receiver != d.owner).then_some((d.id, receiver))
        }));
        scratch.volunteer_belligerents.sort_unstable();
    }
    let volunteer_belligerents = scratch.volunteer_belligerents;
    let index_ready = {
        let _profile = batch_profile_details.then(|| hot_profile::named("hours batch roster"));
        let mask = if world.logistics.transit.sailings.is_empty()
            && (world.air.airborne_runtime.flights.is_empty() || !airborne_mask.iter().any(|&reserved| reserved))
        {
            &[][..]
        } else {
            &sea_mask
        };
        aoww_sim_land::batch_roster::prepare(world, mask, &named_combat, &ledger.carry, &mut scratch.previous_front, &mut scratch.engaged)
    };
    world.combat.controller_alt.copy_from_slice(&world.controller);
    // Technology plus ideas and doctrines.
    scratch.soft_attack.clear();
    scratch.soft_attack.extend(world.research.tech_soft_attack.iter().zip(&world.countries.country_mods).map(|(t, m)| t + m.army_attack));
    let soft_attack = scratch.soft_attack;
    scratch.defense.clear();
    scratch.defense.extend(world.research.tech_defense.iter().zip(&world.countries.country_mods).map(|(t, m)| t + m.army_defence));
    let defense = scratch.defense;
    let previous_front = scratch.previous_front;
    // Buffers alternate by batch-relative hour; odd batches copy back after join.
    // Attacked fortified hours and the strongest damage multiplier per province.
    let fort_siege_hours = scratch.fort_siege_hours;
    let landing_permitted = scratch.landing_permitted;
    scratch.adv_written[0].clear();
    scratch.adv_written[1].clear();
    let adv_written = scratch.adv_written;
    let front_len = AtomicUsize::new(world.combat.front_len);
    let divs_moved = AtomicBool::new(!index_ready);
    scratch.captured.clear();
    let captured = scratch.captured;
    scratch.cas_receipts.clear();
    let cas_receipts = scratch.cas_receipts;
    let hq_deaths: Vec<(u32, u32, u32, u16)> = Vec::new();
    let land_equipment_losses: Vec<LandEquipmentHourLoss> = Vec::new();
    let combat_manpower = scratch.combat_manpower;
    // The front lines of the hourly battles: who held the line last hour, who fights this hour, and
    // what each division lost and where it fought today (settled into captures after the loop).
    let engaged = scratch.engaged;
    let mut active_battles = scratch.active_battles;
    for &p in &world.army_command.land_reserve_battles {
        if let Some(active) = active_battles.get_mut(p as usize) {
            *active = 1;
        }
    }
    let next_active_battles = scratch.next_active_battles;
    let fought_hour = scratch.fought_hour;
    let fought_day = scratch.fought_day;
    let lost_day = scratch.lost_day;
    // Casualties a field hospital returns, per country, in `FULL` x 1000 x people.
    let trickle_rows = scratch.trickle_rows;
    drop(batch_profile);

    Ok(BatchPrep {
        air_superiority_modifiers,
        hq_distances,
        cas_damage_reduction,
        division_fuel,
        issued_equipment,
        peace_combat_credit,
        land_intel_credit,
        land_retreat_credit,
        peace_capture_credit,
        targeted_combat,
        exile_fighters,
        province_defence,
        province_speed,
        hq_speed,
        ability_march,
        province_attrition,
        controller_penalties,
        fort_effectiveness,
        attrition_hours,
        combat_hours,
        equipment_hours,
        named_equipment_hours,
        active_ciphers,
        passage,
        paradrops,
        landings,
        airborne_mask,
        sea_mask,
        sea_targets,
        sea_arrivals,
        sea_passage,
        landing_modifiers,
        has_front,
        reinforcement_modifiers,
        named_combat,
        cas_sources,
        cas_requests,
        cas_aa_exposures,
        st_handle,
        ability_combat,
        naval_shore,
        volunteer_belligerents,
        soft_attack,
        defense,
        previous_front,
        fort_siege_hours,
        landing_permitted,
        adv_written,
        front_len,
        divs_moved,
        captured,
        cas_receipts,
        hq_deaths,
        land_equipment_losses,
        combat_manpower,
        engaged,
        active_battles,
        next_active_battles,
        fought_hour,
        fought_day,
        lost_day,
        trickle_rows,
    })
}

/// Only the divisions admitted by the voyage check can ask for passage
/// during this batch. The target may change hands in combat, so fill every
/// possible controller for each arriving owner, including its own country.
fn landing_permissions(world: &World, arrivals: &[(usize, u32)], table: &mut Vec<bool>) {
    table.clear();
    if arrivals.is_empty() {
        return;
    }
    let n = world.st.n_countries;
    table.resize(n * n, false);
    for &(index, _) in arrivals {
        let Some(division) = world.divisions.get(index) else { continue };
        let a = division.owner.index();
        if a >= n || table.get(a * n + a) == Some(&true) {
            continue;
        }
        let owner = division.owner.raw();
        if let Some(row) = table.get_mut(a * n..(a + 1) * n) {
            for (b, slot) in row.iter_mut().enumerate() {
                *slot = a == b || (!world.wars.at_war(owner, to_u16(b)) && crate::sim::world_autonomy::is_ally(world, owner, to_u16(b)));
            }
        }
    }
}

fn collect_targeted_combat(world: &mut World) -> Vec<(u16, u16, f32, f32, f32)> {
    let mut targeted_combat = Vec::new();
    for actor in 0..to_u16(world.st.n_countries) {
        let mut unresolved_targeted_source = false;
        for enemy in world.wars.enemies(actor) {
            let (attack, defense, breakthrough) = match try_active_targeted_combat_modifiers(world, actor, enemy) {
                Ok(value) => value,
                Err(_) => {
                    unresolved_targeted_source = true;
                    continue;
                }
            };
            if attack != 0.0 || defense != 0.0 || breakthrough != 0.0 {
                targeted_combat.push((actor, enemy, attack, defense, breakthrough));
            }
        }
        if unresolved_targeted_source {
            note_reward_failure(world, CountryId(actor), "targeted_combat_source_unresolved");
        }
    }
    targeted_combat
}
