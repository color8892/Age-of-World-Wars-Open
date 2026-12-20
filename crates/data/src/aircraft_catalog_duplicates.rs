//! Native duplicate-archetype families, matching the equipment loader and source copy exclusions.
use super::*;
use crate::pdx::Op;
use std::collections::BTreeSet;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DuplicateAirframeOrigin {
    pub source_model: String,
    pub declaration_source: String,
    pub overridden_stats: BTreeSet<String>,
}
const EXCLUDED: [&str; 4] = ["alias", "type", "variant_name", "derived_variant_name"];
fn strip(def: &mut AirframeDef) {
    for key in EXCLUDED {
        def.stats.remove(key);
        def.quoted.remove(key);
    }
    def.restrictions.retain(|b| !EXCLUDED.contains(&b.name.as_str()));
    def.types.clear();
}
fn sets(dup: &DuplicateArchetype) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for block in &dup.raw_blocks {
        if block.name == "variant_name" {
            continue;
        }
        if block.name != "for_each" {
            return Err(format!("unsupported duplicate block {}", block.name));
        }
        for item in &block.script.items {
            let key = item.key.as_ref().ok_or("unnamed duplicate per-model field")?;
            let b = item.value.as_block().ok_or("duplicate per-model operation must be a block")?;
            let set = match b.items.as_slice() {
                [set] if item.op == Op::Eq && set.key.as_deref() == Some("set") && set.op == Op::Eq => set,
                _ => return Err("only exact numeric duplicate for_each.set is implemented".into()),
            };
            let value = set
                .value
                .as_str()
                .filter(|v| v.parse::<f64>().is_ok_and(f64::is_finite))
                .ok_or("duplicate set must be a finite literal")?;
            if out.insert(key.clone(), value.into()).is_some() {
                return Err("duplicate per-model set key".into());
            }
        }
    }
    Ok(out)
}
impl AircraftCatalog {
    fn duplicate_family(&mut self, dup: &DuplicateArchetype) -> Result<(), String> {
        let source = dup.archetype.as_ref().ok_or("missing duplicate source archetype")?;
        if dup.types.is_empty() {
            return Err("missing explicit duplicate type".into());
        }
        let original = self.airframes.get(source).ok_or("duplicate source is unavailable")?.clone();
        if original.is_archetype != Some(true) || self.resolve_airframe(source).is_err() {
            return Err("duplicate source must be a resolvable archetype".into());
        }
        let each = sets(dup)?;
        if dup.scalars.keys().any(|k| matches!(k.as_str(), "parent" | "year" | "is_archetype")) {
            return Err("unsupported structural duplicate scalar".into());
        }
        // Only actual numbered members of this declared family are duplicated;
        // no arbitrary prefix match or alias/legacy fixed-name manufacture.
        let variants: Vec<_> = self
            .airframes
            .iter()
            .filter(|(id, d)| {
                d.archetype.as_ref() == Some(source)
                    && id
                        .strip_prefix(source.as_str())
                        .is_some_and(|s| s.starts_with('_') && !s[1..].is_empty() && s[1..].bytes().all(|b| b.is_ascii_digit()))
            })
            .map(|(n, d)| (n.clone(), d.clone()))
            .collect();
        let mut root = original;
        strip(&mut root);
        root.id = dup.id.clone();
        root.parent = None;
        root.archetype = None;
        root.is_archetype = Some(true);
        root.types = dup.types.clone();
        for (k, v) in &dup.scalars {
            if k == "has_dlc" {
                root.scalar_gates.insert(k.clone(), v.clone());
            } else {
                root.stats.insert(k.clone(), v.clone());
                root.quoted.remove(k);
            }
        }
        if let Some(slots) = dup.scalars.get("module_slots") {
            if slots != "none" {
                return Err("unsupported duplicate module_slots scalar".into());
            }
            root.module_slots = SlotsSpec::Block(BTreeMap::new());
            root.stats.remove("module_slots");
        }
        root.quoted.extend(dup.quoted.clone());
        root.restrictions.extend(dup.raw_blocks.iter().filter(|b| b.name == "variant_name").cloned());
        if !self.airframes.contains_key(&dup.id) {
            self.airframes.insert(dup.id.clone(), root);
            self.duplicate_origins.insert(
                dup.id.clone(),
                DuplicateAirframeOrigin {
                    source_model: source.clone(),
                    declaration_source: dup.source.clone(),
                    overridden_stats: dup.scalars.keys().cloned().collect(),
                },
            );
        }
        for (id, mut model) in variants {
            let name = format!("{}{}", dup.id, &id[source.len()..]);
            if self.airframes.contains_key(&name) {
                continue;
            }
            strip(&mut model);
            model.id = name.clone();
            model.archetype = Some(dup.id.clone());
            model.parent =
                model.parent.map(|p| if p.starts_with(source.as_str()) { format!("{}{}", dup.id, &p[source.len()..]) } else { p });
            model.stats.extend(each.clone());
            for key in each.keys() {
                model.quoted.remove(key);
            }
            // Copy provenance stays on the original definition file, so a legacy
            // equipments gate in the declaration file cannot gate an unrelated
            // duplicate_archetypes block. Per-stat overrides keep their own source.
            self.airframes.insert(name.clone(), model);
            self.duplicate_origins.insert(
                name,
                DuplicateAirframeOrigin {
                    source_model: id,
                    declaration_source: dup.source.clone(),
                    overridden_stats: each.keys().cloned().collect(),
                },
            );
        }
        Ok(())
    }
    pub(super) fn materialize_duplicate_archetypes(&mut self) {
        let mut pending = self.duplicate_archetypes.clone();
        while !pending.is_empty() {
            let ready: Vec<_> = pending
                .iter()
                .filter(|(_, d)| d.archetype.as_ref().is_some_and(|s| self.airframes.contains_key(s)))
                .map(|(id, _)| id.clone())
                .collect();
            if ready.is_empty() {
                for (_, d) in pending {
                    self.issues.push(CatalogIssue {
                        kind: "unexpanded_duplicate_archetype",
                        source: d.source,
                        detail: format!("{}: missing or cyclic source archetype", d.id),
                    });
                }
                break;
            }
            for id in ready {
                let Some(d) = pending.remove(&id) else { continue };
                if let Err(e) = self.duplicate_family(&d) {
                    self.issues.push(CatalogIssue {
                        kind: "unexpanded_duplicate_archetype",
                        source: d.source,
                        detail: format!("{}: {e}", d.id),
                    });
                }
            }
        }
    }
}
#[cfg(test)]
#[path = "aircraft_catalog_duplicates_unit_tests.rs"]
mod tests;
