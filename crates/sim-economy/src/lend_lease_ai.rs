//! The computer's lend-lease: once a month an AI country offers lend-lease to countries at war it
//! wants to help, reviews what it already sends, answers requests, and asks the player for help
//! when short. A new routine beside the existing AI; it leaves the existing AI's decisions alone.
//! See docs/country.md#lend-lease.
use super::{CountryId, EquipmentType, KINDS, LendLeaseLine, World};
use crate::EconomyHost;
use crate::lend_lease::{LEND_LEASE_FUEL, cancel_lend_lease};

/// The desire at or above which the AI lend-leases: `NAI.PROPOSE_LEND_LEASE_AIDESIRE_SAME_IDEOLOGY`,
/// so a fellow ideology is reason enough (engine estimate; the game's other desire sources
/// are not modelled).
fn lend_lease_threshold(defines: &aoww_data::defines::Defines) -> i32 {
    defines.ai_lend_lease_same_ideology
}

/// The `send_lend_lease_desire` the sender's AI strategy plans give `receiver` (`allowed` and
/// `enable` hold for the sender; `abort` is not modelled).
fn strategy_lend_lease_desire(world: &World, host: &dyn EconomyHost, sender: CountryId, receiver: CountryId) -> i32 {
    let Some(tag) = world.st.tags.get(receiver.index()) else { return 0 };
    let mut sum = 0;
    for plan in &world.st.game_rules.lend_lease_desires {
        let entries: Vec<i32> = plan.entries.iter().filter(|(t, _)| t == tag).map(|(_, v)| *v).collect();
        if entries.is_empty() {
            continue;
        }
        let holds = |s: &Option<aoww_script::Script>| s.as_ref().is_none_or(|s| host.script_trigger(world, s, sender) == Some(true));
        if holds(&plan.allowed) && holds(&plan.enable) {
            sum += entries.iter().sum::<i32>();
        }
    }
    sum
}

/// Land equipment `country` holds beyond what its divisions and training need.
pub fn lend_lease_surplus(world: &World, country: CountryId) -> [i64; KINDS] {
    let (field, training) = crate::trade::equipment_need_breakdown(world, country);
    let Some(stock) = world.equipment.stockpiles.get(country.index()) else { return [0; KINDS] };
    std::array::from_fn(|k| {
        (stock.get(k).copied().unwrap_or(0) - field.get(k).copied().unwrap_or(0) - training.get(k).copied().unwrap_or(0)).max(0)
    })
}

/// Land equipment `country` lacks, as stock minus need (negative when short).
pub fn lend_lease_balance(world: &World, country: CountryId) -> [i64; KINDS] {
    let (field, training) = crate::trade::equipment_need_breakdown(world, country);
    let Some(stock) = world.equipment.stockpiles.get(country.index()) else { return [0; KINDS] };
    std::array::from_fn(|k| stock.get(k).copied().unwrap_or(0) - field.get(k).copied().unwrap_or(0) - training.get(k).copied().unwrap_or(0))
}

/// What a computer lend-lease weighs a month: land equipment by kind, then fuel in the last slot.
const AID: usize = KINDS + 1;

/// The least fuel worth a monthly line (engine rule, docs/country.md#lend-lease-fuel).
const MIN_MONTHLY_FUEL: i64 = 1_000;

fn with_fuel(land: [i64; KINDS], fuel: i64) -> [i64; AID] {
    std::array::from_fn(|k| land.get(k).copied().unwrap_or(fuel))
}

/// Land equipment `country` lacks, by kind, and the fuel it lacks of its reserve: what a computer
/// lend-lease may fill.
fn lend_lease_gap(w: &World, country: CountryId) -> [i64; AID] {
    let fuel = crate::trade::fuel_reserve_balance(w, country).saturating_neg().max(0);
    with_fuel(lend_lease_balance(w, country).map(|b| b.saturating_neg().max(0)), fuel)
}

