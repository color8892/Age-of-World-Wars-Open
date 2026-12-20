use crate::script::tag_index;
use crate::script::{EffectCtx, Scope, World, audit_unsupported};
use crate::sim::CountryId;

pub(in crate::script) fn effect_extra_politics_and_decisions(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, previous_state: _, num, country, .. } = *ctx;
    let _tag = |w: &World, s: &str| tag_index(w, s, root, scope);
    match lk {
        "set_cosmetic_tag" => {
            let Scope::Country(c) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            if !v.as_str().is_some_and(|tag| crate::sim::cosmetic_tags::set_cosmetic_tag(world, CountryId(c), Some(tag))) {
                audit_unsupported("effect", key);
            }
        }
        "drop_cosmetic_tag" => {
            let Scope::Country(c) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            crate::sim::cosmetic_tags::set_cosmetic_tag(world, CountryId(c), None);
        }
        // `uncomplete_national_focus = { focus = X uncomplete_children = yes }`.
        "uncomplete_national_focus" => {
            let (Some(b), Some(tree)) = (v.as_block(), world.focus.tree.get(country as usize).copied().flatten()) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(id) = b.get_str("focus") else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(focuses) = world.st.focus.trees.get(tree).map(|t| &t.focuses) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(start) = focuses.iter().position(|f| f.id == id) else {
                audit_unsupported("effect", key);
                return;
            };
            let mut undo = vec![start];
            if b.get_str("uncomplete_children") == Some("yes") {
                // Everything that lists an undone focus among its prerequisites.
                let mut i = 0;
                while let Some(&parent_idx) = undo.get(i) {
                    let parent = aoww_types::cast::to_u16(parent_idx);
                    for (k, f) in focuses.iter().enumerate() {
                        if f.prerequisites.iter().flatten().any(|&p| p == parent) && !undo.contains(&k) {
                            undo.push(k);
                        }
                    }
                    i += 1;
                }
            }
            for k in undo {
                if let Some(done) = world.focus.done.get_mut(country as usize).and_then(|d| d.get_mut(k)) {
                    *done = false;
                }
                if world.focus.current.get(country as usize).is_some_and(|c| c.is_some_and(|(cur, _)| cur as usize == k))
                    && let Some(slot) = world.focus.current.get_mut(country as usize)
                {
                    *slot = None;
                }
            }
        }
        // `set_popularities = { fascism = 40 democratic = 60 }`: percentages; an ideology not named gets 0.
        "set_popularities" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let mut p = [0.0f64; 4];
            for item in &b.items {
                let (Some(k), Some(x)) = (item.key.as_deref(), item.value.as_f64()) else { continue };
                if let Some(i) = crate::game_data::PARTIES.iter().position(|&party| party == k)
                    && let Some(slot) = p.get_mut(i)
                {
                    *slot = (x / 100.0).clamp(0.0, 1.0);
                }
            }
            let total: f64 = p.iter().sum();
            if total <= 0.0 {
                audit_unsupported("effect", key);
                return;
            }
            if let Some(slot) = world.politics.popularity.get_mut(country as usize) {
                *slot = p.map(|x| x / total);
            }
        }
        // Ends a mission without its complete or timeout effects.
        "remove_mission" => {
            let Some(id) = v.as_str() else {
                audit_unsupported("effect", key);
                return;
            };
            let st = world.st.clone();
            let missions = &st.decision_data.missions;
            if let Some(active) = world.statecraft.missions.active_missions.get_mut(country as usize) {
                active.retain(|m| missions.get(m.mission_idx as usize).is_none_or(|d| d.id != id));
            }
        }
        "add_days_mission_timeout" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let (Some(id), Some(days)) = (b.get_str("mission"), b.get("days").and_then(|d| d.as_f64())) else {
                audit_unsupported("effect", key);
                return;
            };
            let st = world.st.clone();
            let missions = &st.decision_data.missions;
            if let Some(active) = world.statecraft.missions.active_missions.get_mut(country as usize) {
                for m in active.iter_mut().filter(|m| missions.get(m.mission_idx as usize).is_some_and(|d| d.id == id)) {
                    m.days_left = aoww_types::cast::to_u32((m.days_left as i64 + aoww_types::cast::f64_to_i64(days)).max(1));
                }
            }
        }
        // Starts a decision as if it had been taken, without its conditions or cost (the
        // documentation only says "activates"; not charging the cost is this engine's reading).
        "activate_decision" => {
            let Some(id) = v.as_str() else {
                audit_unsupported("effect", key);
                return;
            };
            let st = world.st.clone();
            let Some((d, def)) = st.decision_data.decisions.iter().enumerate().find(|(_, d)| d.id == id) else {
                audit_unsupported("effect", key);
                return;
            };
            let c = country as usize;
            if world.statecraft.decisions.decisions_active.get(c).is_some_and(|row| row.iter().any(|x| x.0 as usize == d)) {
                return;
            }
            let Some((_, days, cooldown)) =
                crate::sim::decision_lifecycle::decision_numbers(world, CountryId(country), aoww_types::cast::to_u16(d))
            else {
                audit_unsupported("effect", key);
                return;
            };
            if let Some(taken) = world.statecraft.decisions.decisions_taken.get_mut(c) {
                taken.retain(|x| x.0 as usize != d);
                taken.push((aoww_types::cast::to_u16(d), world.day));
            }
            if let Some(cd) = world.statecraft.decisions.decision_cooldowns.get_mut(c) {
                cd.retain(|x| x.0 as usize != d);
            }
            if days > 0 {
                if let Some(active) = world.statecraft.decisions.decisions_active.get_mut(c) {
                    active.push((aoww_types::cast::to_u16(d), world.day.saturating_add(days)));
                }
            } else if cooldown > 0
                && let Some(cd) = world.statecraft.decisions.decision_cooldowns.get_mut(c)
            {
                cd.push((aoww_types::cast::to_u16(d), world.day.saturating_add(cooldown)));
            }
            if let Some(e) = &def.complete_effect {
                crate::script::effect_dispatch::run_effects(world, e, country);
            }
        }
        "remove_decision" | "remove_decision_on_cooldown" => {
            let Scope::Country(c) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(id) = v.as_str() else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(d) = world.st.decision_data.decisions.iter().position(|d| d.id == id) else {
                audit_unsupported("effect", key);
                return;
            };
            let active =
                world.statecraft.decisions.decisions_active.get(c as usize).is_some_and(|row| row.iter().any(|x| x.0 as usize == d));
            if (lk == "remove_decision" && active) || (lk == "remove_decision_on_cooldown" && !active) {
                if let Some(row) = world.statecraft.decisions.decisions_active.get_mut(c as usize) {
                    row.retain(|x| x.0 as usize != d);
                }
                if let Some(row) = world.statecraft.decisions.decisions_taken.get_mut(c as usize) {
                    row.retain(|x| x.0 as usize != d);
                }
                if let Some(row) = world.statecraft.decisions.decision_cooldowns.get_mut(c as usize) {
                    row.retain(|x| x.0 as usize != d);
                }
            }
        }
        "set_stability" | "set_war_support" => {
            let Some(x) = num else {
                audit_unsupported("effect", key);
                return;
            };
            // Percent in the file (`set_stability = 80`) or a fraction (`0.8`), stored per mille.
            let per_mille = if x > 1.0 { x * 10.0 } else { x * 1000.0 };
            let slot = if lk == "set_stability" {
                world.politics.stability.get_mut(country as usize)
            } else {
                world.politics.war_support.get_mut(country as usize)
            };
            if let Some(slot) = slot {
                *slot = aoww_types::cast::f64_to_i32(per_mille.round()).clamp(0, 1000);
            }
        }
        // `unlock_national_focus = X`: the focus counts as completed, without its reward (the game's
        // scripts use it to mark a second country's matching focus as completed).
        "unlock_national_focus" => {
            let (Some(id), Some(tree)) = (v.as_str(), world.focus.tree.get(country as usize).copied().flatten()) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(focuses_len) = world.st.focus.trees.get(tree).map(|t| t.focuses.len()) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(f) = world.st.focus.trees.get(tree).and_then(|t| t.focuses.iter().position(|f| f.id == id)) else {
                audit_unsupported("effect", key);
                return;
            };
            let c = country as usize;
            if let Some(done_row) = world.focus.done.get_mut(c) {
                if done_row.len() != focuses_len {
                    *done_row = vec![false; focuses_len];
                }
                if let Some(slot) = done_row.get_mut(f) {
                    *slot = true;
                }
            }
            if world.focus.current.get(c).is_some_and(|cur| cur.is_some_and(|(idx, _)| idx as usize == f))
                && let Some(slot) = world.focus.current.get_mut(c)
            {
                *slot = None;
            }
        }
        // `set_political_party = { ideology = X popularity = N }` (percent): that party is set; the others
        // share the rest in their present proportions.
        "set_political_party" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let i = b.get_str("ideology").and_then(|g| crate::game_data::PARTIES.iter().position(|&x| x == g));
            let (Some(i), Some(x)) = (i, b.get("popularity").and_then(|p| p.as_f64())) else {
                audit_unsupported("effect", key);
                return;
            };
            if !x.is_finite() {
                audit_unsupported("effect", key);
                return;
            }
            let new = (x / 100.0).clamp(0.0, 1.0);
            let Some(p) = world.politics.popularity.get_mut(country as usize) else { return };
            let rest: f64 = p.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, &v)| v).sum();
            for (j, slot) in p.iter_mut().enumerate() {
                if j != i {
                    *slot = if rest > 0.0 { *slot / rest * (1.0 - new) } else { (1.0 - new) / 3.0 };
                } else {
                    *slot = new;
                }
            }
        }
        _ => unreachable!("routed by `World::effect_extra`"),
    }
}
