use super::{
    Bin, CountryId, EconomyHost, EquipmentType, KINDS, MioProduction, MioResearchWork, NONE, RESEARCH_WORK_SCALE, ResearchCallback, World,
    can_assign_mio, mio_can_research, mio_def, mio_enabled, mio_equipment_bonus, mio_line_index, mio_modifier, mio_policy_bonus,
    mio_research_bonus, mio_research_team, mio_task_room, mio_trait_open, mio_traits, mio_type_kind, trait_covers, types_cover,
};

pub fn clear_mio_research_team(w: &mut World, country: CountryId, slot: u8) {
    let (mut econ, _) = crate::world_view::split(w);
    clear_mio_research_team_in(&mut econ, country, slot)
}

pub fn clear_mio_research_team_in(econ: &mut crate::world_view::EconomyMut<'_>, country: CountryId, slot: u8) {
    econ.production.mio.mio_research_teams.retain(|t| (t.0, t.1) != (country.raw(), slot));
}

fn take_mio_research_team(w: &mut World, country: CountryId, slot: u8) -> Option<u16> {
    let (mut econ, _) = crate::world_view::split(w);
    take_mio_research_team_in(&mut econ, country, slot)
}

fn take_mio_research_team_in(econ: &mut crate::world_view::EconomyMut<'_>, country: CountryId, slot: u8) -> Option<u16> {
    let org = econ.production.mio.mio_research_teams.iter().find(|t| (t.0, t.1) == (country.raw(), slot)).map(|t| t.2);
    clear_mio_research_team_in(econ, country, slot);
    org
}

pub fn clear_mio_research_work(w: &mut World, country: CountryId, slot: u8) {
    let (mut econ, _) = crate::world_view::split(w);
    clear_mio_research_work_in(&mut econ, country, slot)
}

pub fn clear_mio_research_work_in(econ: &mut crate::world_view::EconomyMut<'_>, country: CountryId, slot: u8) {
    econ.production.mio.mio_research_work.retain(|t| (t.country, t.slot) != (country.raw(), slot));
}

pub(super) fn changed_research_work(
    world: &World,
    host: &dyn EconomyHost,
    country: CountryId,
    slot: u8,
    tech: u16,
    mio: Option<u32>,
) -> Option<MioResearchWork> {
    let c = country.index();
    if world.alive.get(c) != Some(&true)
        || slot >= *world.research.research_slots.get(c)?
        || world.st.tech.get(tech).is_none()
        || *world.research.researched.get(c)?.get(tech as usize)?
        || mio.is_some_and(|m| !mio_can_research(world, host, aoww_types::CountryId(country.raw()), tech, m))
    {
        return None;
    }
    if mio.is_some_and(|m| !mio_task_room(world, m, mio_research_team(world, aoww_types::CountryId(country.raw()), slot) == Some(m))) {
        return None;
    }
    let (active, progress, days) = world.research.current_research.get(c)?.get(slot as usize).copied().flatten()?;
    if active != tech || days == 0 || progress >= days {
        return None;
    }
    let speed = |team: Option<u32>| {
        aoww_types::cast::f64_to_u32(
            ((1.0 + host.research_base_speed_bonus(world, country, tech) + team.map_or(0.0, |m| mio_research_bonus(world, m))).max(0.1)
                as f64
                * RESEARCH_WORK_SCALE as f64)
                .round()
                .clamp(1.0, u32::MAX as f64),
        )
    };
    let old = mio_research_team(world, aoww_types::CountryId(country.raw()), slot);
    let mut work = world.production.mio.mio_research_work.iter().find(|w| (w.country, w.slot) == (country.raw(), slot)).cloned().unwrap_or(
        MioResearchWork {
            country: country.raw(),
            slot,
            tech,
            reference_speed: speed(old),
            total: days as u64 * RESEARCH_WORK_SCALE,
            completed: progress as u64 * RESEARCH_WORK_SCALE,
            daily: aoww_types::cast::to_u32(RESEARCH_WORK_SCALE),
        },
    );
    // Selecting the current team is a no-op, even if other modifiers changed.
    if old != mio {
        work.daily =
            aoww_types::cast::to_u32((speed(mio) as u64 * RESEARCH_WORK_SCALE / work.reference_speed as u64).clamp(1, u32::MAX as u64));
    }
    Some(work)
}

