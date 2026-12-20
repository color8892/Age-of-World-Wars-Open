use super::{DivisionTemplate, equipment_slot};
use crate::types::{DivisionKind, FULL};
use aoww_data::{defines, units_data};
use aoww_logistics::equipment_types::TankClass;
use aoww_tactics::template_terrain::SpecialTerrain;
use std::collections::{BTreeMap, BTreeSet, HashMap};

impl DivisionTemplate {
    pub const LINE_COLUMNS: usize = 5;
    pub const LINE_ROWS: usize = 5;
    pub const LINE_COUNT: usize = 56;
    pub const SUBUNIT_COUNT: usize = Self::LINE_COUNT + 3 + Self::EXTRA_SUPPORT.len() + Self::EXTENDED_SUPPORT.len();
    pub const FIRST_FAMILY_CODE: u8 = 23;
    pub const FIRST_V118_CODE: u8 = 32;
    pub const FIRST_V162_CODE: u8 = 33;
    pub const FIRST_V164_CODE: u8 = 45;
    pub const LINE_NAMES: [&'static str; Self::LINE_COUNT + 1] = [
        "empty",
        "infantry",
        "cavalry",
        "artillery_brigade",
        "motorized",
        "light_armor",
        "medium_armor",
        "heavy_armor",
        "light_sp_artillery_brigade",
        "medium_sp_artillery_brigade",
        "heavy_sp_artillery_brigade",
        "light_tank_destroyer_brigade",
        "medium_tank_destroyer_brigade",
        "heavy_tank_destroyer_brigade",
        "marine",
        "marine_commando",
        "mountaineers",
        "ranger_battalion",
        "paratrooper",
        "bicycle_battalion",
        "irregular_infantry",
        "militia",
        "penal_battalion",
        "mechanized",
        "anti_tank_brigade",
        "anti_air_brigade",
        "rocket_artillery_brigade",
        "mot_anti_tank_brigade",
        "mot_anti_air_brigade",
        "mot_rocket_artillery_brigade",
        "mot_artillery_brigade",
        "motorized_rocket_brigade",
        "camelry",
        "amphibious_mechanized",
        "modern_armor",
        "amphibious_armor",
        "amphibious_light_armor",
        "amphibious_medium_armor",
        "amphibious_heavy_armor",
        "light_sp_anti_air_brigade",
        "medium_sp_anti_air_brigade",
        "heavy_sp_anti_air_brigade",
        "modern_sp_anti_air_brigade",
        "modern_sp_artillery_brigade",
        "modern_tank_destroyer_brigade",
        "armored_car",
        "bus",
        "fake_intel_unit",
        "hq_armored_car",
        "hq_heavy_armor",
        "hq_infantry",
        "hq_light_armor",
        "hq_medium_armor",
        "hq_motorized",
        "hq_paratrooper",
        "railway_gun",
        "super_heavy_railway_gun",
    ];
    /// Codes of the special forces and minor infantry battalions (no aggregate field holds them;
    /// they exist only in explicit layouts).
    pub const FIRST_EXTRA_CODE: u8 = 14;

    /// How many railway guns (of either kind) the layout holds.
    pub fn railway_guns(&self) -> u32 {
        self.layout_counts().map_or(0, |c| c[Self::LINE_COUNT - 2] as u32 + c[Self::LINE_COUNT - 1] as u32)
    }

