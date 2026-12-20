//! Unit-leader sickness only. Native on_action supplies chance/threshold/durations;
//! division exposure aggregation and stateless daily admission are engine rules.
use super::{BTreeMap, BTreeSet, Bin, Division, NONE, PoliticsHost, World, military_hour, template_of};
use crate::character_traits::{unit_leader_active_trait_names, unit_leader_has_trait, unit_leader_skill_bonus_factor};
use aoww_script::{Op, Script};
use aoww_types::CountryId;
use aoww_types::rng::{self, Stream};
pub use aoww_world::LeaderSicknessRules;
pub use aoww_world::state::leader_sickness::{LeaderSicknessState, SicknessEpisode};

pub fn parse_rule(body: &Script) -> Result<LeaderSicknessRules, String> {
    let fail = || "unsupported native army-leader sickness rule".to_owned();
    let limit = body.get("limit").and_then(|v| v.as_block()).ok_or_else(fail)?;
    if limit.get("set_temp_variable").and_then(|v| v.as_block()).and_then(|b| b.get_str("temp"))
        != Some("sum_unit_terrain_modifier@sickness_chance")
        || limit.get("divide_temp_variable").and_then(|v| v.as_block()).and_then(|b| b.get_str("temp")) != Some("num_units")
    {
        return Err(fail());
    }
    let mut chance = None;
    let mut threshold = None;
    let mut sick_gate = false;
    let mut immune_gate = false;
    for row in &limit.items {
        let key = row.key.as_deref().ok_or_else(fail)?;
        if key == "check_variable" {
            let b = row.value.as_block().ok_or_else(fail)?;
            let [i] = b.items.as_slice() else {
                return Err(fail());
            };
            match i.key.as_deref() {
                Some("random") if i.op == Op::Lt => {
                    if chance.replace(i.value.as_f64().ok_or_else(fail)?).is_some() {
                        return Err(fail());
                    }
                }
                Some("temp") if i.op == Op::Gt => {
                    if threshold.replace(i.value.as_f64().ok_or_else(fail)?).is_some() {
                        return Err(fail());
                    }
                }
                _ => return Err(fail()),
            }
        } else if key == "NOT" {
            let b = row.value.as_block().ok_or_else(fail)?;
            if b.items.len() != 1 {
                return Err(fail());
            }
            if b.get_str("has_trait") == Some("sick") {
                sick_gate = true;
            } else if b.get_str("has_unit_leader_flag") == Some("recently_sick") {
                immune_gate = true;
            } else {
                return Err(fail());
            }
        } else if !matches!(key, "set_temp_variable" | "divide_temp_variable") {
            return Err(fail());
        }
    }
    let timed = body.get("add_timed_unit_leader_trait").and_then(|v| v.as_block()).ok_or_else(fail)?;
    let flag = body.get("set_unit_leader_flag").and_then(|v| v.as_block()).ok_or_else(fail)?;
    let days = |b: &Script| -> Result<u32, String> {
        let n = b.get("days").and_then(|v| v.as_f64()).ok_or_else(fail)?;
        if !n.is_finite() || n < 1.0 || n > u32::MAX as f64 || n.fract() != 0.0 {
            return Err(fail());
        }
        Ok(aoww_types::cast::f64_to_u32(n))
    };
    if body.items.len() != 3
        || !sick_gate
        || !immune_gate
        || timed.get_str("trait") != Some("sick")
        || flag.get_str("flag") != Some("recently_sick")
        || flag.get("value").and_then(|v| v.as_f64()) != Some(1.0)
    {
        return Err(fail());
    }
    let daily_chance = chance.ok_or_else(fail)?;
    let exposure_threshold = threshold.ok_or_else(fail)?;
    if !daily_chance.is_finite() || !(0.0..=1.0).contains(&daily_chance) || !exposure_threshold.is_finite() || exposure_threshold < 0.0 {
        return Err(fail());
    }
    Ok(LeaderSicknessRules {
        daily_chance,
        exposure_threshold,
        sick_days: days(timed)?,
        immunity_days: days(flag)?,
        terrain: Default::default(),
    })
}

