//! Physical operation costs. Native phase bills freeze at acceptance, then collect
//! equipment and civilian factory work before the execution timer can advance.
use crate::IntelHost;
use crate::intel_operation_effects::clear_intel_operation_effects_country;
use crate::intel_visibility::country_intel_modifier;
use crate::intelligence_coordination::clear_intelligence_coordination_country;
use crate::intelligence_coup::intelligence_coup_parameters;
use crate::operative_missions::{clear_operative_mission_country, operative_agency_defense};
use crate::operative_recruitment::operative_modifier;
use crate::world_view::IntelMut;
use aoww_data::world_data::PARTIES;
use aoww_intel::operation_costs::CostEquipment;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_logistics::lots::{EquipmentLots, KINDS};
use aoww_save::Bin;
use aoww_script::Script;
use aoww_types::CountryId;
use aoww_types::rng::{self, Stream};
use aoww_world::World;

pub use aoww_intel::preparation::{
    IntelPreparationState, OperationCompletionCount, OperationPreparation, PreparationEquipment, PreparationFactory,
};
use aoww_intel::preparation::{PreparationBounds, count_key, key, scaled};

/// The same immutable bill feeds preflight, the GUI, JSON and accepted commands.
#[derive(Clone, Debug, Default)]
pub struct IntelPreparationPreview {
    pub factor: f64,
    pub phases: Vec<String>,
    pub equipment: Vec<(String, u32, u32, u32, bool)>,
    pub factory_work: Vec<(u32, u64, u64)>,
    pub allocated_factories: u32,
    pub started: bool,
    pub legacy_paid: bool,
    pub refund_all_on_cancel: bool,
    pub coup_ideology: Option<String>,
    pub coup_state: Option<u32>,
}
pub fn intel_operation_is_prepared(w: &World, owner: CountryId, def: u16, target: u16) -> bool {
    w.intel.preparation.bills.iter().find(|b| key(b) == (owner.raw(), def, target)).is_none_or(|b| b.started)
}
pub fn intel_preparation_preview(
    host: &dyn IntelHost,
    w: &World,
    owner: CountryId,
    def: u16,
    target: u16,
    slots: &[u8],
) -> Result<IntelPreparationPreview, String> {
    let running = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .is_some_and(|a| a.operations.iter().any(|op| op.def == def && op.target == target));
    let saved = w.intel.preparation.bills.iter().find(|b| key(b) == (owner.raw(), def, target));
    if running && saved.is_none() {
        return Ok(IntelPreparationPreview { factor: 1.0, started: true, legacy_paid: true, ..Default::default() });
    }
    let plan;
    let bill = match saved {
        Some(b) => b,
        None => {
            plan = plan_intel_preparation(host, w, owner, def, target, slots)?;
            &plan
        }
    };
    // A shared stock budget prevents counting the same item for consumable/refundable rows twice.
    let mut spare = std::collections::BTreeMap::new();
    let equipment = bill
        .equipment
        .iter()
        .map(|e| {
            let available = spare.entry(e.id.clone()).or_insert_with(|| intel_cost_available(w, owner, &e.id).unwrap_or(0));
            let pending = e.required.saturating_sub(e.collected);
            let ready = pending.min(*available);
            *available -= ready;
            (e.id.clone(), e.required, e.collected, ready, e.refundable)
        })
        .collect();
    let mut budget = intel_factory_budget(host, w, owner);
    let mut allocated = 0;
    for row in &w.intel.preparation.bills {
        for f in &row.factories {
            if row.owner != owner || row.started {
                continue;
            }
            let used = f.amount.min(aoww_types::cast::to_u32(f.remaining.min(u32::MAX as u64))).min(budget);
            budget -= used;
            if key(row) == (owner.raw(), def, target) {
                allocated += used;
            }
        }
    }
    if saved.is_none() {
        allocated = bill
            .factories
            .iter()
            .map(|f| {
                let used = f.amount.min(aoww_types::cast::to_u32(f.remaining.min(u32::MAX as u64))).min(budget);
                budget -= used;
                used
            })
            .sum();
    }
    Ok(IntelPreparationPreview {
        factor: bill.factor,
        phases: bill.phases.clone(),
        equipment,
        factory_work: bill.factories.iter().map(|f| (f.amount, f.total, f.remaining)).collect(),
        allocated_factories: allocated,
        started: bill.started,
        legacy_paid: false,
        refund_all_on_cancel: true,
        coup_ideology: bill.coup_ideology.clone(),
        coup_state: bill.coup_state.and_then(|s| w.st.states.get(s as usize)).map(|s| s.id),
    })
}