    pub fn layout_counts(&self) -> Option<[u8; Self::LINE_COUNT]> {
        if self.line_layout.len() != Self::LINE_COLUMNS * Self::LINE_ROWS {
            return None;
        }
        let mut counts = [0u8; Self::LINE_COUNT];
        for &code in &self.line_layout {
            if code != 0 {
                *counts.get_mut(code as usize - 1)? += 1;
            }
        }
        Some(counts)
    }
    pub fn layout_consistent(&self) -> bool {
        self.line_layout.is_empty()
            || self.layout_counts().is_some_and(|counts| {
                counts.get(..4)
                    == Some(&[self.infantry_battalions, self.cavalry_battalions, self.artillery_battalions, self.motorized_battalions][..])
                    && Self::armor_count(&counts) == self.tank_battalions as u16
                    && counts
                        .get(4..13)
                        .and_then(|s| s.iter().position(|&n| n > 0))
                        .is_none_or(|i| TankClass::ALL.get(i).copied() == Some(self.tank_class))
            })
    }
    /// Aggregate GUI edits intentionally return to the legacy count editor.
    pub fn discard_stale_layout(&mut self) {
        if self.layout_counts().is_some() && !self.layout_consistent() {
            self.line_layout.clear();
        }
    }
    pub fn layout_valid(&self, units: &units_data::UnitData) -> bool {
        if self.line_layout.is_empty() {
            return true;
        }
        if !self.layout_consistent() {
            return false;
        }
        if self.line_layout.iter().all(|&n| n == 0) {
            return false;
        }
        for column in self.line_layout.as_chunks::<5>().0 {
            let mut group = None;
            for &code in column.iter().filter(|&&code| code != 0) {
                let Some(&name) = Self::LINE_NAMES.get(code as usize) else {
                    return false;
                };
                let Some(unit) = units.get(name) else {
                    return false;
                };
                let category = match unit.group.as_str() {
                    "combat_support" => "infantry",
                    "mobile_combat_support" => "mobile",
                    "armor_combat_support" => "armor",
                    other => other,
                };
                if group.is_some_and(|previous| previous != category) {
                    return false;
                }
                group = Some(category);
            }
        }
        true
    }
    /// Materialize a legacy aggregate without inventing historical positions.
    pub fn materialize_layout(&mut self, units: &units_data::UnitData) -> Result<(), String> {
        if !self.line_layout.is_empty() {
            return if self.layout_valid(units) { Ok(()) } else { Err("invalid line layout".into()) };
        }
        let counts = self.battalion_counts();
        let mut layout = vec![0; Self::LINE_COLUMNS * Self::LINE_ROWS];
        let mut next_column = 0;
        // Each supported family gets whole columns; no historical coordinates are inferred.
        for (index, &count) in counts.iter().enumerate().filter(|(_, count)| **count > 0) {
            if Self::LINE_NAMES.get(index + 1).and_then(|name| units.get(name)).is_none() {
                return Err("subunit definition missing".into());
            }
            for n in 0..count as usize {
                let column = next_column + n / Self::LINE_ROWS;
                if column >= Self::LINE_COLUMNS {
                    return Err("aggregate cannot fit in five columns; use template layout to specify cells".into());
                }
                if let Some(cell) = layout.get_mut(column * Self::LINE_ROWS + n % Self::LINE_ROWS) {
                    *cell = aoww_types::cast::to_u8(index + 1);
                }
            }
            next_column += (count as usize).div_ceil(Self::LINE_ROWS);
        }
        self.line_layout = layout;
        Ok(())
    }
    pub fn set_layout_cells(&mut self, edits: &[(usize, usize, &str)], units: &units_data::UnitData) -> Result<(), String> {
        let mut draft = self.clone();
        draft.materialize_layout(units)?;
        let mut seen = std::collections::BTreeSet::new();
        for &(column, row, name) in edits {
            if column >= Self::LINE_COLUMNS || row >= Self::LINE_ROWS {
                return Err("line cell coordinates must be 0..4".into());
            }
            if self.is_army_hq && (column >= 1 || row >= 4) {
                return Err("army HQ line cell must be within 1 by 4 native layout".into());
            }
            if !seen.insert((column, row)) {
                return Err("duplicate line cell".into());
            }
            let code = Self::LINE_NAMES.iter().position(|&n| n == name).ok_or("unsupported line subunit")?;
            if let Some(cell) = draft.line_layout.get_mut(column * Self::LINE_ROWS + row) {
                *cell = aoww_types::cast::to_u8(code);
            }
        }
        let counts = draft.layout_counts().ok_or("invalid line layout")?;
        let armor: Vec<_> = counts.get(4..13).into_iter().flatten().enumerate().filter(|(_, n)| **n > 0).collect();
        draft.infantry_battalions = counts[0];
        draft.cavalry_battalions = counts[1];
        draft.artillery_battalions = counts[2];
        draft.motorized_battalions = counts[3];
        draft.tank_battalions = aoww_types::cast::to_u8(Self::armor_count(&counts));
        if let Some(&(index, _)) = armor.first()
            && let Some(&cls) = TankClass::ALL.get(index)
        {
            draft.tank_class = cls;
        }
        // Mounted cavalry belongs to the native mobile layout group, but does
        // not make a template motorized.
        let mobile = counts
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                let Some(&name) = Self::LINE_NAMES.get(*i + 1) else {
                    return false;
                };
                !matches!(name, "cavalry" | "camelry")
                    && units.get(name).is_some_and(|u| matches!(u.group.as_str(), "mobile" | "mobile_combat_support"))
            })
            .map(|(_, &n)| n as u16)
            .sum::<u16>();
        draft.kind = if counts[Self::LINE_COUNT - 2] + counts[Self::LINE_COUNT - 1] > 0 {
            DivisionKind::RailwayGun
        } else if draft.tank_battalions > 0 {
            DivisionKind::Armor
        } else if mobile > draft.infantry_battalions as u16 {
            DivisionKind::Motorized
        } else if draft.cavalry_battalions as u16 + counts[31] as u16 > draft.infantry_battalions as u16 {
            DivisionKind::Cavalry
        } else {
            DivisionKind::Infantry
        };
        if counts.iter().all(|&n| n == 0) {
            return Err("template needs a line battalion".into());
        }
        if !draft.layout_valid(units) {
            return Err("column mixes incompatible battalion groups".into());
        }
        *self = draft;
        Ok(())
    }
    pub fn replace_layout_cells(&mut self, edits: &[(usize, usize, &str)], units: &units_data::UnitData) -> Result<(), String> {
        let mut draft = self.clone();
        draft.line_layout.clear();
        draft.infantry_battalions = 0;
        draft.cavalry_battalions = 0;
        draft.artillery_battalions = 0;
        draft.motorized_battalions = 0;
        draft.tank_battalions = 0;
        draft.set_layout_cells(edits, units)?;
        *self = draft;
        Ok(())
    }
    pub fn armor_count(counts: &[u8; Self::LINE_COUNT]) -> u16 {
        counts[4..13].iter().chain(&counts[33..44]).chain([&counts[48], &counts[50], &counts[51]]).map(|&n| n as u16).sum()
    }
    pub fn layout_change_xp(&self, updated: &Self, defines: &defines::Defines) -> Option<i32> {
        if self.line_layout.len() != 25 || updated.line_layout.len() != 25 {
            return None;
        }
        if !self.layout_consistent() || !updated.layout_consistent() {
            return None;
        }
        let mut cost = 0i32;
        for (old, new) in self.line_layout.as_chunks::<5>().0.iter().zip(updated.line_layout.as_chunks::<5>().0) {
            if old.iter().all(|&n| n == 0) && new.iter().any(|&n| n != 0) {
                cost = cost.saturating_add(defines.division_group_cost_xp);
            }
            cost = cost.saturating_add(
                aoww_types::cast::to_i32(old.iter().zip(new).filter(|(a, b)| a != b).count())
                    .saturating_mul(defines.division_change_cost_xp),
            );
        }
        Some(cost)
    }
}