/// Expected technology guards queued commands against replacing a different project.
pub fn change_research_mio(world: &mut World, host: &dyn EconomyHost, country: CountryId, slot: u8, tech: u16, mio: Option<u32>) -> bool {
    let Some(work) = changed_research_work(world, host, country, slot, tech, mio) else { return false };
    if mio_research_team(world, aoww_types::CountryId(country.raw()), slot) == mio {
        return true;
    }
    let c = country.index();
    let new_org = mio.and_then(|m| world.production.mio.mios.get(m as usize).map(|i| i.org));
    let old_org = take_mio_research_team(world, country, slot);
    clear_mio_research_work(world, country, slot);
    world.research.set_research_slot(c, slot as usize, work.project());
    match world.production.mio.mio_research_work.binary_search_by_key(&(country, slot), |w| (CountryId(w.country), w.slot)) {
        Err(at) => world.production.mio.mio_research_work.insert(at, work),
        Ok(at) => {
            if let Some(item) = world.production.mio.mio_research_work.get_mut(at) {
                *item = work;
            }
        }
    }
    world.research.set_tech_manual(c);
    if let Some(org) = new_org {
        match world.production.mio.mio_research_teams.binary_search_by_key(&(country, slot), |t| (CountryId(t.0), t.1)) {
            Err(at) => world.production.mio.mio_research_teams.insert(at, (country.raw(), slot, org)),
            Ok(at) => {
                if let Some(item) = world.production.mio.mio_research_teams.get_mut(at) {
                    *item = (country.raw(), slot, org);
                }
            }
        }
    }
    if let Some(org) = old_org {
        research_callback(world, host, country, org, ResearchCallback::Cancelled);
    }
    if let Some(org) = new_org
        && world.production.mio.mio_research_teams.contains(&(country.raw(), slot, org))
        && world.research.current_research.get(c).and_then(|r| r.get(slot as usize)).copied().flatten().is_some_and(|p| p.0 == tech)
    {
        research_callback(world, host, country, org, ResearchCallback::Assigned);
    }
    true
}

pub fn advance_mio_research_work(world: &mut World, country: CountryId, slot: u8) -> Option<u32> {
    let (mut econ, _) = crate::world_view::split(world);
    advance_mio_research_work_in(&mut econ, country, slot)
}

pub fn advance_mio_research_work_in(econ: &mut crate::world_view::EconomyMut<'_>, country: CountryId, slot: u8) -> Option<u32> {
    let w = econ.production.mio.mio_research_work.iter_mut().find(|w| (w.country, w.slot) == (country.raw(), slot))?;
    w.completed = w.completed.saturating_add(w.daily as u64).min(w.total);
    Some(w.project().1)
}

/// Resolve by catalog id each time: a preceding effect may reorder country instances.
fn research_callback(w: &mut World, host: &dyn EconomyHost, country: CountryId, org: u16, event: ResearchCallback) {
    let Ok(m) = w.production.mio.mios.binary_search_by_key(&(country, org), |i| (CountryId(i.country), i.org)) else { return };
    let Some(d) = mio_def(w, aoww_types::cast::to_u32(m)) else { return };
    let script = match event {
        ResearchCallback::Assigned => &d.on_design_team_assigned_to_tech,
        ResearchCallback::Cancelled => &d.on_tech_research_cancelled,
        ResearchCallback::Completed => &d.on_tech_research_completed,
        ResearchCallback::VariantAssigned => &d.on_design_team_assigned_to_variant,
        ResearchCallback::ManufacturerAssigned => &d.on_industrial_manufacturer_assigned,
        ResearchCallback::ManufacturerUnassigned => &d.on_industrial_manufacturer_unassigned,
    }
    .clone();
    if let Some(script) = script {
        host.mio_effects(w, &script, aoww_types::cast::to_u32(m));
    }
}

pub fn cancel_research_with_mio(w: &mut World, host: &dyn EconomyHost, country: CountryId, slot: u8) {
    let c = country.index();
    if !w.research.set_tech_manual(c) {
        return;
    }
    let org = take_mio_research_team(w, country, slot);
    clear_mio_research_work(w, country, slot);
    let active = w.research.take_research_slot(c, slot as usize).is_some();
    if active && let Some(org) = org {
        research_callback(w, host, country, org, ResearchCallback::Cancelled);
    }
}

