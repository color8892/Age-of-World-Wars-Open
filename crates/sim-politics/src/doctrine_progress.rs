//! Track rewards unlock in order; a completed track grants its grand-doctrine milestone.
use super::{CommandError, CountryId, PoliticsHost, World};

pub use aoww_country::doctrines::DoctrineProgress;

pub fn sub_doctrine_check(w: &World, host: &dyn PoliticsHost, owner: CountryId, track: &str, sub: &str, paid: bool) -> Result<(), String> {
    resolve_sub_doctrine(w, host, owner, track, sub, paid).map(|_| ()).map_err(|error| error.to_string())
}

pub fn add_doctrine_mastery(w: &mut World, host: &dyn PoliticsHost, owner: CountryId, track: &str, amount: f64) {
    if !amount.is_finite() || amount <= 0.0 {
        return;
    }
    let c = owner.index();
    let milli = aoww_types::cast::f64_to_u32((amount * 1000.0).round().min(u32::MAX as f64));
    if milli == 0
        || w.st
            .doctrine_data
            .tracks
            .get(track)
            .and_then(|t| t.active.as_ref())
            .is_some_and(|a| host.script_trigger(w, a, owner) != Some(true))
    {
        return;
    }
    let Some(pos) = w.research.doctrines.doctrine_progress.get(c).and_then(|list| list.iter().position(|p| p.track == track)) else {
        crate::branch_doctrine_mastery::bank_doctrine_mastery(w, host, owner, track, milli);
        return;
    };
    if w.research.doctrines.doctrine_progress.get(c).and_then(|list| list.get(pos)).is_some_and(|p| p.milestone) {
        crate::branch_doctrine_mastery::bank_doctrine_mastery(w, host, owner, track, milli);
        return;
    }
    let data = w.st.doctrine_data.clone();
    let mut effects = Vec::new();
    let Some(p) = w.research.doctrines.doctrine_progress.get_mut(c).and_then(|list| list.get_mut(pos)) else {
        return;
    };
    let Some(sub) = data.nodes.get(&p.sub) else {
        return;
    };
    p.mastery = p.mastery.saturating_add(milli);
    while let Some(reward) = sub.rewards.get(p.unlocked as usize) {
        if p.mastery < reward.mastery {
            break;
        }
        p.mastery -= reward.mastery;
        p.unlocked += 1;
        if let Some(effect) = &reward.effect {
            effects.push(effect.clone());
        }
    }
    if p.unlocked as usize == sub.rewards.len() && !sub.rewards.is_empty() && !p.milestone {
        p.milestone = true;
        if let Some(completed) = w.research.doctrines.completed_subdoctrines.get_mut(c)
            && !completed.contains(&p.sub)
        {
            completed.push(p.sub.clone());
        }
        if let Some(grand) = data.nodes.get(&p.grand)
            && let Some(i) = grand.tracks.iter().position(|t| t == track)
            && let Some(effect) = grand.milestones.get(i).and_then(|r| r.effect.as_ref())
        {
            effects.push(effect.clone());
        }
    }
    let bank = if p.milestone { std::mem::take(&mut p.mastery) } else { 0 };
    if bank > 0 {
        crate::branch_doctrine_mastery::bank_doctrine_mastery(w, host, owner, track, bank);
    }
    host.refresh_country_mods_of(w, owner.raw());
    host.refresh_template_combat_of(w, owner.raw());
    for effect in effects {
        host.run_effects(w, &effect, owner);
    }
}

pub use aoww_world::shared_reads::active_doctrine_rewards;

pub fn set_sub_doctrine(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    track: &str,
    sub: &str,
    paid: bool,
) -> Result<(), CommandError> {
    let (grand, charge) = resolve_sub_doctrine(w, host, owner, track, sub, paid)?;
    let c = owner.index();
    let effect = w.st.doctrine_data.nodes.get(sub).and_then(|n| n.effect.clone());
    if let Some((branch, cost)) = charge {
        spend_branch_experience(w, c, branch, cost);
    }
    // Switching a track removes its active rewards rather than stacking them.
    if let Some(list) = w.research.doctrines.doctrine_progress.get_mut(c) {
        list.retain(|p| p.track != track);
        list.push(DoctrineProgress { grand, track: track.into(), sub: sub.into(), ..Default::default() });
        list.sort_by(|a, b| a.track.cmp(&b.track));
    }
    host.refresh_country_mods_of(w, owner.raw());
    host.refresh_template_combat_of(w, owner.raw());
    if let Some(effect) = effect {
        host.run_effects(w, &effect, owner);
    }
    crate::branch_doctrine_mastery::apply_reserved_mastery(w, host, owner, track);
    Ok(())
}