/// What the AI may send of each kind in a month: `NAI.LENDLEASE_FRACTION_OF_STOCKPILE` of its
/// surplus, for fuel the store above its own reserve.
fn lend_lease_budget(w: &World, sender: CountryId) -> [i64; AID] {
    let share = f64::from(w.st.defines.lend_lease_stockpile_fraction);
    let fuel = crate::trade::fuel_reserve_balance(w, sender).max(0);
    with_fuel(lend_lease_surplus(w, sender), fuel).map(|n| aoww_types::cast::f64_to_i64((n as f64 * share).floor()))
}

/// Monthly lines for `amounts`: the equipment unless it is below `MINIMUM_MONTHLY_LEND_LEASE_EQUIPMENT`
/// in all, and the fuel unless it is below `MIN_MONTHLY_FUEL`.
fn monthly_lines(w: &World, amounts: [i64; AID]) -> Vec<LendLeaseLine> {
    let (land, fuel) = amounts.split_at(KINDS);
    let equipment = land.iter().sum::<i64>() >= w.st.defines.ai_lend_lease_min_monthly;
    let fuel = fuel.iter().copied().filter(|&n| n >= MIN_MONTHLY_FUEL).map(|n| (LEND_LEASE_FUEL, n));
    EquipmentType::LAND
        .iter()
        .map(|kind| *kind as u8)
        .zip(land.iter().copied())
        .filter(|&(_, n)| equipment && n > 0)
        .chain(fuel)
        .map(|(kind, n)| LendLeaseLine {
            kind,
            amount: aoww_types::cast::to_u32(n.min(i64::from(u32::MAX))),
            monthly: true,
            percent: false,
            ..Default::default()
        })
        .collect()
}

/// The lines `sender` would send `receiver`. The player's offer (`ai` false): each delivery,
/// `NAI.LENDLEASE_FRACTION_OF_STOCKPILE` of what it holds of each land equipment, at least
/// one. The AI's: that share of its surplus, no more than the receiver lacks, and nothing below
/// `MINIMUM_MONTHLY_LEND_LEASE_EQUIPMENT` in all; for a request (`asked`) only the kinds the
/// asker is short of by more than `MINIMUM_EQUIPMENT_TO_ASK_LEND_LEASE`. The AI's also carries fuel.
pub fn lend_lease_offer(w: &World, sender: CountryId, receiver: CountryId, ai: bool, asked: bool) -> Vec<LendLeaseLine> {
    let d = &w.st.defines;
    let Some(stock) = w.equipment.stockpiles.get(sender.index()) else { return Vec::new() };
    if !ai {
        let share = d.lend_lease_stockpile_fraction as f64;
        return EquipmentType::LAND
            .iter()
            .filter_map(|&k| {
                let have = stock.get(k.stock_slot()?).copied().unwrap_or(0);
                (have > 0).then(|| LendLeaseLine {
                    kind: k as u8,
                    amount: aoww_types::cast::to_u32(
                        aoww_types::cast::f64_to_i64((have as f64 * share).floor()).clamp(1, i64::from(u32::MAX)),
                    ),
                    monthly: true,
                    percent: false,
                    ..Default::default()
                })
            })
            .collect();
    }
    let budget = lend_lease_budget(w, sender);
    let gap = lend_lease_gap(w, receiver);
    let amounts = std::array::from_fn(|k| {
        let short = gap.get(k).copied().unwrap_or(0);
        if asked && k < KINDS && short <= -d.ai_lend_lease_min_to_ask { 0 } else { short.min(budget.get(k).copied().unwrap_or(0)) }
    });
    monthly_lines(w, amounts)
}

