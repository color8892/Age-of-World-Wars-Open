//! Saved, event-time naval reports and public-information engagement estimates.
//! Decision readers never look up current enemy ship counts, HP or fits.
use crate::air_recon::recon_hostile;
use crate::naval_air_recon::naval_recon_visible;
use crate::naval_condition::naval_side_aggression;
use crate::naval_engagement_policy::naval_ship_aggression_level;
use crate::naval_search_runtime::{ContactQuality, SearchHourInput, SearchTarget};
use crate::{Bin, NavalAirHost};
use aoww_data::defines::NavalAggression;
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_combat::CombatShip;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::CountryId;
use aoww_world::World;
pub use aoww_world::state::naval_assessment::{NavalStrengthObservation, NavalStrengthShip};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug)]
struct ConvoyProfile {
    hp: f64,
    fire: [f64; 3],
    armor: f64,
    piercing: f64,
}
#[derive(Clone, Debug, Default)]
struct EnemyView {
    ships: Vec<NavalStrengthShip>,
    convoys: u32,
    half_range: f64,
    known: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct NavalEngagementAssessment {
    pub own: f64,
    pub enemy: Option<f64>,
    pub known_hunters: usize,
    pub own_convoys: u32,
    pub enemy_convoys: u32,
}

pub fn snapshot(ship: &CombatShip) -> NavalStrengthShip {
    let factor = (1.0 + ship.damage_factor as f64).max(0.0);
    NavalStrengthShip {
        ship: ship.id.0,
        heavy: ship.role == ShipRole::Capital || ship.is_carrier,
        submarine: ship.role == ShipRole::Submarine,
        hp: ship.hp.max(0.0) as f64,
        effective_hp: ship.hp.max(0.0) as f64 / (1.0 - ship.defense_factor as f64).max(0.1),
        fire: [ship.stats.lg_attack, ship.stats.hg_attack, ship.stats.torpedo_attack].map(|v| v.max(0.0) as f64 * factor),
        armor: ship.stats.armor_value.max(0.0) as f64,
        piercing: ship.stats.lg_armor_piercing.max(ship.stats.hg_armor_piercing).max(0.0) as f64,
        sub_attack: ship.stats.sub_attack.max(0.0) as f64,
    }
}
fn force_strength(
    own: &[NavalStrengthShip],
    own_convoys: u32,
    enemy: &[NavalStrengthShip],
    enemy_convoys: u32,
    convoy: Option<ConvoyProfile>,
    a: &NavalAggression,
    convoy_factor: f64,
) -> f64 {
    let mut enemy_hp = 0.0;
    let mut heavy_hp = 0.0;
    let mut piercing = 0.0;
    for s in enemy {
        enemy_hp += s.hp;
        if s.heavy {
            heavy_hp += s.hp;
        }
        piercing += s.hp * s.piercing;
    }
    if let Some(c) = convoy {
        let hp = enemy_convoys as f64 * c.hp;
        enemy_hp += hp;
        piercing += hp * c.piercing;
    }
    let heavy = if enemy_hp > 0.0 { heavy_hp / enemy_hp } else { 0.0 };
    let blend = |light: f32, heavy_eff: f32| light as f64 * (1.0 - heavy) + heavy_eff as f64 * heavy;
    let weights = [
        blend(a.light_on_light, a.light_on_heavy),
        blend(a.heavy_on_light, a.heavy_on_heavy),
        blend(a.torpedo_on_light, a.torpedo_on_heavy),
    ];
    let piercing = if enemy_hp > 0.0 { piercing / enemy_hp } else { 0.0 };
    let armor = |v: f64| {
        if piercing > 0.0 { (v / piercing * a.armor_mult as f64).clamp(a.armor_min as f64, a.armor_max as f64) } else { a.armor_max as f64 }
    };
    let mut fire = 0.0;
    let mut durability = 0.0;
    for s in own {
        fire += s.fire.iter().zip(weights).map(|(&f, w)| f * w).sum::<f64>();
        durability += s.effective_hp * armor(s.armor);
    }
    let mut strength = fire.max(0.0) * durability.max(0.0);
    // Native factor scales the complete convoy strength, not both components
    // independently. Cargo never becomes a synthetic ShipId or combat hull.
    if let Some(c) = convoy {
        let n = own_convoys as f64;
        strength += convoy_factor * c.fire.iter().zip(weights).map(|(&f, w)| f * w).sum::<f64>() * n * c.hp * n * armor(c.armor);
    }
    strength
}

pub fn naval_strength_ship(w: &World, host: &dyn NavalAirHost, id: u64) -> Option<NavalStrengthShip> {
    let instance = w.naval.runtime.ship(ShipId(id)).filter(|s| s.status != ShipStatus::Sunk && s.hp > 0.0)?;
    let design = crate::naval_construction::designs::resolve_naval_service_design(w, instance).ok()?;
    let mut combat = CombatShip::from_design(instance, &w.st.naval_catalog, design);
    if let Some(s) = w.naval.equipment_snapshots.get(&id) {
        combat.stats.apply_equipment_bonus(&s.combined_bonus());
    }
    crate::naval_ships::naval_country_modifiers(w, host, &mut combat);
    Some(snapshot(&combat))
}

fn insert_naval_strength_report(w: &mut World, mut record: NavalStrengthObservation) {
    record.ships.sort_by_key(|s| s.ship);
    record.ships.dedup_by_key(|s| s.ship);
    if record.quality == ContactQuality::None || (record.ships.is_empty() && record.convoys == 0) {
        return;
    }
    let key = record.order();
    match w.naval.strength_observations.binary_search_by_key(&key, NavalStrengthObservation::order) {
        Ok(i) => {
            if let Some(slot) = w.naval.strength_observations.get_mut(i)
                && record.observed_hour > slot.observed_hour
            {
                *slot = record;
            }
        }
        Err(i) => w.naval.strength_observations.insert(i, record),
    }
}

pub fn capture_naval_strength_observations(
    w: &mut World,
    hour: u64,
    inputs: &[SearchHourInput],
    frozen: BTreeMap<u64, Option<NavalStrengthShip>>,
) {
    for input in inputs {
        for (source, &quality) in input.observations.iter().enumerate() {
            let Some(quality) = quality.filter(|q| *q != ContactQuality::None) else {
                continue;
            };
            let identity = &input.identity;
            let ships = identity
                .members
                .iter()
                .filter_map(|&id| {
                    let value = frozen.get(&id).cloned().flatten()?;
                    // A fleet observation does not reveal hidden submarines.
                    (!value.submarine || matches!(identity.target, SearchTarget::Submarine(_))).then_some(value)
                })
                .collect();
            insert_naval_strength_report(
                w,
                NavalStrengthObservation {
                    observer: input.observer,
                    target: identity.owner,
                    zone: identity.zone,
                    source: aoww_types::cast::to_u8(source),
                    key: identity.target,
                    observed_hour: hour,
                    quality,
                    ships,
                    convoys: 0,
                },
            );
        }
    }
    prune_naval_strength_observations(w);
}

pub fn record_naval_air_strength_observation(w: &mut World, host: &dyn NavalAirHost, observer: u16, id: u64, zone: u16, hour: u64) {
    if !w.naval.air_recon_spots.iter().any(|r| {
        r.observer == observer && r.ship == id && r.zone == zone && r.observed_hour == hour && naval_recon_visible(w, host, r, hour)
    }) {
        return;
    }
    let Some(ship) = naval_strength_ship(w, host, id) else {
        return;
    };
    let Some(target) = w.naval.runtime.ship(ShipId(id)).map(|s| s.owner) else {
        return;
    };
    if !recon_hostile(w, observer, target) {
        return;
    }
    let key = if ship.submarine { SearchTarget::Submarine(id) } else { SearchTarget::SurfaceShip(id) };
    insert_naval_strength_report(
        w,
        NavalStrengthObservation {
            observer,
            target,
            zone,
            source: 2,
            key,
            observed_hour: hour,
            quality: ContactQuality::Exact,
            ships: vec![ship],
            convoys: 0,
        },
    );
}

/// Call only at the actual convoy-contact producer, never for a mere fleet
/// observation or by scanning opponents during an engagement decision.
pub fn record_naval_convoy_observation(w: &mut World, host: &dyn NavalAirHost, observer: u16, target: u16, zone: u16, hour: u64) {
    if !recon_hostile(w, observer, target) {
        return;
    }
    let (trade, transfer) = crate::naval_invasion::convoy_engagement_roles(w, host, CountryId(target), Some(zone));
    let convoys = trade.saturating_add(transfer);
    if convoys == 0 {
        return;
    }
    insert_naval_strength_report(
        w,
        NavalStrengthObservation {
            observer,
            target,
            zone,
            source: 3,
            key: SearchTarget::Invalid,
            observed_hour: hour,
            quality: ContactQuality::Exact,
            ships: Vec::new(),
            convoys,
        },
    );
}

pub fn clear_naval_strength_country(w: &mut World, c: u16) {
    w.naval.strength_observations.retain(|r| r.observer != c && r.target != c);
}

pub fn prune_naval_strength_observations(w: &mut World) {
    // country_ai runs after the completed military hours but before day is
    // incremented. These are actual producer cursors, not report timestamps.
    let hour = [w.event_queue.script_military_hour, w.naval.search_runtime.last_hour, w.naval.air_recon_last_hour]
        .into_iter()
        .flatten()
        .fold(w.day as u64 * 24, u64::max);
    let mut rows = std::mem::take(&mut w.naval.strength_observations);
    rows.retain(|r| {
        recon_hostile(w, r.observer, r.target) && (r.observed_hour > hour || r.quality_at(hour, &w.st.defines) != ContactQuality::None)
    });
    w.naval.strength_observations = rows;
}

pub fn validate_naval_strength_observations(w: &World) -> bool {
    let limit = w.day as u64 * 24 + 24;
    w.naval.strength_observations.windows(2).all(|r| matches!(r, [a, b] if a.order() < b.order()))
        && w.naval.strength_observations.iter().all(|r| {
            (r.observer as usize)<w.st.n_countries
            &&(r.target as usize)<w.st.n_countries&&r.observer!=r.target&&(r.zone as usize)<w.st.num_sea_zones
            &&r.source<=3&&r.observed_hour<=limit&&r.quality!=ContactQuality::None
            &&((r.source==3&&r.key==SearchTarget::Invalid&&r.ships.is_empty()&&r.convoys>0)
                ||(r.source<3&&r.key!=SearchTarget::Invalid&&!r.ships.is_empty()&&r.convoys==0))
            &&r.ships.windows(2).all(|s| matches!(s, [a, b] if a.ship < b.ship))
            // ShipRuntime allocates from zero; it is a real first ShipId,
            // not an unknown-identity sentinel.
            &&r.ships.iter().all(|s|s.hp>0.0&&s.effective_hp>0.0
                &&[s.hp,s.effective_hp,s.armor,s.piercing,s.sub_attack].into_iter().chain(s.fire).all(|v|v.is_finite()&&v>=0.0))
        })
}

pub fn state_naval_strength_observations(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.naval.strength_observations);
    if !b.is_err() && !validate_naval_strength_observations(w) {
        b.fail("invalid naval strength observation");
    }
}

