//! Issued-equipment division fuel projection within one unchanged World query.
use super::{CachedOwnerDivState, FuelModelKey, FuelRepresentatives};
use crate::LandHost;
use crate::division_template::equipment_slot;
use crate::support_companies::support_of;
use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_types::CountryId;
use aoww_world::types::{Division, DivisionKind};
use aoww_world::{FULL, KINDS, World, template_of};
use std::collections::{BTreeMap, HashMap, HashSet};

pub fn anon_model_fuel(world: &World, host: &dyn LandHost, owner: CountryId, representative: &str) -> f64 {
    let raw = world
        .st
        .equipment
        .resolve_design(representative, None, &Default::default(), &Default::default())
        .ok()
        .and_then(|p| p.stats.get("fuel_consumption").copied())
        .unwrap_or(0.0)
        .max(0.0);
    raw * (1.0 + host.equipment_reward_fuel_bonus(world, owner, representative)).max(0.0)
}

trait FuelLookup<'a> {
    fn prepare_owner(&mut self, world: &'a World, owner: CountryId);
    fn representative(&mut self, world: &'a World, owner: CountryId, archetype: &'a str) -> &'a str;
    fn anon_model(&mut self, world: &'a World, owner: CountryId, representative: &'a str) -> f64;
    fn design(&self, world: &'a World, id: u32) -> Option<&'a EquipmentDesign>;
    fn named_model(&mut self, world: &'a World, owner: CountryId, id: u32, design: &'a EquipmentDesign) -> f64;
}

struct MutableLookup<'a, 'b> {
    host: &'b dyn LandHost,
    models: &'b mut HashMap<FuelModelKey<'a>, f64>,
    enabled_by_owner: &'b mut BTreeMap<u16, HashSet<&'a str>>,
    representatives: Option<&'b mut FuelRepresentatives<'a>>,
}

impl<'a> FuelLookup<'a> for MutableLookup<'a, '_> {
    fn prepare_owner(&mut self, world: &'a World, owner: CountryId) {
        self.enabled_by_owner.entry(owner.raw()).or_insert_with(|| self.host.enabled_equipment(world, owner.index()));
    }
    #[allow(clippy::explicit_auto_deref)]
    fn representative(&mut self, world: &'a World, owner: CountryId, archetype: &'a str) -> &'a str {
        let enabled = self.enabled_by_owner.entry(owner.raw()).or_insert_with(|| self.host.enabled_equipment(world, owner.index()));
        if let Some(cache) = self.representatives.as_deref_mut() {
            *cache.entry((owner.raw(), archetype)).or_insert_with(|| world.st.equipment.best_enabled_model(archetype, enabled))
        } else {
            world.st.equipment.best_enabled_model(archetype, enabled)
        }
    }
    fn anon_model(&mut self, world: &'a World, owner: CountryId, representative: &'a str) -> f64 {
        *self
            .models
            .entry(FuelModelKey::Anonymous(owner.raw(), representative))
            .or_insert_with(|| anon_model_fuel(world, self.host, owner, representative))
    }
    fn design(&self, world: &'a World, id: u32) -> Option<&'a EquipmentDesign> {
        self.host.equipment_design_any(world, id)
    }
    fn named_model(&mut self, world: &'a World, owner: CountryId, id: u32, design: &'a EquipmentDesign) -> f64 {
        *self
            .models
            .entry(FuelModelKey::Named(owner.raw(), id))
            .or_insert_with(|| self.host.equipment_model_fuel_consumption(world, owner, design))
    }
}

struct SharedLookup<'a, 'b> {
    host: &'b dyn LandHost,
    owner_states: &'a [CachedOwnerDivState],
    designs: &'a HashMap<u32, &'a EquipmentDesign>,
}

impl<'a> FuelLookup<'a> for SharedLookup<'a, '_> {
    fn prepare_owner(&mut self, _world: &'a World, _owner: CountryId) {}
    fn representative(&mut self, world: &'a World, owner: CountryId, archetype: &'a str) -> &'a str {
        self.owner_states
            .get(owner.index())
            .and_then(|s| s.representatives.get(archetype))
            .map(String::as_str)
            .unwrap_or_else(|| world.st.equipment.best_enabled_model(archetype, &self.host.enabled_equipment(world, owner.index())))
    }
    fn anon_model(&mut self, world: &'a World, owner: CountryId, representative: &'a str) -> f64 {
        self.owner_states
            .get(owner.index())
            .and_then(|s| s.anon_models.get(representative).copied())
            .unwrap_or_else(|| anon_model_fuel(world, self.host, owner, representative))
    }
    fn design(&self, _world: &'a World, id: u32) -> Option<&'a EquipmentDesign> {
        self.designs.get(&id).copied()
    }
    fn named_model(&mut self, world: &'a World, owner: CountryId, id: u32, design: &'a EquipmentDesign) -> f64 {
        self.owner_states
            .get(owner.index())
            .and_then(|s| s.named_models.get(&id).copied())
            .unwrap_or_else(|| self.host.equipment_model_fuel_consumption(world, owner, design))
    }
}

pub fn division_base_fuel_hour<'a>(
    world: &'a World,
    host: &dyn LandHost,
    d: &Division,
    models: &mut HashMap<FuelModelKey<'a>, f64>,
    enabled_by_owner: &mut BTreeMap<u16, HashSet<&'a str>>,
    representatives: Option<&mut FuelRepresentatives<'a>>,
) -> f64 {
    let mut lookup = MutableLookup { host, models, enabled_by_owner, representatives };
    division_base_fuel_hour_impl(world, d, &mut lookup)
}

pub fn division_base_fuel_hour_shared<'a>(
    world: &'a World,
    host: &dyn LandHost,
    d: &Division,
    owner_states: &'a [CachedOwnerDivState],
    designs: &'a HashMap<u32, &'a EquipmentDesign>,
) -> f64 {
    let mut lookup = SharedLookup { host, owner_states, designs };
    division_base_fuel_hour_impl(world, d, &mut lookup)
}

