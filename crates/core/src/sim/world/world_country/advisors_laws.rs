use crate::sim::CountryId;
use crate::sim::World;
use crate::sim::advisor_traits::appoint_advisor_trait_role;
use crate::sim::advisor_traits::held_advisor_role;

/// Political power (hundredths) to promote a corps commander to field marshal.
pub(crate) const LEADER_PROMOTE_PP: i32 = 4_000;

/// The country's laws by group, in the game's order: each option with
/// its political power cost and whether it can be adopted now (allowed,
/// available, affordable). Groups with no allowed option are left out.
pub fn law_options(w: &World, owner: CountryId) -> Vec<(String, Vec<(String, i32, bool)>)> {
    let st = &*w.st;
    let ok =
        |s: &Option<crate::pdx::Script>| s.as_ref().is_none_or(|s| crate::script::conditions::trigger(w, s, owner.raw()) != Some(false));
    let mut laws: Vec<(&String, &crate::ideas_data::IdeaDef)> =
        st.idea_data.ideas.iter().filter(|(_, d)| d.law && ok(&d.allowed)).collect();
    laws.sort_by_key(|(_, d)| d.order);
    let mut out: Vec<(String, Vec<(String, i32, bool)>)> = Vec::new();
    let pp = w.politics.political_power.get(owner.index()).copied().unwrap_or(0);
    for (id, d) in laws {
        let adoptable = w.alive.get(owner.index()) == Some(&true)
            && !w.countries.country_mods.get(owner.index()).is_some_and(|m| m.disabled_ideas > 0.0)
            && ok(&d.available)
            && d.cost.checked_mul(100).is_some_and(|cost| cost >= 0 && pp >= cost);
        match out.iter_mut().find(|(c, _)| *c == d.category) {
            Some((_, opts)) => opts.push((id.clone(), d.cost, adoptable)),
            None => out.push((d.category.clone(), vec![(id.clone(), d.cost, adoptable)])),
        }
    }
    out
}

/// The officer corps of `owner`: per slot, the characters holding it
/// now (indexes into `CharacterData::characters`) and everyone who
/// could be appointed (the gates hold, strictly, and they are not
/// already hired in any office).
pub fn advisor_slots(w: &World, owner: CountryId) -> Vec<(&'static str, Vec<u32>, Vec<(u32, u32)>)> {
    const SLOTS: [&str; 6] = ["army_chief", "navy_chief", "air_chief", "high_command", "theorist", "political_advisor"];
    let mut out: Vec<(&'static str, Vec<u32>, Vec<(u32, u32)>)> = SLOTS.iter().map(|&s| (s, Vec::new(), Vec::new())).collect();
    let slot = |s: &str| SLOTS.iter().position(|&x| x == s);
    let ch = &*w.people.character_data;
    let owner_ideas = w.politics.ideas.get(owner.index()).map_or(&[][..], Vec::as_slice);
    for id in owner_ideas {
        if let Ok(Some((i, ai))) = held_advisor_role(w, owner, id)
            && let Some(a) = ch.characters.get(i as usize).and_then(|c| c.advisors.get(ai as usize))
            && let Some(k) = slot(&a.slot)
            && let Some(entry) = out.get_mut(k)
        {
            entry.1.push(i);
        }
    }
    'candidates: for (i, c) in ch.characters.iter().enumerate() {
        for (ai, a) in c.advisors.iter().enumerate() {
            let Some(k) = slot(&a.slot) else { continue };
            if !w.people.characters.get(owner.index()).is_some_and(|r| r.contains(&c.id)) {
                continue;
            }
            if !advisor_gates_hold(w, owner, aoww_types::cast::to_u32(i), a) {
                continue;
            }
            if owner_ideas.iter().any(|id| match held_advisor_role(w, owner, id) {
                Ok(Some((held, _))) => held == aoww_types::cast::to_u32(i),
                Err(_) => ch.advisor_candidates(id).iter().any(|&(candidate, _)| candidate == aoww_types::cast::to_u32(i)),
                _ => false,
            }) {
                continue 'candidates;
            }
            if let Some(entry) = out.get_mut(k) {
                entry.2.push((aoww_types::cast::to_u32(i), aoww_types::cast::to_u32(ai)));
            }
        }
    }
    out
}