/// One sender's budget split among its receivers in proportion to what each still lacks.
fn split_budget(budget: [i64; AID], gaps: &[[i64; AID]]) -> Vec<[i64; AID]> {
    let totals: [i64; AID] = std::array::from_fn(|k| gaps.iter().map(|g| g.get(k).copied().unwrap_or(0)).sum());
    gaps.iter()
        .map(|gap| {
            std::array::from_fn(|k| {
                let (short, total, have) =
                    (gap.get(k).copied().unwrap_or(0), totals.get(k).copied().unwrap_or(0), budget.get(k).copied().unwrap_or(0));
                if total <= have { short } else { i64::try_from(i128::from(have) * i128::from(short) / i128::from(total)).unwrap_or(0) }
            })
        })
        .collect()
}

/// How much `sender` wants to lend-lease `receiver`: `PROPOSE_LEND_LEASE_AIDESIRE_SAME_IDEOLOGY`
/// for a fellow ideology it holds no war goal against (`_CIVIL_WAR` more when the receiver is
/// in a civil war), 50 for a co-belligerent and 50 for a faction member (engine estimates),
/// and its strategy plans' `send_lend_lease_desire`. Never against a faction member, its
/// overlord or its subject.
pub fn lend_lease_desire(w: &World, host: &dyn EconomyHost, sender: CountryId, receiver: CountryId) -> i32 {
    let (s, r) = (sender.index(), receiver.index());
    let tied = |e: u16| {
        aoww_world::same_faction(w, sender.raw(), e)
            || w.diplomacy.subjects.overlord.get(e as usize).copied().flatten() == Some(sender.raw())
            || w.diplomacy.subjects.overlord.get(s).copied().flatten() == Some(e)
    };
    if w.wars.enemies(receiver.raw()).any(tied) {
        return i32::MIN / 2;
    }
    let d = &w.st.defines;
    let mut desire = 0;
    if w.politics.ideology.get(s) == w.politics.ideology.get(r)
        && w.politics.ideology.get(s).is_some()
        && !host.has_usable_wargoal(w, CountryId(aoww_types::cast::to_u16(s)), receiver.raw())
    {
        desire += d.ai_lend_lease_same_ideology;
        if host.in_civil_war(w, receiver.raw()) {
            desire += d.ai_lend_lease_same_ideology_civil_war;
        }
    }
    if w.wars.enemies(receiver.raw()).any(|e| w.wars.at_war(sender.raw(), e)) {
        desire += 50;
    }
    if aoww_world::same_faction(w, sender.raw(), receiver.raw()) {
        desire += 50;
    }
    desire + strategy_lend_lease_desire(w, host, sender, receiver)
}

/// An AI asked for lend-lease sends when it wants to help the asker and has something the
/// asker is short of.
pub fn ai_accepts_lend_lease_request(w: &World, host: &dyn EconomyHost, asker: u16, supplier: u16) -> bool {
    lend_lease_desire(w, host, CountryId(supplier), CountryId(asker)) >= lend_lease_threshold(&w.st.defines)
        && !crate::lend_lease_ai::lend_lease_offer(w, CountryId(supplier), CountryId(asker), true, true).is_empty()
}

