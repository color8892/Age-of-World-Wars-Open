//! Engine rules (docs/air.md#air-war-score): war score from shot-down
//! aircraft, strategic bombing and sunk ships and convoys, with the monthly
//! decay of the bombing share.
use crate::{AirNavalContributionKind as Kind, NavalAirHost, date_of};
use aoww_navy::naval_ship_combat::{BattleReport, CombatShip};
use aoww_types::CountryId;
use aoww_world::World;
use std::collections::BTreeSet;

/// Share of a ship's crew lost for all of its hit points of damage, and when it sinks.
pub const NAVY_HIT_CASUALTY: f64 = 0.2;
pub const NAVY_SINK_CASUALTY: f64 = 0.5;

/// Aircraft of `victim` worth `ic` (industrial capacity) were shot down.
/// The enemies that fired share the score by their firepower
/// (`planes x attack`); `shooters` lists `(country, firepower)`.
pub fn record_air_kill_score(world: &mut World, host: &dyn NavalAirHost, victim: u16, ic: f64, shooters: &[(u16, f64)]) {
    let shooters: Vec<_> =
        shooters.iter().copied().filter(|&(c, w)| c != victim && w.is_finite() && w > 0.0 && world.wars.at_war(c, victim)).collect();
    let total: f64 = shooters.iter().map(|s| s.1).sum();
    if !ic.is_finite() || ic <= 0.0 || total <= 0.0 {
        return;
    }
    for (actor, weight) in shooters {
        host.credit_war_score(world, actor, victim, Kind::AirIcLoss, ic * weight / total);
    }
}

/// `hp` of buildings of `enemy` were destroyed by `actor`'s strategic
/// bombing. The share is tracked separately so it can decay.
/// Engine rule: the owner of a ship loses people when it is hit (`NAVY_HIT_CASUALTY` of the crew for the whole
/// hit points, in proportion to the damage) and when it sinks (`NAVY_SINK_CASUALTY` of the crew), scaled by
/// `1 + navy_casualty_on_hit` and `1 + navy_casualty_on_sink`.
pub fn apply_naval_casualties(w: &mut World, report: &BattleReport, sides: [&[CombatShip]; 2]) {
    for (side, outcome) in report.sides.iter().enumerate() {
        for o in &outcome.ships {
            let Some(ship) = sides.get(side.min(1)).and_then(|s| s.iter().find(|s| s.id == o.id)) else { continue };
            let crew = f64::from(ship.stats.manpower);
            if crew <= 0.0 {
                continue;
            }
            let share = if o.hp_before > 0.0 { f64::from(o.damage_taken / o.hp_before).clamp(0.0, 1.0) } else { 0.0 };
            lose_ship_crew(w, CountryId(o.owner), crew * NAVY_HIT_CASUALTY * share, false);
            if o.sunk {
                lose_ship_crew(w, CountryId(o.owner), crew * NAVY_SINK_CASUALTY, true);
            }
        }
    }
}

pub fn lose_ship_crew(w: &mut World, owner: CountryId, people: f64, sunk: bool) {
    let m = w.countries.country_mods.get(owner.index()).copied().unwrap_or_default();
    let factor = f64::from(if sunk { m.navy_casualty_on_sink } else { m.navy_casualty_on_hit });
    let loss = aoww_types::cast::f64_to_i64((people * (1.0 + factor).max(0.0)).round());
    if let Some(pool) = w.pools.manpower_mut(owner.index()) {
        *pool = (*pool - loss).max(0);
    }
}

pub fn record_bombing_score(w: &mut World, host: &dyn NavalAirHost, actor: u16, enemy: u16, hp: f64) {
    w.countries.add_weekly_bombed(enemy as usize, aoww_types::cast::f64_to_i64(hp.max(0.0) * 1_000_000.0));
    host.record_bombing_war_score(w, actor, enemy, hp);
}

pub fn record_sunk_convoy_score(w: &mut World, host: &dyn NavalAirHost, actor: u16, enemy: u16, convoys: i32) {
    if convoys > 0 {
        w.countries.add_weekly_convoys_lost(enemy as usize, i64::from(convoys));
        host.credit_war_score(w, actor, enemy, Kind::SunkConvoy, convoys as f64);
    }
}

/// The air-strike adapter calls this only on a successfully settled
/// surviving-to-sunk transition, using the destroyed ship's frozen value.
/// As with a naval battle's identified killer, the actual finishing attacker
/// earns the ship, not every country that previously requested damage.
pub fn record_air_sunk_ship_score(w: &mut World, host: &dyn NavalAirHost, actor: u16, ship: &CombatShip) {
    lose_ship_crew(w, CountryId(ship.owner), f64::from(ship.stats.manpower) * NAVY_SINK_CASUALTY, true);
    host.credit_war_score(w, actor, ship.owner, Kind::SunkShipManpower, ship.stats.manpower as f64);
    host.credit_war_score(w, actor, ship.owner, Kind::SunkShipIc, ship.stats.build_cost_ic as f64);
}

/// The ships a battle sank score for the side that sank them: its killer
/// ship's country, else the enemy countries present, equally.
pub fn record_sunk_ship_scores(w: &mut World, host: &dyn NavalAirHost, report: &BattleReport, sides: [&[CombatShip]; 2]) {
    apply_naval_casualties(w, report, sides);
    for rec in &report.sunk {
        let Some(ship) = sides.get(rec.side.min(1)).and_then(|s| s.iter().find(|s| s.id == rec.ship)) else { continue };
        let Some(enemies) = sides.get(1 - rec.side.min(1)).copied() else { continue };
        let killer = rec.by.and_then(|id| enemies.iter().find(|s| s.id == id)).map(|s| s.owner);
        let owners: Vec<u16> = match killer {
            Some(k) => vec![k],
            None => enemies.iter().map(|s| s.owner).collect::<BTreeSet<_>>().into_iter().collect(),
        };
        let n = owners.len().max(1) as f64;
        for actor in owners {
            host.credit_war_score(w, actor, rec.owner, Kind::SunkShipManpower, ship.stats.manpower as f64 / n);
            host.credit_war_score(w, actor, rec.owner, Kind::SunkShipIc, ship.stats.build_cost_ic as f64 / n);
        }
    }
}

/// On the first of each month the bombing share of every ledger row falls
/// by `WAR_SCORE_STRAT_BOMBING_DECAY_PER_CIVILIAN_FACTORY` per civilian
/// factory the bombed country has, never below zero. The same amount comes
/// off the war contribution it was added to.
pub fn decay_bombing_war_score(w: &mut World, host: &dyn NavalAirHost) {
    if w.countries.bombing_war_score.is_empty() || date_of(w.day).2 != 1 {
        return;
    }
    let per_factory = w.st.peace_rules.value("WAR_SCORE_STRAT_BOMBING_DECAY_PER_CIVILIAN_FACTORY");
    let economy = host.economy(w);
    let cuts = w.countries.decay_bombing_war_score(|r| {
        let civilian = economy.get(r.enemy as usize).map_or(0, |e| e.1).max(0) as f64;
        (per_factory * civilian).min(r.score).max(0.0)
    });
    // The cut of one row never depends on the war contributions, so they take the same cuts, in the
    // same order, after the rows instead of between them.
    for (actor, enemy, cut) in cuts {
        w.war.cut_first_war_contribution(actor, enemy, cut);
    }
}