fn intel_cost_land_slot(w: &World, id: &str) -> Option<usize> {
    w.st.equipment.kind_of(id).and_then(EquipmentType::stock_slot).or(match id {
        "infantry_equipment" => Some(0),
        "support_equipment" => Some(1),
        "artillery_equipment" => Some(2),
        "motorized_equipment" => Some(4),
        _ => None,
    })
}

fn intel_cost_airframe_selector(w: &World, id: &str) -> bool {
    // small_plane_airframe is an explicit native operation-phase cost.
    // It remains a supported, empty requirement in a synthetic world with
    // no aircraft catalog; only real models can supply the physical bill.
    id == "small_plane_airframe"
        || aoww_world::shared_reads::aircraft_catalog(w)
            .is_some_and(|c| c.airframes.contains_key(id) || c.duplicate_archetypes.contains_key(id))
        || w.st.equipment.kind_of(id).is_some_and(|k| aoww_world::shared_reads::plane_index(k).is_some())
}

fn intel_cost_airframe_matches(w: &World, id: &str, model: u32) -> bool {
    let Some(design) = aoww_world::shared_reads::equipment_design_any(w, model) else {
        return false;
    };
    if design.kind.and_then(aoww_world::shared_reads::plane_index).is_none_or(|p| p == 3) {
        return false;
    }
    let equipment = &design.plan.equipment;
    if equipment == id || w.st.equipment.archetype_of(equipment) == Some(id) {
        return true;
    }
    aoww_world::shared_reads::aircraft_catalog(w).is_some_and(|catalog| {
        // Duplicate CAS/naval-bomber frames are native aliases of their
        // physical base frame, rather than an invented fighter mapping.
        let archetype =
            w.st.equipment.archetype_of(equipment).or_else(|| catalog.airframes.get(equipment).and_then(|d| d.archetype.as_deref()));
        archetype.is_some_and(|a| catalog.duplicate_archetypes.get(a).and_then(|d| d.archetype.as_deref()) == Some(id))
    })
}

/// Validate the actual physical bill by its native selector. An airframe
/// may contain several aircraft roles; unidentified planes cannot pay it.
pub fn intel_cost_equipment_lots_valid(host: &dyn IntelHost, w: &World, id: &str, lots: &EquipmentLots, amount: u32) -> bool {
    if !lots.origins_valid(Some(w.st.n_countries)) || lots.0.values().any(|&n| n <= 0) {
        return false;
    }
    let Some(named) = lots.0.values().try_fold(0i64, |sum, &n| sum.checked_add(n)) else {
        return false;
    };
    if named > amount as i64 {
        return false;
    }
    if let Some(slot) = intel_cost_land_slot(w, id) {
        let mut totals = [0; KINDS];
        if let Some(t) = totals.get_mut(slot) {
            *t = amount as i64;
        }
        return lots.0.keys().all(|&model| {
            aoww_world::shared_reads::equipment_design_any(w, model).and_then(|d| d.kind).and_then(EquipmentType::stock_slot) == Some(slot)
        }) && lots.properties_valid_for_totals(w.st.n_countries, &aoww_world::shared_reads::named_equipment_kinds(w), &totals);
    }
    let transport = id == "transport_plane_equipment";
    if !transport && (!intel_cost_airframe_selector(w, id) || named != amount as i64) {
        return false;
    }
    let mut totals = [0i64; 5];
    for (&model, &count) in &lots.0 {
        let Some(role) =
            aoww_world::shared_reads::equipment_design_any(w, model).and_then(|d| d.kind).and_then(aoww_world::shared_reads::plane_index)
        else {
            return false;
        };
        if if transport { role != 3 } else { !intel_cost_airframe_matches(w, id, model) } {
            return false;
        }
        let Some(slot) = totals.get_mut(role) else {
            return false;
        };
        let Some(total) = slot.checked_add(count) else {
            return false;
        };
        *slot = total;
    }
    if transport {
        totals[3] = amount as i64;
    }
    host.cargo_aircraft_batch_properties_valid(w, lots, &totals)
}

