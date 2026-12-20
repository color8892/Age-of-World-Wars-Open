//! Governments in exile: who is exiled where, legitimacy, the scripts that set them, the daily
//! legitimacy change, and capitulation into exile. See docs/country.md#governments-in-exile.
//!
//! A capitulating country with a partner still fighting its enemies (faction, guarantor or other
//! co-belligerent) goes into exile there instead of being annexed (`check_capitulations`): the
//! enemies occupy its land without owning it, it keeps part of its stockpile and manpower, some
//! divisions escape to the host, and it stays in the war. In exile it gains manpower from its
//! occupied states, raises divisions at the host's capital once legitimacy allows, gives the host
//! factories by legitimacy, and makes occupation of its states harder.
use super::{
    Arc, Bin, CountryId, DivisionKind, KINDS, NO_HOP, NO_SLOT, NONE, PoliticsHost, TensionCause, World, is_puppet_of, kit_from_basic,
    province_has_core, same_faction, state_has_core, state_holder, state_population,
};
use crate::decision_lifecycle::targeted_legitimacy_daily;
use crate::special_projects::push_scientist_character;
use crate::world_view::{split_country_books, split_forces};
use aoww_logistics::lots::EquipmentDeficit;
use aoww_world::ledger::Asset;
pub use aoww_world::state::exile::{EscapingDivision, GeneratedLeader};
use std::collections::BTreeSet;

const DEFAULT_TEMPLATES: u32 = 4;
const DIVISION_COST: i64 = 1500;
const MANPOWER_PER_DIVISION: i64 = 10_000;

/// Every dynamic character, in its original global index order. The leader section
/// supplies military roles; the special-project section later supplies scientist roles.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct GeneratedCharacter {
    id: String,
    name: String,
}

impl aoww_save::Saveable for GeneratedCharacter {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self);
    }
}

/// Why a host cannot equip a government in exile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipExileError {
    /// The country is not in exile with this host.
    NotHosted,
    /// Below `GIE_EXILE_TROOP_RECRUITMENT_LEGITIMACY` (or the host lost its capital): no divisions to raise.
    Legitimacy,
    /// It has what it needs (no manpower for another division, or the equipment is there).
    NothingNeeded,
}

/// Why a host cannot reinstate a government in exile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReinstateExileError {
    /// The country is not in exile with this host.
    NotHosted,
    /// It is still capitulated: it holds no capital (`GIE_REINSTATE_DISABLED_CAPITULATED`).
    Capitulated,
}

/// The country `c` is exiled in, if any.
pub fn exile_host(w: &World, c: u16) -> Option<u16> {
    w.people.exile.hosts.get(c as usize).copied().flatten()
}

/// Legitimacy, 0..`GIE_MAX_LEGITIMACY`; 0 for a country that is not in exile.
pub fn legitimacy(w: &World, c: u16) -> f64 {
    w.politics.legitimacy.get(c as usize).map_or(0.0, |&l| l as f64 / 100.0)
}

/// `become_exiled_in = { target = TAG legitimacy = N }`: `c` becomes a government in exile in
/// `host` (moving from another host if it had one). Legitimacy is the given value, else 0.
/// False when the host is `c` itself, not alive, or an exile.
pub fn become_exiled_in(w: &mut World, c: u16, host: u16, legitimacy: Option<f64>) -> bool {
    let n = w.st.n_countries;
    if c == host
        || c as usize >= n
        || host as usize >= n
        || !w.alive.get(host as usize).copied().unwrap_or(false)
        || exile_host(w, host).is_some()
    {
        return false;
    }
    let value = legitimacy.filter(|v| v.is_finite()).unwrap_or(0.0);
    let cap = legitimacy_cap(w);
    let exile = &mut w.people.exile;
    let (Some(host_slot), Some(gained), Some(levels), Some(legitimacy_slot)) = (
        exile.hosts.get_mut(c as usize),
        exile.manpower_gained.get_mut(c as usize),
        exile.leader_levels.get_mut(c as usize),
        w.politics.legitimacy.get_mut(c as usize),
    ) else {
        return false;
    };
    if host_slot.is_none() {
        *gained = 0;
        *levels = 0;
    }
    *host_slot = Some(host);
    *legitimacy_slot = aoww_types::cast::f64_to_i32((value * 100.0).round()).clamp(0, cap);
    // Governments `c` was hosting move on now: an exile does not host.
    for other in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if exile_host(w, other) == Some(c) {
            rehost_exile(w, other);
        }
    }
    true
}

/// Whether `c` capitulated into exile: an exile that holds no capital. A script-made exile
/// that still holds its land (Norway's decision) has not capitulated.
pub fn exile_capitulated(w: &World, c: u16) -> bool {
    exile_host(w, c).is_some() && w.capital.get(c as usize).is_none_or(|&p| p == u32::MAX)
}

/// Each living government in exile with the countries at war with it that hold one of its
/// core provinces (both sorted), for the combat bonuses against occupiers. Empty without exiles.
pub fn exile_occupiers(w: &World) -> Vec<(u16, Vec<u16>)> {
    let mut out: Vec<_> = (0..aoww_types::cast::to_u16(w.st.n_countries))
        .filter(|&c| exile_host(w, c).is_some() && w.alive.get(usize::from(c)) == Some(&true))
        .map(|c| (c, Vec::new()))
        .collect();
    if out.is_empty() {
        return out;
    }

    // The province-to-state index is authoritative even for split states.
    // Read it once, checking only exiles with a core at the current site.
    let mut row = vec![usize::MAX; w.st.n_countries];
    for (i, &(c, _)) in out.iter().enumerate() {
        if let Some(slot) = row.get_mut(usize::from(c)) {
            *slot = i;
        }
    }
    for (&state, &holder) in w.st.state_for_province.iter().zip(&w.controller) {
        if state.is_none() || holder == NONE {
            continue;
        }
        let Some(cores) = w.state_grid.state_cores.get(state.index()) else { continue };
        for &c in cores {
            let Some((_, occupiers)) = row.get(usize::from(c)).and_then(|&i| out.get_mut(i)) else { continue };
            if holder != c && w.wars.at_war(c, holder.raw()) {
                occupiers.push(holder.raw());
            }
        }
    }
    for (_, occupiers) in &mut out {
        occupiers.sort_unstable();
        occupiers.dedup();
    }
    out
}

