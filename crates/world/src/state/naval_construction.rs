use aoww_navy::naval_ship_catalog::{DesignIssue, NavalDesignRecipe, ResolvedDesign, ShipCatalog};
use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock};

#[derive(Default)]
struct Table {
    catalog: Option<Arc<ShipCatalog>>,
    designs: BTreeMap<NavalDesignRecipe, Arc<ResolvedDesign>>,
}

#[derive(Default)]
pub struct ComposedDesigns(RwLock<Table>);

impl Clone for ComposedDesigns {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl ComposedDesigns {
    /// `catalog.compose_recipe(recipe)`, reusing an earlier result. Failures are not kept.
    pub fn compose(&self, catalog: &Arc<ShipCatalog>, recipe: NavalDesignRecipe) -> Result<ResolvedDesign, Vec<DesignIssue>> {
        self.compose_shared(catalog, recipe).map(Arc::unwrap_or_clone)
    }

    /// Each successful (catalog, recipe) pair has one immutable result. Readers
    /// can compare retained Arcs without copying the fit or projecting the catalog.
    pub fn compose_shared(&self, catalog: &Arc<ShipCatalog>, recipe: NavalDesignRecipe) -> Result<Arc<ResolvedDesign>, Vec<DesignIssue>> {
        {
            let table = self.0.read().unwrap_or_else(PoisonError::into_inner);
            if table.holds(catalog)
                && let Some(design) = table.designs.get(&recipe)
            {
                return Ok(Arc::clone(design));
            }
        }
        // Composed outside the lock: concurrent misses of one recipe compute the same value.
        let design = Arc::new(catalog.compose_recipe(recipe.clone())?);
        let mut table = self.0.write().unwrap_or_else(PoisonError::into_inner);
        if !table.holds(catalog) {
            table.designs.clear();
            table.catalog = Some(Arc::clone(catalog));
        }
        // A concurrent miss can have populated the slot while we composed.
        Ok(Arc::clone(table.designs.entry(recipe).or_insert(design)))
    }

    pub fn len(&self) -> usize {
        self.0.read().unwrap_or_else(PoisonError::into_inner).designs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Table {
    pub fn holds(&self, catalog: &Arc<ShipCatalog>) -> bool {
        self.catalog.as_ref().is_some_and(|held| Arc::ptr_eq(held, catalog))
    }
}