fn intel_cost_airframe_lots(w: &World, owner: CountryId, id: &str) -> EquipmentLots {
    let spare = aoww_world::shared_reads::reserves(w).get(owner.index()).copied().unwrap_or_default();
    let mut budget = [spare.fighters, spare.cas, spare.bombers, spare.transports, spare.scouts].map(|n| n.max(0) as i64);
    let mut lots = EquipmentLots::default();
    for entry in w.air.air_service.aircraft_service.snapshot().stock {
        let Some(model) = entry.model.filter(|&model| intel_cost_airframe_matches(w, id, model)) else {
            continue;
        };
        if entry.owner != owner {
            continue;
        }
        let Some(p) =
            aoww_world::shared_reads::equipment_design_any(w, model).and_then(|d| d.kind).and_then(aoww_world::shared_reads::plane_index)
        else {
            continue;
        };
        let Some(rem) = budget.get_mut(p) else {
            continue;
        };
        let n = (entry.count as i64).min(*rem);
        *rem -= n;
        if n > 0 {
            lots.0.insert(model, n);
        }
    }
    lots
}

/// Shared native has_equipment triggers and operation bills read the same
/// physical reserve inventory. Anonymous aircraft never acquire a guessed
/// airframe identity merely because their aggregate role is Fighter/CAS.
pub fn intel_cost_available(w: &World, owner: CountryId, id: &str) -> Result<u32, String> {
    if let Some(slot) = intel_cost_land_slot(w, id) {
        return Ok(aoww_types::cast::to_u32(
            w.equipment.stockpiles.get(owner.index()).and_then(|s| s.get(slot)).copied().unwrap_or(0).clamp(0, u32::MAX as i64),
        ));
    }
    if id == "transport_plane_equipment" {
        return Ok(aoww_types::cast::to_u32(aoww_world::shared_reads::reserves(w).get(owner.index()).map_or(0, |r| r.transports).max(0)));
    }
    if intel_cost_airframe_selector(w, id) {
        return Ok(aoww_types::cast::to_u32(
            intel_cost_airframe_lots(w, owner, id).0.values().copied().sum::<i64>().clamp(0, u32::MAX as i64),
        ));
    }
    Err(format!("operation preparation equipment is not supported: {id}"))
}

fn draw_intel_cost_airframes(host: &dyn IntelHost, w: &mut World, owner: CountryId, id: &str, want: u32) -> (i64, EquipmentLots) {
    let available = intel_cost_airframe_lots(w, owner, id);
    let mut remaining = want as i64;
    let mut collected = 0;
    let mut lots = EquipmentLots::default();
    for p in [0, 1, 2, 4] {
        let mut selected = EquipmentLots::default();
        let mut count = 0;
        for (&model, &n) in &available.0 {
            if aoww_world::shared_reads::equipment_design_any(w, model).and_then(|d| d.kind).and_then(aoww_world::shared_reads::plane_index)
                != Some(p)
            {
                continue;
            }
            let n = n.min(remaining - count);
            if n > 0 {
                selected.0.insert(model, n);
                count += n;
            }
        }
        if count > 0 {
            // All requested stock is explicitly selected. The category
            // helper therefore never falls back to anonymous/wrong frames.
            let (n, drawn) = host.draw_cargo_aircraft(w, owner, p, count, &selected);
            remaining -= n;
            collected += n;
            lots.merge(drawn);
        }
        if remaining == 0 {
            break;
        }
    }
    (collected, lots)
}

