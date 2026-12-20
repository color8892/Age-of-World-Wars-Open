use crate::sim::CountryId;
use crate::sim::advisor_traits::reconcile_advisor_appointments;
use crate::sim::attache::attache_modifiers;
use crate::sim::catalog_buildings::{add_catalog_country_modifiers, catalog_modifier_control};
use crate::sim::character_traits::advisor_trait_modifiers;
use crate::sim::decision_lifecycle::add_active_decision_modifiers;
use crate::sim::equipment_bonuses::anonymous_equipment_combat;
use crate::sim::exercise_attrition::division_reliability_for;
use crate::sim::licenses::enabled_equipment;
use crate::sim::mio::mio_manufacturer_pp_cost;
use crate::sim::power_balance::power_balance_country_modifiers;
use crate::sim::{
    DivisionTemplate, EquipmentType, HashMap, RefCell, TemplateCombat, World, equipment_slot, res, template_combat_with_mods,
};

/// Aggregates all sub-unit / category modifiers from researched tech and doctrines for country `c`.
pub(crate) fn country_sub_unit_modifiers(w: &World, c: u16) -> HashMap<String, crate::units_data::SubUnitModifier> {
    let mut mods: HashMap<String, crate::units_data::SubUnitModifier> = HashMap::new();
    let cu = c as usize;
    if let Some(res) = w.research.researched.get(cu) {
        for (idx, &is_researched) in res.iter().enumerate() {
            if is_researched && let Some(tech) = w.st.tech.get(aoww_types::cast::to_u16(idx)) {
                for (cat, m) in &tech.sub_unit_modifiers {
                    mods.entry(cat.clone()).or_default().add(m);
                }
            }
        }
    }
    if let Some(doc_ids) = w.research.doctrines.grand_doctrines.get(cu) {
        for id in doc_ids {
            if let Some(node) = w.st.doctrine_data.nodes.get(id) {
                for (cat, m) in &node.sub_unit_modifiers {
                    mods.entry(cat.clone()).or_default().add(m);
                }
            }
        }
    }
    for p in w.research.doctrines.doctrine_progress.get(cu).into_iter().flatten() {
        if let Some(sub) = w.st.doctrine_data.nodes.get(&p.sub) {
            for (cat, m) in &sub.sub_unit_modifiers {
                mods.entry(cat.clone()).or_default().add(m);
            }
        }
    }
    for reward in crate::sim::doctrine_progress::active_doctrine_rewards(w, CountryId(c)) {
        for (cat, m) in &reward.sub_unit_modifiers {
            mods.entry(cat.clone()).or_default().add(m);
        }
    }
    // `rocket_attack_factor`: rocket artillery hits harder (or softer).
    let rocket = w.countries.country_mods.get(cu).map_or(0.0, |m| m.rocket_attack_factor);
    if rocket != 0.0 {
        for name in ["rocket_artillery", "motorized_rocket_artillery"] {
            let e = mods.entry(name.to_owned()).or_default();
            e.soft_attack += rocket;
            e.hard_attack += rocket;
        }
    }
    mods
}

