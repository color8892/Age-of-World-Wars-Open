//! Presence admission only; budgets/routes come from real supply and transport producers.
use crate::sim::Command;
use crate::sim::CountryId;
use crate::sim::DivisionKind;
#[cfg(feature = "real-data-tests")]
use crate::sim::NO_HOP;
use crate::sim::RAIL_LAND;
use crate::sim::WarMode;
#[cfg(feature = "real-data-tests")]
use crate::sim::ai_rules;
use aoww_core::sim::FULL;
use aoww_core::sim::NONE;
use aoww_core::sim::World;
use aoww_core::sim::test_planners::ai_naval_invasions;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::test_runtime::ai_allied_theatre_shortfall;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::test_runtime::ai_naval_division_free;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::test_runtime::ai_naval_objective_with_funding;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::test_runtime::player_managed;
use aoww_core::testkit::scenarios::allied_port_allowances;
use aoww_core::testkit::scenarios::prepare_sea_supply;
use aoww_core::testkit::scenarios::refresh_infra;
use aoww_core::testkit::scenarios::refresh_supply_demand;
#[cfg(feature = "real-data-tests")]
use aoww_core::testkit::scenarios::sea_edge_allowed;
use aoww_core::testkit::scenarios::sea_supply_deliveries;
use aoww_sim_ai::ai_naval::ai_naval_land_component;
#[cfg(feature = "real-data-tests")]
use aoww_sim_ai::ai_naval::land_contact;
#[cfg(feature = "real-data-tests")]
use aoww_sim_naval_air::sea_supply::port_capacity100;
#[cfg(feature = "real-data-tests")]
use std::collections::BTreeSet;
#[cfg(feature = "real-data-tests")]
use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Clone)]
struct Scenario {
    w: World,
    c: u16,
    h: u16,
    source: u32,
    other: u32,
    target: u32,
}
#[cfg(feature = "real-data-tests")]
fn effect(w: &mut World, root: u16, text: &str) {
    let tree = crate::pdx::parse(text).0;
    crate::script::effect_dispatch::run_effects(w, &crate::pdx::Script::from_block(&tree, &Default::default()), root);
}
#[cfg(feature = "real-data-tests")]
fn controller(w: &mut World, state: usize, to: u16) {
    let id = w.st.states[state].id;
    let tag = w.st.tags[to as usize].clone();
    effect(w, to, &format!("{id} = {{ set_state_controller_to = {tag} }}"));
    assert!(w.st.states[state].provinces.iter().filter(|&&p| w.st.is_land(p as usize)).all(|&p| w.controller[p as usize] == to));
}
fn unit(w: &mut World, owner: u16, at: u32, manual: bool) -> u32 {
    let mut d = aoww_core::testkit::equipment::new_division(w, CountryId(owner), at, DivisionKind::Infantry, 0);
    let id = d.id;
    d.strength = FULL;
    d.org = FULL;
    d.army = NONE;
    d.manual = manual;
    w.divisions.push(d);
    crate::sim::equipment_inventory::reconcile_named_divisions(w);
    crate::sim::equipment_readiness::reconcile_equipment_deficits(w);
    id
}
fn setup_roles(w: &mut World, c: u16, h: u16, t: u16, e: u16) {
    w.session.human_country = None;
    w.training_state.recruit_manual.fill(true);
    w.production.build_manual.fill(true);
    w.production.production_manual.fill(true);
    w.focus.manual.fill(true);
    w.research.tech_manual.fill(true);
    for flags in [
        &mut w.training_state.recruit_manual,
        &mut w.production.build_manual,
        &mut w.production.production_manual,
        &mut w.focus.manual,
        &mut w.research.tech_manual,
    ] {
        flags[c as usize] = false;
    }
    for owner in [c, h, t] {
        w.diplomacy.factions.leader[owner as usize] = Some(h);
    }
    assert!(
        crate::sim::world_autonomy::is_ally(w, c, h)
            && crate::sim::world_autonomy::is_ally(w, h, t)
            && !crate::sim::world_autonomy::is_ally(w, c, e)
    );
    w.wars.declare(c, e);
    assert!(w.wars.at_war(c, e));
    for owner in [c, h, t] {
        w.equipment.train_stockpiles[owner as usize] = 10000;
    }
    w.pools.convoys[c as usize] = w.pools.convoys[c as usize].max(10000);
    assert_eq!(w.day, 0, "use the ordinary initial planning day, never rewrite a timer");
}
#[cfg(feature = "real-data-tests")]
fn path(w: &World, from: u32, to: u32, owners: &[u16]) -> Vec<u32> {
    let mut previous = vec![u32::MAX; w.controller.len()];
    let mut queue = VecDeque::from([from]);
    previous[from as usize] = from;
    while let Some(p) = queue.pop_front() {
        if p == to {
            break;
        }
        for &q in w.st.map.neighbors(p as usize) {
            if w.st.is_land(q as usize) && owners.contains(&w.controller[q as usize].raw()) && previous[q as usize] == u32::MAX {
                previous[q as usize] = p;
                queue.push_back(q);
            }
        }
    }
    assert_ne!(previous[to as usize], u32::MAX, "fixture needs a real allied land/rail corridor");
    let mut result = vec![to];
    while *result.last().unwrap() != from {
        result.push(previous[*result.last().unwrap() as usize]);
    }
    result.reverse();
    result
}
fn fund(case: &mut Scenario) {
    let w = &mut case.w;
    refresh_infra(w);
    refresh_supply_demand(w);
    prepare_sea_supply(w);
    aoww_core::testkit::scenarios::supply(w);
    assert!(ai_naval_land_component(w, case.h, case.target)[case.target as usize]);
    assert!(!ai_naval_land_component(w, case.h, case.target)[case.other as usize], "holder theatres must really be disconnected");
    assert!(!crate::sim::trade::land_connected_cached(w, case.c, case.h), "the user must really require sea supply");
    assert_eq!(w.logistics.rail_connected[case.target as usize], RAIL_LAND, "controller reaches its port by actual allied rails");
    assert!(allied_port_allowances(w).get(&(case.c, case.target)).copied().unwrap_or(0) > 0);
    assert!(
        sea_supply_deliveries(w).iter().any(|&(c, p, n)| c == case.c && p == case.target && n > 0),
        "funded target must come from actual sea supply, not a parameter"
    );
    assert!(
        w.logistics.supply_ratio[case.source as usize] >= 800 && w.logistics.supply_ratio[case.target as usize] >= 800,
        "both real ports need sufficient actual supply"
    );
}
fn synthetic() -> Scenario {
    let mut data = crate::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC", "DDD"], 2, 2);
    data.states.retain(|s| ((s.provinces[0] - 1) % 18) != 3);
    for state in &mut data.states {
        let x = (state.provinces[0] - 1) % 18;
        let owner = match x {
            0 => 0,
            6 | 12 => 1,
            9 => 2,
            15 => 3,
            _ => panic!("unexpected state column"),
        };
        state.owner = Some(owner);
        state.cores = vec![owner];
        state.undated_core_order = Some(vec![owner]);
    }
    let mut map = crate::testkit::grid_map(18, 7, 1);
    for y in 0..6 {
        for x in 3..6 {
            let p = 1 + y * 18 + x;
            map.defs[p].kind = crate::map::ProvKind::Sea;
            map.defs[p].terrain = "ocean".into();
        }
    }
    let sea: Vec<_> = map.defs.iter().map(|d| d.kind == crate::map::ProvKind::Sea).collect();
    for p in 1..map.defs.len() {
        map.defs[p].coastal = !sea[p] && map.neighbors(p).iter().any(|&q| sea[q as usize]);
    }
    let mut w = crate::sim::new_world(Arc::new(map), &data, WarMode::None, 1.0);
    w.divisions.clear();
    crate::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    crate::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.naval.fleet_registry.fleets.clear();
    w.air.wings.clear();
    crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.air.air_service.aircraft_service = Default::default();
    setup_roles(&mut w, 0, 1, 2, 3);
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases.fill(0);
    st.hub.fill(false);
    st.naval_base_provinces = vec![91, 97, 103];
    for p in [91, 97, 103] {
        st.naval_bases[p] = 5;
    }
    let d = Arc::make_mut(&mut st.defines);
    d.supply_base_mult = 0.0;
    d.capital_supply_base = 1000.0;
    d.capital_initial_supply_flow = 1000.0;
    d.capital_supply_civilian_factories = 0.0;
    d.capital_supply_military_factories = 0.0;
    d.capital_supply_dockyards = 0.0;
    d.railway_base_flow = 1000.0;
    d.railway_flow_per_level = 0.0;
    d.naval_base_flow = 1000.0;
    d.naval_flow_per_level = 0.0;
    d.supply_convoy_factor = 0.25;
    d.naval_invasion_prepare_days = 0;
    for _ in 0..12 {
        unit(&mut w, 0, 91, false);
    }
    unit(&mut w, 0, 97, true);
    unit(&mut w, 1, 103, true);
    for _ in 0..4 {
        unit(&mut w, 3, 106, true);
    }
    assert!(crate::sim::supply::railway::raise_railway_path(&mut w, &[1, 19, 37, 55, 73, 91], 1));
    assert!(crate::sim::supply::railway::raise_railway_path(&mut w, &[7, 25, 43, 61, 79, 97, 98, 99, 100, 101, 102, 103], 1));
    let mut case = Scenario { w, c: 0, h: 1, source: 91, other: 97, target: 103 };
    fund(&mut case);
    case
}
fn not_target(case: &mut Scenario) {
    fund(case);
    let theatre = ai_naval_land_component(&case.w, case.h, case.target);
    assert!(
        !case.w.divisions.iter().any(|d| d.owner == case.c
            && d.strength > 0
            && !crate::sim::naval_invasion::division_at_sea(&case.w, d.id)
            && theatre[d.loc as usize]),
        "negative premise: no eligible own land presence"
    );
    assert!(
        case.w.divisions.iter().any(|d| d.owner == case.h && d.strength > 0 && theatre[d.loc as usize]),
        "the ally itself must have a real unit here, exposing the old friendly-count bypass"
    );
    ai_naval_invasions(&mut case.w);
    assert!(
        !case.w.naval.invasions.iter().any(|p| p.owner == case.c && p.target == case.target),
        "this ally theatre has no eligible own presence; unrelated legal objectives are allowed"
    );
    assert!(!case.w.naval.ai_naval_staging.iter().any(|r| r.owner == case.c && r.target == case.target));
}
fn checkpoint(w: &World, label: &str) -> World {
    let file = std::env::temp_dir().join(format!("allied-presence-{label}-{}.aoww", std::process::id()));
    let before = crate::testkit::world_bytes(w);
    crate::sim::save_state::save_to(w, &file).expect("legal scenario must write complete Header");
    let file_before = std::fs::read(&file).unwrap();
    let mut loaded = w.clone();
    crate::sim::save_state::load_from(&mut loaded, &file).expect("complete reader must accept scenario; never relax validation");
    crate::sim::save_state::save_to(&loaded, &file).unwrap();
    let file_after = std::fs::read(&file).unwrap();
    assert!(file_before == file_after, "complete Header file bytes differ: before={} after={}", file_before.len(), file_after.len());
    std::fs::remove_file(file).unwrap();
    assert_eq!(
        format!("{:?}", aoww_core::testkit::steps::save_header(w)),
        format!("{:?}", aoww_core::testkit::steps::save_header(&loaded))
    );
    assert!(before == crate::testkit::world_bytes(&loaded), "complete persisted bytes changed after Header roundtrip");
    loaded
}
#[test]
fn allied_presence_requires_own_alive_land_unit_despite_real_funded_port() {
    let base = synthetic();
    let mut absent = base.clone();
    not_target(&mut absent);
    let mut dead = base.clone();
    let id = unit(&mut dead.w, dead.c, dead.target, true);
    dead.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = 0;
    not_target(&mut dead);
    let mut sailing = base.clone();
    let id = unit(&mut sailing.w, sailing.c, sailing.target, true);
    // Real public transport command leaves the departure location in the theatre, but the ID is at sea.
    Arc::make_mut(&mut sailing.w.st);
    crate::testkit::route::seed_route_control(&mut sailing.w, sailing.c, &[sailing.target], sailing.source);
    let _ = crate::sim::world_commands::apply_commands(
        &mut sailing.w,
        &[Command::NavalInvasion(crate::sim::NavalInvasionCommand::CreateNavalInvasion {
            owner: CountryId(sailing.c),
            target: sailing.source,
            divisions: vec![id],
        })],
    );
    let plan = sailing
        .w
        .naval
        .invasions
        .iter()
        .find(|p| p.owner == sailing.c && p.divisions == vec![id])
        .expect("real transport must be admitted")
        .id;
    let _ = crate::sim::world_commands::apply_commands(
        &mut sailing.w,
        &[Command::NavalInvasion(crate::sim::NavalInvasionCommand::ExecuteNavalInvasion { owner: CountryId(sailing.c), plan })],
    );
    assert!(crate::sim::naval_invasion::division_at_sea(&sailing.w, id));
    assert_eq!(sailing.w.divisions.iter().find(|d| d.id == id).unwrap().loc, sailing.target);
    not_target(&mut sailing);
}
#[test]
fn allied_presence_real_ai_plan_voyage_and_header_continue_one_eight() {
    let mut case = synthetic();
    unit(&mut case.w, case.c, case.target, true);
    fund(&mut case);
    Arc::make_mut(&mut case.w.st);
    crate::testkit::route::seed_route_control(&mut case.w, case.c, &[case.source], case.target);
    ai_naval_invasions(&mut case.w);
    let plan = case
        .w
        .naval
        .invasions
        .iter()
        .find(|p| p.owner == case.c && p.target == case.target)
        .expect("eligible own presence must allow a real AI plan")
        .clone();
    assert!(!plan.divisions.is_empty());
    let loaded = checkpoint(&case.w, "synthetic-plan");
    let target = case.target;
    let owner = case.c;
    let run = |mut w: World, workers| {
        rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap().install(|| {
            ai_naval_invasions(&mut w);
            assert!(
                plan.divisions.iter().all(|&id| w
                    .logistics
                    .transit
                    .sailings
                    .iter()
                    .any(|s| s.division == id && s.target == target && s.owner == owner))
            );
            let arrival =
                w.logistics.transit.sailings.iter().filter(|s| plan.divisions.contains(&s.division)).map(|s| s.arrive_day).max().unwrap();
            for _ in 0..arrival + 2 {
                crate::sim::world_day::step_day(&mut w);
                if plan.divisions.iter().all(|id| !crate::sim::naval_invasion::division_at_sea(&w, *id)) {
                    break;
                }
            }
            assert!(
                plan.divisions.iter().all(|id| w.divisions.iter().any(|d| d.id == *id && d.loc == target)
                    && !crate::sim::naval_invasion::division_at_sea(&w, *id)),
                "real friendly arrival must land at the ally port"
            );
            crate::testkit::world_bytes(&w)
        })
    };
    assert!(run(case.w.clone(), 1) == run(loaded, 8), "Header-loaded AI continuation differs across1/8 workers");
}
#[cfg(feature = "real-data-tests")]
fn state_neighbors(w: &World, state: usize) -> BTreeSet<usize> {
    w.st.states[state]
        .provinces
        .iter()
        .flat_map(|&p| w.st.map.neighbors(p as usize).iter().copied())
        .filter(|&p| w.st.is_land(p as usize))
        .map(|p| w.st.state_for_province[p as usize].index())
        .filter(|&s| s != state && s < w.st.states.len())
        .collect()
}
#[test]
#[cfg(feature = "real-data-tests")]
fn allied_presence_native_corridor_real_supply_and_ai_header_witness() {
    let (mut w, _) = crate::testkit::real_world(WarMode::None).expect("native world required");
    let (c, h, t, e) = (w.st.tag_lookup["USA"], w.st.tag_lookup["ENG"], w.st.tag_lookup["FRA"], w.st.tag_lookup["GER"]);
    setup_roles(&mut w, c, h, t, e);
    let capital_state = w.st.state_for_province[w.capital[h as usize].index()].index();
    let original_home = ai_naval_land_component(&w, h, w.capital[h as usize].raw());
    let choice = crate::sim::logistics_runtime::naval_base_provinces(&w)
        .into_iter()
        .filter(|&p| w.controller[p as usize] == h && original_home[p as usize] && port_capacity100(&w, p) > 0)
        .find_map(|p| {
            let s = w.st.state_for_province[p as usize].index();
            if s == capital_state {
                return None;
            }
            let neighbors = state_neighbors(&w, s);
            if neighbors.len() < 2 || neighbors.contains(&capital_state) {
                return None;
            }
            neighbors
                .iter()
                .copied()
                .find(|&enemy_state| !state_neighbors(&w, enemy_state).contains(&capital_state))
                .map(|enemy_state| (p, s, enemy_state, neighbors))
        })
        .expect("native UK port state needs a noncapital allied corridor and distinct enemy border; no fake funding fallback");
    let (target, target_state, enemy_state, neighbors) = choice;
    let mut corridor = neighbors;
    corridor.remove(&enemy_state);
    corridor.extend(state_neighbors(&w, enemy_state));
    corridor.remove(&target_state);
    corridor.remove(&enemy_state);
    assert!(!corridor.contains(&capital_state));
    for state in corridor {
        controller(&mut w, state, t);
    }
    controller(&mut w, enemy_state, e);
    let enemy = w.st.states[target_state]
        .provinces
        .iter()
        .flat_map(|&p| w.st.map.neighbors(p as usize).iter().copied())
        .find(|&p| w.st.is_land(p as usize) && w.controller[p as usize] == e)
        .unwrap();
    let home = ai_naval_land_component(&w, c, w.capital[c as usize].raw());
    // Place NEW ready divisions at the shortest actual allowed embarkation route, not the largest port.
    // The planner compares real route distance after selecting a target; it may otherwise stage
    // our ready divisions to another port. Existing divisions are never moved by this fixture.
    let source = crate::sim::logistics_runtime::naval_base_provinces(&w)
        .into_iter()
        .filter(|&p| w.controller[p as usize] == c && port_capacity100(&w, p) > 0 && home[p as usize])
        .filter_map(|p| {
            let route = crate::sea_route::find_each_with(&w.st.map, &[p], &[target], |a, b| sea_edge_allowed(&w, CountryId(c), a, b, true))
                .pop()
                .flatten()?;
            if route
                .provinces
                .iter()
                .skip(1)
                .take(route.provinces.len().saturating_sub(2))
                .any(|&q| w.st.prov_sea_zone.get(q as usize).is_none_or(|&z| (z as usize) >= w.st.num_sea_zones))
            {
                return None;
            }
            Some((route.distance_m, p))
        })
        .min()
        .map(|(_, p)| p)
        .expect("native USA home port needs a real allowed route with valid sea zones to the ally target");
    let cpath = path(&w, w.capital[c as usize].raw(), source, &[c]);
    let hpath = path(&w, w.capital[h as usize].raw(), target, &[h, t]);
    assert!(
        (cpath.len() < 2 || crate::sim::supply::railway::raise_railway_path(&mut w, &cpath, 1))
            && crate::sim::supply::railway::raise_railway_path(&mut w, &hpath, 1)
    );
    let other = w.capital[h as usize];
    // Keep existing native field strength/reserves, but only two fresh ready units compete for embarkation.
    // Real supply must sustain them; native defines and port levels remain unchanged.
    for d in w.divisions.iter_mut().filter(|d| d.owner == c) {
        d.manual = true;
    }
    assert!(w.divisions.iter().filter(|d| d.owner == c && d.strength > 0 && home[d.loc as usize]).count() >= 8);
    for _ in 0..2 {
        unit(&mut w, c, source, false);
    }
    unit(&mut w, c, other.raw(), true);
    unit(&mut w, h, target, true);
    let theatre = ai_naval_land_component(&w, h, target);
    let friendly = w
        .divisions
        .iter()
        .filter(|d| {
            d.strength > 0 && theatre[d.loc as usize] && (d.owner == c || crate::sim::world_autonomy::is_ally(&w, c, d.owner.raw()))
        })
        .count();
    for _ in 0..friendly + 4 {
        unit(&mut w, e, enemy, true);
    }
    let mut base = Scenario { w, c, h, source, other: other.raw(), target };
    fund(&mut base);
    checkpoint(&base.w, "native-seed");

    // On day zero the original US roster is still recovering. Even with a
    // living unit in the supplied theatre, national policy vetoes a new plan.
    let mut recovering = base.clone();
    unit(&mut recovering.w, c, target, true);
    fund(&mut recovering);
    let funded =
        sea_supply_deliveries(&recovering.w).into_iter().filter(|&(_, _, n)| n > 0).map(|(owner, port, _)| (owner, port)).collect();
    let objective = ai_naval_objective_with_funding(&recovering.w, c, &home, 2, &funded).unwrap();
    assert_eq!((objective.target, objective.port), (target, source));
    ai_naval_invasions(&mut recovering.w);
    assert!(!recovering.w.naval.invasions.iter().any(|p| p.owner == c));
    assert!(!recovering.w.naval.ai_naval_staging.iter().any(|r| r.owner == c));

    // Isolate allied presence under the same ready home roster in the
    // absent, dead and present cases. Raise only existing manual reserves
    // to the national 50% floor. They stay below embarkation strength.
    let owner = |d: &&crate::sim::Division| d.owner == c && d.strength > 0;
    let count = base.w.divisions.iter().filter(owner).count();
    let fit = base
        .w
        .divisions
        .iter()
        .filter(owner)
        .filter(|d| d.strength >= FULL / 2 && d.org >= FULL / 2 && i32::from(d.supply_lack) < FULL / 2)
        .count();
    assert!(fit * 2 < count);
    let mut missing = count.div_ceil(2) - fit;
    for d in &mut base.w.divisions {
        if missing == 0 {
            break;
        }
        if d.owner == c
            && d.manual
            && home[d.loc as usize]
            && d.strength > 0
            && d.strength < FULL / 2
            && d.org >= FULL / 2
            && i32::from(d.supply_lack) < FULL / 2
        {
            d.strength = FULL / 2;
            missing -= 1;
        }
    }
    assert_eq!(missing, 0, "native roster must have enough manual reserves at home");
    crate::sim::equipment_inventory::reconcile_named_divisions(&mut base.w);
    crate::sim::equipment_readiness::reconcile_equipment_deficits(&mut base.w);
    let mut absent = base.clone();
    not_target(&mut absent);
    let mut dead = base.clone();
    let id = unit(&mut dead.w, c, target, true);
    dead.w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = 0;
    not_target(&mut dead);
    let mut positive = base;
    unit(&mut positive.w, c, target, true);
    fund(&mut positive);
    // Keep the exact pre-dispatch input; diagnose only a failure, without changing its admission.
    let before_ai = positive.w.clone();
    ai_naval_invasions(&mut positive.w);
    if !positive.w.naval.invasions.iter().any(|p| p.owner == c && p.target == target) {
        let w = &before_ai;
        let home = ai_naval_land_component(w, c, w.capital[c as usize].raw());
        let field = w.divisions.iter().filter(|d| d.owner == c && d.strength > 0 && home[d.loc as usize]).count();
        let land_war = (0..w.st.n_countries as u16).any(|e| w.wars.at_war(c, e) && land_contact(w, c, e));
        let reserve = if land_war { field.saturating_mul(3) / 4 } else { field / 2 };
        let assigned = w.naval.invasions.iter().filter(|p| p.owner == c).map(|p| p.divisions.len() as u64).sum::<u64>()
            + w.logistics.transit.sailings.iter().filter(|s| s.owner == c).count() as u64;
        let cap = (crate::sim::naval_invasion::naval_invasion_division_cap(w, CountryId(c)) as usize)
            .min(field.saturating_sub(reserve.max(4)))
            .min(crate::sim::naval_invasion::naval_invasion_capacity(w, CountryId(c)).saturating_sub(assigned).min(usize::MAX as u64)
                as usize);
        let funded =
            sea_supply_deliveries(w).into_iter().filter(|&(_, _, n)| n > 0).map(|(owner, port, _)| (owner, port)).collect::<BTreeSet<_>>();
        let objective = ai_naval_objective_with_funding(w, c, &home, cap, &funded);
        let port = objective.as_ref().map_or(source, |o| o.port);
        let ready = w
            .divisions
            .iter()
            .filter(|d| ai_naval_division_free(w, c, d, &home) && d.loc == port && d.next == NO_HOP)
            .map(|d| d.id)
            .collect::<Vec<_>>();
        let limit = objective.as_ref().map_or(cap, |o| o.limit);
        let ids = ready.iter().copied().take(limit).collect::<Vec<_>>();
        let creation = crate::sim::naval_invasion::validate_naval_invasion_creation(w, CountryId(c), target, &ids).map(|ids| ids.len());
        let route = crate::sea_route::find_each_with(&w.st.map, &[source], &[target], |a, b| sea_edge_allowed(w, CountryId(c), a, b, true))
            .pop()
            .flatten();
        let route_summary = route.as_ref().map(|r| {
            (
                r.distance_m,
                r.provinces.len(),
                r.provinces
                    .iter()
                    .skip(1)
                    .take(r.provinces.len().saturating_sub(2))
                    .all(|&p| w.st.prov_sea_zone.get(p as usize).is_some_and(|&z| (z as usize) < w.st.num_sea_zones)),
            )
        });
        let at_sea = w.logistics.transit.sailings.iter().map(|s| s.division).collect::<BTreeSet<_>>();
        let shortfall = ai_allied_theatre_shortfall(w, c, CountryId(h), target, &at_sea);
        let plans = positive
            .w
            .naval
            .invasions
            .iter()
            .filter(|p| p.owner == c)
            .take(8)
            .map(|p| (p.id, p.target, p.divisions.len()))
            .collect::<Vec<_>>();
        let staged = positive
            .w
            .naval
            .ai_naval_staging
            .iter()
            .filter(|r| r.owner == c)
            .take(8)
            .map(|r| (r.division, r.port, r.target))
            .collect::<Vec<_>>();
        panic!(
            "native positive premise must reach actual AI producer, not just shortfall helper; day={} alive={} war={} managed={} legacy_naval={} field={field} land_war={land_war} reserve={reserve} cap={cap} plan_cap={} total_capacity={} assigned={assigned} free_convoys={} source={source} target={target} funded={} source_supply={} target_supply={} shortfall={shortfall} objective={objective:?} selected_port={port} ready_count={} creation={creation:?} physical_route={route_summary:?} after_plans_first8={plans:?} after_staged_first8={staged:?}",
            w.day,
            w.alive[c as usize],
            w.wars.any(c),
            player_managed(w, c as usize),
            w.st.ai_legacy[c as usize] & ai_rules::NAVAL,
            crate::sim::naval_invasion::naval_invasion_plan_cap(w, CountryId(c)),
            crate::sim::naval_invasion::naval_invasion_capacity(w, CountryId(c)),
            crate::sim::naval_invasion::naval_invasion_free_convoys(w, CountryId(c)),
            funded.contains(&(c, target)),
            w.logistics.supply_ratio[source as usize],
            w.logistics.supply_ratio[target as usize],
            ready.len()
        );
    }
    let loaded = checkpoint(&positive.w, "native-ai-plan");
    let run = |mut w: World, n| {
        rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap().install(|| {
            ai_naval_invasions(&mut w);
            crate::testkit::world_bytes(&w)
        })
    };
    assert!(run(positive.w, 1) == run(loaded, 8), "native actual AI/header continuation differs1/8");
}