/// `end_exile`, and an exile reinstated by liberation: the government returns home and
/// `on_exile_government_reinstated` runs (ROOT the exile, FROM the old host). False when `c`
/// is not in exile.
pub fn end_exile(w: &mut World, ph: &dyn PoliticsHost, c: u16) -> bool {
    let Some(host) = exile_host(w, c) else { return false };
    if let Some(slot) = w.people.exile.hosts.get_mut(c as usize) {
        *slot = None;
    }
    if let Some(slot) = w.politics.legitimacy.get_mut(c as usize) {
        *slot = 0;
    }
    ph.fire_on_action(w, "on_exile_government_reinstated", CountryId(c), host);
    true
}

/// Whether `host` may equip exile `c` now (`DiplomacyCommand::EquipExile`): `c` is in exile there,
/// may raise divisions (`GIE_EXILE_TROOP_RECRUITMENT_LEGITIMACY`) and lacks equipment.
pub fn check_equip_exile(w: &World, ph: &dyn PoliticsHost, host: u16, c: u16) -> Result<(), EquipExileError> {
    if exile_host(w, c) != Some(host) {
        return Err(EquipExileError::NotHosted);
    }
    if deployment_capital(w, c).is_none() {
        return Err(EquipExileError::Legitimacy);
    }
    if exile_equipment_gap(w, ph, c).iter().all(|&n| n == 0) {
        return Err(EquipExileError::NothingNeeded);
    }
    Ok(())
}

/// Whether `host` may reinstate exile `c` (the manage-exiles window's Reinstate button): `c`
/// is in exile there and not capitulated (it holds a capital again, or never lost it).
pub fn check_reinstate_exile(w: &World, host: u16, c: u16) -> Result<(), ReinstateExileError> {
    if exile_host(w, c) != Some(host) {
        return Err(ReinstateExileError::NotHosted);
    }
    if exile_capitulated(w, c) {
        return Err(ReinstateExileError::Capitulated);
    }
    Ok(())
}

/// `add_legitimacy = N`, clamped to 0..cap. Only a government in exile has legitimacy.
pub fn add_legitimacy(w: &mut World, c: u16, amount: f64) -> bool {
    if exile_host(w, c).is_none() || !amount.is_finite() {
        return false;
    }
    let cap = legitimacy_cap(w);
    let Some(l) = w.politics.legitimacy.get_mut(c as usize) else { return false };
    *l = aoww_types::cast::to_i32((*l as i64 + aoww_types::cast::f64_to_i64((amount * 100.0).round())).clamp(0, cap as i64));
    true
}

/// Where a capitulating `c` can go into exile. A host is alive, not an exile, not at war with
/// `c`, not `c`'s own subject (France's mandates join its wars) and at war with one of `enemies`. In order: `c`'s faction leader, another faction
/// partner, a country guaranteeing `c`, any other co-belligerent ??which must be at war with
/// the main occupier (the enemy holding most of `c`'s core provinces, as the capitulation's
/// winner), so a country fighting a different war of one of the enemies does not qualify.
/// Within a rank the most war contribution against these enemies, then the lowest index. The
/// rank order beyond the faction is an engine choice (the game files do not state it).
pub fn gie_host_for(w: &World, c: u16, enemies: &[u16]) -> Option<u16> {
    let mut held = vec![0u32; w.st.n_countries];
    for (p, &holder) in w.controller.iter().enumerate() {
        if holder != NONE
            && enemies.contains(&holder.raw())
            && province_has_core(w, CountryId(c), p)
            && let Some(count) = held.get_mut(holder.index())
        {
            *count += 1;
        }
    }
    let occupier = enemies.iter().copied().max_by_key(|&e| (held.get(e as usize).copied().unwrap_or(0), std::cmp::Reverse(e)));
    let leader = w.diplomacy.factions.leader.get(c as usize).copied().flatten();
    let rank = |h: u16| {
        if Some(h) == leader && same_faction(w, c, h) {
            3
        } else if same_faction(w, c, h) {
            2
        } else if w.diplomacy.guarantees.get(h as usize).is_some_and(|g| g.contains(&c)) {
            1
        } else {
            0
        }
    };
    let fits = |h: u16| {
        h != c
            && w.alive.get(h as usize).copied().unwrap_or(false)
            && exile_host(w, h).is_none()
            && !w.wars.at_war(c, h)
            && !is_puppet_of(w, h, c)
            && enemies.iter().any(|&e| w.wars.at_war(h, e))
            && (rank(h) > 0 || occupier.is_some_and(|o| w.wars.at_war(h, o)))
    };
    (0..aoww_types::cast::to_u16(w.st.n_countries)).filter(|&h| fits(h)).max_by(|&a, &b| {
        rank(a)
            .cmp(&rank(b))
            .then(war_contribution_against(w, a, enemies).total_cmp(&war_contribution_against(w, b, enemies)))
            .then(b.cmp(&a))
    })
}