pub fn load_rules(game_dir: &std::path::Path) -> Result<Option<LeaderSicknessRules>, String> {
    let hooks = aoww_data::on_actions::load(game_dir);
    let Some(hook) = hooks.get("on_army_leader_daily") else {
        return Ok(None);
    };
    let mut found = None;
    for script in &hook.effects {
        for item in &script.items {
            let Some(body) = item.value.as_block() else {
                continue;
            };
            if body.get("add_timed_unit_leader_trait").and_then(|v| v.as_block()).and_then(|b| b.get_str("trait")) != Some("sick") {
                continue;
            }
            if item.key.as_deref() != Some("if") || found.is_some() {
                return Err("ambiguous army-leader sickness source".into());
            }
            found = Some(parse_rule(body)?);
        }
    }
    if let Some(rule) = found.as_mut() {
        rule.terrain = aoww_data::terrain::load(&game_dir.join("common/terrain"))?
            .categories
            .into_iter()
            .map(|(k, v)| (k, v.sickness_chance))
            .collect();
    }
    Ok(found)
}

pub fn leader_sickness_info(w: &World, host: &dyn PoliticsHost, character: u32) -> Option<aoww_types::LeaderHealthView> {
    let c = w.people.character_data.characters.get(character as usize)?;
    c.leader.as_ref()?;
    let now = military_hour(w);
    let rule = w.st.border_war_traits.sickness.as_ref();
    let sick = unit_leader_has_trait(w, host, character, "sick");
    let immune = leader_sickness_immune(w, character, now)
        || w.people.character_flags.get(character as usize).is_some_and(|f| f.contains("recently_sick"));
    let exposure = sickness_exposure(w, host, character, now);
    let available = aoww_world::inspection::army_leader_available(w, CountryId(host.character_country(w, character)), character);
    let probability = rule
        .map(|r| if !sick && !immune && available && exposure.is_some_and(|v| v > r.exposure_threshold) { r.daily_chance } else { 0.0 });
    let due = w
        .people
        .timed_unit_leader_traits
        .iter()
        .find(|r| r.character == character && r.name == "sick" && r.due_hour > now)
        .map(|r| r.due_hour);
    let immune_until =
        w.people.leader_sickness.episodes.iter().find(|r| r.character == character && r.immune_until > now).map(|r| r.immune_until);
    let eligibility = if rule.is_none() {
        "source_unavailable"
    } else if !available {
        "unavailable_leader"
    } else if sick {
        "already_sick"
    } else if immune {
        "immune"
    } else if exposure.is_none() {
        "no_live_assigned_divisions"
    } else if probability == Some(0.0) {
        "terrain_threshold_or_probability_zero"
    } else {
        "eligible"
    };
    Some(aoww_types::LeaderHealthView {
        status_traits: unit_leader_active_trait_names(w, host, character)
            .into_iter()
            .filter(|name| {
                w.st.border_war_traits.traits.get(*name).is_some_and(|t| {
                    t.personal_modifiers.contains_key("skill_bonus_factor") || t.personal_modifiers.contains_key("cannot_use_abilities")
                })
            })
            .map(str::to_owned)
            .collect(),
        checked_today: w.people.leader_sickness.last_day == Some(w.day),
        eligibility: eligibility.into(),
        sick,
        sick_hours_left: due.map(|d| d - now),
        immune_hours_left: immune_until.map(|d| d - now),
        daily_probability: probability,
        exposure,
        skill_bonus_factor: unit_leader_skill_bonus_factor(w, host, character),
        cannot_use_abilities: unit_leader_active_trait_names(w, host, character)
            .iter()
            .filter_map(|name| w.st.border_war_traits.traits.get(*name))
            .map(|t| t.personal_modifiers.get("cannot_use_abilities").copied().unwrap_or(0.0))
            .sum::<f64>()
            > 0.0,
    })
}

fn sickness_carrier_live(w: &World, host: &dyn PoliticsHost, character: u32) -> bool {
    let owner = host.character_country(w, character);
    w.alive.get(owner as usize) == Some(&true)
        && w.people
            .character_data
            .characters
            .get(character as usize)
            .is_some_and(|c| c.leader.is_some() && w.people.characters.get(owner as usize).is_some_and(|set| set.contains(&c.id)))
}

pub fn leader_sickness_immune(w: &World, character: u32, hour: u64) -> bool {
    w.people
        .leader_sickness
        .episodes
        .binary_search_by_key(&character, |r| r.character)
        .ok()
        .is_some_and(|i| w.people.leader_sickness.episodes.get(i).is_some_and(|e| e.immune_until > hour))
}