fn intel_phase_weight(host: &dyn IntelHost, w: &World, script: &Script, owner: CountryId, target: u16) -> f64 {
    let mut weight = script.get("base").or(script.get("factor")).and_then(|v| v.as_f64()).unwrap_or(1.0);
    for m in script.items.iter().filter(|i| i.key.as_deref() == Some("modifier")).filter_map(|i| i.value.as_block()) {
        let conditions =
            Script { items: m.items.iter().filter(|i| !matches!(i.key.as_deref(), Some("factor" | "add"))).cloned().collect() };
        if host.trigger_with_country_from(w, &conditions, owner, target) == Some(true) {
            if let Some(n) = m.get("add").and_then(|v| v.as_f64()) {
                weight += n;
            }
            if let Some(n) = m.get("factor").and_then(|v| v.as_f64()) {
                weight *= n;
            }
        }
    }
    if weight.is_finite() { weight.max(0.0) } else { 0.0 }
}

fn add_intel_cost(w: &World, bill: &mut OperationPreparation, cost: &CostEquipment) -> Result<(), String> {
    for (id, &amount) in &cost.equipment {
        intel_cost_available(w, CountryId(bill.owner), id)?;
        let required = u32::try_from(scaled(amount as u64, bill.factor)?).map_err(|_| "operation equipment cost overflow")?;
        if required == 0 {
            continue;
        }
        if let Some(row) = bill.equipment.iter_mut().find(|r| r.id == *id && r.refundable == cost.return_on_complete) {
            row.required = row.required.checked_add(required).ok_or("operation equipment cost overflow")?;
        } else {
            bill.equipment.push(PreparationEquipment {
                id: id.clone(),
                required,
                refundable: cost.return_on_complete,
                ..Default::default()
            });
        }
    }
    for factory in &cost.factories {
        let total = scaled(factory.amount as u64 * factory.days as u64, bill.factor)?;
        if total > 0 {
            bill.factories.push(PreparationFactory { amount: factory.amount, total, remaining: total });
        }
    }
    Ok(())
}

pub fn plan_intel_preparation(
    host: &dyn IntelHost,
    world: &World,
    owner: CountryId,
    def: u16,
    target: u16,
    slots: &[u8],
) -> Result<OperationPreparation, String> {
    if owner == target || world.alive.get(owner.index()) != Some(&true) || world.alive.get(target as usize) != Some(&true) {
        return Err("operation preparation requires live foreign countries".into());
    }
    let operation = world.st.intel_data.operations.get(def as usize).ok_or("unknown operation")?;
    let count = world.intel.preparation.completions.iter().find(|r| count_key(r) == (owner.raw(), def, target)).map_or(0, |r| r.count);
    let mut modifiers = operation.costs.modifiers.clone();
    // These native trait keys differ from / are absent in the operation's cost_modifiers list.
    if operation.id == "operation_rescue_operative" {
        modifiers.push("operation_rescue_operative_cost".into());
    }
    if operation.id == "operation_coup_government" {
        modifiers.push("operation_coup_government_cost".into());
    }
    modifiers.sort();
    modifiers.dedup();
    let mut additive = 0.0;
    for modifier in modifiers {
        additive += country_intel_modifier(host, world, owner, &modifier)
            .ok_or_else(|| format!("unresolved operation cost modifier: {modifier}"))?;
        if !slots.is_empty() {
            additive += slots.iter().map(|&slot| operative_modifier(world, owner, slot, &modifier)).sum::<f64>() / slots.len() as f64;
        }
    }
    let multiplier = operation.costs.multiplier.unwrap_or(world.st.intel_data.cost_rules.default_multiplier);
    let defense = (1.0 + operative_agency_defense(host, world, target) * world.st.intel_data.cost_rules.hostile_defense_factor).max(0.0);
    let factor = (1.0 + additive).max(0.0) * (1.0 + multiplier * count as f64) * defense;
    if !factor.is_finite() {
        return Err("operation cost factor is not finite".into());
    }
    let mut bill = OperationPreparation { owner: owner.raw(), def, target, factor, ..Default::default() };
    add_intel_cost(world, &mut bill, &operation.costs.equipment)?;
    for (group_index, group) in operation.costs.phases.iter().enumerate() {
        let options = group
            .iter()
            .filter_map(|option| {
                let phase = world.st.intel_data.phase_defs.get(&option.id)?;
                if phase.requirements.as_ref().is_some_and(|s| host.trigger_with_country_from(world, s, owner, target) != Some(true)) {
                    return None;
                }
                let weight = intel_phase_weight(host, world, &option.weight, owner, target);
                (weight > 0.0).then_some((option, phase, weight))
            })
            .collect::<Vec<_>>();
        let sum = options.iter().map(|(_, _, w)| w).sum::<f64>();
        if sum <= 0.0 || !sum.is_finite() {
            return Err(format!("no eligible operation phase in group {}", group_index + 1));
        }
        // Native supplies weights, not its RNG stream: stable operation/day sampling.
        let keys = [0, u64::from(world.day), def as u64, group_index as u64, u64::from(owner.raw()), u64::from(target)];
        let mut roll = rng::unit(Stream::IntelOperations, &keys) * sum;
        let Some(mut chosen) = options.last() else {
            return Err(format!("no eligible operation phase in group {}", group_index + 1));
        };
        for option in &options {
            roll -= option.2;
            if roll < 0.0 {
                chosen = option;
                break;
            }
        }
        bill.phases.push(chosen.0.id.clone());
        add_intel_cost(world, &mut bill, &chosen.1.equipment)?;
    }
    bill.equipment.sort_by(|a, b| (&a.id, a.refundable).cmp(&(&b.id, b.refundable)));
    if operation.id == "operation_coup_government" {
        let (ideology, state) = intelligence_coup_parameters(host, world, owner, target)?;
        bill.coup_ideology = Some(ideology);
        bill.coup_state = Some(state);
    }
    bill.started = bill.equipment.is_empty() && bill.factories.is_empty();
    Ok(bill)
}