const INLINE_ARCHETYPES: usize = 16;
const INLINE_LOTS: usize = 16;

struct ArchetypeNeeds<'a> {
    inline: [(&'a str, i64); INLINE_ARCHETYPES],
    len: usize,
    overflow: Vec<(&'a str, i64)>,
}

impl<'a> ArchetypeNeeds<'a> {
    fn new() -> Self {
        Self { inline: [("", 0); INLINE_ARCHETYPES], len: 0, overflow: Vec::new() }
    }

    fn update(&mut self, key: &'a str, f: impl FnOnce(&mut i64)) {
        if let Some((_, v)) = self.inline.iter_mut().take(self.len).find(|(k, _)| *k == key) {
            f(v);
            return;
        }
        if let Some(slot) = self.inline.get_mut(self.len) {
            let mut val = 0;
            f(&mut val);
            *slot = (key, val);
            self.len += 1;
            return;
        }
        if let Some((_, v)) = self.overflow.iter_mut().find(|(k, _)| *k == key) {
            f(v);
            return;
        }
        let mut val = 0;
        f(&mut val);
        self.overflow.push((key, val));
    }

    fn add(&mut self, key: &'a str, delta: i64) {
        self.update(key, |v| *v += delta);
    }

    fn set(&mut self, key: &'a str, val: i64) {
        self.update(key, |v| *v = val);
    }

    fn scale(&mut self, strength: i64) {
        for (_, v) in self.inline.iter_mut().take(self.len) {
            *v = *v * strength / FULL as i64;
        }
        for (_, v) in &mut self.overflow {
            *v = *v * strength / FULL as i64;
        }
    }

    fn get(&self, key: &str) -> i64 {
        for &(k, v) in self.inline.iter().take(self.len) {
            if k == key {
                return v;
            }
        }
        for &(k, v) in &self.overflow {
            if k == key {
                return v;
            }
        }
        0
    }
}

struct PreResolvedLots<'a> {
    inline: [(u32, i64, Option<&'a EquipmentDesign>, &'a str); INLINE_LOTS],
    len: usize,
    overflow: Vec<(u32, i64, &'a EquipmentDesign, &'a str)>,
}

impl<'a> PreResolvedLots<'a> {
    fn new() -> Self {
        Self { inline: [(0, 0, None, ""); INLINE_LOTS], len: 0, overflow: Vec::new() }
    }

    fn push(&mut self, id: u32, count: i64, design: &'a EquipmentDesign, archetype: &'a str) {
        if let Some(slot) = self.inline.get_mut(self.len) {
            *slot = (id, count, Some(design), archetype);
            self.len += 1;
        } else {
            self.overflow.push((id, count, design, archetype));
        }
    }

    fn iter(&self) -> impl Iterator<Item = (u32, i64, &'a EquipmentDesign, &'a str)> + '_ {
        self.inline
            .iter()
            .take(self.len)
            .filter_map(|&(id, count, design, arch)| design.map(|d| (id, count, d, arch)))
            .chain(self.overflow.iter().copied())
    }
}