fn naval_enemy_view(w: &World, host: &dyn NavalAirHost, observers: &BTreeSet<u16>, zone: u16, hour: u64) -> EnemyView {
    let mut ships = BTreeMap::<u64, (u64, ContactQuality, NavalStrengthShip)>::new();
    let mut convoys = BTreeMap::<u16, (u64, u32, ContactQuality)>::new();
    for r in &w.naval.strength_observations {
        if r.zone != zone
            || !observers
                .iter()
                .any(|&c| recon_hostile(w, c, r.target) && crate::naval_spotting::naval_search_shared(w, host, c, r.observer))
        {
            continue;
        }
        let quality = r.quality_at(hour, &w.st.defines);
        if quality == ContactQuality::None {
            continue;
        }
        for s in &r.ships {
            let replace = ships.get(&s.ship).is_none_or(|old| (r.observed_hour, quality) > (old.0, old.1));
            if replace {
                ships.insert(s.ship, (r.observed_hour, quality, s.clone()));
            }
        }
        if r.source == 3 && convoys.get(&r.target).is_none_or(|old| r.observed_hour > old.0) {
            convoys.insert(r.target, (r.observed_hour, r.convoys, quality));
        }
    }
    let ranges = w.st.defines.naval_condition.intel_strength_half_range;
    let half = |q| match q {
        ContactQuality::Low => ranges[0] as f64,
        ContactQuality::Medium => ranges[1] as f64,
        _ => 0.0,
    };
    let half_range = ships.values().map(|(_, q, _)| half(*q)).chain(convoys.values().map(|(_, _, q)| half(*q))).fold(0.0, f64::max);
    let known = !ships.is_empty() || !convoys.is_empty();
    EnemyView {
        ships: ships.into_values().map(|(_, _, s)| s).collect(),
        convoys: aoww_types::cast::to_u32(convoys.values().map(|(_, n, _)| *n as u64).sum::<u64>().min(u32::MAX as u64)),
        half_range,
        known,
    }
}