pub fn sickness_divisions<'w>(w: &'w World, host: &dyn PoliticsHost, character: u32) -> Vec<&'w Division> {
    let owner = host.character_country(w, character);
    if !aoww_world::inspection::army_leader_available(w, CountryId(owner), character) {
        return Vec::new();
    }
    let mut armies = BTreeSet::new();
    for a in &w.army_command.armies {
        if a.owner == owner && a.general == Some(character) {
            armies.insert(a.id);
        }
    }
    for g in &w.army_command.army_groups {
        if g.owner == owner && g.marshal == Some(character) {
            for &id in &g.armies {
                if w.army_command.armies.iter().any(|a| a.owner == owner && a.id == id) {
                    armies.insert(id);
                }
            }
        }
    }
    let mut rows = w
        .divisions
        .iter()
        .filter(|d| {
            d.owner == owner
                && d.strength > 0
                && d.army != NONE
                && armies.contains(&(d.army as u32))
                && !host.division_at_sea(w, d.id)
                && template_of(&w.training_state.templates, d).is_some_and(|t| !t.is_army_hq)
                && w.army_command.armies.iter().any(|a| a.owner == owner && a.id == d.army as u32 && a.divisions.contains(&d.id))
        })
        .collect::<Vec<_>>();
    rows.sort_by_key(|d| d.id);
    rows
}

pub fn sickness_exposure(w: &World, host: &dyn PoliticsHost, character: u32, hour: u64) -> Option<f64> {
    let rule = w.st.border_war_traits.sickness.as_ref()?;
    let divisions = sickness_divisions(w, host, character);
    if divisions.is_empty() {
        return None;
    }
    let mut sum = 0.0;
    for d in &divisions {
        let terrain = w.st.map.defs.get(d.loc as usize)?.terrain.as_str();
        let raw = rule.terrain.get(terrain).copied().unwrap_or(0.0);
        let ability = sickness_ability_modifier(w, host, d, hour);
        let hq = host.deployed_hq_modifier(w, d, "sickness_chance", hour);
        let modified = raw + ability + hq;
        if !modified.is_finite() {
            return None;
        }
        let value = modified.max(0.0);
        if !value.is_finite() {
            return None;
        }
        sum += value;
        if !sum.is_finite() {
            return None;
        }
    }
    Some(sum / divisions.len() as f64)
}

/// Same strongest-valid-scope per ability as combat; a raw scalar avoids
/// silently dropping sickness_chance through CountryMods' limited key set.
pub fn sickness_ability_modifier(w: &World, host: &dyn PoliticsHost, d: &Division, hour: u64) -> f64 {
    let mut strengths = BTreeMap::<&str, f32>::new();
    for record in w.army_command.army_ability_activations.iter().filter(|r| r.owner == d.owner) {
        let strength = host.army_ability_strength(w, record, hour);
        if strength > 0.0 && host.army_ability_scope_divisions(w, CountryId(record.owner), record.scope).binary_search(&d.id).is_ok() {
            strengths.entry(&record.ability).and_modify(|old| *old = old.max(strength)).or_insert(strength);
        }
    }
    strengths
        .into_iter()
        .map(|(name, strength)| {
            w.st.border_war_traits.abilities.get(name).and_then(|a| a.modifiers.get("sickness_chance")).copied().unwrap_or(0.0)
                * strength as f64
        })
        .sum()
}

fn leader_sickness_daily_probability(w: &World, host: &dyn PoliticsHost, character: u32, hour: u64) -> Option<f64> {
    let rule = w.st.border_war_traits.sickness.as_ref()?;
    let owner = host.character_country(w, character);
    if !aoww_world::inspection::army_leader_available(w, CountryId(owner), character)
        || unit_leader_has_trait(w, host, character, "sick")
        || leader_sickness_immune(w, character, hour)
        || w.people.character_flags.get(character as usize).is_some_and(|flags| flags.contains("recently_sick"))
    {
        return Some(0.0);
    }
    Some(if sickness_exposure(w, host, character, hour).is_some_and(|v| v > rule.exposure_threshold) { rule.daily_chance } else { 0.0 })
}