/// Experience (hundredths) a doctrine node costs `c`: its `xp_cost` scaled by the land, air or
/// naval doctrine cost factor (plus special-forces factor when applicable); never negative.
fn doctrine_node_cost(w: &World, c: usize, node: &aoww_data::doctrines::DoctrineNode, special_forces: bool) -> i32 {
    let base = node.xp_cost.max(0).saturating_mul(100);
    let Some(m) = w.countries.country_mods.get(c) else { return base };
    let factor = match node.xp_type.as_str() {
        "army" => m.land_doctrine_cost,
        "navy" => m.naval_doctrine_cost,
        "air" => m.air_doctrine_cost,
        _ => 0.0,
    } + if special_forces { m.special_forces_doctrine_cost } else { 0.0 };
    aoww_types::cast::f64_to_i32((f64::from(base) * (1.0 + f64::from(factor)).max(0.0)).round().min(f64::from(i32::MAX)))
}

/// Experience (hundredths) a sub-doctrine costs `c`.
fn sub_doctrine_cost(w: &World, c: usize, node: &aoww_data::doctrines::DoctrineNode, track: &str) -> i32 {
    doctrine_node_cost(w, c, node, track.starts_with("special_forces"))
}

fn resolve_sub_doctrine(
    w: &World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    track: &str,
    sub: &str,
    paid: bool,
) -> Result<(String, Option<(&'static str, i32)>), CommandError> {
    let c = owner.index();
    if c >= w.st.n_countries {
        return Err(CommandError::invalid("invalid country"));
    }
    let data = &w.st.doctrine_data;
    let node = data.nodes.get(sub).ok_or(CommandError::invalid("unknown subdoctrine"))?;
    if !node.supports_track(track) {
        return Err(CommandError::invalid("subdoctrine does not belong to this track"));
    }
    if data.tracks.get(track).and_then(|t| t.active.as_ref()).is_some_and(|a| host.script_trigger(w, a, owner) != Some(true)) {
        return Err(CommandError::forbidden("doctrine track is inactive or its requirements are unsupported"));
    }
    if !node.allow_in_multiple_tracks
        && w.research.doctrines.doctrine_progress.get(c).is_some_and(|list| list.iter().any(|p| p.track != track && p.sub == sub))
    {
        return Err(CommandError::forbidden("subdoctrine cannot be active in multiple tracks"));
    }
    if w.research.doctrines.doctrine_progress.get(c).into_iter().flatten().any(|p| {
        p.track != track && (node.xor.contains(&p.sub) || data.nodes.get(&p.sub).is_some_and(|n| n.xor.iter().any(|id| id == sub)))
    }) {
        return Err(CommandError::forbidden("subdoctrine is mutually exclusive with another active track"));
    }
    if node.available.as_ref().is_some_and(|a| host.script_trigger(w, a, owner) != Some(true)) {
        return Err(CommandError::forbidden("subdoctrine availability requirements are not met or supported"));
    }
    let grand = w
        .research
        .doctrines
        .grand_doctrines
        .get(c)
        .and_then(|ids| ids.iter().find(|id| data.nodes.get(*id).is_some_and(|n| n.tracks.iter().any(|t| t == track))))
        .cloned()
        .ok_or(CommandError::forbidden("your grand doctrine has no such track"))?;
    if w.research.doctrines.doctrine_progress.get(c).is_some_and(|list| list.iter().any(|p| p.track == track && p.sub == sub)) {
        return Err(CommandError::forbidden("subdoctrine already selected"));
    }
    let charge = if paid {
        let branch = match node.xp_type.as_str() {
            "army" => "army",
            "navy" => "navy",
            "air" => "air",
            _ => return Err(CommandError::invalid("unsupported doctrine experience type")),
        };
        let experience = branch_experience(w, c, branch).ok_or(CommandError::invalid("unsupported doctrine experience type"))?;
        let cost = sub_doctrine_cost(w, c, node, track);
        if experience < cost {
            return Err(CommandError::forbidden(format!("not enough {} experience", node.xp_type)));
        }
        Some((branch, cost))
    } else {
        None
    };
    Ok((grand, charge))
}

const DOCTRINE_FOLDERS: [&str; 4] = ["land", "naval", "air", "special_forces"];

fn branch_experience(w: &World, c: usize, xp_type: &str) -> Option<i32> {
    match xp_type {
        "army" => w.experience.army_experience.get(c).copied(),
        "navy" => w.experience.navy_experience.get(c).copied(),
        "air" => w.air.experience.get(c).copied(),
        _ => None,
    }
}

fn spend_branch_experience(w: &mut World, c: usize, xp_type: &str, cost: i32) {
    let (mut xp, _) = crate::world_view::split_branch_experience(w);
    spend_branch_experience_in(&mut xp, c, xp_type, cost);
}

fn spend_branch_experience_in(xp: &mut crate::world_view::BranchExperienceMut, c: usize, xp_type: &str, cost: i32) {
    if cost <= 0 {
        return;
    }
    let slot = match xp_type {
        "army" => xp.experience.army_experience.get_mut(c),
        "navy" => xp.experience.navy_experience.get_mut(c),
        "air" => xp.air.get_mut(c),
        _ => None,
    };
    if let Some(xp) = slot {
        *xp -= cost;
    }
}

/// Daily AI doctrine progression (`docs/ai.md#ai-doctrine-development`): adopts
/// an eligible grand doctrine in empty folders and unlocks eligible
/// sub-doctrines on empty active tracks using `ai_will_do` weights and branch XP.
pub fn tick_doctrine_ai(w: &mut World, host: &dyn PoliticsHost) {
    let data = w.st.doctrine_data.clone();
    if data.nodes.is_empty() {
        return;
    }
    let mut grand_by_folder: [Vec<String>; 4] = Default::default();
    let mut sub_ids = Vec::new();
    for (id, node) in &data.nodes {
        if node.track.is_empty() && node.sub_tracks.is_empty() {
            if let Some(fi) = DOCTRINE_FOLDERS.iter().position(|&f| f == node.folder)
                && let Some(bucket) = grand_by_folder.get_mut(fi)
            {
                bucket.push(id.clone());
            }
        } else {
            sub_ids.push(id.clone());
        }
    }
    for bucket in &mut grand_by_folder {
        bucket.sort();
    }
    sub_ids.sort();

    for c in 0..w.st.n_countries {
        let owner = CountryId(aoww_types::cast::to_u16(c));
        if !w.alive.get(c).copied().unwrap_or(false)
            || w.session.human_country == Some(owner.raw())
            || w.research.tech_manual.get(c).copied().unwrap_or(false)
        {
            continue;
        }

        // Phase A: Adopt a grand doctrine in any empty folder.
        for (fi, &folder) in DOCTRINE_FOLDERS.iter().enumerate() {
            let already_held = w
                .research
                .doctrines
                .grand_doctrines
                .get(c)
                .is_some_and(|held| held.iter().any(|id| data.nodes.get(id).is_some_and(|n| n.folder == folder)));
            if already_held {
                continue;
            }
            let Some(candidates) = grand_by_folder.get(fi) else { continue };
            let mut best: Option<(f64, String, String, i32)> = None;
            for id in candidates {
                let Some(node) = data.nodes.get(id) else { continue };
                let cost = doctrine_node_cost(w, c, node, folder == "special_forces");
                let xp = if node.xp_type.is_empty() && cost <= 0 {
                    0
                } else {
                    let Some(val) = branch_experience(w, c, &node.xp_type) else { continue };
                    val
                };
                if xp < cost {
                    continue;
                }
                if node.available.as_ref().is_some_and(|a| host.script_trigger(w, a, owner) != Some(true)) {
                    continue;
                }
                let weight = node.ai_will_do.as_ref().map_or(1.0, |s| host.script_weight(w, s, owner));
                if !weight.is_finite() || weight <= 0.0 {
                    continue;
                }
                if best.as_ref().is_none_or(|(best_w, _, _, _)| weight > *best_w) {
                    best = Some((weight, id.clone(), node.xp_type.clone(), cost));
                }
            }
            if let Some((_, picked, xp_type, cost)) = best {
                spend_branch_experience(w, c, &xp_type, cost);
                host.set_grand_doctrine(w, owner, &picked);
                if let Some(effect) = data.nodes.get(&picked).and_then(|n| n.effect.as_ref()) {
                    host.run_effects(w, effect, owner);
                }
            }
        }

        // Phase B: Unlock an eligible sub-doctrine on each empty active track.
        for &folder in &DOCTRINE_FOLDERS {
            let tracks = w
                .research
                .doctrines
                .grand_doctrines
                .get(c)
                .and_then(|held| held.iter().find_map(|id| data.nodes.get(id).filter(|n| n.folder == folder)))
                .map(|g| g.tracks.clone())
                .unwrap_or_default();
            for track in tracks {
                if w.research.doctrines.doctrine_progress.get(c).is_some_and(|list| list.iter().any(|p| p.track == track)) {
                    continue;
                }
                if data.tracks.get(&track).and_then(|t| t.active.as_ref()).is_some_and(|a| host.script_trigger(w, a, owner) != Some(true)) {
                    continue;
                }
                let mut best: Option<(f64, String)> = None;
                for id in &sub_ids {
                    let Some(node) = data.nodes.get(id) else { continue };
                    if !node.supports_track(&track) {
                        continue;
                    }
                    let Some(xp) = branch_experience(w, c, &node.xp_type) else { continue };
                    if xp < sub_doctrine_cost(w, c, node, &track) {
                        continue;
                    }
                    if resolve_sub_doctrine(w, host, owner, &track, id, true).is_err() {
                        continue;
                    }
                    let weight = node.ai_will_do.as_ref().map_or(1.0, |s| host.script_weight(w, s, owner));
                    if !weight.is_finite() || weight <= 0.0 {
                        continue;
                    }
                    if best.as_ref().is_none_or(|(best_w, _)| weight > *best_w) {
                        best = Some((weight, id.clone()));
                    }
                }
                if let Some((_, picked)) = best {
                    let _ = set_sub_doctrine(w, host, owner, &track, &picked, true);
                }
            }
        }
    }
}