/// Whether an advisor role's `allowed`, `visible` and `available` are all known to hold.
/// They are asked of the person, so that person triggers and country triggers both decide.
fn advisor_gates_hold(w: &World, owner: CountryId, character: u32, a: &crate::characters::Advisor) -> bool {
    [&a.allowed, &a.visible, &a.available]
        .into_iter()
        .all(|s| s.as_ref().is_none_or(|s| crate::script::character_scope_trigger(w, s, owner.raw(), character) == Some(true)))
}

/// Why an advisor appointment would be rejected by the simulation.
pub fn advisor_error(w: &World, owner: CountryId, character: u32, advisor: u32, seat: u32) -> Option<&'static str> {
    let c = owner.index();
    let Some(ch) = w.people.character_data.characters.get(character as usize) else { return Some("character does not exist") };
    if !w.alive.get(c).copied().unwrap_or(false) {
        return Some("country is not active");
    }
    if !w.people.characters.get(c).is_some_and(|recruited| recruited.contains(&ch.id)) {
        return Some("character is not recruited by this country");
    }
    let Some(a) = ch.advisors.get(advisor as usize) else { return Some("advisor role does not exist") };
    if w.countries.country_mods.get(c).is_some_and(|m| m.disabled_ideas > 0.0) {
        return Some("ideas, laws and advisors cannot be changed by hand");
    }
    if !w.people.advisor_role_traits.iter().any(|row| row.character == ch.id && row.role == advisor && row.appointed_owner.is_none()) {
        return Some("advisor role state is unavailable");
    }
    if !advisor_gates_hold(w, owner, character, a) {
        return Some("advisor requirements are not met");
    }
    if !matches!(a.slot.as_str(), "army_chief" | "navy_chief" | "air_chief" | "high_command" | "theorist" | "political_advisor")
        || seat >= crate::characters::CharacterData::seat_count(&a.slot)
    {
        return Some("invalid advisor seat");
    }
    if advisor_cost(w, owner, a).checked_mul(100).is_none_or(|cost| w.politics.political_power.get(c).is_none_or(|&pp| pp < cost)) {
        return Some("not enough political power");
    }
    for id in w.politics.ideas.get(c).into_iter().flatten() {
        // Preserve the existing one-idea-per-token admission rule even
        // when another character has an explicitly resolved shared token.
        if *id == a.token {
            return Some("advisor entry is already in use");
        }
        match held_advisor_role(w, owner, id) {
            Ok(Some((held, _))) if held == character => return Some("character already holds an advisor office"),
            Err(_)
                if w.people.character_data.advisor_candidates(id).iter().any(|&(candidate, role)| {
                    w.people.character_data.characters.get(candidate as usize).is_some_and(|cand| {
                        w.people.characters.get(c).is_some_and(|recruited| recruited.contains(&cand.id))
                            && (candidate == character || cand.advisors.get(role as usize).is_some_and(|adv| adv.slot == a.slot))
                    })
                }) =>
            {
                return Some("the current advisor could not be identified");
            }
            _ => {}
        }
    }
    None
}

/// Command power (hundredths) choosing a preferred tactic costs `owner`: 20 points plus
/// `choose_preferred_tactics_cost` points (never below zero).
pub fn preferred_tactic_cost(w: &World, owner: CountryId) -> i32 {
    let extra = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.choose_preferred_tactics_cost));
    aoww_types::cast::f64_to_i32((f64::from(crate::sim::land_tactics::PREFERRED_TACTIC_COST) + extra * 100.0).round().max(0.0))
}