/// Capitulation into exile, after `check_capitulations` has handed `c`'s provinces to the
/// coalition (control only: the states stay `c`'s). Starting legitimacy decides how much
/// survives: `GIE_CAPITULATE_MAX_STOCKPILE_TRANSFER` ? legitimacy/100 of the stockpile, trains,
/// fuel and convoys (nothing below `GIE_CAPITULATE_MIN_LEGIT_FOR_TRANSFER`), the rest going to
/// the coalition as in an annexation; and `GIE_ESCAPING_DIVISIONS_AMOUNT_RATIO` ?
/// legitimacy/100 of the divisions (rounded down, lowest ids first), which move to the host's
/// capital (`GIE_ESCAPING_DIVISIONS_TRANSFER_DAYS` later, off the map until then) with
/// `GIE_ESCAPING_DIVISIONS_XP_BOOST` more experience and
/// `GIE_ESCAPING_DIVISIONS_EQUIPMENT_RATIO` of their equipment while the others are destroyed;
/// the coalition captures what they leave behind as it does the destroyed divisions' kit. The navy is lost as in an annexation. `c` stays alive
/// and at war; `on_capitulation` runs (ROOT `c`, FROM the winner), not `on_annex`.
pub fn capitulate_into_exile(w: &mut World, ph: &dyn PoliticsHost, c: u16, host: u16, enemies: &[u16], taken: &[u32], winner: u16) {
    if crate::occupation::release_country_garrison(w, CountryId(c)).is_err() {
        return;
    }
    let ci = c as usize;
    let legitimacy = gie_starting_legitimacy(w, c, enemies);
    let d = &w.st.defines;
    let unit = legitimacy / d.gie_max_legitimacy.max(1.0) as f64;
    let keep = if legitimacy >= d.gie_stockpile_transfer_min_legitimacy as f64 { d.gie_stockpile_transfer_max as f64 * unit } else { 0.0 };
    let mut fielded: Vec<u32> = w.divisions.iter().filter(|x| x.owner == c && x.strength > 0).map(|x| x.id).collect();
    fielded.sort_unstable();
    let escaping = aoww_types::cast::f64_to_usize((fielded.len() as f64 * d.gie_escaping_divisions_ratio as f64 * unit).floor());
    let refuge = w.capital.get(host as usize).copied().filter(|&p| p != u32::MAX);
    let escaped: BTreeSet<u32> = if refuge.is_some() { fielded.iter().take(escaping).copied().collect() } else { BTreeSet::new() };
    let abandoned = escape_with_equipment(w, ph, &escaped);
    ph.hand_over_capitulation_spoils(w, CountryId(c), enemies, taken, winner, keep, &escaped, abandoned);
    let xp_boost = aoww_types::cast::f64_to_u32((w.st.defines.gie_escaping_xp_boost as f64 * 10_000.0).round());
    ph.detach_from_plans(w, CountryId(c), &fielded);
    for x in split_forces(w).0.divisions.iter_mut().filter(|x| x.owner == c) {
        if escaped.contains(&x.id) {
            x.exp = aoww_types::cast::to_u16((x.exp as u32 + xp_boost).min(10_000));
        } else {
            x.strength = 0;
        }
    }
    let arrives = w.day.saturating_add(w.st.defines.gie_escape_transfer_days);
    send_escaping_divisions(w, ph, &escaped, arrives);
    ph.reconcile_land_reserves(w);
    if let Some(ships) = w.pools.count_mut(Asset::Ships, ci) {
        *ships = 0;
    }
    if let Some(submarines) = w.pools.count_mut(Asset::Submarines, ci) {
        *submarines = 0;
    }
    if let Some(capital) = split_country_books(w).0.capital.get_mut(ci) {
        *capital = aoww_types::ProvinceId(u32::MAX);
    }
    // `COUNTRY_MANPOWER_CAPITULATED_FREE_POOL_FACTOR` of the pool stays; `GIE_CONVOY_ON_CREATION`.
    let manpower_kept = w.st.defines.gie_capitulated_manpower_kept as f64;
    if let Some(manpower) = w.pools.manpower_mut(ci) {
        *manpower = aoww_types::cast::f64_to_i64((*manpower as f64 * manpower_kept).floor());
    }
    let convoys_added = w.st.defines.gie_convoys_on_creation;
    if let Some(convoys) = w.pools.count_mut(Asset::Convoys, ci) {
        *convoys = convoys.saturating_add(convoys_added);
    }
    become_exiled_in(w, c, host, Some(legitimacy));
    ph.add_tension(w, 20, TensionCause::Capitulation, CountryId(c), winner);
    ph.fire_on_action(w, "on_capitulation", CountryId(c), winner);
}

/// Whether every state `c` owns is held by `c`, its host or a faction partner. A country that
/// owns nothing is not liberated.
pub fn exile_liberated(w: &World, c: u16, host: u16) -> bool {
    let mut owned = w.state_owner.iter().enumerate().filter(|&(_, &owner)| owner == c).map(|(i, _)| i).peekable();
    owned.peek().is_some()
        && owned.all(|i| {
            let holder = state_holder(w, i);
            holder == c || holder == host || (holder != NONE && same_faction(w, c, holder))
        })
}

/// Daily: `legitimacy_daily` (its gains scaled by `legitimacy_gain_factor`), and once the
/// exile's land is liberated `GIE_LIBERATED_NATION_DAILY_LEGITIMACY_CHANGE`; at 0 a liberated
/// exile is reinstated. Exile manpower is added (`exile_manpower_gain`). An exile whose host died
/// moves to the next host by `gie_host_for`, keeping
/// `GIE_EXILE_TRANSFER_ON_LEADER_CAPITULATION_MANPOWER_FACTOR` of its manpower; with none it
/// leaves exile without the reinstatement on_action.
pub fn tick_exiles(w: &mut World, ph: &dyn PoliticsHost) {
    // The day each country's current stretch of war began, for starting legitimacy.
    for c in 0..w.st.n_countries {
        let at_war = w.wars.any(aoww_types::cast::to_u16(c));
        let Some(since) = w.war.war_since.get_mut(c) else { continue };
        if !at_war {
            *since = u32::MAX;
        } else if *since == u32::MAX {
            *since = w.day;
        }
    }
    land_escaped_divisions(w);
    if w.people.exile.hosts.iter().all(Option::is_none) {
        return;
    }
    let cap = legitimacy_cap(w);
    for c in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        let Some(host) = exile_host(w, c) else { continue };
        if !w.alive.get(c as usize).copied().unwrap_or(false) {
            if let Some(slot) = w.people.exile.hosts.get_mut(c as usize) {
                *slot = None;
            }
            if let Some(slot) = w.politics.legitimacy.get_mut(c as usize) {
                *slot = 0;
            }
            continue;
        }
        if (!w.alive.get(host as usize).copied().unwrap_or(false) || exile_host(w, host).is_some()) && !rehost_exile(w, c) {
            continue;
        }
        let host = exile_host(w, c).unwrap_or(host);
        let recruits = exile_manpower_gain(w, c);
        if let Some(veteran) = w.people.exile.veteran_manpower.get_mut(c as usize) {
            *veteran += recruits;
        }
        if let Some(gained) = w.people.exile.manpower_gained.get_mut(c as usize) {
            *gained += recruits;
        }
        let mods = w.countries.country_mods.get(c as usize).copied().unwrap_or_default();
        let mut daily = mods.legitimacy_daily as f64;
        if daily > 0.0 {
            daily *= (1.0 + mods.legitimacy_gain_factor as f64).max(0.0);
        }
        // What other countries aim at this exile with `targeted_legitimacy_daily` adds, losses included.
        daily += targeted_legitimacy_daily(w, ph, c);
        let liberated = exile_liberated(w, c, host);
        if liberated {
            daily += w.st.defines.gie_liberated_daily_legitimacy as f64;
        }
        let Some(slot) = w.politics.legitimacy.get_mut(c as usize) else { continue };
        let l = aoww_types::cast::to_i32((*slot as i64 + aoww_types::cast::f64_to_i64((daily * 100.0).round())).clamp(0, cap as i64));
        *slot = l;
        if liberated && l == 0 {
            end_exile(w, ph, c);
            continue;
        }
        grant_exile_leaders(w, c, host);
        rebase_exile_wings(w, ph, c, host);
        equip_exile(w, ph, c, host);
    }
}