impl DivisionTemplate {
    pub const EXTENDED_SUPPORT: [&'static str; 54] = [
        "airborne_light_armor",
        "anti_air_battery",
        "anti_tank_battery",
        "armored_car_recon",
        "armored_engineer",
        "armored_maintenance",
        "armored_signal",
        "assault_engineer",
        "blackshirt_assault_battalion",
        "elephantry",
        "field_guns",
        "fire_support",
        "heavy_flame_tank",
        "heavy_sp_anti_air_support",
        "heavy_tank_destroyer_support",
        "helicopter_brigade",
        "helicopter_field_hospital",
        "helicopter_recon",
        "helicopter_transport",
        "hq_air_liaison",
        "hq_engineer",
        "hq_field_hospital",
        "hq_logistics",
        "hq_maintenance",
        "hq_military_police",
        "hq_naval_liaison",
        "hq_recon",
        "hq_signal",
        "hq_specops",
        "hq_support_company",
        "jungle_pioneers_support",
        "land_cruiser",
        "light_flame_tank",
        "light_sp_anti_air_support",
        "light_tank_destroyer_support",
        "long_range_patrol_support",
        "medium_flame_tank",
        "medium_sp_anti_air_support",
        "medium_tank_destroyer_support",
        "modern_sp_anti_air_support",
        "modern_tank_destroyer_support",
        "mot_fire_support",
        "motorized_military_police",
        "northern_territory_recon_support",
        "pioneer_support",
        "rangers_support",
        "rocket_battery",
        "self_propelled_super_heavy_artillery",
        "sturmtruppe_battalion",
        "super_heavy_artillery",
        "super_heavy_sp_anti_air_brigade",
        "super_heavy_sp_artillery_brigade",
        "super_heavy_tank_destroyer_brigade",
        "winter_logistics_support",
    ];
    pub const EXTENDED_SUPPORT_MASK: u64 = (1u64 << Self::EXTENDED_SUPPORT.len()) - 1;