fn naval_convoy_profile(w: &World) -> Option<ConvoyProfile> {
    let plan = w.st.equipment.resolve_design("convoy_1", None, &BTreeMap::new(), &BTreeMap::new()).ok()?;
    if !plan.complete {
        return None;
    }
    let stat = |key: &str| plan.stats.get(key).copied().filter(|v| v.is_finite() && *v >= 0.0);
    let hp = stat("max_strength")?;
    if hp <= 0.0 {
        return None;
    }
    Some(ConvoyProfile {
        hp,
        fire: [stat("lg_attack").unwrap_or(0.0), stat("hg_attack").unwrap_or(0.0), stat("torpedo_attack").unwrap_or(0.0)],
        armor: stat("armor_value").unwrap_or(0.0),
        piercing: stat("lg_armor_piercing").unwrap_or(0.0).max(stat("hg_armor_piercing").unwrap_or(0.0)),
    })
}

pub fn naval_engagement_assessment(
    w: &World,
    host: &dyn NavalAirHost,
    own: &[CombatShip],
    zone: u16,
    hour: u64,
) -> NavalEngagementAssessment {
    let observers = own.iter().filter(|s| s.hp > 0.0).map(|s| s.owner).collect::<BTreeSet<_>>();
    let mut ships = own.iter().filter(|s| s.hp > 0.0).map(snapshot).collect::<Vec<_>>();
    ships.sort_by_key(|s| s.ship);
    let own_convoys = aoww_types::cast::to_u32(
        observers
            .iter()
            .map(|&c| {
                let (a, b) = crate::naval_invasion::convoy_engagement_roles(w, host, CountryId(c), Some(zone));
                a as u64 + b as u64
            })
            .sum::<u64>()
            .min(u32::MAX as u64),
    );
    let view = naval_enemy_view(w, host, &observers, zone, hour);
    let template = if own_convoys > 0 || view.convoys > 0 { naval_convoy_profile(w) } else { None };
    let enemy_known = view.known && (view.convoys == 0 || template.is_some());
    let a = &w.st.defines.naval_aggression;
    let factor = w.st.defines.naval_condition.convoy_strength_factor as f64;
    NavalEngagementAssessment {
        own: force_strength(&ships, own_convoys, &view.ships, view.convoys, template, a, factor),
        enemy: enemy_known
            .then(|| force_strength(&view.ships, view.convoys, &ships, own_convoys, template, a, factor) * (1.0 + view.half_range)),
        known_hunters: view.ships.iter().filter(|s| s.sub_attack > 0.0).count(),
        own_convoys,
        enemy_convoys: view.convoys,
    }
}

