use crate::types::DivisionKind;
use aoww_data::{defines, equipment, tech, units_data};
use aoww_logistics::equipment_types::{EquipmentType, TankClass};
use aoww_logistics::lots::KINDS;
use aoww_save::{Bin, Saveable};
use aoww_tactics::template_terrain::SpecialTerrain;
use std::collections::HashMap;

mod layout_and_support;
pub use layout_and_support::ResolvedBattalion;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DivisionTemplate {
    pub id: u32,
    pub name: String,
    pub kind: DivisionKind,
    pub infantry_battalions: u8,
    pub cavalry_battalions: u8,
    pub artillery_battalions: u8,
    pub tank_battalions: u8,
    pub tank_class: TankClass,
    /// Column-major 5 x 5 cells; empty means legacy aggregate positions are unspecified.
    pub line_layout: Vec<u8>,
    pub motorized_battalions: u8,
    pub support_artillery: bool,
    pub engineer: bool,
    pub recon: bool,
    /// Reinforcement priority, 0 low / 1 normal / 2 high: the designer's
    /// `priority_button_1..3`. Higher-priority templates receive field
    /// reinforcements first when manpower or equipment is scarce.
    pub priority: u8,
    /// Whether the template may use foreign (captured or leased) equipment:
    /// the designer's `foreign_equipment_allowed_button`. Captured equipment
    /// is only drawn when this is enabled; equipment leasing is not modelled.
    pub foreign_equipment: bool,
    /// Further support companies, one bit each in `EXTRA_SUPPORT` order (anti-tank, anti-air, field
    /// hospital, logistics, maintenance, signal, military police, rocket artillery, motorized recon). Their stats,
    /// manpower, equipment and training come from the game's sub-unit files like the other companies.
    pub support_extra: u16,
    /// Stable v164 support identities; legacy support bits retain their encoding.
    pub support_extended: u64,
    /// Native HQ-only template identity, distinct from ordinary army templates.
    pub is_army_hq: bool,
}

impl Default for DivisionTemplate {
    fn default() -> Self {
        DivisionTemplate {
            id: 0,
            name: String::new(),
            kind: DivisionKind::default(),
            infantry_battalions: 0,
            cavalry_battalions: 0,
            artillery_battalions: 0,
            tank_battalions: 0,
            tank_class: TankClass::Light,
            line_layout: Vec::new(),
            motorized_battalions: 0,
            support_artillery: false,
            engineer: false,
            recon: false,
            priority: Self::PRIORITY_NORMAL,
            foreign_equipment: false,
            support_extra: 0,
            support_extended: 0,
            is_army_hq: false,
        }
    }
}

impl DivisionTemplate {
    /// The support companies `support_extra` holds, by their `common/units` names.
    pub const EXTRA_SUPPORT: [&'static str; 11] = [
        "anti_tank",
        "anti_air",
        "field_hospital",
        "logistics_company",
        "maintenance_company",
        "signal_company",
        "military_police",
        "rocket_artillery",
        "mot_recon",
        "light_tank_recon",
        "super_heavy_armor",
    ];

    pub fn has_extra_support(&self, name: &str) -> bool {
        Self::EXTRA_SUPPORT.iter().position(|&n| n == name).is_some_and(|i| self.support_extra & (1 << i) != 0)
            || Self::EXTENDED_SUPPORT.iter().position(|&n| n == name).is_some_and(|i| self.extended_support_selected(i))
    }

    /// `MAX_DIVISION_SUPPORT_WIDTH` (1) x `MAX_DIVISION_SUPPORT_HEIGHT` (5) in `00_defines.lua`:
    /// the support slots of a normal division template.
    pub const SUPPORT_SLOTS: u32 = 5;

    /// How many support slots the template fills: artillery, engineer, recon and the extra companies.
    pub fn support_slots_used(&self) -> u32 {
        self.support_artillery as u32
            + self.engineer as u32
            + self.recon as u32
            + self.support_extra.count_ones()
            + self.support_extended.count_ones()
    }