/// Whether `host` hosts any government in exile.
pub fn is_exile_host(w: &World, host: u16) -> bool {
    w.people.exile.hosts.contains(&Some(host))
}

/// Native starting XP level, converted using the air branch's actual thresholds.
pub fn exile_starting_wing_experience(w: &World, owner: CountryId) -> u16 {
    if exile_host(w, owner.raw()).is_none() {
        return 0;
    }
    let level = usize::from(w.st.defines.gie_exile_air_start_experience);
    if level == 0 || w.st.defines.air_wing_xp_max <= 0.0 {
        0
    } else {
        aoww_types::cast::f32_to_u16(
            (w.st.defines.air_wing_xp_levels.get(level - 1).copied().unwrap_or(0.0) / w.st.defines.air_wing_xp_max * 10_000.0)
                .round()
                .clamp(0.0, 10_000.0),
        )
    }
}

pub fn exile_deployment_training_cap(w: &World, owner: CountryId) -> u16 {
    let level = usize::from(if exile_host(w, owner.raw()).is_some() {
        w.st.defines.gie_exile_troops_deploy_training_max_level
    } else {
        w.st.defines.training_max_level
    });
    if level == 0 {
        0
    } else {
        aoww_types::cast::f32_to_u16(
            (w.st.defines.unit_exp_levels.get(level - 1).copied().unwrap_or(0.0) * 10_000.0).round().clamp(0.0, u16::MAX as f32),
        )
    }
}

fn legitimacy_cap(w: &World) -> i32 {
    aoww_types::cast::f64_to_i32((w.st.defines.gie_max_legitimacy as f64 * 100.0).round())
}

/// Where `c` deploys new divisions: its capital while it controls it; a government in exile
/// with `GIE_EXILE_TROOP_RECRUITMENT_LEGITIMACY` uses its host's capital. None otherwise.
pub fn deployment_capital(w: &World, c: u16) -> Option<u32> {
    let ci = c as usize;
    if !w.alive.get(ci).copied().unwrap_or(false) {
        return None;
    }
    let own = w.capital.get(ci).copied()?;
    if own != u32::MAX && w.controller.get(own.index()) == Some(&aoww_types::CountryId(c)) {
        return Some(own.raw());
    }
    let host = exile_host(w, c)?;
    let cap = w.capital.get(host as usize).copied()?;
    (legitimacy(w, c) >= w.st.defines.gie_troop_recruitment_legitimacy as f64
        && cap != u32::MAX
        && w.controller.get(cap.index()) == Some(&aoww_types::CountryId(host)))
    .then_some(cap.raw())
}

/// Per country: (military, civilian) factories it receives from the governments in exile it
/// hosts, `GIE_HOST_MIC/CIC_FROM_LEGITIMACY_MAX` ? legitimacy/100 each, rounded down.
pub fn gie_host_factories(w: &World) -> Vec<(i32, i32)> {
    let mut out = vec![(0, 0); w.st.n_countries];
    if w.people.exile.hosts.iter().all(Option::is_none) {
        return out;
    }
    let d = &w.st.defines;
    for (c, host) in w.people.exile.hosts.iter().enumerate() {
        let Some(h) = host else { continue };
        let unit = legitimacy(w, aoww_types::cast::to_u16(c)) / d.gie_max_legitimacy.max(1.0) as f64;
        let Some(slot) = out.get_mut(*h as usize) else { continue };
        slot.0 += aoww_types::cast::f64_to_i32((d.gie_host_mil_max as f64 * unit).floor());
        slot.1 += aoww_types::cast::f64_to_i32((d.gie_host_civ_max as f64 * unit).floor());
    }
    // A host with `military_factory_donations` or `industrial_factory_donations` (the expatriate donations
    // decision) gets that many more from its exiles, once.
    for (h, slot) in out.iter_mut().enumerate() {
        if w.people.exile.hosts.contains(&Some(aoww_types::cast::to_u16(h))) {
            let m = w.countries.country_mods.get(h).copied().unwrap_or_default();
            slot.0 += aoww_types::cast::f32_to_i32(m.military_factory_donations.max(0.0).floor());
            slot.1 += aoww_types::cast::f32_to_i32(m.industrial_factory_donations.max(0.0).floor());
        }
    }
    out
}

/// Per country: dockyards it receives from the governments in exile it hosts (`dockyard_donations`).
pub fn gie_host_dockyards(w: &World) -> Vec<i32> {
    (0..w.st.n_countries)
        .map(|h| {
            if w.people.exile.hosts.contains(&Some(aoww_types::cast::to_u16(h))) {
                w.countries.country_mods.get(h).map_or(0, |m| aoww_types::cast::f32_to_i32(m.dockyard_donations.max(0.0).floor()))
            } else {
                0
            }
        })
        .collect()
}