    pub fn extended_support_selected(&self, index: usize) -> bool {
        index < Self::EXTENDED_SUPPORT.len() && self.support_extended & (1u64 << index) != 0
    }

    /// Atomic identity edit; unknown names never alter either saved word.
    pub fn set_extra_support_named(&mut self, name: &str, enabled: bool) -> Result<(), String> {
        if let Some(index) = Self::EXTRA_SUPPORT.iter().position(|&n| n == name) {
            let bit = 1u16 << index;
            if enabled {
                self.support_extra |= bit;
            } else {
                self.support_extra &= !bit;
            }
        } else if let Some(index) = Self::EXTENDED_SUPPORT.iter().position(|&n| n == name) {
            let bit = 1u64 << index;
            if enabled {
                self.support_extended |= bit;
            } else {
                self.support_extended &= !bit;
            }
        } else {
            return Err(format!("unsupported support company: {name}"));
        }
        Ok(())
    }

    pub fn extra_support_names() -> impl Iterator<Item = &'static str> {
        Self::EXTRA_SUPPORT.into_iter().chain(Self::EXTENDED_SUPPORT)
    }

    /// Preserve the historical 58-item floating-point accumulation order exactly;
    /// append new line identities and then extended supports.
    pub fn native_sub_units(&self) -> [(&'static str, u32); Self::SUBUNIT_COUNT] {
        let counts = self.battalion_counts();
        const LEGACY_ORDER: [u8; 58] = [
            1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 3, 45, 46, 47, 14, 15, 16, 17, 18, 19, 20, 21, 22, 48, 49, 50, 51, 52, 53, 54, 55, 23,
            24, 25, 26, 27, 28, 29, 30, 31, 32, 56, 57, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 58,
        ];
        std::array::from_fn(|index| {
            if let Some(&legacy) = LEGACY_ORDER.get(index) {
                return match legacy {
                    1..=44 => (
                        Self::LINE_NAMES.get(legacy as usize).copied().unwrap_or(""),
                        counts.get(legacy as usize - 1).copied().unwrap_or(0) as u32,
                    ),
                    45 => ("artillery", self.support_artillery as u32),
                    46 => ("engineer", self.engineer as u32),
                    47 => ("recon", self.recon as u32),
                    _ => {
                        let bit = legacy as usize - 48;
                        (Self::EXTRA_SUPPORT.get(bit).copied().unwrap_or(""), ((self.support_extra >> bit) & 1) as u32)
                    }
                };
            }
            let appended = index - LEGACY_ORDER.len();
            if appended < Self::LINE_COUNT - 44 {
                return (
                    Self::LINE_NAMES.get(45 + appended).copied().unwrap_or(""),
                    counts.get(44 + appended).copied().unwrap_or(0) as u32,
                );
            }
            let bit = appended - (Self::LINE_COUNT - 44);
            (Self::EXTENDED_SUPPORT.get(bit).copied().unwrap_or(""), self.extended_support_selected(bit) as u32)
        })
    }
}