    /// Only declared bits may be persisted. Mounted, motorized and light tank reconnaissance
    /// share the vanilla `same_support_type = recon` slot.
    pub fn support_selection_valid(&self) -> bool {
        self.support_extra & !((1u16 << Self::EXTRA_SUPPORT.len()) - 1) == 0
            && self.support_extended & !Self::EXTENDED_SUPPORT_MASK == 0
            && (u32::from(self.recon)
                + u32::from(self.has_extra_support("mot_recon"))
                + u32::from(self.has_extra_support("light_tank_recon")))
                <= 1
    }

    /// Diagnose missing definitions and equipment instead of granting free units.
    /// Empty synthetic catalogs retain the legacy test-world behavior.
    pub fn unit_requirements_error(&self, units: &units_data::UnitData) -> Option<String> {
        if !self.support_selection_valid() {
            return Some("invalid or conflicting support companies".into());
        }
        if units.sub_units.is_empty() {
            return None;
        }
        let mut support_types = std::collections::BTreeSet::new();
        for (name, _) in self.sub_units().into_iter().filter(|&(_, n)| n > 0) {
            let Some(unit) = units.get(name) else {
                return Some(format!("missing subunit definition: {name}"));
            };
            if !self.is_army_hq && unit.allow_in_non_army_hq == Some(false) {
                return Some(format!("HQ-only subunit requires army HQ runtime: {name}"));
            }
            for (equipment, &amount) in &unit.need {
                if amount < 0 || (amount > 0 && equipment_slot(equipment).is_none()) {
                    return Some(format!("unsupported equipment requirement: {name} needs {equipment}"));
                }
            }
            if unit.is_support {
                for group in &unit.same_support_types {
                    if !support_types.insert(group) {
                        return Some(format!("conflicting support type: {group}"));
                    }
                }
            }
        }
        None
    }

    pub fn battalion_counts(&self) -> [u8; Self::LINE_COUNT] {
        if self.layout_consistent()
            && let Some(counts) = self.layout_counts()
        {
            return counts;
        }
        let mut counts = [0; Self::LINE_COUNT];
        counts[..4].copy_from_slice(&[
            self.infantry_battalions,
            self.cavalry_battalions,
            self.artillery_battalions,
            self.motorized_battalions,
        ]);
        if let Some(slot) = counts.get_mut(4 + self.tank_class.code() as usize) {
            *slot = self.tank_battalions;
        }
        counts
    }
    /// The three settings of the designer's priority strip.
    pub const PRIORITY_LOW: u8 = 0;
    pub const PRIORITY_NORMAL: u8 = 1;
    pub const PRIORITY_HIGH: u8 = 2;

    /// XP for changing the currently modelled battalions and support slots.
    /// A newly used battalion type represents opening a regiment column in
    /// this aggregate editor; name, equipment policy and priority are free.
    pub fn change_xp_cost(&self, updated: &Self, defines: &defines::Defines) -> i32 {
        let support_diffs = aoww_types::cast::to_u32(
            [(self.support_artillery, updated.support_artillery), (self.engineer, updated.engineer), (self.recon, updated.recon)]
                .into_iter()
                .filter(|(old, new)| old != new)
                .count(),
        );
        aoww_tactics::land_combat::division_template_change_xp_cost(aoww_tactics::land_combat::DivisionTemplateChangeXpInput {
            before: self.battalion_counts(),
            after: updated.battalion_counts(),
            layout_cost: self.layout_change_xp(updated, defines),
            support_diffs,
            support_extra_xor_ones: (self.support_extra ^ updated.support_extra).count_ones(),
            support_extended_xor_ones: (self.support_extended ^ updated.support_extended).count_ones(),
            group_cost_xp: defines.division_group_cost_xp,
            change_cost_xp: defines.division_change_cost_xp,
            support_cost_xp: defines.division_support_cost_xp,
        })
    }