/// War score earned by a government in exile's own units raises its legitimacy by
/// `GIE_WARSCORE_GAIN_LEGITIMACY_FACTOR` per point. Nothing for other countries.
pub fn exile_war_score_legitimacy(w: &mut World, c: u16, score: f64) {
    if score > 0. && exile_host(w, c).is_some() {
        add_legitimacy(w, c, score * w.st.defines.gie_warscore_legitimacy as f64);
    }
}

/// The war contribution `c` recorded against any of `enemies`.
fn war_contribution_against(world: &World, c: u16, enemies: &[u16]) -> f64 {
    world.war.war_contribution.iter().filter(|w| w.actor == c && enemies.contains(&w.enemy)).map(|w| w.score).sum()
}

/// Starting legitimacy on capitulation: `c`'s share (in percent) of its side's war contribution
/// against `enemies` times `GIE_CAPITULATION_LEGITIMACY_WARSCORE_FACTOR`, plus the weeks it has
/// been at war times `GIE_CAPITULATION_LEGITIMACY_WARLENGTH_FACTOR`, within 0..cap.
pub fn gie_starting_legitimacy(world: &World, c: u16, enemies: &[u16]) -> f64 {
    let own = war_contribution_against(world, c, enemies);
    let side: f64 = world
        .war
        .war_contribution
        .iter()
        .filter(|w| enemies.contains(&w.enemy) && !enemies.contains(&w.actor) && !world.wars.at_war(w.actor, c))
        .map(|w| w.score)
        .sum();
    let share = if side > 0.0 { own / side * 100.0 } else { 0.0 };
    let since = world.war.war_since.get(c as usize).copied().unwrap_or(u32::MAX);
    let weeks = if since == u32::MAX { 0.0 } else { (world.day.saturating_sub(since) / 7) as f64 };
    let d = &world.st.defines;
    (share * d.gie_legitimacy_per_contribution as f64 + weeks * d.gie_legitimacy_per_war_week as f64)
        .clamp(0.0, d.gie_max_legitimacy as f64)
}

/// Takes escaping divisions off the map until `arrives`: out of their armies, plans and front
/// lines, their equipment shortage kept with them (named models become anonymous).
fn send_escaping_divisions(w: &mut World, ph: &dyn PoliticsHost, escaped: &BTreeSet<u32>, arrives: u32) {
    if escaped.is_empty() {
        return;
    }
    ph.reconcile_equipment_deficits(w);
    ph.reconcile_named_divisions(w);
    let mut leaving = Vec::new();
    split_forces(w).0.divisions.retain(|d| {
        let going = escaped.contains(&d.id);
        if going {
            leaving.push(*d);
        }
        !going
    });
    for mut d in leaving {
        let missing = ph.division_equipment_missing(w, &d);
        w.equipment.clear_division_deficit(d.id);
        w.equipment.take_division_equipment(d.id);
        d.next = NO_HOP;
        d.order = NO_HOP;
        d.order_slot = NO_SLOT;
        d.front = aoww_types::CountryId(NONE);
        d.army = NONE;
        d.progress_m = 0;
        d.entrenchment = 0;
        d.planning = 0;
        w.people.exile.escapes.push(EscapingDivision { division: d, arrives, missing });
    }
    let (forces, _) = split_forces(w);
    for a in &mut forces.army_command.armies {
        a.divisions.retain(|id| !escaped.contains(id));
    }
    forces.army_command.front_line.retain(|id| !escaped.contains(id));
}

/// Where `c`'s escaping divisions arrive: its host's capital while the host holds it; a
/// government no longer in exile, its own capital. None while neither is available.
fn escape_destination(w: &World, c: u16) -> Option<u32> {
    let at = exile_host(w, c).unwrap_or(c);
    let cap = w.capital.get(at as usize).copied().filter(|&p| p != u32::MAX)?;
    (w.controller.get(cap.index()) == Some(&aoww_types::CountryId(at))).then_some(cap.raw())
}

/// Daily: escaping divisions whose transfer is over arrive (or wait while there is nowhere to
/// land); those of a country that is gone are lost.
fn land_escaped_divisions(w: &mut World) {
    if w.people.exile.escapes.is_empty() {
        return;
    }
    let mut waiting = Vec::new();
    for e in std::mem::take(&mut w.people.exile.escapes) {
        let c = e.division.owner;
        if !w.alive.get(c.index()).copied().unwrap_or(false) {
            continue;
        }
        match escape_destination(w, c.raw()).filter(|_| e.arrives <= w.day) {
            Some(p) => {
                let mut d = e.division;
                d.loc = p;
                if e.missing.iter().any(|&n| n > 0) {
                    w.equipment.set_division_deficit(d.id, EquipmentDeficit { division: d.id, strength: d.strength, missing: e.missing });
                }
                split_forces(w).0.divisions.push(d);
            }
            None => waiting.push(e),
        }
    }
    w.people.exile.escapes = waiting;
}

/// Escaping divisions keep at most `GIE_ESCAPING_DIVISIONS_EQUIPMENT_RATIO` of the equipment
/// their strength needs (rounded down per category); returns what they leave behind.
fn escape_with_equipment(w: &mut World, ph: &dyn PoliticsHost, escaped: &BTreeSet<u32>) -> [i64; KINDS] {
    let mut abandoned = [0i64; KINDS];
    if escaped.is_empty() {
        return abandoned;
    }
    ph.reconcile_equipment_deficits(w);
    ph.reconcile_named_divisions(w);
    let ratio = w.st.defines.gie_escaping_equipment_ratio as f64;
    for &id in escaped {
        let Some(d) = w.divisions.iter().find(|d| d.id == id).copied() else { continue };
        let (need, held) = (ph.division_equipment_required(w, &d), ph.division_equipment_held(w, &d));
        for (k, ((&held_k, &need_k), left)) in held.iter().zip(&need).zip(abandoned.iter_mut()).enumerate() {
            let excess = held_k - aoww_types::cast::f64_to_i64((need_k as f64 * ratio).floor());
            if excess > 0 {
                *left += ph.lose_division_equipment_reconciled(w, id, k, excess, None).unwrap_or(0);
            }
        }
    }
    abandoned
}

