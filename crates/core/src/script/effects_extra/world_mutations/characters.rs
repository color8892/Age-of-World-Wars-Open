use crate::script::tag_index;
use crate::script::{EffectCtx, Scope, ScriptValue, World, audit_unsupported, yes};
use crate::sim::CountryId;
use crate::sim::advisor_traits::held_advisor_role;

pub(in crate::script) fn effect_extra_characters_and_intel(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, previous_state: _, num, country, .. } = *ctx;
    let tag = |w: &World, s: &str| tag_index(w, s, root, scope);
    match lk {
        // `remove_country_leader_role = { character = X ideology = Y }`; in a character's scope
        // the character may be left out.
        "remove_country_leader_role" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let scoped = match scope {
                Scope::Character(ch) => world.people.character_data.characters.get(ch as usize).map(|c| c.id.clone()),
                _ => None,
            };
            let Some(character) = b.get_str("character").map(str::to_owned).or(scoped) else {
                audit_unsupported("effect", key);
                return;
            };
            let character = character.as_str();
            let group = b.get_str("ideology").map(|i| crate::sim::leader_traits::ideology_group_of(world, i));
            if let Some(roster) = world.people.leader_roster.get_mut(country as usize) {
                roster.retain(|e| !(e.leader.character == character && group.as_deref().is_none_or(|g| e.group == g)));
                crate::sim::leader_traits::sync_leader(world, country);
            }
        }
        // In a character scope `set_nationality = TAG`; in a country scope
        // `set_nationality = { character = X target_country = TAG }`.
        "set_nationality" => {
            let (character, target) = match (scope, v) {
                (Scope::Character(ch), ScriptValue::Scalar(t) | ScriptValue::OriginalScalar(t)) => (Some(ch), tag(world, t)),
                (_, ScriptValue::Block(b)) => {
                    let ch = match b.get_str("character") {
                        Some("THIS") | None => match scope {
                            Scope::Character(ch) => Some(ch),
                            _ => None,
                        },
                        Some(id) => world.people.character_data.by_id.get(id).copied(),
                    };
                    (ch, b.get_str("target_country").or_else(|| b.get_str("target")).and_then(|t| tag(world, t)))
                }
                _ => (None, None),
            };
            let (Some(ch), Some(target)) = (character, target) else {
                audit_unsupported("effect", key);
                return;
            };
            let Some(id) = world.people.character_data.characters.get(ch as usize).map(|c| c.id.clone()) else {
                audit_unsupported("effect", key);
                return;
            };
            let from = crate::script::character_country(world, ch);
            if from != target && (from as usize) < world.st.n_countries {
                crate::sim::leader_traits::retire_character_fully(world, from, &id);
            }
            if let Some(set) = world.people.characters.get_mut(target as usize) {
                set.insert(id);
            }
        }
        // A unit leader's skills: the overall level, or one of attack, defence, logistics.
        "add_skill_level" | "add_attack" | "add_defense" | "add_logistics" => {
            let (Scope::Character(ch), Some(n)) = (scope, num) else {
                audit_unsupported("effect", key);
                return;
            };
            if world.people.character_data.characters.get(ch as usize).and_then(|c| c.leader.as_ref()).is_none() {
                audit_unsupported("effect", key);
                return;
            }
            match lk {
                "add_skill_level" => crate::sim::leaders::add_leader_level(world, ch, aoww_types::cast::f64_to_i32(n)),
                "add_attack" => crate::sim::leaders::add_leader_skill(world, ch, 0, aoww_types::cast::f64_to_i32(n)),
                "add_defense" => crate::sim::leaders::add_leader_skill(world, ch, 1, aoww_types::cast::f64_to_i32(n)),
                _ => crate::sim::leaders::add_leader_skill(world, ch, 3, aoww_types::cast::f64_to_i32(n)),
            }
        }
        // In a character scope: the character retires from every role it has.
        "retire" => {
            let Scope::Character(ch) = scope else {
                audit_unsupported("effect", key);
                return;
            };
            if !yes(v) {
                return;
            }
            let Some(id) = world.people.character_data.characters.get(ch as usize).map(|c| c.id.clone()) else {
                audit_unsupported("effect", key);
                return;
            };
            let owner = crate::script::character_country(world, ch);
            crate::sim::leader_traits::retire_character_fully(world, owner, &id);
        }
        // `remove_advisor_role = { character = X slot = Y }`: if hired in that slot, the advisor leaves
        // office. (Keeping it from being hired again is not modelled.)
        "remove_advisor_role" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let ch = match (b.get_str("character"), scope) {
                (Some(id), _) => world.people.character_data.by_id.get(id).copied(),
                (None, Scope::Character(ch)) => Some(ch),
                _ => None,
            };
            let Some(ch) = ch else {
                audit_unsupported("effect", key);
                return;
            };
            let slot = b.get_str("slot");
            let owner = crate::script::character_country(world, ch);
            if (owner as usize) < world.st.n_countries
                && let Some(ideas) = world.politics.ideas.get(owner as usize)
                && let Some(ch_def) = world.people.character_data.characters.get(ch as usize)
            {
                let mut tokens = Vec::new();
                for token in ideas {
                    match held_advisor_role(world, CountryId(owner), token) {
                        Ok(Some((held_ch, held_role))) if held_ch == ch => {
                            if let Some(role) = ch_def.advisors.get(held_role as usize)
                                && slot.is_none_or(|s| role.slot == s)
                            {
                                tokens.push(token.clone());
                            }
                        }
                        Err(_) if ch_def.advisors.iter().any(|role| role.token == *token) => {
                            audit_unsupported("effect", key);
                            return;
                        }
                        _ => {}
                    }
                }
                if let Some(ideas_mut) = world.politics.ideas.get_mut(owner as usize) {
                    let before = ideas_mut.len();
                    ideas_mut.retain(|i| !tokens.contains(i));
                    if ideas_mut.len() != before {
                        crate::sim::world_country::refresh_country_mods_of(world, owner);
                    }
                }
            }
        }
        // `create_intelligence_agency = yes | { name icon }`: the agency exists at once, without the
        // creation days or the factories (one still being created is finished). The block picks the
        // agency whose name list or logo matches; otherwise the country's historical one.
        "create_intelligence_agency" => {
            let c = country as usize;
            if v.as_str().is_some_and(|s| s != "yes") {
                return;
            }
            let intel = &world.st.intel_data;
            let chosen = v.as_block().and_then(|b| {
                let (name, icon) = (b.get_str("name"), b.get_str("icon"));
                intel
                    .agencies
                    .iter()
                    .position(|a| name.is_some_and(|n| a.names.iter().any(|x| x == n)) || icon.is_some_and(|i| a.picture == i))
            });
            let def = aoww_types::cast::to_u16(
                chosen
                    .or_else(|| world.st.tags.get(c).and_then(|t| intel.default_by_tag.get(t.as_str()).copied()))
                    .or_else(|| intel.agencies.iter().position(|a| a.default_tag.is_none()))
                    .unwrap_or(0)
                    .min(u16::MAX as usize),
            );
            match world.people.agency.get_mut(c) {
                Some(Some(a)) => a.created = true,
                Some(slot) => *slot = Some(crate::sim::Agency { def, created: true, ..Default::default() }),
                None => {}
            }
        }
        // `upgrade_intelligence_agency = upgrade_x`: one more level of it at once, up to its last level.
        "upgrade_intelligence_agency" => {
            let Some(id) = v.as_str() else {
                audit_unsupported("effect", key);
                return;
            };
            let Some((up, upgrade_def)) = world.st.intel_data.upgrades.iter().enumerate().find(|(_, u)| u.id == id) else {
                audit_unsupported("effect", key);
                return;
            };
            let max = aoww_types::cast::to_u8(upgrade_def.new_operative_slots.len().max(1));
            let Some(Some(a)) = world.people.agency.get_mut(country as usize) else { return };
            if !a.created {
                return;
            }
            match a.upgrades.iter_mut().find(|(u, _)| *u == aoww_types::cast::to_u16(up)) {
                Some((_, level)) => *level = (*level + 1).min(max),
                None => a.upgrades.push((aoww_types::cast::to_u16(up), 1)),
            }
            // This effect completes the pending level, rather than leaving it to
            // complete again and grant another level on the next daily tick.
            if a.building.is_some_and(|(b, _)| b == aoww_types::cast::to_u16(up)) {
                a.building = None;
            }
        }
        // `create_operative_leader = { ... }`: `bypass_recruitment = no` puts the named candidate in
        // the country's recruitment pool, `yes` adds it to the agency at once (see
        // `World::create_operative_leader`). A refusal (no agency, missing or unknown
        // `bypass_recruitment`) does nothing, as before.
        "create_operative_leader" => {
            let Some(b) = v.as_block() else {
                audit_unsupported("effect", key);
                return;
            };
            let _ = crate::sim::operative_recruitment::create_operative_leader(world, CountryId(country), b);
        }
        _ => unreachable!("routed by `World::effect_extra`"),
    }
}
