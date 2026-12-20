//! Exact, path-bounded input projection for compose_design; no catalog ownership.
use super::*;

#[derive(Default)]
struct Key(Vec<u8>);
impl Key {
    fn n(&mut self, n: u64) {
        self.0.extend_from_slice(&n.to_le_bytes());
    }
    fn s(&mut self, s: &str) {
        self.n(s.len() as u64);
        self.0.extend_from_slice(s.as_bytes());
    }
    fn opt(&mut self, s: Option<&str>) {
        self.n(s.is_some() as u64);
        if let Some(s) = s {
            self.s(s);
        }
    }
    fn strings(&mut self, s: &[String]) {
        self.n(s.len() as u64);
        for s in s {
            self.s(s);
        }
    }
    fn stats(&mut self, m: &StatMap) {
        self.n(m.len() as u64);
        for (k, v) in m {
            self.s(k);
            self.n(v.to_bits() as u64);
        }
    }
}
impl ShipCatalog {
    /// Selection runs before this projection. Equal recipes imply equal selected
    /// modules even if a new higher-priority source selected that same fit.
    /// This visits only the requested hull chain, fitted modules and upgrades.
    pub fn naval_stats_projection(&self, r: &NavalDesignRecipe) -> Result<Vec<u8>, Vec<DesignIssue>> {
        let prefix = self.hull_projection(&r.hull)?;
        Ok(self.finish_projection(r, Key(prefix)))
    }

    /// Share the byte-identical hull prefix only within one immutable catalog pass.
    pub fn naval_stats_projection_cached(
        &self,
        r: &NavalDesignRecipe,
        prefixes: &mut std::collections::HashMap<String, Vec<u8>>,
    ) -> Result<Vec<u8>, Vec<DesignIssue>> {
        let prefix = match prefixes.get(&r.hull) {
            Some(v) => v,
            None => prefixes.entry(r.hull.clone()).or_insert(self.hull_projection(&r.hull)?),
        };
        let mut bytes = Vec::with_capacity(prefix.len().saturating_add(256));
        bytes.extend_from_slice(prefix);
        Ok(self.finish_projection(r, Key(bytes)))
    }

    fn hull_projection(&self, hull: &str) -> Result<Vec<u8>, Vec<DesignIssue>> {
        let mut k = Key::default();
        let chain = self.hull_chain(hull).map_err(|e| vec![e])?;
        k.n(chain.len() as u64);
        for d in chain {
            k.s(&d.name);
            k.opt(d.parent.as_deref());
            k.opt(d.archetype.as_deref());
            k.opt(d.ship_kind.as_deref());
            k.stats(&d.stats);
            // Validation and default selection dependencies. Extra metadata is
            // deliberately excluded; no entire catalog clone or Arc is kept.
            k.n(d.slots.is_some() as u64);
            if let Some(slots) = &d.slots {
                k.n(slots.len() as u64);
                for (name, slot) in slots {
                    k.s(name);
                    k.strings(&slot.categories);
                    k.n(slot.required as u64);
                    k.opt(slot.reference.as_deref());
                }
            }
            k.n(d.default_modules.len() as u64);
            for (a, b) in &d.default_modules {
                k.s(a);
                k.s(b);
            }
            k.n(d.module_count_limits.len() as u64);
            for l in &d.module_count_limits {
                k.s(&l.category);
                k.s(&format!("{:?}", l.comparison));
                k.n(l.count as u64);
            }
            k.strings(&d.upgrades);
        }
        Ok(k.0)
    }

    fn finish_projection(&self, r: &NavalDesignRecipe, mut k: Key) -> Vec<u8> {
        k.n(r.modules.len() as u64);
        for (slot, name) in &r.modules {
            k.s(slot);
            k.s(name);
            let m = self.modules.get(name);
            k.n(m.is_some() as u64);
            if let Some(m) = m {
                k.opt(m.category.as_deref());
                k.opt(m.add_equipment_type.as_deref());
                k.strings(&m.forbid_categories);
                k.stats(&m.add_stats);
                k.stats(&m.add_average_stats);
                k.stats(&m.multiply_stats);
            }
        }
        k.n(r.upgrades.len() as u64);
        for (name, level) in &r.upgrades {
            k.s(name);
            k.n(*level as u64);
            let d = self.upgrades.get(name);
            k.n(d.is_some() as u64);
            if let Some(d) = d {
                k.n(d.max_level as u64);
                k.stats(&d.deltas);
            }
        }
        k.0
    }
}