/// Moves exile `c` off a host that fell or went into exile itself: the next host by
/// `gie_host_for` takes it in, and it keeps
/// `GIE_EXILE_TRANSFER_ON_LEADER_CAPITULATION_MANPOWER_FACTOR` of its manpower. With none it
/// leaves exile (no reinstatement on_action) and, still at war without land, the capitulation
/// rules annex it. Returns whether it is still in exile.
fn rehost_exile(w: &mut World, c: u16) -> bool {
    let enemies: Vec<u16> = w.wars.enemies(c).collect();
    if let Some(slot) = w.people.exile.hosts.get_mut(c as usize) {
        *slot = None;
    }
    match gie_host_for(w, c, &enemies) {
        Some(new_host) => {
            if let Some(slot) = w.people.exile.hosts.get_mut(c as usize) {
                *slot = Some(new_host);
            }
            let kept = w.st.defines.gie_transfer_manpower_kept as f64;
            if let Some(manpower) = w.pools.manpower_mut(c as usize) {
                *manpower = aoww_types::cast::f64_to_i64((*manpower as f64 * kept).floor());
            }
            true
        }
        None => {
            if let Some(legitimacy) = w.politics.legitimacy.get_mut(c as usize) {
                *legitimacy = 0;
            }
            false
        }
    }
}

/// Whether `owner` may fly from air bases its host holds: a government in exile with
/// `GIE_EXILE_AIR_RECRUITMENT_LEGITIMACY`.
pub fn flies_from_host(w: &World, owner: CountryId, holder: CountryId) -> bool {
    exile_host(w, owner.raw()) == Some(holder.raw()) && legitimacy(w, owner.raw()) >= w.st.defines.gie_air_recruitment_legitimacy as f64
}

/// An AI government in exile that may fly from its host moves wings stranded on lost bases to
/// the host's largest air base (lowest state first). Nothing moves for the player's country.
fn rebase_exile_wings(world: &mut World, ph: &dyn PoliticsHost, c: u16, host: u16) {
    if world.session.human_country == Some(c) || !flies_from_host(world, CountryId(c), CountryId(host)) {
        return;
    }
    let stranded: Vec<u32> = world
        .air
        .wings
        .iter()
        .filter(|w| {
            w.owner == c
                && !aoww_world::shared_reads::is_carrier_air_wing(world, w.id)
                && !ph.is_air_base_of(world, w.base_state as usize, CountryId(c))
        })
        .map(|w| w.id)
        .collect();
    if stranded.is_empty() {
        return;
    }
    let Some(base) = world
        .buildings
        .state_air_base
        .iter()
        .enumerate()
        .filter(|&(s, &level)| s < world.st.states.len() && state_holder(world, s) == host && level > 0)
        .max_by_key(|&(s, &level)| (level, std::cmp::Reverse(s)))
        .map(|(s, _)| s)
    else {
        return;
    };
    for id in stranded {
        if let Some(w) = split_forces(world).0.air.wings.iter_mut().find(|w| w.id == id) {
            w.base_state = aoww_types::cast::to_u16(base);
            w.days_in_zone = 0;
        }
        ph.refresh_air_wing_efficiency(world, id);
    }
}

/// Makes an exiled army leader of `exile` and gives it to `recipient`: a corps commander of
/// `GIE_EXILE_ARMY_LEADER_START_LEVEL`, named from the exile's `common/names` (a numbered name
/// without them). Returns its character index.
pub fn grant_exile_army_leader(w: &mut World, exile: u16, recipient: u16) -> u32 {
    let tag = w.st.tags.get(exile as usize).cloned().unwrap_or_default();
    let n = w.people.generated_leaders.iter().filter(|l| l.nationality == exile).count();
    let name = match w.people.character_data.names.get(&tag) {
        Some((first, last)) => {
            // A fixed name per (exile, n), independent of the run.
            let mut names = aoww_types::rng::StreamRng::new(aoww_types::rng::Stream::ExileLeaderName, &[u64::from(exile), n as u64]);
            match (first.get(names.index(first.len())), last.get(names.index(last.len()))) {
                (Some(first), Some(last)) => format!("{first} {last}"),
                _ => format!("{tag} {}", n + 1),
            }
        }
        None => format!("{tag} {}", n + 1),
    };
    let mut id = format!("{tag}_exile_leader_{}", n + 1);
    while w.people.character_data.by_id.contains_key(&id) {
        id.push('_');
    }
    let m = w.countries.country_mods.get(recipient as usize).copied().unwrap_or_default();
    let levels = |x: f32| aoww_types::cast::f32_to_u8(x.round().clamp(0.0, f32::from(aoww_data::characters::SKILL_MAX)));
    let skill = (w.st.defines.gie_army_leader_start_level + levels(m.army_leader_start_level)).min(aoww_data::characters::SKILL_MAX);
    let bonus = [
        levels(m.army_leader_start_attack_level),
        levels(m.army_leader_start_defense_level),
        levels(m.army_leader_start_planning_level),
        levels(m.army_leader_start_logistics_level),
    ];
    let leader = GeneratedLeader { id: id.clone(), name, nationality: exile, skill, bonus };
    let index = add_generated_character(w, &leader);
    w.people.generated_leaders.push(leader);
    if let Some(set) = w.people.characters.get_mut(recipient as usize) {
        set.insert(id);
    }
    index
}

/// Appends a generated leader's character to this world's characters.
fn add_generated_character(w: &mut World, leader: &GeneratedLeader) -> u32 {
    let data = Arc::make_mut(&mut w.people.character_data);
    let index = aoww_types::cast::to_u32(data.characters.len());
    data.by_id.insert(leader.id.clone(), index);
    data.characters.push(leader.character());
    if w.people.character_flags.len() < data.characters.len() {
        w.people.character_flags.resize(data.characters.len(), Default::default());
    }
    index
}