    /// The cheapest legal source for a new template is an existing template.
    /// An exact duplicate therefore costs no XP, while an edited copy pays
    /// for its changed battalions and support slots.
    pub fn save_xp_cost(&self, templates: &[Self], source: Option<usize>, defines: &defines::Defines) -> Option<i32> {
        match source {
            Some(index) => Some(templates.get(index)?.change_xp_cost(self, defines)),
            None => Some(templates.iter().map(|existing| existing.change_xp_cost(self, defines)).min().unwrap_or(0)),
        }
    }

    /// An existing formation may be copied or renamed even if a later ruleset
    /// no longer offers one of its sub-units. Only newly added locked units are
    /// refused. This check is repeated at the command boundary, not just UI.
    pub fn newly_locked_subunit(
        &self,
        templates: &[Self],
        source: Option<usize>,
        tech: &tech::TechData,
        researched: &[bool],
    ) -> Option<&'static str> {
        self.newly_disallowed_subunit(templates, source, |name| tech.subunit_unlocked(researched, name))
    }

    /// Native availability includes activation, HQ and actual enabled DLC rules.
    /// Existing identities may be retained; only additions require current permission.
    pub fn newly_unavailable_subunit(
        &self,
        templates: &[Self],
        source: Option<usize>,
        tech: &tech::TechData,
        researched: &[bool],
        units: &units_data::UnitData,
        dlcs: &std::collections::HashSet<String>,
    ) -> Option<&'static str> {
        self.newly_disallowed_subunit(templates, source, |name| {
            units.get(name).map_or_else(
                || units.sub_units.is_empty() && tech.subunit_unlocked(researched, name),
                |unit| {
                    if self.is_army_hq {
                        unit.hq_template_available(tech, researched, dlcs)
                    } else {
                        unit.ordinary_template_available(tech, researched, dlcs)
                    }
                },
            )
        })
    }

    pub fn newly_disallowed_subunit(
        &self,
        templates: &[Self],
        source: Option<usize>,
        allowed: impl Fn(&'static str) -> bool,
    ) -> Option<&'static str> {
        let counts = |t: &Self| {
            let mut counts = [0; Self::SUBUNIT_COUNT];
            counts[..Self::LINE_COUNT].copy_from_slice(&t.battalion_counts());
            if let Some(dst) = counts.get_mut(Self::LINE_COUNT..Self::LINE_COUNT + 3) {
                dst.copy_from_slice(&[u8::from(t.support_artillery), u8::from(t.engineer), u8::from(t.recon)]);
            }
            if let Some(extra) = counts.get_mut(Self::LINE_COUNT + 3..Self::LINE_COUNT + 3 + Self::EXTRA_SUPPORT.len()) {
                for (i, slot) in extra.iter_mut().enumerate() {
                    *slot = ((t.support_extra >> i) & 1) as u8;
                }
            }
            if let Some(ext) = counts.get_mut(Self::LINE_COUNT + 3 + Self::EXTRA_SUPPORT.len()..) {
                for (i, slot) in ext.iter_mut().enumerate() {
                    *slot = u8::from(t.extended_support_selected(i));
                }
            }
            counts
        };
        let old = if let Some(index) = source {
            counts(templates.get(index)?)
        } else {
            let mut available = [0; Self::SUBUNIT_COUNT];
            for template in templates {
                for (current, count) in available.iter_mut().zip(counts(template)) {
                    *current = (*current).max(count);
                }
            }
            available
        };
        let names = Self::LINE_NAMES[1..].iter().copied().chain(["artillery", "engineer", "recon"]).chain(Self::extra_support_names());
        names.zip(counts(self)).zip(old).find_map(|((name, new), old)| (new > old && !allowed(name)).then_some(name))
    }

    /// The priority's name, for the panel's notices.
    pub fn priority_label(&self) -> &'static str {
        match self.priority {
            Self::PRIORITY_LOW => "低",
            Self::PRIORITY_HIGH => "高",
            _ => "标准",
        }
    }

    pub fn manpower_cost(&self) -> i64 {
        let mut mp = 0i64;
        mp += self.infantry_battalions as i64 * 1000;
        mp += self.cavalry_battalions as i64 * 1000;
        mp += self.motorized_battalions as i64 * 1200;
        mp += self.tank_battalions as i64 * 500;
        mp += self.artillery_battalions as i64 * 500;
        if self.support_artillery {
            mp += 300;
        }
        if self.engineer {
            mp += 300;
        }
        if self.recon {
            mp += 300;
        }
        if self.has_extra_support("light_tank_recon") {
            mp += 500;
        }
        if self.has_extra_support("super_heavy_armor") {
            mp += 500;
        }
        mp.max(1000)
    }

    pub fn equipment_costs(&self) -> [i64; KINDS] {
        let mut costs = [0i64; KINDS];
        costs[0] += self.infantry_battalions as i64 * 100;
        costs[0] += self.cavalry_battalions as i64 * 100;
        costs[0] += self.motorized_battalions as i64 * 100;
        if self.engineer {
            costs[0] += 10;
        }
        if self.recon {
            costs[0] += 20;
        }

        if self.engineer {
            costs[1] += 30;
        }
        if self.recon {
            costs[1] += 24;
        }
        if self.support_artillery {
            costs[1] += 10;
        }

        costs[2] += self.artillery_battalions as i64 * 36;
        if self.support_artillery {
            costs[2] += 24;
        }

        costs[3] += self.tank_battalions as i64 * if matches!(self.tank_class, TankClass::Light | TankClass::Medium) { 50 } else { 40 };

        costs[4] += self.motorized_battalions as i64 * 50;
        if self.has_extra_support("light_tank_recon") {
            costs[3] += 24;
        }
        if self.has_extra_support("super_heavy_armor") {
            costs[3] += 20;
        }

        costs
    }

    /// The template's sub-units by their `common/units` names, with counts.
    pub fn sub_units(&self) -> [(&'static str, u32); Self::SUBUNIT_COUNT] {
        self.native_sub_units()
    }

    /// Manpower from the game's sub-unit definitions, falling back to
    /// `manpower_cost` when they are missing.
    pub fn manpower_cost_from(&self, units: &units_data::UnitData) -> i64 {
        if units.sub_units.is_empty() {
            return self.manpower_cost();
        }
        // Empty slots add nothing, so they are skipped before the name lookup: most of the fixed slot list is empty.
        let mp: i64 = self
            .sub_units()
            .into_iter()
            .filter(|&(_, n)| n > 0)
            .map(|(name, n)| n as i64 * units.get(name).map_or(1000, |u| u.manpower) as i64)
            .sum();
        mp.max(1000)
    }

    /// The division's weight: the sum of its battalions' and support companies' `weight`
    /// (`common/units`), which is the convoys it needs at sea. None without unit data.
    pub fn weight_from(&self, units: &units_data::UnitData) -> Option<f64> {
        if units.sub_units.is_empty() {
            return None;
        }
        Some(self.sub_units().iter().map(|&(name, n)| n as f64 * units.get(name).map_or(0.0, |u| u.weight as f64)).sum())
    }

    /// Equipment of a full-strength division from the game's sub-unit
    /// definitions (`need`), falling back to `equipment_costs`.
    pub fn equipment_costs_from(&self, units: &units_data::UnitData) -> [i64; KINDS] {
        if units.sub_units.is_empty() {
            return self.equipment_costs();
        }
        let mut costs = [0i64; KINDS];
        // Empty slots are skipped before the name lookup: most of the fixed slot list is empty.
        for (name, n) in self.sub_units().into_iter().filter(|&(_, n)| n > 0) {
            let Some(u) = units.get(name) else { continue };
            for (equipment, &amount) in &u.need {
                if let Some(kind) = equipment_slot(equipment)
                    && let Some(slot) = costs.get_mut(kind)
                {
                    *slot += n as i64 * amount as i64;
                }
            }
        }
        costs
    }

    pub fn suppression_from(&self, units: &units_data::UnitData) -> f32 {
        let fallback = if units.sub_units.is_empty() { 1.5 } else { 0.0 };
        self.sub_units().iter().map(|&(name, n)| n as f32 * units.get(name).map_or(fallback, |u| u.suppression)).sum::<f32>().max(0.0)
    }

    /// Days to train: the longest of its sub-units' `training_time`, for a country with no modifiers.
    pub fn training_days(&self, units: &units_data::UnitData) -> u16 {
        aoww_types::cast::to_u16(
            self.sub_units()
                .iter()
                .filter(|(_, n)| *n > 0)
                .filter_map(|(name, _)| units.get(name))
                .map(|u| u.training_time)
                .max()
                .unwrap_or(90)
                .clamp(1, 1000),
        )
    }

    /// The default infantry template every country starts with; its 1936
    /// stats are the yardstick for `TemplateCombat`.
    pub fn standard_infantry() -> DivisionTemplate {
        DivisionTemplate {
            id: 0,
            name: "步兵师编制".to_string(),
            kind: DivisionKind::Infantry,
            infantry_battalions: 9,
            artillery_battalions: 1,
            support_artillery: true,
            engineer: true,
            ..Default::default()
        }
    }

    /// Division stats from the game's sub-unit files, with `equipment` giving
    /// the stats of each equipment archetype the country fields: each
    /// battalion's stats are those of its equipment times its own
    /// multipliers; the division sums them. Armour and piercing mix the best
    /// and the average battalion, as in the game.
    pub fn stats_with_mods(
        &self,
        units: &units_data::UnitData,
        equipment: impl Fn(&str) -> equipment::Stats,
        sub_unit_mods: &HashMap<String, units_data::SubUnitModifier>,
    ) -> Option<equipment::Stats> {
        if units.sub_units.is_empty() {
            return None;
        }
        Self::stats_with_resolved(units, &self.resolve_battalions(units, sub_unit_mods), equipment)
    }

    /// The battalions with a positive count and known unit data, in `sub_units` order, each with
    /// its `match_modifiers` and the `battalion_bonus` the whole list gives it under `sub_unit_mods`.
    /// None of this depends on equipment, so a caller that evaluates one template under many
    /// equipment closures resolves it once.
    pub fn resolve_battalions<'a>(
        &self,
        units: &'a units_data::UnitData,
        sub_unit_mods: &HashMap<String, units_data::SubUnitModifier>,
    ) -> Vec<ResolvedBattalion<'a>> {
        let found: Vec<(&'static str, &'a units_data::SubUnit, u32)> =
            self.sub_units().into_iter().filter(|&(_, n)| n > 0).filter_map(|(name, n)| Some((name, units.get(name)?, n))).collect();
        let companies: Vec<(&units_data::SubUnit, u32)> = found.iter().map(|&(_, unit, n)| (unit, n)).collect();
        found
            .iter()
            .map(|&(name, unit, count)| {
                let (share, flat) = units.battalion_bonus(unit, &companies, sub_unit_mods);
                ResolvedBattalion { name, unit, count, modifier: unit.match_modifiers(sub_unit_mods), share, flat }
            })
            .collect()
    }

    /// `stats_with_mods` from `resolve_battalions(units, sub_unit_mods)`, resolved by the caller.
    pub fn stats_with_resolved(
        units: &units_data::UnitData,
        battalions: &[ResolvedBattalion<'_>],
        equipment: impl Fn(&str) -> equipment::Stats,
    ) -> Option<equipment::Stats> {
        if units.sub_units.is_empty() {
            return None;
        }
        let mut total = equipment::Stats::default();
        let (mut armor_max, mut armor_sum, mut pierce_max, mut pierce_sum, mut count) = (0f32, 0f32, 0f32, 0f32, 0f32);
        for r in battalions {
            let (name, u, n) = (r.name, r.unit, r.count);
            let mut b = equipment::Stats::default();
            for archetype in u.need.keys() {
                let e = equipment(archetype);
                b.soft_attack += e.soft_attack;
                b.hard_attack += e.hard_attack;
                b.air_attack += e.air_attack;
                b.defense += e.defense;
                b.breakthrough += e.breakthrough;
                b.ap_attack = b.ap_attack.max(e.ap_attack);
                b.armor = b.armor.max(e.armor);
            }
            let m = u.stat_mult;
            if name == "light_tank_recon" {
                b.armor *= (1.0 + m.armor).max(0.0);
            }
            let u_mod = r.modifier;
            let n = n as f32;
            // The support companies' `battalion_mult`s: shares of this battalion's stats, and flat amounts.
            let (share, flat) = (r.share, r.flat);
            let sa_mult = (1.0 + m.soft_attack) * (1.0 + u_mod.soft_attack).max(0.0) * (1.0 + share.soft_attack).max(0.0);
            let ha_mult = (1.0 + m.hard_attack) * (1.0 + u_mod.hard_attack).max(0.0) * (1.0 + share.hard_attack).max(0.0);
            let def_mult = (1.0 + m.defense) * (1.0 + u_mod.defense).max(0.0) * (1.0 + share.defense).max(0.0);
            let brk_mult = (1.0 + m.breakthrough) * (1.0 + u_mod.breakthrough).max(0.0) * (1.0 + share.breakthrough).max(0.0);
            total.soft_attack += (b.soft_attack * sa_mult + flat.soft_attack) * n;
            total.hard_attack += (b.hard_attack * ha_mult + flat.hard_attack) * n;
            let aa_mult = (1.0 + u.air_attack.unwrap_or(0.0)) * (1.0 + u_mod.air_attack).max(0.0) * (1.0 + share.air_attack).max(0.0);
            total.air_attack += (b.air_attack * aa_mult + flat.air_attack) * n;
            total.defense += (b.defense * def_mult + flat.defense) * n;
            total.breakthrough += (b.breakthrough * brk_mult + flat.breakthrough) * n;
            let ap = b.ap_attack * (1.0 + m.ap_attack + share.ap_attack).max(0.0) + u_mod.ap_attack + flat.ap_attack;
            let arm = b.armor + u_mod.armor;
            armor_max = armor_max.max(arm);
            armor_sum += arm * n;
            pierce_max = pierce_max.max(ap);
            pierce_sum += ap * n;
            count += n;
        }
        if count == 0.0 {
            return None;
        }
        total.armor = units.armor_vs_average * armor_max + (1.0 - units.armor_vs_average) * armor_sum / count;
        total.ap_attack = units.pen_vs_average * pierce_max + (1.0 - units.pen_vs_average) * pierce_sum / count;
        Some(total)
    }

    pub fn stats(&self, units: &units_data::UnitData, equipment: impl Fn(&str) -> equipment::Stats) -> Option<equipment::Stats> {
        let empty_mods = HashMap::new();
        self.stats_with_mods(units, equipment, &empty_mods)
    }

    pub fn combat_weight(&self) -> i32 {
        let mut w = 0;
        w += self.infantry_battalions as i32 * 10;
        w += self.cavalry_battalions as i32 * 12;
        w += self.motorized_battalions as i32 * 14;
        w += self.tank_battalions as i32 * 20;
        w += self.artillery_battalions as i32 * 15;
        if self.support_artillery {
            w += 5;
        }
        if self.engineer {
            w += 5;
        }
        if self.recon {
            w += 5;
        }
        w.max(50)
    }

    pub fn armor_rating(&self) -> u8 {
        (self.tank_battalions as u16 * 15).min(100) as u8
    }

    pub fn piercing_rating(&self) -> u8 {
        let mut p = 5u16;
        p += self.artillery_battalions as u16 * 10;
        if self.support_artillery {
            p += 15;
        }
        p += self.tank_battalions as u16 * 12;
        p.min(100) as u8
    }

    pub fn max_entrench(&self) -> u8 {
        let base = match self.kind {
            DivisionKind::Infantry => 25,
            DivisionKind::Cavalry => 20,
            DivisionKind::Armor => 15,
            DivisionKind::Motorized => 20,
            DivisionKind::RailwayGun => 5,
        };
        if self.engineer { base + 5 } else { base }
    }

    pub fn speed_mult(&self) -> f32 {
        if self.recon || self.has_extra_support("mot_recon") || self.has_extra_support("light_tank_recon") { 1.10 } else { 1.0 }
    }
}