/// Validate everything before replacing research or consuming a limited-use reward.
pub fn start_research_with_mio(w: &mut World, host: &dyn EconomyHost, country: CountryId, slot: u8, tech: u16, mio: Option<u32>) -> bool {
    let c = country.index();
    let Some(&max_slots) = w.research.research_slots.get(c) else {
        return false;
    };
    if slot >= max_slots
        || !host.research_allowed(w, country, tech)
        || w.research.current_research.get(c).is_some_and(|r| r.iter().flatten().any(|&(t, _, _)| t == tech))
        || mio.is_some_and(|m| !mio_can_research(w, host, aoww_types::CountryId(country.raw()), tech, m))
    {
        return false;
    }
    if mio.is_some_and(|m| !mio_task_room(w, m, mio_research_team(w, aoww_types::CountryId(country.raw()), slot) == Some(m))) {
        return false;
    }
    let Some(days) = host.preview_research_days_with_mio(w, country, tech, mio) else { return false };
    // Preview already includes sharing and a limited reward; spend only that reward here.
    if let Some(i) = host.matching_research_bonus_index(w, country, tech) {
        w.research.spend_research_bonus(c, i);
    }
    w.research.set_tech_manual(c);
    w.research.ensure_research_slot(c, slot as usize);
    let old_org = take_mio_research_team(w, country, slot);
    clear_mio_research_work(w, country, slot);
    let new_org = mio.and_then(|m| w.production.mio.mios.get(m as usize).map(|i| i.org));
    if let Some(org) = new_org {
        match w.production.mio.mio_research_teams.binary_search_by_key(&(country, slot), |t| (CountryId(t.0), t.1)) {
            Err(at) => w.production.mio.mio_research_teams.insert(at, (country.raw(), slot, org)),
            Ok(at) => {
                if let Some(item) = world_team_mut(&mut w.production.mio.mio_research_teams, at) {
                    *item = (country.raw(), slot, org);
                }
            }
        }
    }
    w.research.set_research_slot(c, slot as usize, (tech, 0, days));
    if let Some(org) = old_org {
        research_callback(w, host, country, org, ResearchCallback::Cancelled);
    }
    if let Some(org) = new_org
        && w.production.mio.mio_research_teams.contains(&(country.raw(), slot, org))
        && w.research.current_research.get(c).and_then(|r| r.get(slot as usize)).copied().flatten().is_some_and(|p| p.0 == tech)
    {
        research_callback(w, host, country, org, ResearchCallback::Assigned);
    }
    true
}

/// Completion rewards the active organization once; cancellation/replacement grants nothing.
pub fn complete_mio_research(w: &mut World, host: &dyn EconomyHost, country: CountryId, slot: u8, tech: u16) {
    clear_mio_research_work(w, country, slot);
    let Some(org) = take_mio_research_team(w, country, slot) else { return };
    let Ok(m) = w.production.mio.mios.binary_search_by_key(&(country, org), |i| (CountryId(i.country), i.org)) else { return };
    let m = aoww_types::cast::to_u32(m);
    let cost = w.st.tech.get(tech).map_or(0.0, |t| t.research_cost as f64);
    let funds_gain = w.production.mio.mios.get(m as usize).map_or(0, |i| i.funds_gain);
    let gain = (1.0 + mio_modifier(w, m, "military_industrial_organization_funds_gain") as f64 + funds_gain as f64 / 1000.0).max(0.0);
    add_mio_funds(w, m, aoww_types::cast::f64_to_i64((cost * w.st.defines.mio_funds_per_research_cost as f64 * gain * 100.0).round()));
    research_callback(w, host, country, org, ResearchCallback::Completed);
}

/// Production bonuses of organization `m` on a line making `kind`. The equipment's own
/// `build_cost_ic` bonus lowers what each piece made on its line costs, as `production_cost_factor`.
pub fn mio_production(w: &World, m: u32, kind: EquipmentType) -> MioProduction {
    let mut out = MioProduction::default();
    let Some(d) = mio_def(w, m) else { return out };
    for t in mio_traits(w, m) {
        if !trait_covers(w, d, t, kind) {
            continue;
        }
        out.cost += t.equipment_bonus.iter().filter(|(k, _)| k == "build_cost_ic").map(|(_, v)| *v).sum::<f32>();
        for (k, v) in &t.production_bonus {
            out.add(k, *v);
        }
    }
    for (key, value) in mio_policy_bonus(w, m, kind, false, None) {
        out.add(&key, aoww_types::cast::f64_to_f32(value));
    }
    out.cost += aoww_types::cast::f64_to_f32(mio_policy_bonus(w, m, kind, true, None).get("build_cost_ic").copied().unwrap_or(0.0));
    out
}

pub fn mio_production_for_design(w: &World, m: u32, kind: EquipmentType, design_id: u32) -> MioProduction {
    let mut out = mio_production(w, m, kind);
    if crate::equipment_inventory::equipment_design_any(w, design_id).is_some_and(|d| d.design_team.is_some())
        && let Some(d) = mio_def(w, m)
    {
        // This variant already carries its designer's build-cost snapshot.
        out.cost -= mio_traits(w, m)
            .iter()
            .filter(|t| trait_covers(w, d, t, kind))
            .flat_map(|t| t.equipment_bonus.iter())
            .filter(|(k, _)| k == "build_cost_ic")
            .map(|(_, v)| *v)
            .sum::<f32>();
        out.cost -= aoww_types::cast::f64_to_f32(mio_policy_bonus(w, m, kind, true, None).get("build_cost_ic").copied().unwrap_or(0.0));
    }
    out
}

