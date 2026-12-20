use aoww_core::naval_ship_catalog::{HullDef, NavalDesignRecipe, ShipCatalog};
use aoww_world::state::naval_construction::ComposedDesigns;
use std::collections::BTreeMap;
use std::sync::Arc;

fn catalog() -> Arc<ShipCatalog> {
    let mut catalog = ShipCatalog::default();
    for (name, speed) in [("slow", 10.0), ("fast", 30.0)] {
        let hull = HullDef { name: name.into(), stats: [("naval_speed".to_owned(), speed)].into_iter().collect(), ..Default::default() };
        catalog.hulls.insert(name.into(), hull);
    }
    Arc::new(catalog)
}

fn recipe(hull: &str, name_group: Option<&str>) -> NavalDesignRecipe {
    NavalDesignRecipe {
        hull: hull.into(),
        modules: BTreeMap::new(),
        upgrades: BTreeMap::new(),
        strict: false,
        variant: None,
        name_group: name_group.map(str::to_owned),
        dangling_variant: None,
    }
}

#[test]
fn composed_design_matches_a_fresh_composition_for_every_recipe() {
    let (catalog, table) = (catalog(), ComposedDesigns::default());
    let recipes = [recipe("slow", None), recipe("fast", None), recipe("slow", Some("group"))];
    for _ in 0..2 {
        for r in &recipes {
            assert_eq!(table.compose(&catalog, r.clone()), catalog.compose_recipe(r.clone()));
        }
    }
    assert_eq!(table.len(), recipes.len(), "the whole recipe is the key");
}

#[test]
fn composed_designs_are_dropped_when_the_catalog_is_edited() {
    let (mut catalog, table) = (catalog(), ComposedDesigns::default());
    let before = table.compose(&catalog, recipe("slow", None)).unwrap();
    table.compose(&catalog, recipe("fast", None)).unwrap();
    let held = Arc::as_ptr(&catalog);
    // The only outside owner edits it, as tests do with a unique `Arc`.
    Arc::make_mut(&mut catalog).hulls.get_mut("slow").unwrap().stats.insert("naval_speed".into(), 20.0);
    assert_ne!(Arc::as_ptr(&catalog), held, "the table's own reference forces a copy");
    let after = table.compose(&catalog, recipe("slow", None)).unwrap();
    assert_ne!(after, before);
    assert_eq!(after, catalog.compose_recipe(recipe("slow", None)).unwrap());
    assert_eq!(table.len(), 1, "no entry of the old catalog survives");
}

#[test]
fn composed_design_failures_are_not_kept_and_a_clone_starts_empty() {
    let (catalog, table) = (catalog(), ComposedDesigns::default());
    let missing = recipe("missing", None);
    assert_eq!(table.compose(&catalog, missing.clone()), catalog.compose_recipe(missing));
    assert_eq!(table.len(), 0);
    table.compose(&catalog, recipe("slow", None)).unwrap();
    assert_eq!((table.len(), table.clone().len()), (1, 0));
}

#[test]
fn concurrent_misses_publish_one_design_per_catalog_and_recipe() {
    let (mut catalog, table) = (catalog(), ComposedDesigns::default());
    let readers = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let designs = readers.broadcast(|_| table.compose_shared(&catalog, recipe("fast", None)).unwrap());
    assert_eq!(designs.len(), 8);
    assert!(designs.iter().all(|d| Arc::ptr_eq(d, &designs[0])));
    let variant = table.compose_shared(&catalog, recipe("fast", Some("other"))).unwrap();
    assert!(!Arc::ptr_eq(&variant, &designs[0]));
    Arc::make_mut(&mut catalog).hulls.get_mut("fast").unwrap().stats.insert("naval_speed".into(), 40.0);
    let changed = table.compose_shared(&catalog, recipe("fast", None)).unwrap();
    assert_ne!(changed, designs[0]);
    assert_eq!(*changed, catalog.compose_recipe(recipe("fast", None)).unwrap());
    assert_eq!(table.len(), 1);
}