pub fn naval_engagement_will_at(w: &World, host: &dyn NavalAirHost, sides: &[Vec<CombatShip>], zone: u16, hour: u64) -> [(bool, bool); 2] {
    if sides.len() != 2 {
        return [(false, false); 2];
    }
    [0, 1].map(|i| {
        let side = sides.get(i).map(Vec::as_slice).unwrap_or(&[]);
        side_engagement_will(w, host, side, zone, hour)
    })
}

/// A decision uses the observer's reports only. No enemy roster is needed.
pub(crate) fn side_engagement_will(w: &World, host: &dyn NavalAirHost, side: &[CombatShip], zone: u16, hour: u64) -> (bool, bool) {
    let estimate = naval_engagement_assessment(w, host, side, zone, hour);
    let value = naval_side_aggression(w, side, estimate.enemy.is_none_or(|enemy| estimate.own < enemy)) as f64;
    match estimate.enemy {
        Some(enemy) => (
            value > 0.0 && estimate.own * value >= enemy,
            estimate.own * value * (w.st.defines.naval_aggression.retreat_hysteresis as f64) < enemy,
        ),
        // No missing report is filled from the real enemy side. The
        // explicit always-engage setting may accept a known contact;
        // admission still requires the separate live contact gate.
        None => (side.iter().any(|s| s.hp > 0.0 && naval_ship_aggression_level(w, s.id, true) == 4), false),
    }
}

pub fn seed_for_test(w: &mut World, observer: u16, zone: u16, hour: u64, quality: ContactQuality, ships: &[CombatShip]) {
    w.naval.strength_observations.retain(|r| r.observer != observer);
    w.event_queue.script_military_hour = Some(hour);
    w.day = aoww_types::cast::to_u32(hour / 24);
    for s in ships.iter().filter(|s| s.hp > 0.0) {
        insert_naval_strength_report(
            w,
            NavalStrengthObservation {
                observer,
                target: s.owner,
                zone,
                source: 0,
                key: if s.role == ShipRole::Submarine { SearchTarget::Submarine(s.id.0) } else { SearchTarget::SurfaceShip(s.id.0) },
                observed_hour: hour,
                quality,
                ships: vec![snapshot(s)],
                convoys: 0,
            },
        );
    }
}