fn collect_intel_preparation_equipment(host: &dyn IntelHost, w: &mut World, bill: &mut OperationPreparation) {
    for cargo in &mut bill.equipment {
        let remaining = cargo.required.saturating_sub(cargo.collected);
        if remaining == 0 {
            continue;
        }
        let (amount, lots) = if let Some(slot) = intel_cost_land_slot(w, &cargo.id) {
            host.draw_equipment_named(w, bill.owner as usize, slot, remaining as i64, false)
        } else if cargo.id == "transport_plane_equipment" {
            host.draw_cargo_aircraft(w, CountryId(bill.owner), 3, remaining as i64, &Default::default())
        } else {
            draw_intel_cost_airframes(host, w, CountryId(bill.owner), &cargo.id, remaining)
        };
        cargo.collected += aoww_types::cast::to_u32(amount.max(0));
        cargo.lots.merge(lots);
    }
    if bill.equipment.iter().all(|e| e.required == e.collected) && bill.factories.iter().all(|f| f.remaining == 0) {
        bill.started = true;
    }
}

pub fn begin_intel_preparation(host: &dyn IntelHost, w: &mut World, mut bill: OperationPreparation) {
    // Truly free synthetic/legacy operations keep their historical byte layout.
    let Some(native) = w.st.intel_data.operations.get(bill.def as usize).map(|op| &op.costs) else {
        return;
    };
    if native.equipment.equipment.is_empty()
        && native.equipment.factories.is_empty()
        && native.phases.is_empty()
        && bill.coup_ideology.is_none()
    {
        return;
    }
    collect_intel_preparation_equipment(host, w, &mut bill);
    bill.last_day = Some(w.day);
    if let Err(i) = w.intel.preparation.bills.binary_search_by_key(&key(&bill), key) {
        w.intel.preparation.bills.insert(i, bill);
    }
}

fn intel_factory_budget(host: &dyn IntelHost, w: &World, owner: CountryId) -> u32 {
    if w.people.agency.get(owner.index()).and_then(Option::as_ref).is_none_or(|a| !a.created || a.building.is_some()) {
        return 0;
    }
    aoww_types::cast::to_u32(host.free_civs_without_intel(w, owner).clamp(0, u32::MAX as i64))
}

pub fn intel_preparation_factory_use(host: &dyn IntelHost, w: &World, owner: CountryId) -> i64 {
    if !w.intel.preparation.bills.iter().any(|b| b.owner == owner && !b.started && b.factories.iter().any(|f| f.remaining > 0)) {
        return 0;
    }
    let mut budget = intel_factory_budget(host, w, owner);
    let initial = budget;
    for bill in w.intel.preparation.bills.iter().filter(|b| b.owner == owner && !b.started) {
        for f in &bill.factories {
            let used = f.amount.min(aoww_types::cast::to_u32(f.remaining.min(u32::MAX as u64))).min(budget);
            budget -= used;
        }
    }
    (initial - budget) as i64
}