/// A full-strength division's battle numbers in the game's own units (see
/// docs/land.md#land-combat).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DivProfile {
    /// Maximum organisation: the average of its battalions'.
    pub org: f32,
    /// Hit points: the sum of its battalions' `max_strength`.
    pub hp: f32,
    /// Combat width.
    pub width: f32,
    pub soft_attack: f32,
    pub hard_attack: f32,
    pub defense: f32,
    pub breakthrough: f32,
    /// 0 (all soft) ..= 1 (all armoured).
    pub hardness: f32,
    pub armor: f32,
    pub piercing: f32,
    /// Supply needed a day: the sum of its sub-units' `supply_consumption`.
    pub supply: f32,
}

impl DivProfile {
    /// A division without template data: the standard 1936 infantry
    /// division's numbers, with its kind's hardness, armour and piercing.
    pub fn fallback(kind: DivisionKind) -> DivProfile {
        let (hardness, armor, piercing) = match kind {
            DivisionKind::Armor => (0.5, 13.0, 18.0),
            DivisionKind::Motorized => (0.1, 0.0, 4.0),
            _ => (0.0, 0.0, 4.5),
        };
        DivProfile {
            org: 54.0,
            hp: 232.0,
            width: 21.0,
            soft_attack: 96.0,
            hard_attack: 13.0,
            defense: 239.0,
            breakthrough: 46.5,
            hardness,
            armor,
            piercing,
            supply: 1.0,
        }
    }
}

