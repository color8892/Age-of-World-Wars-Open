//! Preserved original eager selector body plus source-only oracle tests.
use crate::naval_ship_catalog::DlcSet;
use crate::sim::CountryId;
use crate::sim::WarMode;
use crate::sim::World;
use crate::sim::naval_construction::designs::player_naval_design;
use crate::sim::naval_construction::designs::select_naval_reference_recipe;
use crate::sim::naval_construction::naming_history::historical_naval_design;
use crate::sim::naval_construction::{NavalDesign, NavalHistoricalDesign};
use std::collections::BTreeMap;
use std::sync::Arc;
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Counts {
    lazy: u64,
    eager: u64,
}
thread_local! {
    static EAGER: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
fn eager_constructed() {
    EAGER.with(|count| count.set(count.get() + 1));
}
fn take() -> Counts {
    Counts { lazy: aoww_core::sim::test_runtime::take_naval_recipe_count(), eager: EAGER.with(|count| count.replace(0)) }
}
// Exact original function body: only self->w and one test counter insertion.
fn eager_recipe(
    w: &World,
    source: &str,
    hull: &str,
    variant: Option<&str>,
) -> Result<crate::naval_ship_catalog::NavalDesignRecipe, String> {
    if variant.is_some_and(str::is_empty) {
        return Err("naval variant runtime name is empty; original generated name is unavailable".into());
    }
    if let (Some(owner), Some(name)) = (w.st.tags.iter().position(|tag| tag == source), variant)
        && let Some(design) = player_naval_design(w, CountryId(owner as u16), hull, name)
    {
        return Ok(crate::naval_ship_catalog::NavalDesignRecipe {
            hull: hull.into(),
            modules: design.modules.clone(),
            upgrades: design.upgrades.clone(),
            strict: true,
            variant: Some((source.into(), name.into())),
            name_group: design.name_group.clone(),
            dangling_variant: None,
        });
    }
    eager_constructed();
    let dlc = DlcSet(w.st.installed_dlcs.iter().cloned().collect());
    if w.naval.history_start_day.is_some()
        && let Some(name) = variant
    {
        if let Some(owner) = w.st.tags.iter().position(|tag| tag == source)
            && let Some(saved) = historical_naval_design(w, owner as u16, hull, name)
        {
            return Ok(crate::naval_ship_catalog::NavalDesignRecipe {
                hull: hull.into(),
                modules: saved.modules.clone(),
                upgrades: saved.upgrades.clone(),
                strict: false,
                variant: Some((source.into(), name.into())),
                name_group: saved.name_group.clone(),
                dangling_variant: None,
            });
        }
        if !hull.starts_with("ship_hull_") {
            let mut resolved = w.st.naval_catalog.select_recipe(source, hull, None, &dlc).map_err(|e| format!("{e:?}"))?;
            resolved.dangling_variant = Some(name.into());
            return Ok(resolved);
        }
        return Err("naval variant is outside the executed initial history".into());
    }
    w.st.naval_catalog.select_recipe(source, hull, variant, &dlc).map_err(|e| format!("{e:?}"))
}

fn check(
    w: &World,
    source: &str,
    hull: &str,
    variant: Option<&str>,
    lazy: u64,
    eager: u64,
) -> Result<crate::naval_ship_catalog::NavalDesignRecipe, String> {
    take();
    let actual = select_naval_reference_recipe(w, source, hull, variant);
    let original = eager_recipe(w, source, hull, variant);
    assert_eq!(actual.clone().map_err(String::from), original, "exact original eager recipe/error differs: {source}/{hull}/{variant:?}");
    assert_eq!(take(), Counts { lazy, eager });
    actual.map_err(String::from)
}
fn fixture() -> World {
    let data = crate::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    let mut catalog = crate::naval_ship_catalog::ShipCatalog::default();
    for hull in ["legacy_fixture", "ship_hull_fixture_1"] {
        catalog.hulls.insert(
            hull.into(),
            crate::naval_ship_catalog::HullDef {
                name: hull.into(),
                ship_kind: Some("screen_ship".into()),
                default_modules: BTreeMap::from([("gun".into(), "default-gun".into())]),
                stats: BTreeMap::from([("fuel_consumption".into(), 1.0), ("max_strength".into(), 20.0)]),
                ..Default::default()
            },
        );
        for name in ["gated", "historic"] {
            catalog.variants.insert(
                ("GER".into(), hull.into(), name.into()),
                vec![crate::naval_ship_catalog::NamedVariant {
                    owner: "GER".into(),
                    hull: hull.into(),
                    name: name.into(),
                    modules: BTreeMap::from([("gun".into(), "dlc-gun".into())]),
                    condition: crate::naval_ship_catalog::VariantCondition {
                        dlc: Some(vec![("Fixture Pack".into(), false)]),
                        unknown: false,
                    },
                    ..Default::default()
                }],
            );
        }
    }
    for (name, attack) in [("default-gun", 1.0), ("dlc-gun", 3.0)] {
        catalog.modules.insert(
            name.into(),
            crate::naval_ship_catalog::ModuleDef {
                name: name.into(),
                add_stats: BTreeMap::from([("lg_attack".into(), attack)]),
                ..Default::default()
            },
        );
    }
    Arc::make_mut(&mut w.st).naval_catalog = Arc::new(catalog);
    w.naval.history_start_day = Some(w.day);
    w
}
#[test]
fn naval_dlc_on_demand_original_eager_branch_errors_and_precedence() {
    let mut w = fixture();
    assert_eq!(
        check(&w, "GER", "ship_hull_fixture_1", Some(""), 0, 0).unwrap_err(),
        "naval variant runtime name is empty; original generated name is unavailable"
    );
    w.naval.designs[0].push(NavalDesign {
        hull: "ship_hull_fixture_1".into(),
        name: "player".into(),
        modules: BTreeMap::from([("gun".into(), "default-gun".into())]),
        ..Default::default()
    });
    assert!(check(&w, "GER", "ship_hull_fixture_1", Some("player"), 0, 0).unwrap().strict);
    w.naval.historical_designs[0].push(NavalHistoricalDesign {
        hull: "ship_hull_fixture_1".into(),
        name: "historic".into(),
        modules: BTreeMap::from([("gun".into(), "default-gun".into())]),
        ..Default::default()
    });
    assert_eq!(
        check(&w, "GER", "ship_hull_fixture_1", Some("historic"), 0, 1).unwrap().modules["gun"],
        "default-gun",
        "executed history precedes competing gated catalog fit"
    );
    for (source, hull) in [("GER", "ship_hull_fixture_1"), ("ZZZ", "ship_hull_fixture_1"), ("GER", "ship_hull_missing")] {
        assert_eq!(check(&w, source, hull, Some("missing"), 0, 1).unwrap_err(), "naval variant is outside the executed initial history");
    }
    let legacy = check(&w, "GER", "legacy_fixture", Some("gated"), 0, 1).unwrap();
    assert_eq!(legacy.dangling_variant.as_deref(), Some("gated"));
    assert_eq!(legacy.modules["gun"], "default-gun");
    assert!(check(&w, "GER", "missing-legacy-hull", Some("missing"), 0, 1).unwrap_err().contains("UnknownHull"));
    assert!(check(&w, "GER", "missing-legacy-hull", None, 0, 1).unwrap_err().contains("UnknownHull"));
    w.naval.history_start_day = None;
    w.naval.historical_designs[0].clear();
    assert!(check(&w, "GER", "ship_hull_fixture_1", Some("gated"), 1, 1).unwrap_err().contains("VariantGated"));
    Arc::make_mut(&mut w.st).installed_dlcs.insert("Fixture Pack".into());
    assert_eq!(check(&w, "GER", "ship_hull_fixture_1", Some("gated"), 1, 1).unwrap().modules["gun"], "dlc-gun");
    assert!(check(&w, "GER", "ship_hull_fixture_1", Some("missing"), 1, 1).unwrap_err().contains("UnknownVariant"));
    assert_eq!(check(&w, "GER", "legacy_fixture", Some("missing"), 1, 1).unwrap().dangling_variant.as_deref(), Some("missing"));
}
struct ForbiddenDlc;
impl crate::naval_ship_catalog::DlcEligibility for ForbiddenDlc {
    fn has_dlc(&self, _: &str) -> crate::naval_ship_catalog::Tristate {
        panic!("None/default recipe must not consult DLC eligibility")
    }
}
struct ProbeDlc(std::cell::Cell<u64>);
impl crate::naval_ship_catalog::DlcEligibility for ProbeDlc {
    fn has_dlc(&self, _: &str) -> crate::naval_ship_catalog::Tristate {
        self.0.set(self.0.get() + 1);
        crate::naval_ship_catalog::Tristate::True
    }
}
#[test]
fn naval_dlc_on_demand_default_fit_ignores_dlc_even_with_competing_gated_variants() {
    for installed in [vec![], vec!["Fixture Pack"], vec!["Fixture Pack", "Other Pack"]] {
        let mut w = fixture();
        Arc::make_mut(&mut w.st).installed_dlcs = installed.into_iter().map(String::from).collect();
        for history in [None, Some(w.day)] {
            w.naval.history_start_day = history;
            for hull in ["legacy_fixture", "ship_hull_fixture_1"] {
                let recipe = check(&w, "GER", hull, None, 0, 1).unwrap();
                assert_eq!(recipe.modules["gun"], "default-gun");
                assert_eq!(
                    Ok(recipe.clone()),
                    w.st.naval_catalog.select_recipe("GER", hull, None, &ForbiddenDlc).map_err(|e| format!("{e:?}"))
                );
                let resolved = w.st.naval_catalog.compose_recipe(recipe).unwrap();
                assert_eq!(resolved.stats.lg_attack, 1.0);
            }
        }
        let probe = ProbeDlc(std::cell::Cell::new(0));
        let selected = w.st.naval_catalog.select_recipe("GER", "ship_hull_fixture_1", Some("gated"), &probe).unwrap();
        assert_eq!(selected.modules["gun"], "dlc-gun");
        assert!(probe.0.get() > 0, "the competing named fit must really consume DLC eligibility");
    }
}
#[cfg(feature = "real-data-tests")]
fn full(w: &World) -> Vec<u8> {
    let path = crate::testkit::TempSave::new("dlc-demand");
    crate::sim::save_state::save_to(w, &path).expect("full current Header writer");
    crate::save::read(&path).unwrap()
}
#[cfg(feature = "real-data-tests")]
fn same_bytes(a: &[u8], b: &[u8], label: &str) {
    assert!(a == b, "{label}: lengths{} vs{} sha256{} vs{}", a.len(), b.len(), aoww_core::sha256_hex(a), aoww_core::sha256_hex(b));
}
#[test]
#[cfg(feature = "real-data-tests")]
fn naval_dlc_on_demand_native_distribution_service_oracle_full_header_continue_one_eight() {
    let (w, _) = crate::testkit::real_world(WarMode::None).expect("native data required");
    assert!(!w.st.installed_dlcs.is_empty());
    let bytes = full(&w);
    let state = crate::testkit::world_bytes(&w);
    let checksum = crate::sim::world_day::checksum(&w);
    native_mtg_default_and_catalog_gate_probe(&w);
    let mut total = Counts::default();
    let mut historical = 0;
    let mut ships = 0;
    for ship in w.naval.runtime.active_ships() {
        let source = ship
            .variant
            .as_ref()
            .map(|v| v.0.as_str())
            .or_else(|| w.st.tags.get(ship.owner as usize).map(String::as_str))
            .expect("native ship source");
        let variant = ship.variant.as_ref().map(|v| v.1.as_str());
        take();
        let actual = select_naval_reference_recipe(&w, source, &ship.hull, variant);
        let original = eager_recipe(&w, source, &ship.hull, variant);
        let counts = take();
        assert_eq!(actual.map_err(String::from), original);
        total.lazy += counts.lazy;
        total.eager += counts.eager;
        if let Some(name) = variant
            && let Some(owner) = w.st.tags.iter().position(|tag| tag == source)
            && player_naval_design(&w, CountryId(owner as u16), &ship.hull, name).is_none()
            && historical_naval_design(&w, owner as u16, &ship.hull, name).is_some()
        {
            historical += 1;
            assert_eq!(counts, Counts { lazy: 0, eager: 1 });
        }
        assert_eq!(
            crate::sim::naval_construction::designs::resolve_naval_service_design(&w, ship).map_err(String::from),
            original.and_then(|recipe| w.st.naval_catalog.compose_recipe(recipe).map_err(|e| format!("{e:?}")))
        );
        ships += 1;
    }
    assert!(
        ships > 0 && historical > 0 && total.eager > total.lazy,
        "native history fastpath must avoid real installed-DLC set construction: {total:?}"
    );
    assert_eq!(crate::sim::world_day::checksum(&w), checksum);
    same_bytes(&crate::testkit::world_bytes(&w), &state, "native query readonly state");
    same_bytes(&full(&w), &bytes, "native query full Header unchanged");
    let mut loaded = w.clone();
    crate::testkit::load_complete(&mut loaded, bytes.clone()).expect("complete current Header reader");
    same_bytes(&full(&loaded), &bytes, "Header reload");
    let mut original = w;
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| {
        crate::sim::world_day::step_day(&mut original);
    });
    eight.install(|| {
        crate::sim::world_day::step_day(&mut loaded);
    });
    assert_eq!(crate::sim::world_day::checksum(&original), crate::sim::world_day::checksum(&loaded));
    same_bytes(&full(&original), &full(&loaded), "ordinary one/eight continuation");
    eprintln!(
        "NAVAL_DLC_ON_DEMAND native_ships={ships} historical_hits={historical} old_sets={} on_demand_sets={}",
        total.eager, total.lazy
    );
}