/// `land_equipment_held` for several countries in one pass over the divisions.
fn land_equipment_held_by(w: &World, countries: &std::collections::BTreeSet<u16>) -> std::collections::BTreeMap<u16, [i64; KINDS]> {
    let mut out: std::collections::BTreeMap<u16, [i64; KINDS]> =
        countries.iter().map(|&c| (c, w.equipment.stockpiles.get(c as usize).copied().unwrap_or([0; KINDS]))).collect();
    for d in w.divisions.iter().filter(|d| d.strength > 0) {
        if let Some(held) = out.get_mut(&d.owner.raw()) {
            let carried = crate::equipment_readiness::division_equipment_held(w, d);
            for (slot, value) in held.iter_mut().zip(carried) {
                *slot += value;
            }
        }
    }
    out
}

/// After a day of production: today's output of each slot mixes into what the country holds,
/// so each organization's share is (share x what was there before + what it made) / now held.
/// Losses, transfers and other production dilute every share alike. `made` is (instance, slot,
/// pieces) and `all_made` each country's pieces per slot. Countries whose bonus changed get
/// their templates' combat numbers refreshed.
pub fn mix_mio_shares(w: &mut World, host: &dyn crate::EconomyEquipmentHost, made: &[(u32, usize, i64)], all_made: &[[i64; KINDS]]) {
    if w.production.mio.mios.iter().all(|i| i.shares.is_empty()) && made.is_empty() {
        return;
    }
    let countries: std::collections::BTreeSet<u16> = w
        .production
        .mio
        .mios
        .iter()
        .filter(|i| !i.shares.is_empty())
        .map(|i| i.country)
        .chain(made.iter().filter_map(|&(m, _, _)| w.production.mio.mios.get(m as usize).map(|i| i.country)))
        .collect();
    let held_by = land_equipment_held_by(w, &countries);
    for c in countries {
        let before = mio_equipment_bonus(w, c);
        let held = held_by.get(&c).copied().unwrap_or([0; KINDS]);
        let produced = all_made.get(c as usize).copied().unwrap_or([0; KINDS]);
        let mine: Vec<u32> =
            w.production.mio.mios.iter().enumerate().filter(|(_, i)| i.country == c).map(|(m, _)| aoww_types::cast::to_u32(m)).collect();
        for m in mine {
            let mut shares: [f64; KINDS] = [0.0; KINDS];
            if let Some(mio) = w.production.mio.mios.get(m as usize) {
                for &(slot, ppm) in &mio.shares {
                    if let Some(s) = shares.get_mut(slot as usize) {
                        *s = ppm as f64 / 1_000_000.0;
                    }
                }
            }
            let mut own = [0i64; KINDS];
            for &(_, slot, n) in made.iter().filter(|x| x.0 == m) {
                if let Some(s) = own.get_mut(slot) {
                    *s += n.max(0);
                }
            }
            let next: Vec<(u8, u32)> = (0..KINDS)
                .filter_map(|k| {
                    let h = held.get(k).copied().unwrap_or(0);
                    if h <= 0 {
                        return None;
                    }
                    let old = (h - produced.get(k).copied().unwrap_or(0)).max(0) as f64;
                    let share = ((shares.get(k).copied().unwrap_or(0.0) * old + own.get(k).copied().unwrap_or(0) as f64) / h as f64)
                        .clamp(0.0, 1.0);
                    let ppm = aoww_types::cast::f64_to_u32((share * 1_000_000.0).round());
                    (ppm > 0).then_some((aoww_types::cast::to_u8(k), ppm))
                })
                .collect();
            if let Some(mio) = w.production.mio.mios.get_mut(m as usize) {
                mio.shares = next;
            }
        }
        if mio_equipment_bonus(w, c) != before {
            host.refresh_template_combat_of(w, c);
        }
    }
}

/// `add_mio_funds`, and funds earned: whole size-ups go to size and trait points.
pub fn add_mio_funds(w: &mut World, m: u32, hundredths: i64) {
    let (mut econ, read) = crate::world_view::split(w);
    add_mio_funds_in(&mut econ, &read, m, hundredths);
}

pub fn add_mio_funds_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, m: u32, hundredths: i64) {
    let Some(i) = econ.production.mio.mios.get_mut(m as usize) else {
        return;
    };
    i.funds = i.funds.saturating_add(hundredths).max(0);
    for _ in 0..64 {
        let cost = super::mio_size_up_cost_of(econ.production, read.st, read.country_mods, m);
        let Some(i) = econ.production.mio.mios.get_mut(m as usize) else {
            break;
        };
        if i.funds < cost {
            break;
        }
        i.funds -= cost;
        i.size = i.size.saturating_add(1);
        i.points = i.points.saturating_add(read.st.defines.mio_traits_per_size_up);
    }
}

/// `add_mio_size = N`: N size-ups at once, each with its trait points.
pub fn add_mio_size(w: &mut World, m: u32, n: i32) {
    let (mut econ, read) = crate::world_view::split(w);
    add_mio_size_in(&mut econ, &read, m, n)
}