/// What a division of one template brings to battle, relative to the standard
/// infantry division with 1936 equipment (attack and defence 100).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TemplateCombat {
    /// Its numbers in the game's units, for the battle model.
    pub profile: DivProfile,
    pub attack: u16,
    pub defense: u16,
    pub armor: u8,
    pub piercing: u8,
    pub anti_air_attack: f32,
    /// Attack modifier (percent) per `LAND_TERRAINS` entry: the average of
    /// its battalions', e.g. -20 for artillery in forest.
    pub terrain_attack: [i8; 8],
    /// Defence modifier (percent) per `LAND_TERRAINS` entry, averaged the same way.
    pub terrain_defense: [i8; 8],
    /// Movement modifier (fraction) per `LAND_TERRAINS`: line average plus support.
    pub terrain_movement: [f32; 8],
    pub amphibious_attack: f32,
    pub amphibious_defense: f32,
    /// River and fort modifiers of its units (fractions, line average plus support).
    pub special: SpecialTerrain,
    /// What its support companies do for the division as a whole (casualties, captures, fuel...).
    pub support: units_data::SupportStats,
    /// Recovery rate, averaged over all battalions (including support).
    pub morale: f32,
    /// Additional raw entrenchment points from units and category modifiers.
    pub entrenchment: f32,
    /// Slowest line battalion's speed modifier relative to its unmodified value.
    pub speed_factor: f32,
    /// Division initiative; support contributions add, line contributions average.
    pub initiative: f32,
    /// Suppression points before the division-wide police factor.
    pub suppression: f32,
    /// Equipment reliability of the division, 0..1: the average of all its equipment (weighted by
    /// pieces) plus its support companies' bonus. 1 until `refresh_template_combat_of` sets it.
    pub reliability: f32,
    pub is_special_forces: bool,
    pub is_marine: bool,
}