/// Calculates the political power cost to hire an advisor, scaled by country modifiers.
pub fn advisor_cost(w: &World, owner: CountryId, a: &crate::characters::Advisor) -> i32 {
    let base = a.cost;
    if base <= 0 {
        return 0;
    }
    let Some(m) = w.countries.country_mods.get(owner.index()) else {
        return base;
    };
    let factor = match a.slot.as_str() {
        "air_chief" => m.air_advisor_cost_factor,
        "army_chief" => m.army_advisor_cost_factor,
        "navy_chief" => m.navy_advisor_cost_factor,
        _ => match a.ledger.as_deref() {
            Some("air") => m.air_advisor_cost_factor,
            Some("army") => m.army_advisor_cost_factor,
            Some("navy") => m.navy_advisor_cost_factor,
            _ => 0.0,
        },
    };
    aoww_types::cast::f64_to_i32(((base as f64) * (1.0 + factor as f64).max(0.1)).round().max(1.0))
}

/// Political power (hundredths) annexing a subject costs `owner`: 300, scaled by `1 + annex_subject_cost_factor`.
pub(crate) fn annex_subject_cost(w: &World, owner: CountryId) -> i32 {
    let factor = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.annex_subject_cost_factor));
    aoww_types::cast::f64_to_i32((30_000.0 * (1.0 + factor).max(0.0)).round())
}

/// Political power for promoting a corps commander to field marshal: `LEADER_PROMOTE_PP`,
/// scaled by `1 + promote_cost_factor` of the country (never below zero).
pub(crate) fn promote_leader_cost(w: &World, owner: CountryId) -> i32 {
    let factor = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.promote_cost_factor));
    aoww_types::cast::f64_to_i32((f64::from(LEADER_PROMOTE_PP) * (1.0 + factor).max(0.0)).round())
}

/// Calculates the political power cost to recruit an army leader (general/field marshal), scaled by army_leader_cost_factor.
pub(crate) fn army_leader_cost(w: &World, owner: CountryId, base_cost: i32) -> i32 {
    if base_cost <= 0 {
        return 0;
    }
    let Some(m) = w.countries.country_mods.get(owner.index()) else {
        return base_cost;
    };
    aoww_types::cast::f64_to_i32(
        ((base_cost as f64) * (1.0 + (m.army_leader_cost_factor + m.military_leader_cost) as f64).max(0.1)).round().max(1.0),
    )
}

/// Appoints `character` to `seat` of their slot: pays the political
/// power, removes the current holder of that seat (if the seats are
/// full — a free seat is taken instead) and grants the character's idea
/// (whose modifiers the traits carry).
pub(crate) fn set_advisor(w: &mut World, owner: CountryId, character: u32, advisor: u32, seat: u32) {
    if crate::sim::world_country::advisor_error(w, owner, character, advisor, seat).is_some() {
        return;
    }
    let Some(ch) = w.people.character_data.characters.get(character as usize) else { return };
    let c = owner.index();
    let Some(a) = ch.advisors.get(advisor as usize) else { return };
    let token = a.token.clone();
    let slot = a.slot.clone();
    let cost = advisor_cost(w, owner, a);
    let mut holders: Vec<String> = w
        .politics
        .ideas
        .get(c)
        .into_iter()
        .flatten()
        .filter(|id| {
            held_advisor_role(w, owner, id).ok().flatten().is_some_and(|(ch, role)| {
                w.people
                    .character_data
                    .characters
                    .get(ch as usize)
                    .and_then(|c| c.advisors.get(role as usize))
                    .is_some_and(|a| a.slot == slot)
            })
        })
        .cloned()
        .collect();
    if holders.len() >= crate::characters::CharacterData::seat_count(&slot) as usize {
        let seat = (seat as usize).min(holders.len() - 1);
        let replaced = holders.remove(seat);
        if let Some(ideas) = w.politics.ideas.get_mut(c) {
            ideas.retain(|id| *id != replaced);
        }
    }
    if let Some(ideas) = w.politics.ideas.get_mut(c) {
        ideas.push(token);
    }
    assert!(appoint_advisor_trait_role(w, owner, character, advisor), "appointed advisor lacks concrete role state");
    if let Some(pp) = w.politics.political_power.get_mut(c) {
        *pp -= cost * 100;
    }
    crate::sim::world_country::refresh_country_mods_of(w, owner.raw());
}