/// Exiled army leaders: each `GIE_EXILE_ARMY_LEADER_LEGITIMACY_LEVELS` level reached since
/// going into exile grants one, to the exile when it is the player's country and to its host
/// otherwise (the AI host commands the exile's forces, as the game's tooltip says).
fn grant_exile_leaders(w: &mut World, c: u16, host: u16) {
    let legitimacy = legitimacy(w, c);
    let levels = w.st.defines.gie_army_leader_levels.clone();
    for (k, &level) in levels.iter().take(8).enumerate() {
        let bit = 1u8 << k;
        let Some(reached) = w.people.exile.leader_levels.get_mut(c as usize) else { return };
        if *reached & bit == 0 && legitimacy >= level as f64 {
            *reached |= bit;
            let recipient = if w.session.human_country == Some(c) { c } else { host };
            grant_exile_army_leader(w, c, recipient);
        }
    }
}

/// One division of `c`'s AI infantry template (the one `recruit_ai_divisions` falls back to):
/// its equipment and manpower.
pub fn ai_infantry_cost(w: &World, c: usize) -> ([i64; KINDS], i64) {
    let templates = w.training_state.templates.get(c);
    let template = templates
        .into_iter()
        .flatten()
        .enumerate()
        .skip(DEFAULT_TEMPLATES as usize)
        .find(|(_, t)| t.kind == DivisionKind::Infantry)
        .map_or(0, |(i, _)| i);
    match templates.and_then(|row| row.get(template)) {
        Some(t) => (t.equipment_costs_from(&w.st.unit_data), t.manpower_cost_from(&w.st.unit_data)),
        None => (kit_from_basic([DIVISION_COST, 0, 0, 0, 0]), MANPOWER_PER_DIVISION),
    }
}

/// What government in exile `c` lacks beyond its own stockpile: a division of its AI
/// infantry template when it has the manpower and raises divisions itself, what its training
/// queue still needs, and its divisions' equipment shortages.
pub fn exile_equipment_gap(w: &World, ph: &dyn PoliticsHost, c: u16) -> [i64; KINDS] {
    let ci = c as usize;
    let mut need = [0i64; KINDS];
    let (recruit, manpower) = ai_infantry_cost(w, ci);
    let manual = w.training_state.recruit_manual.get(ci).copied().unwrap_or(true);
    if !manual && w.people.exile.veteran_manpower.get(ci).copied().unwrap_or(0) >= manpower {
        need = recruit;
    }
    for t in w.training_state.training.get(ci).into_iter().flatten() {
        if let Some(tmpl) = w.training_state.templates.get(ci).and_then(|row| row.get(t.template_id as usize)) {
            let full = tmpl.equipment_costs_from(&w.st.unit_data);
            for ((slot, &cost), &have) in need.iter_mut().zip(&full).zip(&t.equipment) {
                *slot += (cost - have).max(0);
            }
        }
    }
    for d in w.divisions.iter().filter(|d| d.owner == c && d.strength > 0) {
        let missing = ph.division_equipment_missing(w, d);
        for (slot, &lacking) in need.iter_mut().zip(&missing) {
            *slot += lacking;
        }
    }
    let stock = w.equipment.stockpiles.get(ci).copied().unwrap_or([0; KINDS]);
    std::array::from_fn(|k| (need.get(k).copied().unwrap_or(0) - stock.get(k).copied().unwrap_or(0)).max(0))
}

/// `host` sends exile `c` up to `gap` from its stockpile (named models with them), keeping
/// `reserve` of each category for itself. Returns what was sent.
pub fn send_to_exile(w: &mut World, ph: &dyn PoliticsHost, host: u16, c: u16, gap: [i64; KINDS], reserve: [i64; KINDS]) -> [i64; KINDS] {
    let (h, ci) = (host as usize, c as usize);
    let mut sent = [0i64; KINDS];
    if h >= w.equipment.stockpiles.len() || ci >= w.equipment.stockpiles.len() || ci >= w.equipment.named_inventory.stock.len() {
        return sent;
    }
    for (k, ((&wanted, &kept), slot)) in gap.iter().zip(&reserve).zip(sent.iter_mut()).enumerate() {
        let held = w.equipment.stockpiles.get(h).and_then(|row| row.get(k)).copied().unwrap_or(0);
        let give = wanted.min(held - kept).max(0);
        if give == 0 {
            continue;
        }
        let taken = ph.transfer_equipment_named_to_stock(
            w,
            CountryId(aoww_types::cast::to_u16(h)),
            CountryId(aoww_types::cast::to_u16(ci)),
            k,
            give,
            false,
        );
        if let Some(stock) = w.equipment.stock_row_mut(ci).and_then(|row| row.get_mut(k)) {
            *stock += taken;
        }
        *slot = taken;
    }
    sent
}

/// Daily: an AI host equips each government in exile it hosts that may raise divisions
/// (`GIE_EXILE_TROOP_RECRUITMENT_LEGITIMACY`): it sends what the exile lacks
/// (`exile_equipment_gap`), keeping one division of its own infantry template in reserve. The
/// exile pays the manpower from its exile manpower, so that pool bounds what it raises. The
/// game's host recruits exile divisions with its own equipment; here the exile owns them.
fn equip_exile(w: &mut World, ph: &dyn PoliticsHost, c: u16, host: u16) {
    if w.session.human_country == Some(host) || deployment_capital(w, c).is_none() {
        return;
    }
    let gap = exile_equipment_gap(w, ph, c);
    if gap.iter().all(|&n| n == 0) {
        return;
    }
    let (reserve, _) = ai_infantry_cost(w, host as usize);
    send_to_exile(w, ph, host, c, gap, reserve);
}