pub fn tick_intel_preparation(host: &dyn IntelHost, w: &mut World, owner: CountryId) {
    // Equipment-only bills still collect each day; only factory work needs
    // the whole-world economy calculation.
    let needs_factories =
        w.intel.preparation.bills.iter().any(|b| {
            b.owner == owner && !b.started && b.last_day.is_none_or(|day| day < w.day) && b.factories.iter().any(|f| f.remaining > 0)
        });
    let mut budget = if needs_factories { intel_factory_budget(host, w, owner) } else { 0 };
    let mut bills = std::mem::take(&mut w.intel.preparation.bills);
    let today = w.day;
    for bill in bills.iter_mut().filter(|b| b.owner == owner && !b.started && b.last_day.is_none_or(|day| day < today)) {
        collect_intel_preparation_equipment(host, w, bill);
        for f in &mut bill.factories {
            let used = f.amount.min(aoww_types::cast::to_u32(f.remaining.min(u32::MAX as u64))).min(budget);
            budget -= used;
            f.remaining -= used as u64;
        }
        bill.last_day = Some(w.day);
        if bill.equipment.iter().all(|e| e.required == e.collected) && bill.factories.iter().all(|f| f.remaining == 0) {
            bill.started = true;
        }
    }
    w.intel.preparation.bills = bills;
}

/// `executed` means an actual attempt, including failed/captured outcomes.
/// Cancellation while preparing returns every physical lot; an actual attempt only
/// native return_on_complete equipment returns. Factory work cannot be refunded.
pub fn finish_intel_preparation(host: &dyn IntelHost, w: &mut World, owner: CountryId, def: u16, target: u16, executed: bool) {
    let Ok(i) = w.intel.preparation.bills.binary_search_by_key(&(owner.raw(), def, target), key) else {
        return;
    };
    let bill = w.intel.preparation.bills.remove(i);
    if w.alive.get(owner.index()) == Some(&true) {
        for cargo in bill.equipment {
            if !executed || cargo.refundable {
                if let Some(slot) = intel_cost_land_slot(w, &cargo.id) {
                    if let Some(sp) = w.equipment.stock_mut(owner.index(), slot) {
                        *sp = sp.saturating_add(cargo.collected as i64);
                    }
                    if let Some(stock) = w.equipment.named_stock_mut(owner.index()) {
                        stock.merge(cargo.lots);
                    }
                } else {
                    let mut amounts = [0; 5];
                    if cargo.id == "transport_plane_equipment" {
                        amounts[3] = cargo.collected as i64;
                    } else {
                        for (&model, &n) in &cargo.lots.0 {
                            if let Some(p) = aoww_world::shared_reads::equipment_design_any(w, model)
                                .and_then(|d| d.kind)
                                .and_then(aoww_world::shared_reads::plane_index)
                                && let Some(slot) = amounts.get_mut(p)
                            {
                                *slot += n;
                            }
                        }
                    }
                    host.receive_cargo_aircraft(w, owner, &amounts, &cargo.lots);
                }
            }
        }
    }
    if executed {
        let index = match w.intel.preparation.completions.binary_search_by_key(&(owner.raw(), def, target), count_key) {
            Ok(i) => i,
            Err(i) => {
                w.intel.preparation.completions.insert(i, OperationCompletionCount { owner: owner.raw(), def, target, count: 0 });
                i
            }
        };
        if let Some(entry) = w.intel.preparation.completions.get_mut(index) {
            entry.count = entry.count.saturating_add(1);
        }
    }
}

pub fn clear_intel_preparation_country(host: &dyn IntelHost, w: &mut World, country: CountryId) {
    let keys = w.intel.preparation.bills.iter().filter(|b| b.owner == country || b.target == country).map(key).collect::<Vec<_>>();
    for (owner, def, target) in keys {
        finish_intel_preparation(host, w, CountryId(owner), def, target, false);
    }
    w.intel.preparation.completions.retain(|r| r.owner != country && r.target != country);
    for bill in &mut w.intel.preparation.bills {
        for equipment in &mut bill.equipment {
            equipment.lots.clear_origin_sender(country.raw());
        }
    }
}