pub fn add_mio_size_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, m: u32, n: i32) {
    let per = read.st.defines.mio_traits_per_size_up as i32;
    if let Some(i) = econ.production.mio.mios.get_mut(m as usize) {
        i.size = aoww_types::cast::to_u16((i32::from(i.size) + n).clamp(0, i32::from(u16::MAX)));
        i.points = aoww_types::cast::to_u16((i32::from(i.points) + n.max(0) * per).clamp(0, i32::from(u16::MAX)));
    }
}

/// Unlocks trait `t` (a point unless `complete`) and runs its `on_complete`.
pub fn unlock_mio_trait(w: &mut World, host: &dyn EconomyHost, m: u32, t: usize, complete: bool) -> bool {
    if !mio_trait_open(w, host, m, t, complete) {
        return false;
    }
    let Some(i) = w.production.mio.mios.get_mut(m as usize) else {
        return false;
    };
    if !complete {
        i.points -= 1;
    }
    i.traits.push(aoww_types::cast::to_u16(t));
    // The bonus is weighted by existing shares. A trait can change it even
    // with no new production, before on_complete or another hour reads it.
    let owner = i.country;
    if !i.shares.is_empty() && mio_def(w, m).and_then(|d| d.traits.get(t)).is_some_and(|tr| !tr.equipment_bonus.is_empty()) {
        host.refresh_template_combat_of(w, owner);
    }
    if let Some(effects) = mio_def(w, m).and_then(|d| d.traits.get(t)).and_then(|tr| tr.on_complete.clone()) {
        host.mio_effects(w, &effects, m);
    }
    true
}

/// Assigns organization `m` (or none) as the manufacturer of line `line` of `country`.
pub fn assign_mio(w: &mut World, host: &dyn EconomyHost, country: CountryId, line: u32, m: Option<u32>) -> bool {
    if can_assign_mio(w, host, aoww_types::CountryId(country.raw()), line, m).is_err() {
        return false;
    }
    let old = w.production.mio.mios.iter().find(|i| i.country == country && i.lines.contains(&line)).map(|i| i.org);
    let new = m.and_then(|m| w.production.mio.mios.get(m as usize).map(|i| i.org));
    if old == new {
        return true;
    }
    for i in w.production.mio.mios.iter_mut().filter(|i| i.country == country) {
        i.lines.retain(|&l| l != line);
    }
    if let Some(m) = m
        && let Some(mio) = w.production.mio.mios.get_mut(m as usize)
    {
        mio.lines.push(line);
    }
    if let Some(org) = old {
        research_callback(w, host, country, org, ResearchCallback::ManufacturerUnassigned);
    }
    if let Some(org) = new
        && w.production.mio.mios.iter().any(|i| i.country == country && i.org == org && i.lines.contains(&line))
    {
        research_callback(w, host, country, org, ResearchCallback::ManufacturerAssigned);
    }
    true
}

/// Remove the assignment before executing its callback, including when a line was deleted.
pub fn detach_mio_line(w: &mut World, host: &dyn EconomyHost, country: CountryId, line: u32) {
    let old = w.production.mio.mios.iter().filter(|i| i.country == country && i.lines.contains(&line)).map(|i| i.org).collect::<Vec<_>>();
    for i in w.production.mio.mios.iter_mut().filter(|i| i.country == country) {
        i.lines.retain(|&l| l != line);
    }
    for org in old {
        research_callback(w, host, country, org, ResearchCallback::ManufacturerUnassigned);
    }
}

pub(super) fn mio_types_cover_equipment(w: &World, tokens: &[String], equipment: &str, kind: EquipmentType) -> bool {
    let family = w.st.equipment.archetype_of(equipment).unwrap_or(equipment);
    w.st.mio.expand(tokens).iter().any(|t| {
        t == equipment || t == family || (!t.ends_with("_chassis") && !t.ends_with("_equipment") && mio_type_kind(t) == Some(kind))
    })
}

/// Designer XP is rounded down to whole XP before the branch's hundredths accounting.
pub fn mio_design_change_xp(w: &World, m: u32) -> i32 {
    let Some(i) = w.production.mio.mios.get(m as usize) else { return 0 };
    let base = i.design_change_base.map_or(w.st.defines.mio_design_team_change_xp_cost as f64, |v| v as f64 / 1000.0);
    let factor = (1.0 + i.design_change_factor as f64 / 1000.0).max(0.0)
        * (1.0 + mio_modifier(w, m, "military_industrial_organization_design_team_change_cost") as f64).max(0.0);
    aoww_types::cast::f64_to_i32((base.max(0.0) * factor).floor().min((i32::MAX / 100) as f64)) * 100
}