#[test]
fn naval_dlc_on_demand_history_precedence_and_all_catalog_eligibility_modes() {
    let mut w = fixture();
    {
        let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
        catalog.hulls.insert(
            "fixture-arch".into(),
            crate::naval_ship_catalog::HullDef { name: "fixture-arch".into(), is_archetype: true, ..Default::default() },
        );
        for hull in ["legacy_fixture", "ship_hull_fixture_1"] {
            catalog.hulls.get_mut(hull).unwrap().archetype = Some("fixture-arch".into());
        }
        catalog.hulls.insert(
            "family-sibling".into(),
            crate::naval_ship_catalog::HullDef {
                name: "family-sibling".into(),
                archetype: Some("fixture-arch".into()),
                ..Default::default()
            },
        );
        catalog.hulls.insert(
            "broken-fixture".into(),
            crate::naval_ship_catalog::HullDef {
                name: "broken-fixture".into(),
                parent: Some("broken-fixture".into()),
                ..Default::default()
            },
        );
    }
    for (hull, group, module, pending) in [
        ("family-sibling", "family-old", "default-gun", false),
        ("legacy_fixture", "exact-old", "dlc-gun", false),
        ("legacy_fixture", "exact-new", "default-gun", false),
        ("legacy_fixture", "exact-pending", "dlc-gun", true),
        ("family-sibling", "family-new", "dlc-gun", false),
    ] {
        w.naval.historical_designs[0].push(NavalHistoricalDesign {
            hull: hull.into(),
            name: "Shared".into(),
            name_group: Some(group.into()),
            modules: BTreeMap::from([("gun".into(), module.into())]),
            pending,
            ..Default::default()
        });
    }
    assert_eq!(check(&w, "GER", "legacy_fixture", Some("Shared"), 0, 1).unwrap().name_group.as_deref(), Some("exact-new"));
    w.naval.historical_designs[0][1].pending = true;
    w.naval.historical_designs[0][2].pending = true;
    assert_eq!(check(&w, "GER", "legacy_fixture", Some("Shared"), 0, 1).unwrap().name_group.as_deref(), Some("family-new"));
    w.naval.historical_designs[0][4].pending = true;
    assert_eq!(check(&w, "GER", "legacy_fixture", Some("Shared"), 0, 1).unwrap().name_group.as_deref(), Some("family-old"));
    w.naval.designs[0].push(NavalDesign {
        hull: "legacy_fixture".into(),
        name: "Shared".into(),
        name_group: Some("player-first".into()),
        ..Default::default()
    });
    assert_eq!(check(&w, "GER", "legacy_fixture", Some("Shared"), 0, 0).unwrap().name_group.as_deref(), Some("player-first"));
    assert_eq!(
        check(&w, "GER", "legacy_fixture", Some(""), 0, 0).unwrap_err(),
        "naval variant runtime name is empty; original generated name is unavailable"
    );
    w.naval.designs[0].clear();
    w.naval.history_start_day = None;
    w.naval.historical_designs[0].clear();
    assert!(check(&w, "GER", "broken-fixture", None, 0, 1).unwrap_err().contains("BrokenInheritance"));
    {
        let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
        let variant = |hull: &str, name: &str, group: &str, terms: Option<Vec<(String, bool)>>, unknown: bool| {
            crate::naval_ship_catalog::NamedVariant {
                owner: "GER".into(),
                hull: hull.into(),
                name: name.into(),
                name_group: Some(group.into()),
                condition: crate::naval_ship_catalog::VariantCondition { dlc: terms, unknown },
                ..Default::default()
            }
        };
        catalog.variants.insert(
            ("GER".into(), "ship_hull_fixture_1".into(), "negative".into()),
            vec![variant("ship_hull_fixture_1", "negative", "negative", Some(vec![("Fixture Pack".into(), true)]), false)],
        );
        catalog.variants.insert(
            ("GER".into(), "ship_hull_fixture_1".into(), "unknown".into()),
            vec![variant("ship_hull_fixture_1", "unknown", "unknown", None, true)],
        );
        catalog.variants.insert(
            ("GER".into(), "ship_hull_fixture_1".into(), "multiple".into()),
            vec![
                variant("ship_hull_fixture_1", "multiple", "base", None, false),
                variant("ship_hull_fixture_1", "multiple", "pack", Some(vec![("Fixture Pack".into(), false)]), false),
                variant(
                    "ship_hull_fixture_1",
                    "multiple",
                    "both",
                    Some(vec![("Fixture Pack".into(), false), ("Other Pack".into(), false)]),
                    false,
                ),
                variant("ship_hull_fixture_1", "multiple", "unknown-last", None, true),
            ],
        );
        catalog.variants.insert(
            ("GER".into(), "family-sibling".into(), "FamilyOnly".into()),
            vec![
                variant("family-sibling", "FamilyOnly", "family-base", None, false),
                variant("family-sibling", "FamilyOnly", "family-pack", Some(vec![("Fixture Pack".into(), false)]), false),
            ],
        );
    }
    for (installed, want, negative_ok, family) in [
        (vec![], "base", true, "family-base"),
        (vec!["Fixture Pack"], "pack", false, "family-pack"),
        (vec!["Fixture Pack", "Other Pack"], "both", false, "family-pack"),
        (vec!["Other Pack"], "base", true, "family-base"),
    ] {
        Arc::make_mut(&mut w.st).installed_dlcs = installed.into_iter().map(String::from).collect();
        assert_eq!(check(&w, "GER", "ship_hull_fixture_1", Some("multiple"), 1, 1).unwrap().name_group.as_deref(), Some(want));
        assert_eq!(check(&w, "GER", "ship_hull_fixture_1", Some("negative"), 1, 1).is_ok(), negative_ok);
        assert!(check(&w, "GER", "ship_hull_fixture_1", Some("unknown"), 1, 1).unwrap_err().contains("VariantGated"));
        assert_eq!(check(&w, "GER", "legacy_fixture", Some("FamilyOnly"), 1, 1).unwrap().name_group.as_deref(), Some(family));
    }
}