/// Call before permanently killing `country`, and before distributing its
/// stock or inheriting its civil-war forces. Refunds unattempted physical
/// cargo once, then drops running operations and persistent posts involving
/// either side. Other countries' missions and the global daily clock stay.
pub fn retire_country_intelligence(host: &dyn IntelHost, w: &mut World, country: CountryId) {
    clear_intel_operation_effects_country(w, country);
    clear_intel_preparation_country(host, w, country);
    clear_intelligence_coordination_country(w, country);
    clear_country_operations_in(&mut crate::world_view::split(w).0, country);
    clear_operative_mission_country(w, country);
}

/// Drop the retired country's own operations and every operation aimed at it.
fn clear_country_operations_in(m: &mut IntelMut, country: CountryId) {
    for (owner, agency) in m.agency.iter_mut().enumerate() {
        let Some(agency) = agency else {
            continue;
        };
        if owner == country.index() {
            agency.operations.clear();
        } else {
            agency.operations.retain(|op| op.target != country);
        }
    }
}

fn intel_preparation_bill_shape_valid(w: &World, row: &OperationPreparation) -> bool {
    let Some(def) = w.st.intel_data.operations.get(row.def as usize) else {
        return false;
    };
    if row.phases.len() != def.costs.phases.len()
        || row.phases.iter().zip(&def.costs.phases).any(|(id, group)| !group.iter().any(|option| option.id == *id))
        || (def.id == "operation_coup_government") != row.coup_ideology.is_some()
    {
        return false;
    }
    let mut expected =
        OperationPreparation { owner: row.owner, def: row.def, target: row.target, factor: row.factor, ..Default::default() };
    if add_intel_cost(w, &mut expected, &def.costs.equipment).is_err() {
        return false;
    }
    for id in &row.phases {
        let Some(phase) = w.st.intel_data.phase_defs.get(id) else {
            return false;
        };
        if add_intel_cost(w, &mut expected, &phase.equipment).is_err() {
            return false;
        }
    }
    expected.equipment.sort_by(|a, b| (&a.id, a.refundable).cmp(&(&b.id, b.refundable)));
    expected.equipment.len() == row.equipment.len()
        && expected
            .equipment
            .iter()
            .zip(&row.equipment)
            .all(|(a, b)| a.id == b.id && a.required == b.required && a.refundable == b.refundable)
        && expected.factories.len() == row.factories.len()
        && expected.factories.iter().zip(&row.factories).all(|(a, b)| a.amount == b.amount && a.total == b.total)
}

pub fn state_intel_preparation(host: &dyn IntelHost, w: &mut World, b: &mut Bin) {
    let mut state = if b.writing() { w.intel.preparation.clone() } else { IntelPreparationState::default() };
    b.item(&mut state);
    if b.is_err() {
        return;
    }
    let bounds = PreparationBounds {
        countries: w.st.n_countries,
        operations: w.st.intel_data.operations.len(),
        states: w.st.states.len(),
        day: w.day,
    };
    let invalid = !state.is_valid(bounds, |row| {
        w.people
            .agency
            .get(row.owner as usize)
            .and_then(Option::as_ref)
            .is_some_and(|a| a.operations.iter().any(|op| op.def == row.def && op.target == row.target))
            && row.phases.iter().all(|id| w.st.intel_data.phase_defs.contains_key(id))
            && row.equipment.iter().all(|e| {
                intel_cost_available(w, CountryId(row.owner), &e.id).is_ok()
                    && intel_cost_equipment_lots_valid(host, w, &e.id, &e.lots, e.collected)
            })
            && row.coup_ideology.as_ref().is_none_or(|id| PARTIES.contains(&id.as_str()))
            && intel_preparation_bill_shape_valid(w, row)
    });
    if invalid {
        b.fail("invalid intelligence preparation identity, physical cargo or factory work");
    } else if !b.writing() {
        w.intel.preparation = state;
    }
}