/// Snapshot only the traits that cover this equipment; later trait unlocks keep older variants intact.
pub fn mio_design_equipment_bonus(w: &World, m: u32, equipment: &str, kind: EquipmentType) -> std::collections::BTreeMap<String, f64> {
    let Some(d) = mio_def(w, m) else { return Default::default() };
    let mut bonus = std::collections::BTreeMap::new();
    for t in mio_traits(w, m).into_iter().filter(|t| {
        mio_types_cover_equipment(
            w,
            if t.limit_to_equipment_type.is_empty() { &d.equipment_type } else { &t.limit_to_equipment_type },
            equipment,
            kind,
        )
    }) {
        for (key, value) in &t.equipment_bonus {
            *bonus.entry(key.clone()).or_default() += *value as f64;
        }
    }
    for (key, value) in mio_policy_bonus(w, m, kind, true, Some(equipment)) {
        *bonus.entry(key).or_default() += value;
    }
    bonus.retain(|_, v: &mut f64| *v != 0.0);
    bonus
}

pub(super) fn mio_model_covers(w: &World, tokens: &[String], equipment: &str, categories: &[String]) -> bool {
    let land_family = w.st.equipment.archetype_of(equipment).unwrap_or(equipment);
    let naval_family = w.st.naval_catalog.archetype_of(equipment);
    w.st.mio.expand(tokens).iter().any(|token| {
        token == equipment || token == land_family || naval_family.is_some_and(|family| token == family) || categories.contains(token)
    })
}

fn mio_model_policy_bonus(
    w: &World,
    m: u32,
    equipment: &str,
    categories: &[String],
    equipment_bonus: bool,
) -> std::collections::BTreeMap<String, f64> {
    let mut out = std::collections::BTreeMap::new();
    let Some(d) = mio_def(w, m) else { return out };
    let Some(policy) = w.production.mio.mios.get(m as usize).and_then(|i| i.policy).and_then(|p| w.st.mio.policies.get(p as usize)) else {
        return out;
    };
    let source = if equipment_bonus { &policy.equipment_bonus } else { &policy.production_bonus };
    for (token, values) in source {
        let tokens = if token == "same_as_mio" { d.equipment_type.clone() } else { vec![token.clone()] };
        if mio_model_covers(w, &tokens, equipment, categories) {
            for (key, value) in values {
                *out.entry(key.clone()).or_default() += *value as f64;
            }
        }
    }
    out
}

/// Immutable equipment-stat/resource/build-cost snapshot for a resolved
/// land, air or naval model. Later policy or trait changes do not alter it.
pub fn mio_model_equipment_bonus(w: &World, m: u32, equipment: &str, categories: &[String]) -> std::collections::BTreeMap<String, f64> {
    let Some(d) = mio_def(w, m) else { return Default::default() };
    let mut out = std::collections::BTreeMap::new();
    for t in mio_traits(w, m).into_iter().filter(|t| {
        mio_model_covers(
            w,
            if t.limit_to_equipment_type.is_empty() { &d.equipment_type } else { &t.limit_to_equipment_type },
            equipment,
            categories,
        )
    }) {
        for (key, value) in &t.equipment_bonus {
            *out.entry(key.clone()).or_default() += *value as f64;
        }
    }
    for (key, value) in mio_model_policy_bonus(w, m, equipment, categories, true) {
        *out.entry(key).or_default() += value;
    }
    out.retain(|_, value: &mut f64| *value != 0.0);
    out
}

/// Live manufacturing factors. A model carrying its own equipment snapshot
/// already includes build_cost_ic and must not pay that factor a second time.
pub fn mio_model_production(w: &World, m: u32, equipment: &str, categories: &[String], has_equipment_snapshot: bool) -> MioProduction {
    let Some(d) = mio_def(w, m) else { return Default::default() };
    let mut out = MioProduction::default();
    for t in mio_traits(w, m).into_iter().filter(|t| {
        mio_model_covers(
            w,
            if t.limit_to_equipment_type.is_empty() { &d.equipment_type } else { &t.limit_to_equipment_type },
            equipment,
            categories,
        )
    }) {
        for (key, value) in &t.production_bonus {
            out.add(key, *value);
        }
    }
    for (key, value) in mio_model_policy_bonus(w, m, equipment, categories, false) {
        out.add(&key, aoww_types::cast::f64_to_f32(value));
    }
    if !has_equipment_snapshot {
        out.cost += aoww_types::cast::f64_to_f32(
            mio_model_equipment_bonus(w, m, equipment, categories).get("build_cost_ic").copied().unwrap_or(0.0),
        );
    }
    out
}

/// The order's assignment must be changed before calling this, so callbacks
/// observe the committed manufacturer and cannot cause duplicate notifications.
pub fn mio_manufacturer_callback(w: &mut World, host: &dyn EconomyHost, owner: CountryId, org: u16, assigned: bool) {
    research_callback(
        w,
        host,
        owner,
        org,
        if assigned { ResearchCallback::ManufacturerAssigned } else { ResearchCallback::ManufacturerUnassigned },
    );
}