/// Recomputes one country's `template_combat`, with the equipment its
/// researched technologies unlock (after research or a new template).
pub(crate) fn refresh_template_combat_of(w: &mut World, c: u16) {
    let st = &*w.st;
    let c = c as usize;
    if st.equipment.is_empty() {
        let len = w.training_state.templates.get(c).map_or(0, Vec::len);
        if let Some(slot) = w.countries.template_combat.get_mut(c) {
            *slot = vec![None; len];
        }
        return;
    }
    let base = DivisionTemplate::standard_infantry().stats(&st.unit_data, |a| st.equipment.best(a, 1936)).unwrap_or_default();
    // Researched and licensed models.
    let enabled = enabled_equipment(w, c);
    let cache: RefCell<std::collections::HashMap<String, crate::equipment::Stats>> = Default::default();
    // Military industrial organizations: the share-weighted bonus on each land slot.
    let mio = crate::sim::mio::mio_equipment_bonus(w, aoww_types::cast::to_u16(c));
    let equipment = |a: &str| {
        let cached = cache.borrow().get(a).copied();
        match cached {
            Some(value) => value,
            None => {
                let value = anonymous_equipment_combat(
                    w,
                    CountryId(aoww_types::cast::to_u16(c)),
                    a,
                    &enabled,
                    equipment_slot(a).and_then(|k| mio.get(k)),
                );
                cache.borrow_mut().insert(a.to_owned(), value);
                value
            }
        }
    };
    let sub_unit_mods = country_sub_unit_modifiers(w, aoww_types::cast::to_u16(c));
    let combat: Vec<Option<TemplateCombat>> = w
        .training_state
        .templates
        .get(c)
        .into_iter()
        .flatten()
        .map(|t| {
            template_combat_with_mods(t, &base, &st.unit_data, equipment, &sub_unit_mods).map(|mut tc| {
                tc.reliability = division_reliability_for(w, Some(aoww_types::cast::to_u16(c)), t, &enabled, tc.support.reliability, &mio);
                tc
            })
        })
        .collect();
    if let Some(slot) = w.countries.template_combat.get_mut(c) {
        *slot = combat;
    }
}

/// Recomputes one country's `country_mods`, after its ideas changed.
pub(crate) fn refresh_country_mods_of(w: &mut World, c: u16) {
    reconcile_advisor_appointments(w, CountryId(c));
    let c = c as usize;
    if !aoww_sim_personnel::country_modifiers::refresh_base(w, c) {
        return;
    }
    // Feed through the same supported modifier mapping used by ideas.
    let mut mods = w.countries.country_mods.get_mut(c).map(std::mem::take).unwrap_or_default();
    for reward in crate::sim::doctrine_progress::active_doctrine_rewards(w, CountryId(aoww_types::cast::to_u16(c))) {
        for (key, &v) in &reward.modifiers {
            mods.add(key, v);
        }
    }
    // Traits added to, or taken from, the advisors the country holds.
    for (key, v) in advisor_trait_modifiers(w, c) {
        mods.add(&key, v);
    }
    // The country leader's traits act on the country the way ideas do (the modelled keys only).
    if let Some(leader) = w.people.country_leaders.get(c).and_then(|l| l.as_ref()) {
        for name in &leader.traits {
            for (key, v) in w.st.leader_traits.get(name).into_iter().flatten() {
                mods.add(key, *v);
            }
        }
    }
    for (key, v) in attache_modifiers(w, c) {
        mods.add(&key, v);
    }
    for (key, v) in power_balance_country_modifiers(w, c) {
        mods.add(&key, aoww_types::cast::f64_to_f32(v));
    }
    add_catalog_country_modifiers(w, CountryId(aoww_types::cast::to_u16(c)), &mut mods);
    if let Some(slot) = w.countries.country_mods.get_mut(c) {
        *slot = mods;
    }
    add_active_decision_modifiers(w, CountryId(aoww_types::cast::to_u16(c)));
}

/// Reallocate the AI's discretionary military factories.
pub(crate) fn rebalance_production(w: &mut World) {
    let recruits = planned_recruit_kits(w);
    aoww_sim_economy::production_plan::rebalance_for(w, crate::sim::economy_rules(), &recruits);
}

/// The equipment of the division each AI country raises next (the recruitment role strategies'
/// pick), so the factories also build what it takes to field it; zero for a country whose
/// recruitment the player runs.
fn planned_recruit_kits(w: &World) -> Vec<[i64; aoww_world::KINDS]> {
    let st = &*w.st;
    let counts = aoww_sim_personnel::recruitment::division_role_counts(w, st);
    counts
        .iter()
        .enumerate()
        .map(|(c, row)| {
            let manual = w.training_state.recruit_manual.get(c).copied().unwrap_or(true);
            let template = (!manual)
                .then(|| {
                    aoww_sim_personnel::recruitment::planned_recruit_template(w, st, c, row, |script| {
                        crate::script::conditions::trigger(w, script, aoww_types::cast::to_u16(c)) == Some(true)
                    })
                })
                .flatten();
            template
                .and_then(|id| w.training_state.templates.get(c).and_then(|ts| ts.get(usize::from(id))))
                .map_or([0; aoww_world::KINDS], |t| t.equipment_costs_from(&st.unit_data))
        })
        .collect()
}