impl DivisionTemplate {
    pub fn mixed_armor(&self) -> bool {
        // Armoured support companies need their own chassis family even if the
        // line battalions use another family or no tanks at all.
        if self.has_extra_support("light_tank_recon") || self.has_extra_support("super_heavy_armor") || self.chassis_support_mask() != 0 {
            return true;
        }
        let counts = self.battalion_counts();
        // New chassis families have no safe anonymous predecessor in the shared
        // tank slot. Require a named design even for a single new family.
        counts.get(33..44).into_iter().flatten().any(|&n| n > 0)
            || [48, 50, 51].into_iter().any(|i| counts.get(i).copied().unwrap_or(0) > 0)
            || counts.get(4..13).into_iter().flatten().filter(|&&n| n > 0).count() > 1
    }
    pub fn armor_counts(&self) -> [u8; 23] {
        let counts = self.battalion_counts();
        let mut armor = [0; 23];
        if let (Some(dst), Some(src)) = (armor.get_mut(..9), counts.get(4..13)) {
            dst.copy_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (armor.get_mut(9..20), counts.get(33..44)) {
            dst.copy_from_slice(src);
        }
        if let Some(dst) = armor.get_mut(20..) {
            dst.copy_from_slice(&[counts[48], counts[50], counts[51]]);
        }
        armor
    }
    pub fn armor_retool_required(&self, other: &Self) -> bool {
        self.tank_class != other.tank_class
            || self.has_extra_support("light_tank_recon") != other.has_extra_support("light_tank_recon")
            || self.has_extra_support("super_heavy_armor") != other.has_extra_support("super_heavy_armor")
            || self.chassis_support_mask() != other.chassis_support_mask()
            || ((self.mixed_armor() || other.mixed_armor()) && self.armor_counts() != other.armor_counts())
    }
    /// These exact native support definitions require a family in the shared tank slot.
    /// Independent armored-support vehicles and land cruisers are not tank-slot cargo.
    pub fn chassis_support_mask(&self) -> u64 {
        const BITS: [usize; 15] = [0, 12, 13, 14, 32, 33, 34, 36, 37, 38, 39, 40, 50, 51, 52];
        BITS.into_iter().fold(0, |mask, bit| mask | (self.support_extended & (1u64 << bit)))
    }
    pub fn armor_needs(&self, units: &units_data::UnitData, strength: i32) -> BTreeMap<String, i64> {
        let mut needs = BTreeMap::new();
        for (name, count) in self.sub_units() {
            if count == 0 {
                continue;
            }
            if let Some(unit) = units.get(name) {
                for (family, &amount) in &unit.need {
                    if equipment_slot(family) == Some(3) {
                        *needs.entry(family.clone()).or_default() += count as i64 * amount as i64;
                    }
                }
            }
        }
        for n in needs.values_mut() {
            *n = aoww_types::cast::to_i64(*n as i128 * strength.max(0) as i128 / FULL as i128);
        }
        needs
    }
}

impl DivisionTemplate {
    /// Native HQ uses its own 1×4 line/support geometry. The persisted grid
    /// remains 5×5 so existing layout identities and positions do not change.
    pub fn hq_requirements_error(&self, units: &units_data::UnitData, rules: &defines::ArmyHqRules) -> Option<String> {
        if !self.is_army_hq {
            return Some("template is not an army HQ".into());
        }
        if !self.support_selection_valid() {
            return Some("invalid HQ support selection".into());
        }
        if self.line_layout.len() != Self::LINE_COLUMNS * Self::LINE_ROWS || !self.layout_consistent() {
            return Some("HQ needs an explicit consistent line layout".into());
        }
        if self
            .line_layout
            .iter()
            .enumerate()
            .any(|(i, &code)| code != 0 && (i / Self::LINE_ROWS >= rules.line_width || i % Self::LINE_ROWS >= rules.line_height))
        {
            return Some("HQ line exceeds native layout dimensions".into());
        }
        let mut supports = 0usize;
        let mut lines = 0u32;
        let mut support_types = BTreeSet::new();
        for (name, n) in self.sub_units().into_iter().filter(|&(_, n)| n > 0) {
            let Some(unit) = units.get(name) else {
                return Some(format!("missing HQ subunit {name}"));
            };
            if unit.allow_in_army_hq != Some(true) {
                return Some(format!("subunit cannot be used in army HQ: {name}"));
            }
            if unit.is_support {
                supports += n as usize;
                for group in &unit.same_support_types {
                    if !support_types.insert(group) {
                        return Some(format!("conflicting HQ support type: {group}"));
                    }
                }
            } else {
                lines += n;
            }
            if unit.need.iter().any(|(family, &amount)| amount < 0 || (amount > 0 && equipment_slot(family).is_none())) {
                return Some(format!("unsupported HQ equipment requirement: {name}"));
            }
        }
        if lines == 0 {
            return Some("HQ needs at least one line battalion".into());
        }
        if supports > rules.support_width * rules.support_height {
            return Some("HQ support exceeds native layout dimensions".into());
        }
        None
    }
    pub fn hq_manpower(&self, units: &units_data::UnitData) -> i64 {
        self.sub_units().into_iter().filter_map(|(name, n)| units.get(name).map(|u| u.manpower.max(0) as i64 * n as i64)).sum()
    }
}

impl DivisionTemplate {
    /// (special forces battalions, all other battalions and support companies).
    pub fn special_forces_split(&self, units: &units_data::UnitData) -> (u32, u32) {
        let mut split = (0u32, 0u32);
        for (name, n) in self.sub_units() {
            match units.get(name) {
                Some(u) if u.special_forces => split.0 += n,
                _ => split.1 += n,
            }
        }
        split
    }
}

/// One battalion of a template resolved against the unit data and a country's sub-unit
/// modifiers (see `DivisionTemplate::resolve_battalions`).
#[derive(Clone, Copy, Debug)]
pub struct ResolvedBattalion<'a> {
    pub name: &'static str,
    pub unit: &'a units_data::SubUnit,
    pub count: u32,
    /// `unit.match_modifiers(sub_unit_mods)`.
    pub modifier: units_data::SubUnitModifier,
    /// `battalion_bonus` from the template's battalions: shares of the unit's own stats.
    pub share: units_data::BattalionStats,
    /// `battalion_bonus` from the template's battalions: flat amounts.
    pub flat: units_data::BattalionStats,
}