impl Saveable for DivisionTemplate {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.id);
        b.string(&mut self.name);
        b.item(&mut self.kind);
        b.num(&mut self.infantry_battalions);
        b.num(&mut self.cavalry_battalions);
        b.num(&mut self.artillery_battalions);
        b.num(&mut self.tank_battalions);
        b.num(&mut self.motorized_battalions);
        b.boolean(&mut self.support_artillery);
        b.boolean(&mut self.engineer);
        b.boolean(&mut self.recon);
        b.num(&mut self.priority);
        b.boolean(&mut self.foreign_equipment);
        b.num(&mut self.support_extra);
        if !self.support_selection_valid() {
            b.fail("invalid template support selection");
        }
        let mut code = self.tank_class.code();
        b.num(&mut code);
        self.tank_class = match TankClass::ALL.get(code as usize).copied() {
            Some(class) => class,
            None => {
                b.fail("invalid template tank class");
                TankClass::Light
            }
        };
        let mut count = if b.writing() { aoww_types::cast::to_u32(self.line_layout.len()) } else { 0 };
        b.num(&mut count);
        if count != 0 && count != 25 {
            b.fail("invalid template line layout length");
        } else {
            if !b.writing() {
                self.line_layout.resize(count as usize, 0);
            }
            for code in &mut self.line_layout {
                b.num(code);
            }
        }
        if !self.layout_consistent() {
            b.fail("invalid template line layout");
        }
        #[cfg(feature = "layout-proofs")]
        let start = b.schema_position();
        b.num(&mut self.support_extended);
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(start, "native support identities");
        #[cfg(feature = "layout-proofs")]
        let start = b.schema_position();
        b.item(&mut self.is_army_hq);
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(start, "army HQ template identity");
        if !self.support_selection_valid() {
            b.fail("invalid extended template support selection");
        }
    }
}

