use crate::sim::{CountryId, World};

pub(super) fn special_project_script_key_sums(w: &World, country: CountryId, keys: &[String]) -> Vec<f64> {
    let c = country.index();
    let selected = match crate::sim::targeted_runtime_state::selected_targeted_instances(w, country).map(|rows| rows.collect::<Vec<_>>()) {
        Ok(rows) => rows,
        Err(error) => {
            crate::script::report_reward_failure(&format!("targeted_runtime_project_speed: {error}"));
            Vec::new()
        }
    };
    let active_rewards = crate::sim::doctrine_progress::active_doctrine_rewards(w, country);
    keys.iter()
        .map(|key| {
            let mut total = 0.0;
            for reward in &active_rewards {
                total += reward.modifiers.get(key).copied().unwrap_or(0.0) as f64;
            }
            for &(id, end) in w.statecraft.decisions.decisions_active.get(c).into_iter().flatten() {
                if end > w.day
                    && let Some(value) =
                        w.st.decision_data.decisions.get(id as usize).and_then(|d| d.modifier.as_ref()).and_then(|b| b.get(key))
                {
                    total += crate::script::country_script_number(w, value, country).filter(|v| v.is_finite()).unwrap_or(0.0);
                }
            }
            for active in &selected {
                if let Some(value) =
                    w.st.targeted_decisions
                        .find_record(&active.category_id, &active.decision_id)
                        .and_then(|d| d.raw_body.get("modifier"))
                        .and_then(|v| v.as_block())
                        .and_then(|b| b.get(key))
                {
                    total += crate::script::country_script_number(w, value, country).filter(|v| v.is_finite()).unwrap_or(0.0);
                }
            }
            total
        })
        .collect()
}

pub(super) fn apply_nuclear_land_damage(
    world: &mut World,
    strike: &aoww_world::state::nuclear_strikes::NuclearStrike,
    provinces: &[u32],
    hour: u64,
) -> (i64, Vec<u32>) {
    let contains = |p: u32| p == strike.target || strike.kind == 1 && provinces.contains(&p);
    crate::sim::equipment_readiness::reconcile_equipment_deficits(world);
    crate::sim::equipment_inventory::reconcile_named_divisions(world);
    let mut strength_damage = 0i64;
    let mut contribution = Vec::new();
    let mut damaged = Vec::new();
    let medical_abilities = crate::sim::army_abilities::ability_combat_snapshot(world, hour);
    let affected: Vec<_> = world
        .divisions
        .iter()
        .enumerate()
        .filter(|(_, d)| contains(d.loc) && d.strength > 0)
        .map(|(i, d)| {
            let [minimum, maximum] = world.st.defines.nuclear_damage_range.get(strike.kind as usize).copied().unwrap_or([0.0, 0.0]);
            // The same draw as the naval-air crate's `nuclear_fraction` for this division.
            let roll = |channel: u32| {
                let r = aoww_types::rng::unit(
                    aoww_types::rng::Stream::NuclearStrike,
                    &[strike.launched_hour / 24, u64::from(strike.id), u64::from(d.id), u64::from(channel), u64::from(strike.actor)],
                );
                minimum + (maximum - minimum) * r
            };
            (
                i,
                roll(1),
                roll(2),
                crate::sim::support_companies::support_with_ability(
                    crate::sim::support_companies::support_of(world, d),
                    d.id,
                    &medical_abilities,
                ),
                crate::sim::template_of(&world.training_state.templates, d).map_or(10_000, |t| t.manpower_cost_from(&world.st.unit_data)),
            )
        })
        .collect();
    for (i, strength_ratio, org_ratio, support, manpower) in affected {
        let Some(&before) = world.divisions.get(i) else { continue };
        let belligerent = crate::sim::volunteers::volunteer_belligerent(world, &before);
        let hp = crate::sim::raids::setup::raid_unit_profile(world, &before).hp as f64;
        let equipment_before = crate::sim::peace_equipment::land_equipment_value_at_strength(world, &before, before.strength);
        let Some(d) = world.divisions.get_mut(i) else { continue };
        let loss = aoww_types::cast::f64_to_i32((d.strength.max(0) as f64 * strength_ratio).round()).min(d.strength.max(0));
        strength_damage += loss as i64;
        if loss > 0 {
            damaged.push(d.id);
        }
        let roll = aoww_types::rng::unit(
            aoww_types::rng::Stream::NuclearCasualty,
            &[u64::from(world.day), u64::from(strike.id), u64::from(d.id), u64::from(d.owner.raw())],
        );
        let returned = crate::sim::settle_casualties(d, loss, &support, world.st.defines.experience_loss_factor, manpower, roll);
        let owner_idx = d.owner.index();
        d.strength = d.strength.saturating_sub(loss).max(0);
        d.org = d.org.saturating_sub(aoww_types::cast::f64_to_i32((d.org.max(0) as f64 * org_ratio).round())).max(0);
        let after = *d;
        if let Some(carry_slot) = world.countries.trickle_carry.get_mut(owner_idx) {
            let carry = carry_slot.saturating_add(returned);
            if let Some(mp_slot) = world.pools.manpower.get_mut(owner_idx) {
                *mp_slot = mp_slot.saturating_add(carry / (crate::sim::FULL as i64 * 1000));
            }
            *carry_slot = carry % (crate::sim::FULL as i64 * 1000);
        }
        if loss > 0 && world.wars.at_war(strike.actor, belligerent) {
            let equipment_after = crate::sim::peace_equipment::land_equipment_value_at_strength(world, &after, after.strength);
            let ic = equipment_before.zip(equipment_after).map(|(before, after)| {
                before
                    .iter()
                    .map(|(key, &(count, cost))| {
                        count.saturating_sub(after.get(key).map_or(0, |v| v.0)).max(0) as f64 * cost as f64 / 100.0
                    })
                    .sum::<f64>()
            });
            contribution.push((
                belligerent,
                hp * loss as f64 / crate::sim::FULL as f64,
                manpower as f64 * loss as f64 / crate::sim::FULL as f64,
                ic,
            ));
        }
    }
    for (enemy, hp, casualties, ic) in contribution {
        let mut actor_score =
            crate::sim::peace::record_war_contribution(world, strike.actor, enemy, crate::sim::peace::WarContributionKind::LandDamage, hp);
        if let Some(ic) = ic {
            actor_score += crate::sim::peace::record_war_contribution(
                world,
                strike.actor,
                enemy,
                crate::sim::peace::WarContributionKind::LandEquipmentIc,
                ic,
            );
        }
        let victim_score = crate::sim::peace::record_war_contribution(
            world,
            enemy,
            strike.actor,
            crate::sim::peace::WarContributionKind::Casualties,
            casualties,
        );
        if actor_score > 0.0 && crate::sim::exile::exile_host(world, strike.actor).is_some() {
            crate::sim::exile::exile_war_score_legitimacy(world, strike.actor, actor_score);
        }
        if victim_score > 0.0 && crate::sim::exile::exile_host(world, enemy).is_some() {
            crate::sim::exile::exile_war_score_legitimacy(world, enemy, victim_score);
        }
    }
    crate::sim::equipment_readiness::reconcile_equipment_deficits(world);
    crate::sim::equipment_inventory::reconcile_named_divisions(world);
    (strength_damage, damaged)
}

pub(super) fn naval_navigation_settle_fuel(w: &mut World, hour: u64, moved_fleets: &std::collections::BTreeSet<u32>) {
    crate::sim::unit_fuel::activity::settle_navigation_fuel(w, hour, moved_fleets);
}