fn division_base_fuel_hour_impl<'a>(world: &'a World, d: &Division, lookup: &mut impl FuelLookup<'a>) -> f64 {
    let rules = &world.st.defines.supply_routing;
    let support = (1.0 + (support_of(world, d).fuel as f64 * 1e6).round() / 1e6).max(0.0);
    if world.st.unit_data.sub_units.is_empty() || world.st.equipment.is_empty() {
        let daily = match d.kind {
            DivisionKind::Armor => world.st.defines.fuel_armor_war,
            DivisionKind::Motorized => world.st.defines.fuel_motorized_war,
            _ => 0,
        };
        return daily.max(0) as f64 / 24.0 * support * d.strength.max(0) as f64 / FULL as f64;
    }
    let Some(template) = template_of(&world.training_state.templates, d) else {
        return 0.0;
    };
    let div_named_inv = world.equipment.named_inventory.divisions.get(&d.id);
    let deficit = world.equipment.equipment_deficits.get(&d.id);
    // Research/licenses are immutable throughout one evaluation batch.
    // Build the enabled model set once per owner, not once per division.
    lookup.prepare_owner(world, CountryId(d.owner.raw()));
    let armor = template.armor_needs(&world.st.unit_data, d.strength);
    let mut required = template
        .equipment_costs_from(&world.st.unit_data)
        .map(|n| aoww_types::cast::to_i64(n as i128 * d.strength.clamp(0, FULL) as i128 / FULL as i128));
    if !armor.is_empty() {
        required[3] = armor.values().sum();
    }
    let mut missing = [0i64; KINDS];
    if let Some(e) = deficit {
        let denom = e.strength.max(1) as i128;
        let numer = d.strength.clamp(0, e.strength) as i128;
        for ((miss, &e_miss), &req) in missing.iter_mut().zip(&e.missing).zip(&required) {
            *miss = aoww_types::cast::to_i64((e_miss as i128 * numer / denom).clamp(0, req as i128));
        }
    }
    let resolved_units = template.sub_units().map(|(name, n)| (n > 0).then(|| world.st.unit_data.get(name).map(|u| (u, n))).flatten());
    let mut archetype_need = ArchetypeNeeds::new();
    for (unit, n) in resolved_units.iter().flatten().copied() {
        for (kind, &quantity) in &unit.need {
            archetype_need.add(kind.as_str(), quantity.max(0) as i64 * n as i64);
        }
    }
    archetype_need.scale(d.strength.max(0) as i64);
    for (family, &need) in &armor {
        archetype_need.set(family.as_str(), need);
    }
    let mut pre_lots = PreResolvedLots::new();
    if let Some(issued) = div_named_inv {
        for (&id, &count) in &issued.lots.0 {
            let Some(design) = lookup.design(world, id) else {
                continue;
            };
            let Some(lot_arch) = world.st.equipment.archetype_of(&design.plan.equipment) else {
                continue;
            };
            pre_lots.push(id, count, design, lot_arch);
        }
    }
    let mut hourly = 0.0;
    for (unit, n) in resolved_units.iter().flatten().copied() {
        for (archetype, &quantity) in &unit.need {
            if quantity <= 0 {
                continue;
            }
            let Some(slot) = equipment_slot(archetype) else {
                continue;
            };
            let (Some(&req_slot), Some(&miss_slot)) = (required.get(slot), missing.get(slot)) else {
                continue;
            };
            if req_slot <= 0 {
                continue;
            }
            let representative = lookup.representative(world, CountryId(d.owner.raw()), archetype.as_str());
            let base = lookup.anon_model(world, CountryId(d.owner.raw()), representative);
            let family_need = archetype_need.get(archetype.as_str());
            if family_need <= 0 {
                continue;
            }
            let readiness = if slot == 3 && template.mixed_armor() {
                let held: i64 =
                    pre_lots.iter().filter(|&(_, _, _, lot_arch)| lot_arch == archetype.as_str()).map(|(_, count, _, _)| count).sum();
                (held.max(0) as f64 / family_need as f64).min(1.0)
            } else {
                (req_slot - miss_slot).max(0) as f64 / req_slot as f64
            };
            let mut named = 0.0;
            let mut named_share = 0.0;
            for (id, count, design, lot_arch) in pre_lots.iter() {
                if lot_arch != archetype.as_str() {
                    continue;
                }
                let share = (count.max(0) as f64 / family_need as f64).min((readiness - named_share).max(0.0));
                let fuel = lookup.named_model(world, CountryId(d.owner.raw()), id, design);
                named += fuel * share;
                named_share += share;
            }
            hourly += (base * (readiness - named_share).max(0.0) + named) * n as f64 * unit.own_equipment_fuel_consumption_mult as f64;
        }
    }
    hourly * rules.army_fuel_cost_mult as f64 * support * d.strength.max(0) as f64 / FULL as f64
}