pub fn assigned_variant_mio(w: &mut World, host: &dyn EconomyHost, country: CountryId, org: u16) {
    let Ok(m) = w.production.mio.mios.binary_search_by_key(&(country, org), |i| (CountryId(i.country), i.org)) else { return };
    let funds_gain = w.production.mio.mios.get(m).map_or(0, |i| i.funds_gain);
    let gain = (1.0
        + mio_modifier(w, aoww_types::cast::to_u32(m), "military_industrial_organization_funds_gain") as f64
        + funds_gain as f64 / 1000.0)
        .max(0.0);
    add_mio_funds(
        w,
        aoww_types::cast::to_u32(m),
        aoww_types::cast::f64_to_i64((w.st.defines.mio_variant_funds as f64 * gain * 100.0).round()),
    );
    research_callback(w, host, country, org, ResearchCallback::VariantAssigned);
}

/// Funds from today's production: `FUNDS_FROM_MANUFACTURER_PER_IC_PER_DAY` per IC on the
/// lines an organization manufactures for, up to `MAX_FUNDS_FROM_MANUFACTURER_PER_DAY`, scaled
/// by `military_industrial_organization_funds_gain`. `ic` is (instance, IC in hundredths).
pub fn earn_mio_funds(w: &mut World, ic: &[(u32, i64)]) {
    let (mut econ, read) = crate::world_view::split(w);
    earn_mio_funds_in(&mut econ, &read, ic);
}

pub fn earn_mio_funds_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, ic: &[(u32, i64)]) {
    let mut per: std::collections::BTreeMap<u32, i64> = std::collections::BTreeMap::new();
    for &(m, v) in ic {
        *per.entry(m).or_default() += v;
    }
    let d = &read.st.defines;
    let (rate, cap) = (d.mio_funds_per_ic as f64, d.mio_max_funds_per_day as f64);
    for (m, ic) in per {
        let funds_gain = econ.production.mio.mios.get(m as usize).map_or(0, |i| i.funds_gain);
        let gain = (1.0
            + super::mio_modifier_of(econ.production, read.st, read.country_mods, m, "military_industrial_organization_funds_gain") as f64
            + funds_gain as f64 / 1000.0)
            .max(0.0);
        let mut funds = ic as f64 * rate * gain;
        if cap > 0.0 {
            funds = funds.min(cap * 100.0);
        }
        add_mio_funds_in(econ, read, m, aoww_types::cast::f64_to_i64(funds.floor()));
    }
}

fn world_team_mut(teams: &mut [(u16, u8, u16)], at: usize) -> Option<&mut (u16, u8, u16)> {
    teams.get_mut(at)
}

/// Daily for countries the AI runs: drops assignments to lines that are gone; gives each
/// production line without a manufacturer the enabled organization for its equipment with
/// the largest size (then the first); and spends trait points on the first trait (in the tree's
/// order) that can be unlocked.
pub fn tick_mios(w: &mut World, host: &dyn EconomyHost) {
    if w.production.mio.mios.is_empty() {
        return;
    }
    let mut vanished = Vec::new();
    for i in &w.production.mio.mios {
        let lines = w.production.production_lines.get(i.country as usize);
        for &line in &i.lines {
            if lines.is_none_or(|ls| !ls.iter().any(|l| l.id == line)) {
                vanished.push((i.country, line));
            }
        }
    }
    for (country, line) in vanished {
        detach_mio_line(w, host, CountryId(country), line);
    }
    let mut by_country: Vec<Vec<u32>> = vec![Vec::new(); w.st.n_countries];
    let mut any_ai = false;
    for (m, i) in w.production.mio.mios.iter().enumerate() {
        let c = i.country as usize;
        if w.session.human_country != Some(i.country)
            && w.alive.get(c) == Some(&true)
            && let Some(row) = by_country.get_mut(c)
        {
            row.push(aoww_types::cast::to_u32(m));
            any_ai = true;
        }
    }
    if !any_ai {
        return;
    }
    let mut index = None;
    let mut lines: Vec<(u32, EquipmentType)> = Vec::new();
    let mut mine: Vec<u32> = Vec::new();
    for c in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        let Some(country_mios) = by_country.get(c as usize) else { continue };
        if country_mios.is_empty() {
            continue;
        }
        lines.clear();
        if let Some(prod_lines) = w.production.production_lines.get(c as usize)
            && prod_lines.iter().any(|l| l.factories > 0)
        {
            let idx = index.get_or_insert_with(|| mio_line_index(w));
            lines.extend(prod_lines.iter().filter(|l| l.factories > 0 && !idx.contains_key(&(c, l.id))).map(|l| (l.id, l.equipment_type)));
        }
        for &(line, kind) in &lines {
            let pick = country_mios
                .iter()
                .filter_map(|&m| w.production.mio.mios.get(m as usize).map(|i| (m, i.size)))
                .filter(|&(m, _)| mio_def(w, m).is_some_and(|d| types_cover(w, &d.equipment_type, kind)) && mio_enabled(w, host, m))
                .max_by_key(|&(m, size)| (size, std::cmp::Reverse(m)));
            if let Some((m, _)) = pick {
                assign_mio(w, host, CountryId(c), line, Some(m));
            }
        }
        mine.clear();
        mine.extend(country_mios.iter().copied().filter(|&m| w.production.mio.mios.get(m as usize).is_some_and(|i| i.points > 0)));
        for &m in &mine {
            while w.production.mio.mios.get(m as usize).is_some_and(|i| i.points > 0) {
                let n = mio_def(w, m).map_or(0, |d| d.traits.len());
                let Some(t) = (0..n).find(|&t| mio_trait_open(w, host, m, t, false)) else { break };
                unlock_mio_trait(w, host, m, t, false);
            }
        }
    }
}