impl DivisionTemplate {
    /// Amphibious is a situation modifier, separate from the eight map terrains.
    /// Match their established composition: line average plus support bonuses.
    pub fn amphibious_modifiers(&self, units: &units_data::UnitData) -> (f32, f32) {
        let battalions: Vec<_> =
            self.sub_units().iter().filter(|&&(_, n)| n > 0).filter_map(|&(name, n)| units.get(name).map(|u| (u, n))).collect();
        let (_, attack, defense) = aoww_tactics::template_terrain::aggregate_special(&battalions, &HashMap::new());
        (attack, defense)
    }

    /// The `river` and `fort` blocks of its units, the way amphibious modifiers
    /// combine: line battalions averaged, support companies added.
    pub fn special_terrain_modifiers(&self, units: &units_data::UnitData) -> SpecialTerrain {
        let battalions: Vec<_> =
            self.sub_units().iter().filter(|&&(_, n)| n > 0).filter_map(|&(name, n)| units.get(name).map(|u| (u, n))).collect();
        aoww_tactics::template_terrain::aggregate_special(&battalions, &HashMap::new()).0
    }

    /// Whether every non-support battalion has `marines = yes` (and there is at least one).
    pub fn marines_only(&self, units: &units_data::UnitData) -> bool {
        let mut any = false;
        for (name, n) in self.sub_units() {
            if n == 0 || units.get(name).is_some_and(|u| u.is_support) {
                continue;
            }
            if !units.get(name).is_some_and(|u| u.marines) {
                return false;
            }
            any = true;
        }
        any
    }
}

impl DivisionTemplate {
    /// Whether every battalion and support company of the template can be parachuted.
    pub fn can_paradrop(&self, units: &units_data::UnitData) -> bool {
        let mut any = false;
        for (name, n) in self.sub_units() {
            if n == 0 {
                continue;
            }
            any = true;
            if !units.get(name).is_some_and(|u| u.can_be_parachuted) {
                return false;
            }
        }
        any
    }
}

impl DivisionTemplate {
    /// How many of its railway guns are super-heavy.
    pub fn super_heavy_railway_guns(&self) -> u32 {
        self.layout_counts().map_or(0, |c| c[Self::LINE_COUNT - 1] as u32)
    }
}