pub fn equipment_slot(name: &str) -> Option<usize> {
    let kind = match name {
        "infantry_equipment" => EquipmentType::InfantryWeapons,
        "support_equipment" => EquipmentType::SupportEquipment,
        "armored_car_equipment" => EquipmentType::ArmoredCar,
        "armored_support_vehicle" => EquipmentType::ArmoredSupportVehicle,
        "helicopter_equipment" => EquipmentType::Helicopter,
        "land_cruiser_chassis" => EquipmentType::LandCruiser,
        "motorbike_equipment" => EquipmentType::Motorbike,
        "self_propelled_super_heavy_artillery_equipment" => EquipmentType::SelfPropelledSuperHeavyArtillery,
        "super_heavy_artillery_equipment" => EquipmentType::SuperHeavyArtillery,
        "railway_gun_equipment" | "super_heavy_railway_gun_equipment" => EquipmentType::RailwayGun,
        n if n.starts_with("anti_tank") => EquipmentType::AntiTank,
        n if n.starts_with("anti_air") => EquipmentType::AntiAir,
        n if n.starts_with("rocket_artillery") || n.starts_with("motorized_rocket") => EquipmentType::RocketArtillery,
        n if n.starts_with("mechanized") || n.starts_with("amphibious_mechanized") => EquipmentType::Mechanized,
        n if n.starts_with("artillery") => EquipmentType::Artillery,
        n if tank_equipment_archetype(n) => EquipmentType::Tanks,
        n if n.starts_with("motorized") => EquipmentType::Motorized,
        _ => return None,
    };
    kind.kit_slot()
}

pub fn tank_equipment_archetype(name: &str) -> bool {
    ["light_tank", "medium_tank", "heavy_tank", "modern_tank", "super_heavy_tank", "amphibious_tank"]
        .iter()
        .any(|prefix| name.starts_with(prefix) && (name.len() == prefix.len() || name.as_bytes().get(prefix.len()) == Some(&b'_')))
}

/// Built-in templates precede country-designed templates.
pub const DEFAULT_TEMPLATES: u32 = 4;