/// Exile manpower for today: each owned state an enemy holds gives its people / 1000 ?
/// `GIE_VETERAN_MANPOWER_CORE_GAIN_FACTOR` (or `_NON_CORE_`). The total gained in exile is
/// capped at `GIE_MANPOWER_TOTAL_MAX_FACTOR` % of those states' people; past
/// `GIE_MANPOWER_RATO_OF_MAX_START_PENALTY` of the cap the gain falls linearly, by up to
/// `GIE_MANPOWER_GAIN_PENALTY_MAX` at the cap.
pub fn exile_manpower_gain(w: &World, c: u16) -> i64 {
    let d = &w.st.defines;
    let (mut gain, mut people) = (0.0f64, 0i64);
    for (i, &owner) in w.state_owner.iter().enumerate().take(w.st.states.len()) {
        if owner != c || !w.wars.at_war(c, state_holder(w, i)) {
            continue;
        }
        let factor = if state_has_core(w, CountryId(c), i) { d.gie_manpower_core_gain } else { d.gie_manpower_non_core_gain };
        let population = state_population(w, i);
        gain += population as f64 / 1000.0 * factor as f64;
        people += population;
    }
    let max = people as f64 * d.gie_manpower_max_factor as f64 / 100.0;
    let gained = w.people.exile.manpower_gained.get(c as usize).copied().unwrap_or(0) as f64;
    if max <= 0.0 || gained >= max {
        return 0;
    }
    let ratio = gained / max;
    let start = d.gie_manpower_penalty_start as f64;
    let penalty = if ratio > start && start < 1.0 { d.gie_manpower_penalty_max as f64 * (ratio - start) / (1.0 - start) } else { 0.0 };
    let m = w.countries.country_mods.get(c as usize).copied().unwrap_or_default();
    // `exile_manpower_factor` scales the daily gain; a seventh of `exiled_government_weekly_manpower` is added.
    let scaled = gain * (1.0 - penalty).max(0.0) * (1.0 + f64::from(m.exile_manpower_factor)).max(0.0)
        + f64::from(m.exiled_government_weekly_manpower).max(0.0) / 7.0;
    aoww_types::cast::f64_to_i64(scaled.min(max - gained).floor())
}

/// Army leaders made in play. Reading rebuilds this world's characters from the game
/// files' plus these.
pub fn state_generated_leaders(w: &mut World, ph: &dyn PoliticsHost, b: &mut Bin) {
    ph.state_generated_navy_leaders(w, b);
    if b.is_err() {
        return;
    }
    b.vec(&mut w.people.generated_leaders);
    state_generated_character_order(w, ph, b);
}

fn state_generated_character_order(w: &mut World, ph: &dyn PoliticsHost, b: &mut Bin) {
    let mut roster: Vec<GeneratedCharacter> = if b.writing() {
        w.people
            .character_data
            .characters
            .iter()
            .skip(w.st.character_data.characters.len())
            .map(|ch| GeneratedCharacter { id: ch.id.clone(), name: ch.name.clone() })
            .collect()
    } else {
        Vec::new()
    };
    b.vec(&mut roster);
    if b.is_err() || b.writing() {
        return;
    }
    w.people.character_data = w.st.character_data.clone();
    let mut ids = std::collections::HashSet::new();
    let leaders = w.people.generated_leaders.clone();
    if leaders.iter().any(|l| {
        l.id.is_empty() || l.nationality as usize >= w.st.n_countries || !(1..=aoww_data::characters::SKILL_MAX).contains(&l.skill)
    }) || leaders.iter().map(|l| &l.id).collect::<std::collections::HashSet<_>>().len() != leaders.len()
    {
        b.fail("invalid generated army leaders");
        return;
    }
    for ch in roster {
        if ch.id.is_empty() || !ids.insert(ch.id.clone()) || w.people.character_data.by_id.contains_key(&ch.id) {
            b.fail("invalid generated character order");
            return;
        }
        if let Some(leader) = leaders.iter().find(|l| l.id == ch.id) {
            if leader.name != ch.name {
                b.fail("generated leader name mismatch");
                return;
            }
            add_generated_character(w, leader);
        } else if let Some(navy) = w.naval.generated_navy_leaders.iter().find(|n| n.id == ch.id).cloned() {
            if navy.name != ch.name {
                b.fail("generated navy leader name mismatch");
                return;
            }
            ph.push_generated_navy_character(w, &navy);
        } else {
            push_scientist_character(w, &ch.id, &ch.name);
        }
    }
    if !ph.generated_navy_leaders_valid(w) {
        b.fail("invalid generated navy character order or role");
        return;
    }
    if leaders.iter().any(|l| !ids.contains(&l.id)) {
        b.fail("missing generated leader in character order");
    }
}

/// War start days, exile manpower and leader levels, escaping divisions, hosts and legitimacy.
pub fn state_exiles(w: &mut World, b: &mut Bin) {
    let n = w.st.n_countries;
    b.vec_len(&mut w.war.war_since, n);
    if !b.writing() && w.war.war_since.iter().any(|&d| d != u32::MAX && d > w.day) {
        b.fail("invalid war start day");
    }
    b.vec_len(&mut w.people.exile.manpower_gained, n);
    b.vec_len(&mut w.people.exile.leader_levels, n);
    b.vec(&mut w.people.exile.escapes);
    if !b.writing() && !b.is_err() {
        let mut ids: Vec<u32> = w.divisions.iter().map(|d| d.id).collect();
        ids.extend(w.people.exile.escapes.iter().map(|e| e.division.id));
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        let invalid = ids.len() != total
            || w.people.exile.escapes.iter().any(|e| {
                let d = &e.division;
                d.owner.index() >= n
                    || d.strength <= 0
                    || d.id >= w.army_command.next_div_id
                    || w.training_state.templates.get(d.owner.index()).is_none_or(|ts| !ts.is_empty() && d.template_id as usize >= ts.len())
                    || e.missing.iter().any(|&m| m < 0)
            });
        if invalid {
            b.fail("invalid escaping divisions");
        }
    }
    if !b.writing() && w.people.character_flags.len() < w.people.character_data.characters.len() {
        w.people.character_flags.resize(w.people.character_data.characters.len(), Default::default());
    }
    b.vec_len(&mut w.people.exile.hosts, n);
    b.vec_len(&mut w.politics.legitimacy, n);
    if b.is_err() {
        return;
    }
    let cap = legitimacy_cap(w);
    let invalid = w.people.exile.hosts.iter().zip(&w.politics.legitimacy).enumerate().any(|(c, (host, &l))| match host {
        Some(h) => {
            *h as usize >= n
                || *h as usize == c
                || w.people.exile.hosts.get(*h as usize).is_none_or(Option::is_some)
                || !(0..=cap).contains(&l)
        }
        None => l != 0,
    }) || w.people.exile.manpower_gained.iter().any(|&g| g < 0);
    if invalid {
        b.fail("invalid governments in exile");
    }
}