/// Monthly: each AI country reviews its lend-leases (ending, after
/// `DIPLOMACY_LEND_LEASE_MONTHS_TO_CANCEL`, those it no longer wants or can fill, and resizing
/// the rest), offers lend-lease to the country at war it wants to help most among those short of
/// equipment or fuel, and asks the player for lend-lease when it is short itself. A government in exile
/// reviews what it sends but offers nothing new. Countries act in order, and what one promises is
/// taken off the receiver's shortage for those after it.
pub fn tick_lend_lease_ai(w: &mut World, host: &dyn EconomyHost) {
    if !w.day.is_multiple_of(30) {
        return;
    }
    let n = aoww_types::cast::to_u16(w.st.n_countries);
    let at_war: Vec<u16> = (0..n).filter(|&c| w.alive.get(c as usize) == Some(&true) && w.wars.any(c)).collect();
    if at_war.is_empty() && w.commerce.lend_lease.lend_leases.is_empty() {
        return;
    }
    let threshold = lend_lease_threshold(&w.st.defines);
    let hold = 30 * w.st.defines.ai_lend_lease_months_to_cancel;
    // What each receiver still lacks after this month's earlier promises.
    let mut lacking: std::collections::BTreeMap<u16, [i64; AID]> = Default::default();
    for s in 0..n {
        if w.alive.get(s as usize) != Some(&true) || w.session.human_country == Some(s) {
            continue;
        }
        let current: Vec<u16> = w.commerce.lend_lease.lend_leases.iter().filter(|l| l.sender == s).map(|l| l.receiver).collect();
        let budget = lend_lease_budget(w, CountryId(s));
        let mut receivers: Vec<u16> =
            current.iter().copied().filter(|&r| lend_lease_desire(w, host, CountryId(s), CountryId(r)) >= threshold).collect();
        let unwanted: Vec<u16> = current.iter().copied().filter(|r| !receivers.contains(r)).collect();
        // Offer to the most wanted, one new receiver a month.
        if host.exile_host(w, s).is_none() {
            let mut wanted: Vec<(i32, u16)> = at_war
                .iter()
                .copied()
                .filter(|&r| {
                    r != s
                        && !crate::lend_lease::is_lend_leasing(w, aoww_types::CountryId(s), aoww_types::CountryId(r))
                        && crate::lend_lease::can_lend_lease(w, aoww_types::CountryId(s), aoww_types::CountryId(r)).is_ok()
                })
                .map(|r| (lend_lease_desire(w, host, CountryId(s), CountryId(r)), r))
                .filter(|&(d, _)| d >= threshold)
                .collect();
            wanted.sort_by_key(|&(d, r)| (std::cmp::Reverse(d), r));
            let fillable = wanted.into_iter().map(|(_, r)| r).find(|&r| {
                let gap = lacking.entry(r).or_insert_with(|| lend_lease_gap(w, CountryId(r)));
                !monthly_lines(w, std::array::from_fn(|k| gap.get(k).copied().unwrap_or(0).min(budget.get(k).copied().unwrap_or(0))))
                    .is_empty()
            });
            receivers.extend(fillable);
        }
        let gaps: Vec<[i64; AID]> =
            receivers.iter().map(|&r| *lacking.entry(r).or_insert_with(|| lend_lease_gap(w, CountryId(r)))).collect();
        let mut ended = unwanted;
        for (r, amounts) in receivers.into_iter().zip(split_budget(budget, &gaps)) {
            let lines = monthly_lines(w, amounts);
            if lines.is_empty() {
                ended.push(r);
            } else if crate::lend_lease::start_lend_lease(w, host, CountryId(s), CountryId(r), &lines).is_ok()
                && let Some(gap) = lacking.get_mut(&r)
            {
                for (short, sent) in gap.iter_mut().zip(amounts) {
                    *short -= sent;
                }
            }
        }
        for r in ended {
            if crate::lend_lease::lend_lease(w, aoww_types::CountryId(s), aoww_types::CountryId(r)).is_some_and(|l| w.day >= l.since + hold)
            {
                cancel_lend_lease(w, CountryId(s), CountryId(r));
            }
        }
    }
    // Ask the player when short and the player would plausibly help.
    let Some(h) = w.session.human_country else { return };
    let min = w.st.defines.ai_lend_lease_min_to_ask;
    for r in at_war {
        if r == h
            || lend_lease_balance(w, CountryId(r)).iter().all(|&b| b >= min)
            || lend_lease_desire(w, host, CountryId(h), CountryId(r)) < threshold
        {
            continue;
        }
        let recent = w
            .diplomacy
            .diplomacy_outcomes
            .iter()
            .any(|o| o.from == r && o.to == h && o.kind == aoww_diplomacy::requests::RequestKind::LendLease);
        if !recent && host.can_request(w, r, h, aoww_diplomacy::requests::RequestKind::LendLease) {
            host.send_diplomatic_request(w, r, h, aoww_diplomacy::requests::RequestKind::LendLease);
        }
    }
}
