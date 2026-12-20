//! CAS against anti-air, engine rules (docs/air.md#cas-aa-curve, docs/air.md#cas-loss-model):
//! the damage reduction curve, shoot-downs and the window accounting.
use aoww_core::sim::DivProfile;
use aoww_core::sim::Division;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NO_SLOT;
use aoww_core::sim::NONE;
use aoww_core::sim::TemplateCombat;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_sim_land::combat;
use aoww_sim_land::combat::View;
use aoww_sim_land::combat::cas::CasRequest;
use aoww_sim_land::combat::cas::CasSource;
use aoww_sim_land::combat::cas::settle_cas_requests_with_aa;
use aoww_sim_naval_air::air_operations;
use std::collections::BTreeMap;
use std::sync::Arc;

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "{a} != {b}");
}
// grid_data deliberately has no equipment catalog, so its cached template
// profiles are None. These explicit numbers isolate CAS admission/consumption.
fn synthetic_infantry_combat() -> TemplateCombat {
    TemplateCombat {
        profile: DivProfile::fallback(DivisionKind::Infantry),
        attack: 100,
        defense: 100,
        armor: 0,
        piercing: 0,
        anti_air_attack: 0.0,
        terrain_attack: [0; 8],
        terrain_defense: [0; 8],
        terrain_movement: [0.0; 8],
        amphibious_attack: 0.0,
        amphibious_defense: 0.0,
        special: Default::default(),
        support: Default::default(),
        morale: 0.3,
        entrenchment: 0.0,
        speed_factor: 1.0,
        initiative: 0.0,
        suppression: 0.0,
        reliability: 1.0,
        is_special_forces: false,
        is_marine: false,
    }
}
fn request(p: u32, owner: u16, width: f32, aa: f32) -> CasRequest {
    CasRequest {
        province: p,
        owner,
        battle_side: 0,
        enemy_width: width,
        target_index: p as usize,
        target_hp: 100.0,
        target_org: 100.0,
        payload_factor: 1.0,
        enemy_anti_air: aa,
        aa_countries: Vec::new(),
        str_factor: 1.0,
        org_factor: 1.0,
    }
}
fn source(owner: u16, wing: u32, n: f64, hour: u32) -> CasSource {
    CasSource {
        owner,
        wing,
        model: None,
        planes: n,
        window_hour: hour,
        kind: EquipmentType::Cas,
        targets: [(1, (1.0, 2.0)), (2, (1.0, 2.0))].into(),
        anonymous: 0.6,
        donors: vec![((owner + 1) % 2, 0.4)],
    }
}