/// Recomputes `template_combat` for every country.
pub(crate) fn refresh_template_combat(w: &mut World) {
    w.countries.template_combat = vec![Vec::new(); w.training_state.templates.len()];
    for c in 0..w.training_state.templates.len() {
        crate::sim::world_country::refresh_template_combat_of(w, aoww_types::cast::to_u16(c));
    }
}

/// Refresh both sides of a control change in stable country order. The
/// script hook for state control does not cover individual provinces, and
/// capitulation or scripts may transfer a site after that hook has run.
pub(crate) fn reconcile_catalog_control(w: &mut World) {
    let current = catalog_modifier_control(w);
    if w.countries.catalog_modifier_control == current {
        return;
    }
    let previous = std::mem::replace(&mut w.countries.catalog_modifier_control, current);
    let affected: std::collections::BTreeSet<_> = previous
        .symmetric_difference(&w.countries.catalog_modifier_control)
        .map(|&(_, owner)| owner)
        .filter(|c| c.index() < w.st.n_countries)
        .collect();
    for owner in affected {
        refresh_country_mods_of(w, owner.raw());
    }
}

/// Recomputes `country_mods` from each country's ideas and grand doctrines.
pub(crate) fn refresh_country_mods(w: &mut World) {
    w.countries.catalog_modifier_control = catalog_modifier_control(w);
    w.countries.country_mods = vec![Default::default(); w.politics.ideas.len()];
    for c in 0..w.politics.ideas.len() {
        crate::sim::world_country::refresh_country_mods_of(w, aoww_types::cast::to_u16(c));
    }
}

/// Recomputes what one unit of each production kind costs the country:
/// the variant its research has most recently unlocked for the kind
/// (`enable_equipments`), or the archetype before anything is unlocked.
pub(crate) fn refresh_line_costs_of(w: &mut World, c: u16) {
    let st = &*w.st;
    let mut costs: [[i32; res::N]; EquipmentType::ALL.len()] = core::array::from_fn(|k| {
        EquipmentType::from_u8(aoww_types::cast::to_u8(k))
            .map_or([0; res::N], |t| crate::sim::equipment_types::resource_cost(t, &st.equipment))
    });
    let researched = w.research.researched.get(c as usize);
    for (ti, tech) in st.tech.techs.iter().enumerate() {
        if !researched.and_then(|r| r.get(ti)).copied().unwrap_or(false) {
            continue;
        }
        for id in &tech.enables {
            if let Some(kind) = st.equipment.kind_of(id)
                && let Some(r) = st.equipment.resources(id)
                && let Some(slot) = costs.get_mut(kind as usize)
            {
                *slot = r;
            }
        }
    }
    if let Some(slot) = w.countries.line_costs.get_mut(c as usize) {
        *slot = costs;
    }
}

/// Recomputes every country's `line_costs` (world build, load).
pub(crate) fn refresh_line_costs(w: &mut World) {
    for c in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        refresh_line_costs_of(w, c);
    }
}

pub(crate) fn mio_manufacturer_country_pp_cost(w: &World, c: u16) -> f32 {
    if w.st.defines.mio_manufacturer_pp_per_day == 0.0 {
        return 0.0;
    }
    w.production
        .mio
        .mios
        .iter()
        .enumerate()
        .filter(|(_, m)| m.country == c)
        .map(|(id, m)| {
            let lines = w.production.production_lines.get(c as usize).map_or(0, |lines| {
                lines.iter().filter(|line| line.factories > 0 && line.remaining != Some(0) && m.lines.contains(&line.id)).count()
            });
            let naval = w
                .naval
                .work
                .iter()
                .filter(|work| {
                    work.owner == c && work.manufacturer == Some(m.org) && !work.paused && work.allocated > 0 && work.progress < work.cost
                })
                .count();
            (lines + naval) as f32 * mio_manufacturer_pp_cost(w, aoww_types::cast::to_u32(id))
        })
        .sum()
}
