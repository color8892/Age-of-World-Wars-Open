//! Source-declared wing sizes. A category is not an equipment identity.
use aoww_types::cast;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AirWingBase {
    Land,
    Carrier,
    SubmarineCarrier,
    MegaCarrier,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AirWingUnitSpec {
    pub unit: String,
    pub size: u32,
}
impl AirWingBase {
    pub fn key(self) -> &'static str {
        match self {
            Self::Land => "land_air_wing_size",
            Self::Carrier => "carrier_air_wing_size",
            Self::SubmarineCarrier => "submarine_carrier_air_wing_size",
            Self::MegaCarrier => "mega_carrier_air_wing_size",
        }
    }
}

use crate::pdx;
use std::collections::BTreeMap;

pub trait EquipmentSelectorMatcher {
    fn equipment_unit_selector_matches(&self, selector: &str, model: &str, types: &[String]) -> bool;
}

impl<T: EquipmentSelectorMatcher + ?Sized> EquipmentSelectorMatcher for std::sync::Arc<T> {
    fn equipment_unit_selector_matches(&self, selector: &str, model: &str, types: &[String]) -> bool {
        (**self).equipment_unit_selector_matches(selector, model, types)
    }
}

#[derive(Clone, Debug, Default)]
pub struct AirWingUnit {
    pub needs: Vec<String>,
    pub types: Vec<String>,
    pub sizes: BTreeMap<AirWingBase, Result<u32, String>>,
    pub issue: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub struct AirWingUnits {
    pub units: BTreeMap<String, AirWingUnit>,
}
impl AirWingUnits {
    pub fn record(&mut self, name: &str, b: &pdx::Block) {
        let mut row = AirWingUnit::default();
        for base in [AirWingBase::Land, AirWingBase::Carrier, AirWingBase::SubmarineCarrier, AirWingBase::MegaCarrier] {
            let values: Vec<_> = b.get_all(base.key()).collect();
            if values.is_empty() {
                continue;
            }
            let value = if let [only] = values.as_slice() {
                only.as_f64()
                    .filter(|n| n.is_finite() && *n > 0.0 && n.fract() == 0.0 && *n <= u32::MAX as f64)
                    .map(cast::f64_to_u32)
                    .ok_or_else(|| format!("invalid {}", base.key()))
            } else {
                Err(format!("duplicate {}", base.key()))
            };
            row.sizes.insert(base, value);
        }
        if row.sizes.is_empty() {
            return;
        }
        if let Some(need) = b.get_block("need") {
            for item in &need.items {
                if let (Some(key), Some(1.0)) = (item.key, item.value.as_f64()) {
                    row.needs.push(key.to_owned());
                } else {
                    row.issue = Some("wing unit requires one explicit equipment per plane".into());
                }
            }
        }
        row.types = b
            .get_str("type")
            .map(|t| vec![t.to_owned()])
            .or_else(|| b.get_block("type").map(|v| v.values().filter_map(|v| v.as_str()).map(str::to_owned).collect()))
            .unwrap_or_default();
        if row.needs.len() != 1 || row.types.is_empty() {
            row.issue = Some("wing unit needs an unambiguous equipment and type".into());
        }
        if self.units.contains_key(name) {
            row.issue = Some("duplicate wing unit definition".into());
        }
        self.units.insert(name.to_owned(), row);
    }
    /// `None` means there is no sizing catalog (legacy/synthetic data). A
    /// populated catalog with no exact model/type match is explicitly unknown.
    pub fn capacity(
        &self,
        equipment: &dyn EquipmentSelectorMatcher,
        model: &str,
        types: &[String],
        base: AirWingBase,
    ) -> Result<Option<u32>, String> {
        Ok(self.spec(equipment, model, types, base)?.map(|s| s.size))
    }
    pub fn spec(
        &self,
        equipment: &dyn EquipmentSelectorMatcher,
        model: &str,
        types: &[String],
        base: AirWingBase,
    ) -> Result<Option<AirWingUnitSpec>, String> {
        if self.units.is_empty() {
            return Ok(None);
        }
        let candidates: Vec<_> = self
            .units
            .iter()
            .filter(|(_, u)| {
                u.types.iter().any(|t| types.contains(t))
                    && u.needs.iter().any(|n| equipment.equipment_unit_selector_matches(n, model, types))
            })
            .collect();
        let &[(name, u)] = candidates.as_slice() else {
            return Err(format!("{} has {} matching native air units", model, candidates.len()));
        };
        if let Some(issue) = &u.issue {
            return Err(format!("{name}: {issue}"));
        }
        match u.sizes.get(&base) {
            Some(Ok(n)) => Ok(Some(AirWingUnitSpec { unit: name.clone(), size: *n })),
            Some(Err(e)) => Err(format!("{name}: {e}")),
            None => Err(format!("{name} has no {}", base.key())),
        }
    }
}