#[test]
fn cas_define_namespaces_and_strict_loader() {
    let sections = std::collections::HashMap::from([
        (
            "NMILITARY".into(),
            [
                ("ANTI_AIR_TARGETTING_TO_CHANCE".into(), "0.07".into()),
                ("ANTI_AIR_ATTACK_TO_AMOUNT".into(), "0.005".into()),
                ("ANTI_AIR_ATTACK_TO_DAMAGE_REDUCTION_FACTOR".into(), "999".into()),
            ]
            .into(),
        ),
        (
            "NAIR".into(),
            [
                ("ANTI_AIR_ATTACK_TO_DAMAGE_REDUCTION_FACTOR".into(), "2.5".into()),
                ("ANTI_AIR_MAXIMUM_DAMAGE_REDUCTION_FACTOR".into(), "0.75".into()),
                ("ANTI_AIR_TARGETTING_TO_CHANCE".into(), "999".into()),
            ]
            .into(),
        ),
        (
            "NNAVY".into(),
            [("ANTI_AIR_TARGETTING_TO_CHANCE".into(), "0.2".into()), ("ANTI_AIR_ATTACK_TO_AMOUNT".into(), "0.01".into())].into(),
        ),
    ]);
    let r = aoww_core::defines::from_sections(&sections).unwrap().bombing;
    assert_eq!(
        (r.cas_aa_target_chance, r.cas_aa_attack_amount, r.cas_aa_reduction_factor, r.cas_aa_max_reduction),
        (0.07, 0.005, 2.5, 0.75)
    );
    for (namespace, key) in [
        ("NMILITARY", "ANTI_AIR_TARGETTING_TO_CHANCE"),
        ("NMILITARY", "ANTI_AIR_ATTACK_TO_AMOUNT"),
        ("NAIR", "ANTI_AIR_ATTACK_TO_DAMAGE_REDUCTION_FACTOR"),
        ("NAIR", "ANTI_AIR_MAXIMUM_DAMAGE_REDUCTION_FACTOR"),
        ("NAIR", "AIR_COMBAT_FINAL_DAMAGE_SCALE"),
        ("NAIR", "AIR_COMBAT_FINAL_DAMAGE_PLANES"),
        ("NAIR", "AIR_COMBAT_FINAL_DAMAGE_PLANES_FACTOR"),
    ] {
        for raw in ["invalid", "NaN", "inf", "-1"] {
            let bad = std::collections::HashMap::from([(namespace.into(), [(key.into(), raw.into())].into())]);
            assert!(aoww_core::defines::from_sections(&bad).is_err(), "{namespace}.{key}={raw}");
        }
    }
    for (namespace, key) in [("NMILITARY", "ANTI_AIR_TARGETTING_TO_CHANCE"), ("NAIR", "ANTI_AIR_MAXIMUM_DAMAGE_REDUCTION_FACTOR")] {
        let bad = std::collections::HashMap::from([(namespace.into(), [(key.into(), "1.01".into())].into())]);
        assert!(aoww_core::defines::from_sections(&bad).is_err());
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native 1.19.3 defines")]
fn cas_parameters_are_read_from_the_defines() {
    let dir = aoww_core::testkit::game_dir().expect("installed game required");
    let defines_dir = dir.join("common/defines");
    let sections = aoww_core::defines::read_sections(&defines_dir);
    assert_eq!(sections["NMILITARY"]["ANTI_AIR_TARGETTING_TO_CHANCE"].parse::<f32>().unwrap(), 0.07);
    assert_eq!(sections["NMILITARY"]["ANTI_AIR_ATTACK_TO_AMOUNT"].parse::<f32>().unwrap(), 0.005);
    assert_eq!(sections["NNAVY"]["ANTI_AIR_TARGETTING_TO_CHANCE"].parse::<f32>().unwrap(), 0.2);
    assert_eq!(sections["NNAVY"]["ANTI_AIR_ATTACK_TO_AMOUNT"].parse::<f32>().unwrap(), 0.01);
    let rules = aoww_core::defines::load(&defines_dir).unwrap().bombing;
    assert_eq!(
        (rules.cas_aa_target_chance, rules.cas_aa_attack_amount, rules.cas_aa_reduction_factor, rules.cas_aa_max_reduction),
        (0.07, 0.005, 2.5, 0.75)
    );
}

#[test]
fn cas_aa_curve_and_cas_loss_coefficients_stay_separate() {
    let df = aoww_core::defines::Defines::default();
    let mut previous = 0.0;
    for (aa, expected) in [(0.0, 0.0), (5.0, 0.032952), (15.0, 0.159462), (30.0, 0.39033), (50.0, 0.677441), (55.0, 0.740442), (70.0, 0.75)]
    {
        let actual = df.cas_aa_damage_reduction(aa);
        assert!(actual >= previous && actual <= 0.75);
        previous = actual;
        near(actual as f64, expected);
    }
    let mut custom = df.clone();
    custom.bombing.cas_aa_reduction_factor = 1.25;
    custom.bombing.cas_aa_target_chance = 0.035;
    near(custom.cas_aa_damage_reduction(30.0) as f64, df.cas_aa_damage_reduction(30.0) as f64 * 0.5);
    custom.bombing.cas_aa_attack_amount = 0.01;
    let r = &custom.bombing;
    near(r.cas_aa_loss_fraction(30.0), 0.035f32 as f64 * 30.0 * 0.01f32 as f64 * 0.5);
    let mut requests = vec![request(1, 0, 100.0, 30.0)];
    requests[0].payload_factor = 1.0 - custom.cas_aa_damage_reduction(30.0);
    let (damage, exposure) = settle_cas_requests_with_aa(&[source(0, 7, 20.0, 24)], &mut requests, r, 24);
    let payload = 40.0 * requests[0].payload_factor;
    near(damage[0].hp, r.cas_damage(payload).0 as f64);
    near(exposure[0].expected, 20.0 * r.cas_aa_loss_fraction(30.0));
}

#[test]
fn cas_shared_window_conserves_allocations_exposure_and_source_isolation() {
    let r = aoww_core::defines::BombingRules::default();
    let mut sources = vec![source(0, 7, 120.0, 24), source(1, 8, 60.0, 24), source(0, 9, 1000.0, 23)];
    let mut requests = vec![request(2, 0, 30.0, 30.0), request(1, 1, 20.0, 50.0), request(1, 0, 30.0, 15.0)];
    requests[1].battle_side = 1; // Opposing frontage has a separate width budget.
    let run = |s: &[CasSource], q: &mut Vec<CasRequest>| {
        let (damage, exposure) = settle_cas_requests_with_aa(s, q, &r, 24);
        let rows = damage
            .iter()
            .map(|d| ((d.owner, d.province), (d.planes, d.str_micro, d.org_micro, d.allocated.iter().map(|a| a.planes).sum::<f64>())))
            .collect::<BTreeMap<_, _>>();
        let mut totals = BTreeMap::<(u16, u32), (f64, f64)>::new();
        for e in exposure {
            let t = totals.entry((e.owner, e.wing)).or_default();
            t.0 += e.planes;
            t.1 += e.expected;
        }
        for d in damage {
            for a in d.allocated {
                near(a.anonymous + a.donors.iter().map(|r| r.1).sum::<f64>(), a.planes);
            }
        }
        (rows, totals)
    };
    let first = run(&sources, &mut requests);
    near(first.0[&(0, 1)].3 + first.0[&(0, 2)].3, 120.0);
    near(first.0[&(1, 1)].3, 60.0);
    near(first.1[&(0, 7)].0, 120.0);
    near(first.1[&(1, 8)].0, 60.0);
    assert!(!first.1.contains_key(&(0, 9)));
    sources.reverse();
    requests.reverse();
    assert_eq!(run(&sources, &mut requests), first);
    let (damage, exposure) = settle_cas_requests_with_aa(&sources, &mut requests, &r, 25);
    assert!(damage.is_empty() && exposure.is_empty(), "a different hour cannot refill either damage or AA exposure");
}

fn battle_requests(w: &World, p: usize, protection: &[(u32, Option<f64>)]) -> Vec<CasRequest> {
    let n = w.st.map.num_provinces();
    let nc = w.st.n_countries;
    let zero_n = vec![0; n];
    let zero_u8 = vec![0; n];
    let zero_c = vec![0; nc];
    let weather = vec![WeatherCondition::Clear; n];
    let v = View {
        st: &w.st,
        wars: &w.wars,
        controller: &w.controller,
        prov_def: &zero_n,
        soft_attack: &w.research.tech_soft_attack,
        defense: &w.research.tech_defense,
        cas: &zero_c,
        weather: &weather,
        land_forts: &zero_u8,
        coastal_forts: &zero_u8,
        prov_entrench: &zero_u8,
        zone_air_superiority: &[],
        air_wings: &[],
    };
    let mut start = vec![0; n + 1];
    let mut list = vec![0; w.divisions.len()];
    let mut fill = vec![0; n + 1];
    combat::index_divisions(&w.divisions, &mut start, &mut list, &mut fill);
    let mut org = vec![0; w.divisions.len()];
    let mut strength = org.clone();
    let requests = std::cell::RefCell::new(Vec::new());
    let named = aoww_core::testkit::scenarios::named_division_combat(w);
    let bt = combat::BattleView {
        peace_credit: None,
        intel_credit: None,
        targeted_combat: &[],
        active_ciphers: &[],
        paradrops: &[],
        day: 0,
        landings: &[],
        hour: 12,
        divisions: &w.divisions,
        div_start: &start,
        div_list: &list,
        tc: &w.countries.template_combat,
        named_combat: &named,
        orders: &w.combat.order_fields,
        dmg_org: aoww_core::testkit::scenarios::atomic_i32(&mut org),
        dmg_str: aoww_core::testkit::scenarios::atomic_i32(&mut strength),
        reserve: None,
        extras: combat::CombatExtras { cas_requests: Some(&requests), cas_damage_reduction: protection, ..Default::default() },
    };
    aoww_core::testkit::scenarios::battle_one(&v, &bt, p, 0);
    requests.into_inner()
}

#[test]
fn gameplay_four_cas_aa_battle_candidates_keep_coalition_reserve_country_weights() {
    let data = aoww_core::testkit::grid_data(18, 6, &["GER", "POL", "FRA"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    w.wars.declare(0, 1);
    w.wars.declare(0, 2);
    w.diplomacy.factions.leader[1] = Some(1);
    w.diplomacy.factions.leader[2] = Some(1);
    let p = (1..w.controller.len())
        .find(|&p| {
            w.controller[p] == 1
                && w.st.land[p]
                && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == 0 && w.st.land[q as usize])
        })
        .unwrap();
    let q = *w.st.map.neighbors(p).iter().find(|&&q| w.controller[q as usize] == 0 && w.st.land[q as usize]).unwrap();
    for (country, aa) in [(0, 0.0), (1, 10.0), (2, 30.0)] {
        let mut profile = synthetic_infantry_combat();
        profile.profile.width = 1000.0;
        profile.anti_air_attack = aa;
        w.countries.template_combat[country][0] = Some(profile);
    }
    w.divisions = vec![
        Division {
            id: 100,
            owner: aoww_types::CountryId(1),
            loc: p as u32,
            template_id: 0,
            strength: FULL,
            org: FULL,
            next: NO_HOP,
            order: NO_HOP,
            order_slot: NO_SLOT,
            front: aoww_types::CountryId(NONE),
            army: NONE,
            ..Default::default()
        },
        Division {
            id: 101,
            owner: aoww_types::CountryId(0),
            loc: q,
            template_id: 0,
            strength: FULL,
            org: FULL,
            next: p as u32,
            order: NO_HOP,
            order_slot: NO_SLOT,
            front: aoww_types::CountryId(NONE),
            army: NONE,
            ..Default::default()
        },
        Division {
            id: 102,
            owner: aoww_types::CountryId(2),
            loc: p as u32,
            template_id: 0,
            strength: FULL,
            org: FULL,
            next: NO_HOP,
            order: NO_HOP,
            order_slot: NO_SLOT,
            front: aoww_types::CountryId(NONE),
            army: NONE,
            ..Default::default()
        },
    ];
    let request = battle_requests(&w, p, &[]).into_iter().find(|r| r.owner == 0).unwrap();
    assert_eq!(request.enemy_anti_air, 20.0);
    assert_eq!(request.aa_countries, vec![(1, 10.0), (2, 30.0)]);
    let mut actual_source = source(0, 7, 20.0, 24);
    actual_source.targets = [(p as u32, (1.0, 2.0))].into();
    let (_, exposures) = settle_cas_requests_with_aa(&[actual_source], &mut vec![request], &w.st.defines.bombing, 24);
    assert_eq!(exposures.iter().map(|e| e.defender).collect::<Vec<_>>(), vec![1, 2]);
    near(exposures.iter().map(|e| e.planes).sum(), 20.0);
    near(exposures[1].expected, exposures[0].expected * 3.0);
}

#[test]
fn cas_actual_battle_reserve_aa_protects_without_new_width_and_unknown_retains_exposure() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.wars.declare(0, 1);
    let p = (1..w.controller.len())
        .find(|&p| {
            w.controller[p] == 1
                && w.st.land[p]
                && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == 0 && w.st.land[q as usize])
        })
        .unwrap();
    let q = *w.st.map.neighbors(p).iter().find(|&&q| w.controller[q as usize] == 0 && w.st.land[q as usize]).unwrap();
    w.countries.template_combat[0][0] = Some(synthetic_infantry_combat());
    let mut base = synthetic_infantry_combat();
    base.profile.width = 1000.0;
    base.anti_air_attack = 0.0;
    w.countries.template_combat[1][0] = Some(base);
    let mut reserve = base;
    reserve.anti_air_attack = 110.0;
    w.countries.template_combat[1].push(Some(reserve));
    w.divisions.clear();
    w.divisions.push(Division {
        id: 100,
        owner: aoww_types::CountryId(1),
        loc: p as u32,
        template_id: 0,
        strength: FULL,
        org: FULL,
        next: NO_HOP,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        ..Default::default()
    });
    w.divisions.push(Division {
        id: 101,
        owner: aoww_types::CountryId(0),
        loc: q,
        template_id: 0,
        strength: FULL,
        org: FULL,
        next: p as u32,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        ..Default::default()
    });
    let baseline = battle_requests(&w, p, &[]).into_iter().find(|r| r.owner == 0).unwrap();
    let defender = w.divisions[0];
    let reserve_template = (w.countries.template_combat[1].len() - 1) as u8;
    w.divisions.push(Division { id: 102, owner: aoww_types::CountryId(1), template_id: reserve_template, ..defender });
    let protected = battle_requests(&w, p, &[]).into_iter().find(|r| r.owner == 0).unwrap();
    assert_eq!(protected.target_index, baseline.target_index);
    assert_eq!(protected.enemy_width, baseline.enemy_width);
    // Engine curve (docs/air.md#cas-aa-curve): AA 55 reduces by 0.740442.
    let received = 1.0 - 0.740442;
    assert_eq!(protected.enemy_anti_air, 55.0);
    near(protected.payload_factor as f64, received);
    assert_eq!(protected.aa_countries, vec![(1, 110.0)], "real reserve AA retains its physical owner's identity");
    let rules = &w.st.defines.bombing;
    let mut actual_source = source(0, 7, 20.0, 24);
    actual_source.targets = [(p as u32, (1.0, 2.0))].into();
    let (full, _) = settle_cas_requests_with_aa(std::slice::from_ref(&actual_source), &mut vec![baseline], rules, 24);
    let (reduced, exposure) = settle_cas_requests_with_aa(std::slice::from_ref(&actual_source), &mut vec![protected], rules, 24);
    near(reduced[0].hp, full[0].hp * received);
    assert!((reduced[0].org_micro as f64 - full[0].org_micro as f64 * received).abs() <= 1.0);
    assert!((reduced[0].str_micro as f64 - full[0].str_micro as f64 * received).abs() <= 1.0);
    let unknown = battle_requests(&w, p, &[(100, None)]).into_iter().find(|r| r.owner == 0).unwrap();
    assert_eq!(unknown.payload_factor, 0.0);
    let (damage, unknown_exposure) = settle_cas_requests_with_aa(&[actual_source], &mut vec![unknown], rules, 24);
    assert!(damage.is_empty());
    assert_eq!(unknown_exposure.len(), exposure.len());
    near(unknown_exposure[0].planes, exposure[0].planes);
    near(unknown_exposure[0].expected, exposure[0].expected);
}

// Same physical provider and target in the queued and legacy adapters: the two
// consumers apply the same engine rule (docs/air.md#cas-loss-model).
fn battle_cas_adapter(
    w: &World,
    p: usize,
    protection: &[(u32, Option<f64>)],
    queued: bool,
    ability: aoww_core::sim::army_abilities::AbilityCombatModifiers,
    hour: u32,
) -> (Vec<i32>, Vec<i32>, Vec<CasRequest>) {
    let n = w.st.map.num_provinces();
    let nc = w.st.n_countries;
    let zero_n = vec![0; n];
    let zero_u8 = vec![0; n];
    let zero_c = vec![0; nc];
    let weather = vec![WeatherCondition::Clear; n];
    let mut forts = zero_u8.clone();
    forts[p] = 2;
    let support = BTreeMap::from([((p as u32, 0), (20.0, 40.0, 0.0))]);
    let abilities = [(100, ability)];
    let v = View {
        st: &w.st,
        wars: &w.wars,
        controller: &w.controller,
        prov_def: &zero_n,
        soft_attack: &w.research.tech_soft_attack,
        defense: &w.research.tech_defense,
        cas: &zero_c,
        weather: &weather,
        land_forts: &forts,
        coastal_forts: &zero_u8,
        prov_entrench: &zero_u8,
        zone_air_superiority: &[],
        air_wings: &[],
    };
    let mut start = vec![0; n + 1];
    let mut list = vec![0; w.divisions.len()];
    let mut fill = vec![0; n + 1];
    combat::index_divisions(&w.divisions, &mut start, &mut list, &mut fill);
    let mut org = vec![0; w.divisions.len()];
    let mut strength = org.clone();
    let requests = std::cell::RefCell::new(Vec::new());
    let named = aoww_core::testkit::scenarios::named_division_combat(w);
    let bt = combat::BattleView {
        peace_credit: None,
        intel_credit: None,
        targeted_combat: &[],
        active_ciphers: &[],
        paradrops: &[],
        day: 0,
        landings: &[],
        hour,
        divisions: &w.divisions,
        div_start: &start,
        div_list: &list,
        tc: &w.countries.template_combat,
        named_combat: &named,
        orders: &w.combat.order_fields,
        dmg_org: aoww_core::testkit::scenarios::atomic_i32(&mut org),
        dmg_str: aoww_core::testkit::scenarios::atomic_i32(&mut strength),
        reserve: None,
        extras: combat::CombatExtras {
            cas_requests: queued.then_some(&requests),
            cas_damage_reduction: protection,
            aircraft_support: Some(&support),
            ability_combat: &abilities,
            ..Default::default()
        },
    };
    aoww_core::testkit::scenarios::battle_one(&v, &bt, p, 0);
    (strength, org, requests.into_inner())
}

#[test]
fn cas_legacy_and_queued_share_protection_and_target_damage_factors() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.wars.declare(0, 1);
    let p = (1..w.controller.len())
        .find(|&p| {
            w.controller[p] == 1
                && w.st.land[p]
                && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == 0 && w.st.land[q as usize])
        })
        .unwrap();
    let q = *w.st.map.neighbors(p).iter().find(|&&q| w.controller[q as usize] == 0 && w.st.land[q as usize]).unwrap();
    w.countries.template_combat[0][0] = Some(synthetic_infantry_combat());
    let mut base = synthetic_infantry_combat();
    base.profile.width = 1000.0;
    base.anti_air_attack = 30.0;
    w.countries.template_combat[1][0] = Some(base);
    w.divisions.clear();
    w.divisions.push(Division {
        id: 100,
        owner: aoww_types::CountryId(1),
        loc: p as u32,
        template_id: 0,
        strength: FULL,
        org: FULL,
        next: NO_HOP,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        ..Default::default()
    });
    w.divisions.push(Division {
        id: 101,
        owner: aoww_types::CountryId(0),
        loc: q,
        template_id: 0,
        strength: FULL,
        org: FULL,
        next: p as u32,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        ..Default::default()
    });
    let rules = &w.st.defines.bombing;
    // The east-half grid province is locally dark at UTC 12. cas_window_sources
    // freezes that same night factor in its per-province payload; a hand-built
    // daytime provider would not represent the legacy branch's actual flight.
    for hour in [0, 12] {
        let dark = air_operations::is_night(&w.st.map, p, hour);
        assert_eq!(dark, hour == 12, "fixture covers both local daylight and darkness");
        let night = if dark { w.st.defines.air_cas_night_factor as f64 } else { 1.0 };
        let mut provider = source(0, 7, 20.0, hour);
        provider.targets = [(p as u32, (night, 2.0 * night))].into();
        for ability in [
            aoww_core::sim::army_abilities::AbilityCombatModifiers::default(),
            aoww_core::sim::army_abilities::AbilityCombatModifiers { str_damage: 0.5, org_damage: 0.25, ..Default::default() },
        ] {
            let unknown = battle_cas_adapter(&w, p, &[(100, None)], false, ability, hour);
            let mut unmitigated = None;
            for protection in [vec![], vec![(100, Some(0.0))], vec![(100, Some(0.4))], vec![(100, None)]] {
                let legacy = battle_cas_adapter(&w, p, &protection, false, ability, hour);
                let (mut strength, mut org, mut requests) = battle_cas_adapter(&w, p, &protection, true, ability, hour);
                let target = requests.iter().find(|r| r.owner == 0).unwrap();
                assert_eq!(target.target_index, 0);
                assert_eq!(target.enemy_anti_air, 30.0);
                near(target.str_factor as f64, (1.0 + ability.str_damage) as f64);
                near(target.org_factor as f64, (1.0 + ability.org_damage) as f64);
                let protected = protection.first().map_or(1.0, |r| r.1.map_or(0.0, |r| (1.0 - r).max(0.0) as f32));
                let fort = 1.0 - (2.0 * w.st.defines.cas_fort_mitigation as f32).min(w.st.defines.cas_fort_max_mitigation as f32) / 100.0;
                near(target.payload_factor as f64, (fort * protected * (1.0 - w.st.defines.cas_aa_damage_reduction(30.0))) as f64);
                let (hits, _) = settle_cas_requests_with_aa(std::slice::from_ref(&provider), &mut requests, rules, hour);
                for hit in hits {
                    strength[hit.target_index] += hit.str_micro;
                    org[hit.target_index] += hit.org_micro;
                }
                for i in 0..strength.len() {
                    assert!(
                        (legacy.0[i] - strength[i]).abs() <= 1,
                        "STR adapter mismatch: hour={hour} target={i} legacy={} queued={}",
                        legacy.0[i],
                        strength[i]
                    );
                    assert!(
                        (legacy.1[i] - org[i]).abs() <= 1,
                        "ORG adapter mismatch: hour={hour} target={i} legacy={} queued={}",
                        legacy.1[i],
                        org[i]
                    );
                }
                if protection.is_empty() {
                    unmitigated = Some((legacy.0.clone(), legacy.1.clone()));
                } else if protection[0].1 == Some(0.0) {
                    assert_eq!(unmitigated.as_ref().unwrap(), &(legacy.0.clone(), legacy.1.clone()));
                } else if protection[0].1 == Some(0.4) {
                    let full = unmitigated.as_ref().unwrap();
                    assert!(legacy.0[0] > unknown.0[0] && legacy.0[0] < full.0[0]);
                    assert!(legacy.1[0] > unknown.1[0] && legacy.1[0] < full.1[0]);
                } else {
                    assert_eq!((legacy.0, legacy.1), (unknown.0.clone(), unknown.1.clone()));
                }
            }
        }
    }
}