#[cfg(feature = "real-data-tests")]
struct NativeUnknownDlc;
#[cfg(feature = "real-data-tests")]
impl crate::naval_ship_catalog::DlcEligibility for NativeUnknownDlc {
    fn has_dlc(&self, _: &str) -> crate::naval_ship_catalog::Tristate {
        crate::naval_ship_catalog::Tristate::Unknown
    }
}
#[cfg(feature = "real-data-tests")]
fn native_mtg_default_and_catalog_gate_probe(w: &World) {
    let hull = "ship_hull_heavy_1";
    let name = "Nevada Class";
    let key = ("USA".to_owned(), hull.to_owned(), name.to_owned());
    let variants = w.st.naval_catalog.variants.get(&key).expect("actual native USA MTG Nevada definition required");
    assert!(
        variants.iter().any(|v| v
            .condition
            .dlc
            .as_ref()
            .is_some_and(|terms| terms.iter().any(|(pack, negated)| pack == "Man the Guns" && !*negated))),
        "actual Nevada hull must be associated with a positive MTG gate"
    );
    let defaults =
        w.st.naval_catalog.select_recipe("USA", hull, None, &ForbiddenDlc).expect("actual native MTG hull/defaults require no DLC query");
    assert!(defaults.modules.values().any(|module| module != "empty"), "real native MTG hull must have actual default modules");
    assert!(
        defaults.modules.values().filter(|module| module.as_str() != "empty").all(|module| w.st.naval_catalog.modules.contains_key(module)),
        "actual native default modules must exist in the loaded catalog"
    );
    let no_dlc = w.st.naval_catalog.select_recipe("USA", hull, Some(name), &crate::naval_ship_catalog::NoDlc);
    assert!(
        matches!(&no_dlc,Err(issues) if issues==&vec![crate::naval_ship_catalog::DesignIssue::VariantGated{owner:"USA".into(),hull:hull.into(),name:name.into()}]),
        "actual MTG Nevada must be gated with no DLC"
    );
    assert_eq!(
        w.st.naval_catalog.select_recipe("USA", hull, Some(name), &NativeUnknownDlc),
        no_dlc,
        "unknown eligibility must retain actual native gate refusal"
    );
    for installed in
        [std::collections::HashSet::new(), std::collections::HashSet::from(["Man the Guns".to_owned()]), w.st.installed_dlcs.clone()]
    {
        let mut query = w.clone();
        Arc::make_mut(&mut query.st).installed_dlcs = installed;
        assert_eq!(
            check(&query, "USA", hull, None, 0, 1).unwrap(),
            defaults,
            "native default recipe must equal original eager across actual MTG memberships"
        );
        // Query-only cold-catalog context: no executed/player fit can bypass
        // the actual named variant gate. Original all-DLC World is untouched.
        query.naval.history_start_day = None;
        query.naval.historical_designs.iter_mut().for_each(Vec::clear);
        query.naval.designs.iter_mut().for_each(Vec::clear);
        let result = check(&query, "USA", hull, Some(name), 1, 1);
        assert_eq!(
            result.is_ok(),
            query.st.installed_dlcs.contains("Man the Guns"),
            "native Nevada Some eligibility must retain MTG policy"
        );
    }
}