pub fn tick_leader_sickness(w: &mut World, host: &dyn PoliticsHost) {
    reconcile_leader_sickness(w, host);
    if w.people.leader_sickness.last_day.is_some_and(|d| d >= w.day) {
        return;
    }
    let Some(rule) = w.st.border_war_traits.sickness.clone() else {
        return;
    };
    w.people.leader_sickness.last_day = Some(w.day);
    let now = military_hour(w);
    if now >= u32::MAX as u64 * 24 + 23 {
        return;
    }
    let mut acquired = false;
    for character in 0..aoww_types::cast::to_u32(w.people.character_data.characters.len()) {
        let Some(probability) = leader_sickness_daily_probability(w, host, character, now).filter(|p| *p > 0.0) else {
            continue;
        };
        let owner = host.character_country(w, character);
        if rng::unit(Stream::LeaderSickness, &[u64::from(w.day), u64::from(character), u64::from(owner)]) >= probability {
            continue;
        }
        if !host.add_timed_unit_leader_trait(w, character, "sick", rule.sick_days, now) {
            continue;
        }
        let maximum = u32::MAX as u64 * 24 + 23;
        let row = SicknessEpisode {
            character,
            started_hour: now,
            recovered_hour: now.saturating_add(rule.sick_days as u64 * 24).min(maximum),
            immune_until: now.saturating_add(rule.immunity_days as u64 * 24).min(maximum),
        };
        match w.people.leader_sickness.episodes.binary_search_by_key(&character, |r| r.character) {
            Ok(i) => {
                if let Some(slot) = w.people.leader_sickness.episodes.get_mut(i) {
                    *slot = row;
                }
            }
            Err(i) => w.people.leader_sickness.episodes.insert(i, row),
        };
        acquired = true;
    }
    if acquired {
        host.refresh_army_status_skill_bonuses(w);
    }
}

pub fn clear_country_leader_sickness(w: &mut World, host: &dyn PoliticsHost, owner: CountryId) {
    let removed = w
        .people
        .leader_sickness
        .episodes
        .iter()
        .filter(|r| host.character_country(w, r.character) == owner.raw())
        .map(|r| r.character)
        .collect::<BTreeSet<_>>();
    w.people.leader_sickness.episodes.retain(|r| !removed.contains(&r.character));
    w.people.timed_unit_leader_traits.retain(|r| r.name != "sick" || !removed.contains(&r.character));
}

pub fn reconcile_leader_sickness(w: &mut World, host: &dyn PoliticsHost) {
    let removed = w
        .people
        .leader_sickness
        .episodes
        .iter()
        .filter(|r| !sickness_carrier_live(w, host, r.character))
        .map(|r| r.character)
        .collect::<BTreeSet<_>>();
    w.people.leader_sickness.episodes.retain(|r| !removed.contains(&r.character));
    w.people.timed_unit_leader_traits.retain(|r| r.name != "sick" || !removed.contains(&r.character));
    if !removed.is_empty() {
        host.refresh_army_status_skill_bonuses(w);
    }
}

pub fn clear_leader_sickness_immunity(w: &mut World, character: u32) {
    let now = military_hour(w);
    if let Ok(i) = w.people.leader_sickness.episodes.binary_search_by_key(&character, |r| r.character)
        && let Some(slot) = w.people.leader_sickness.episodes.get_mut(i)
    {
        slot.immune_until = now;
    }
}

pub fn state_leader_sickness(world: &mut World, host: &dyn PoliticsHost, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.item(&mut world.people.leader_sickness.last_day);
    b.vec(&mut world.people.leader_sickness.episodes);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "leader sickness daily clock and immunity");
    if b.is_err() {
        return;
    }
    if !world.people.leader_sickness.episodes.is_empty() && world.people.leader_sickness.last_day.is_none()
        || world.people.leader_sickness.last_day.is_some_and(|d| d > world.day)
        || world.people.leader_sickness.episodes.windows(2).any(|w| matches!(w, [a, b] if a.character >= b.character))
        || world.people.leader_sickness.episodes.iter().any(|r| {
            r.character as usize >= world.people.character_data.characters.len()
                || r.started_hour > world.day as u64 * 24 + 23
                || world.people.leader_sickness.last_day.is_some_and(|day| r.started_hour / 24 > day as u64)
                || r.immune_until < r.started_hour
                || r.recovered_hour <= r.started_hour
                || r.recovered_hour > u32::MAX as u64 * 24 + 23
                || r.immune_until > u32::MAX as u64 * 24 + 23
        })
    {
        b.fail("invalid unit-leader sickness clock or identity");
    }
    if b.writing() && !leader_sickness_identity_valid(world, host) {
        b.fail("invalid sickness leader identity");
    }
}

pub fn leader_sickness_identity_valid(w: &World, host: &dyn PoliticsHost) -> bool {
    w.people.leader_sickness.episodes.iter().all(|r| sickness_carrier_live(w, host, r.character))
}