/// The organizations, their research design teams and changed research work.
pub fn state_mios(world: &mut World, b: &mut Bin) {
    b.vec(&mut world.production.mio.mios);
    if !b.writing() && !b.is_err() {
        let orgs = &world.st.mio.organizations;
        let invalid = world.production.mio.mios.windows(2).any(|w| matches!(w, [a, b] if (a.country, a.org) >= (b.country, b.org)))
            || world.production.mio.mios.iter().any(|i| {
                i.country as usize >= world.st.n_countries
                    || orgs.get(i.org as usize).is_none_or(|d| i.traits.iter().any(|&t| t as usize >= d.traits.len()))
                    || i.shares.iter().any(|&(s, p)| s as usize >= KINDS || p > 1_000_000)
            });
        if invalid {
            b.fail("invalid military industrial organizations");
        }
        let count = world.st.mio.policies.len();
        if world.production.mio.mios.iter().any(|i| {
            !i.policy_initialized
                || i.policy_allowed.windows(2).any(|p| matches!(p, [a, b] if a >= b))
                || i.policy_allowed.iter().any(|&p| p as usize >= count)
                || i.policy.is_some_and(|p| p as usize >= count || !i.policy_allowed.contains(&p) || i.policy_change_day.is_none())
                || i.policy_change_day.is_some_and(|day| day > world.day)
                || i.policy_adjustments.windows(2).any(|p| matches!(p, [a, b] if a.policy >= b.policy))
                || i.policy_adjustments.iter().any(|p| p.policy as usize >= count || (p.cost == 0 && p.cooldown == 0))
                || i.variable_refs.windows(2).any(|r| matches!(r, [a, b] if a >= b))
                || i.variable_refs.iter().any(|r| r.name.is_empty() || (r.country != NONE && r.country as usize >= world.st.n_countries))
        }) {
            b.fail("invalid MIO policies");
        }
        let mut refs = std::collections::BTreeSet::new();
        if world.production.mio.mios.iter().flat_map(|i| &i.variable_refs).any(|r| !refs.insert((r.country, r.name.as_str()))) {
            b.fail("duplicate MIO variable references");
        }
    }
    b.vec(&mut world.production.mio.mio_research_teams);
    if !b.writing() && !b.is_err() {
        let bad =
            world.production.mio.mio_research_teams.windows(2).any(|t| matches!(t, [a, b] if (a.0, a.1) >= (b.0, b.1)))
                || world.production.mio.mio_research_teams.iter().any(|&(c, s, org)| {
                    world.research.current_research.get(c as usize).and_then(|r| r.get(s as usize)).copied().flatten().is_none_or(
                        |(tech, _, _)| {
                            world.research.research_slots.get(c as usize).is_none_or(|&slots| s >= slots)
                                || world.production.mio.mios.binary_search_by_key(&(c, org), |i| (i.country, i.org)).is_err()
                                || world.st.mio.organizations.get(org as usize).is_none_or(|d| {
                                    world.st.tech.get(tech).is_none_or(|t| {
                                        !d.research_categories.iter().any(|cat| cat == &t.folder || t.categories.contains(cat))
                                    })
                                })
                        },
                    )
                });
        if bad {
            b.fail("invalid MIO research design teams");
        }
    }
    b.vec(&mut world.production.mio.mio_research_work);
    if !b.writing() && !b.is_err() {
        let bad =
            world.production.mio.mio_research_work.windows(2).any(|p| matches!(p, [a, b] if (a.country, a.slot) >= (b.country, b.slot)))
                || world.production.mio.mio_research_work.iter().any(|w| {
                    w.total == 0
                        || w.completed >= w.total
                        || w.total > u32::MAX as u64 * RESEARCH_WORK_SCALE
                        || world.st.tech.get(w.tech).is_none()
                        || w.reference_speed == 0
                        || w.daily == 0
                        || world.research.research_slots.get(w.country as usize).is_none_or(|&s| w.slot >= s)
                        || world.research.current_research.get(w.country as usize).and_then(|r| r.get(w.slot as usize)).copied().flatten()
                            != Some(w.project())
                });
        if bad {
            b.fail("invalid MIO research work");
        }
    }
}
