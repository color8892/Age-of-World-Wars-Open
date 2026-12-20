use super::super::Arc;
use super::super::Command;
use super::super::CountryId;
use super::super::Division;
use super::super::DivisionKind;
use super::super::DivisionTemplate;
use super::super::FULL;
use super::super::HashMap;
use super::super::LAND_TERRAINS;
use super::super::NO_HOP;
use super::super::NO_SLOT;
use super::super::NONE;
use super::super::TacticalDirective;
use super::super::View;
use super::super::WarMode;
use super::super::WeatherCondition;
use super::super::World;
use super::super::assessed_cas_battle_damage;
use super::super::assessed_cas_battle_world;
use super::super::battle_hour;
use super::super::battle_hour_damage_with_fuel_ratios;
use super::super::battle_hour_with_fuel_ratios;
use super::super::move_one;
use super::super::seed_land_damage_template_combat;
use super::super::stage_battle;
use super::super::template_combat;
use super::super::template_combat_with_mods;
use super::super::with_view;
use super::super::world;
use aoww_core::sim::test_runtime::apply_combat_army_experience;
use aoww_core::testkit::scenarios::update_weather;
use aoww_core::testkit::steps::declare_war;

#[test]
fn land_piercing_bands_replace_binary_deflection_in_actual_battle_damage() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    seed_land_damage_template_combat(&mut w);
    w.politics.ideas.iter_mut().for_each(Vec::clear);
    w.people.country_leaders.fill(None);
    let p = (1..w.controller.len())
        .find(|&p| {
            w.controller[p] == 1
                && w.st.land[p]
                && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == 0 && w.st.land[q as usize])
        })
        .unwrap();
    stage_battle(&mut w, p, 0, 1, 0, 0);
    w.divisions.truncate(2); // One attacker: no side aggregation ambiguity.
    w.countries.template_combat[0][0].as_mut().unwrap().profile.armor = 0.0;
    w.countries.template_combat[1][0].as_mut().unwrap().profile.armor = 100.0;
    w.countries.template_combat[1][0].as_mut().unwrap().profile.piercing = 100.0;
    let mut sections = std::collections::HashMap::new();
    sections.insert(
        "NMILITARY".into(),
        [("PIERCING_THRESHOLDS".into(), "1,0.75,0.5,0".into()), ("PIERCING_THRESHOLD_DAMAGE_VALUES".into(), "1,0.8,0.65,0.5".into())]
            .into(),
    );
    {
        let st = Arc::make_mut(&mut w.st);
        let defines = Arc::make_mut(&mut st.defines);
        defines.land_piercing = crate::defines::from_sections(&sections).unwrap().land_piercing;
        // Loaded native bands supersede both distinct legacy factors.
        defines.str_armor_deflection = 0.1;
        defines.org_armor_deflection = 0.2;
    }
    let sample = |w: &mut World, piercing: f32| {
        w.countries.template_combat[0][0].as_mut().unwrap().profile.piercing = piercing;
        let (_, org, _, str_damage, _) = with_view(w, |v| battle_hour_damage_with_fuel_ratios(w, v, p, &[]));
        (org, str_damage)
    };
    let full = sample(&mut w, 100.0);
    assert!(full.0 > 0 && full.1 > 0);
    for (piercing, factor) in [(95.0, 0.8), (80.0, 0.8), (70.0, 0.65), (60.0, 0.65), (40.0, 0.5), (0.0, 0.5)] {
        let actual = sample(&mut w, piercing);
        for (actual, full) in [(actual.0, full.0), (actual.1, full.1)] {
            assert!((actual as f64 - full as f64 * factor).abs() <= 2.0, "piercing {piercing}: {actual} versus full {full} times {factor}");
        }
    }
    w.countries.template_combat[1][0].as_mut().unwrap().profile.armor = 0.0;
    assert_eq!(sample(&mut w, 0.0), full, "zero armour takes full damage");
}

#[test]
fn land_armour_die_sizes_replace_base_dice_in_actual_str_and_org_damage() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    seed_land_damage_template_combat(&mut w);
    w.politics.ideas.iter_mut().for_each(Vec::clear);
    w.people.country_leaders.fill(None);
    let p = (1..w.controller.len())
        .find(|&p| {
            w.controller[p] == 1
                && w.st.land[p]
                && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == 0 && w.st.land[q as usize])
        })
        .unwrap();
    stage_battle(&mut w, p, 0, 1, 0, 0);
    w.divisions.truncate(2);
    w.countries.template_combat[1][0].as_mut().unwrap().profile.armor = 0.0;
    w.countries.template_combat[1][0].as_mut().unwrap().profile.piercing = 50.0;
    let sample = |w: &mut World, armor: f32| {
        w.countries.template_combat[0][0].as_mut().unwrap().profile.armor = armor;
        let (_, org, _, str_damage, _) = with_view(w, |v| battle_hour_damage_with_fuel_ratios(w, v, p, &[]));
        (org, str_damage)
    };
    let normal = sample(&mut w, 0.0);
    assert!(normal.0 > 0 && normal.1 > 0);
    assert_eq!(sample(&mut w, 40.0), normal, "pierced armour retains base dice");
    assert_eq!(sample(&mut w, 50.0), normal, "equal piercing does not grant an armour die");
    let unpierced = sample(&mut w, 60.0);
    assert!((unpierced.0 as f64 - normal.0 as f64 * 1.4).abs() <= 2.0, "native ORG mean changes from 2.5 to 3.5");
    assert_eq!(unpierced.1, normal.1, "native STR size stays 2, without an extra die");
    // Different modded sizes establish replacement rather than a fixed 40% boost.
    {
        let st = Arc::make_mut(&mut w.st);
        let defines = Arc::make_mut(&mut st.defines);
        defines.org_dice = 2.0;
        defines.org_armor_dice = 8.0;
        defines.str_dice = 2.0;
        defines.str_armor_dice = 4.0;
    }
    let normal = sample(&mut w, 0.0);
    let unpierced = sample(&mut w, 60.0);
    assert!((unpierced.0 as f64 - normal.0 as f64 * 3.0).abs() <= 3.0, "modded ORG uses 4.5 instead of 1.5");
    assert!((unpierced.1 as f64 - normal.1 as f64 * 5.0 / 3.0).abs() <= 3.0, "modded STR uses 2.5 instead of 1.5");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn unit_fuel_combat_penalty_is_local_for_attacking_and_defending_divisions() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let fra = data.tag("FRA").unwrap();
    assert_eq!(w.st.defines.supply_routing.army_out_of_fuel_equipment_mult, 0.1);
    let border = |holder, neighbor| {
        (0..w.st.map.num_provinces())
            .find(|&p| {
                w.controller[p] == holder
                    && w.st.land[p]
                    && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == neighbor && w.st.land[q as usize])
            })
            .unwrap()
    };
    let french = border(fra, ger);
    let german = border(ger, fra);
    stage_battle(&mut w, french, ger, fra, 0, 0);
    w.pools.fuel[ger as usize] = 1_000_000;
    let infantry_full = with_view(&w, |v| battle_hour(&w, v, french));
    w.pools.fuel[ger as usize] = 0;
    let infantry_empty = with_view(&w, |v| battle_hour(&w, v, french));
    assert_eq!(
        (infantry_empty.1, infantry_empty.2),
        (infantry_full.1, infantry_full.2),
        "fuel-free infantry keeps its attack and defence when the nation has no oil"
    );

    stage_battle(&mut w, french, ger, fra, 2, 0);
    w.divisions[0].strength = FULL;
    let full = [(90_001, 1000), (90_002, 1000), (90_003, 1000)];
    let empty = [(90_001, 0), (90_002, 0), (90_003, 0)];
    let armored_full = with_view(&w, |v| battle_hour_with_fuel_ratios(&w, v, french, &full));
    let armored_empty = with_view(&w, |v| battle_hour_with_fuel_ratios(&w, v, french, &empty));
    assert!(armored_empty.1 < armored_full.1, "out-of-fuel attackers deal less damage");
    assert!(armored_empty.2 > armored_full.2, "out-of-fuel attackers defend less: full={}, empty={}", armored_full.2, armored_empty.2);

    stage_battle(&mut w, german, fra, ger, 0, 2);
    let defender_full = with_view(&w, |v| battle_hour_with_fuel_ratios(&w, v, german, &[(90_000, 1000)]));
    let defender_empty = with_view(&w, |v| battle_hour_with_fuel_ratios(&w, v, german, &[(90_000, 0)]));
    assert!(defender_empty.1 > defender_full.1, "out-of-fuel defenders take more damage");
    assert!(defender_empty.2 < defender_full.2, "out-of-fuel defenders deal less damage");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn template_combat_from_game_files() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let units = crate::units_data::load(&dir.join("common/units"));
    let eq = crate::equipment::load(&dir.join("common/units/equipment")).unwrap();
    let inf = eq.best("infantry_equipment", 1936);
    assert_eq!((inf.soft_attack, inf.defense, inf.breakthrough), (6.0, 22.0, 3.0));
    let tank = eq.best("light_tank_chassis", 1936);
    assert!(tank.armor > 0.0 && tank.soft_attack > 0.0, "{tank:?}");
    // Unlocked equipment wins; with none unlocked, the oldest variant.
    let enabled: std::collections::HashSet<&str> = ["infantry_equipment_2"].into();
    assert_eq!(eq.best_enabled("infantry_equipment", &enabled).soft_attack, 9.0);
    assert!(eq.best_enabled("artillery_equipment", &enabled).soft_attack > 0.0);
    let eq = &eq;
    let at = |year| move |a: &str| eq.best(a, year);
    let base = DivisionTemplate::standard_infantry().stats(&units, at(1936)).unwrap();
    let std_combat = template_combat(&DivisionTemplate::standard_infantry(), &base, &units, at(1936)).unwrap();
    assert_eq!((std_combat.attack, std_combat.defense), (100, 100));
    // Print the default templates' numbers (cargo test -- --nocapture).
    let armor = DivisionTemplate {
        kind: DivisionKind::Armor,
        tank_battalions: 6,
        motorized_battalions: 4,
        support_artillery: true,
        engineer: true,
        ..Default::default()
    };
    let cav = DivisionTemplate { kind: DivisionKind::Cavalry, cavalry_battalions: 6, recon: true, ..Default::default() };
    let mot = DivisionTemplate {
        kind: DivisionKind::Motorized,
        motorized_battalions: 9,
        support_artillery: true,
        recon: true,
        ..Default::default()
    };
    for (name, t) in [("infantry", DivisionTemplate::standard_infantry()), ("armor", armor.clone()), ("cavalry", cav), ("motorized", mot)] {
        for year in [1936, 1939, 1942] {
            let c = template_combat(&t, &base, &units, at(year)).unwrap();
            println!("{name:10} {year}: {c:?}");
        }
    }
    let a = template_combat(&armor, &base, &units, at(1936)).unwrap();
    assert!(a.armor > std_combat.piercing, "tanks should out-armour infantry piercing: {a:?} vs {std_combat:?}");
    // Tanks fight badly in forest and cities, much worse than infantry;
    // nobody has a plains penalty.
    let at = |t: &str| LAND_TERRAINS.iter().position(|&x| x == t).unwrap();
    for t in ["forest", "urban"] {
        assert!(a.terrain_attack[at(t)] < std_combat.terrain_attack[at(t)] - 5, "{t}: {:?}", a.terrain_attack);
    }
    assert_eq!(std_combat.terrain_attack[0], 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn sub_unit_modifiers_scale_template_stats() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let units = crate::units_data::load(&dir.join("common/units"));
    let eq = crate::equipment::load(&dir.join("common/units/equipment")).unwrap();
    let at = |a: &str| eq.best(a, 1936);
    let t = DivisionTemplate::standard_infantry();

    let base_stats = t.stats(&units, at).unwrap();
    let mut mods: HashMap<String, crate::units_data::SubUnitModifier> = HashMap::new();
    // Give infantry +10% soft attack and +5 org
    mods.insert(
        "category_all_infantry".to_string(),
        crate::units_data::SubUnitModifier { soft_attack: 0.10, max_organisation: 5.0, ..Default::default() },
    );

    let boosted_stats = t.stats_with_mods(&units, at, &mods).unwrap();
    // Standard infantry has 9 infantry battalions (54 soft attack) + support artillery (42 soft attack) = 96 total.
    // A 10% boost to category_all_infantry boosts only the 9 infantry battalions (+5.4) to 101.4.
    assert!(
        (boosted_stats.soft_attack - 101.4).abs() < 1e-3,
        "Only infantry battalions should receive the +10% boost: expected 101.4, got {}",
        boosted_stats.soft_attack
    );

    // Also add artillery boost: support artillery should now also gain +10%
    mods.insert("category_artillery".to_string(), crate::units_data::SubUnitModifier { soft_attack: 0.10, ..Default::default() });
    let both_boosted = t.stats_with_mods(&units, at, &mods).unwrap();
    assert!(both_boosted.soft_attack > boosted_stats.soft_attack, "Adding category_artillery modifier should boost support artillery");

    let base_combat = template_combat(&t, &base_stats, &units, at).unwrap();
    let boosted_combat = template_combat_with_mods(&t, &base_stats, &units, at, &mods).unwrap();
    assert!(
        boosted_combat.attack > base_combat.attack,
        "Combat attack score should increase: base {}, boosted {}",
        base_combat.attack,
        boosted_combat.attack
    );
    assert!(
        boosted_combat.profile.org > base_combat.profile.org,
        "Organisation should increase: base {}, boosted {}",
        base_combat.profile.org,
        boosted_combat.profile.org
    );
}

#[test]
fn armor_and_pinning_attacks_work() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();

    // 1. GER has specialized division kinds (Armor, Cavalry, Infantry)
    let ger_divs: Vec<_> = w.divisions.iter().filter(|d| d.owner == ger).collect();
    let tanks = ger_divs.iter().filter(|d| d.kind == DivisionKind::Armor).count();
    let cav = ger_divs.iter().filter(|d| d.kind == DivisionKind::Cavalry).count();
    let inf = ger_divs.iter().filter(|d| d.kind == DivisionKind::Infantry).count();

    assert!(tanks > 0, "GER should field armored divisions");
    assert!(cav > 0, "GER should field cavalry divisions");
    assert!(inf > 0, "GER should field infantry divisions");

    // 2. Division speeds, combat weights, and names
    assert_eq!(DivisionKind::Armor.name(), "裝甲師");
    assert_eq!(DivisionKind::Cavalry.name(), "騎兵師");
    assert_eq!(DivisionKind::Infantry.name(), "步兵師");
    assert_eq!(DivisionKind::Armor.base_speed_m_h(), 10_000);
    assert_eq!(DivisionKind::Cavalry.base_speed_m_h(), 6_400);
    assert_eq!(DivisionKind::Infantry.base_speed_m_h(), 4_000);
    assert_eq!(DivisionKind::Armor.combat_weight(), 200);
    assert_eq!(DivisionKind::Infantry.combat_weight(), 100);

    // 3. Pinning attack mechanism: test move_one with incoming damage
    let loc = w.capital[ger as usize];
    let nbr = *w.st.map.neighbors(loc.index()).iter().find(|&&q| w.controller[q as usize] == ger).unwrap();

    let mut unpinned = Division {
        id: 99991,
        owner: aoww_types::CountryId(ger),
        loc: loc.raw(),
        strength: FULL,
        org: FULL,
        kind: DivisionKind::Armor,
        directive: TacticalDirective::None,
        directive_until_day: 0,
        template_id: 2,
        supply_lack: 0,
        supply_grace_left: 0,
        supply_attrition_carry: 0,
        acclimatization: [0.0; 2],
        planning: 0,
        exp: 0,
        rail_ready_hour: 0,
        progress_m: 0,
        next: nbr,
        manual: true,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        leader_attack: 0,
        leader_defense: 0,
        entrenchment: 0,
    };
    let mut pinned_heavy = unpinned;
    pinned_heavy.id = 99992;
    let mut pinned_light = unpinned;
    pinned_light.id = 99993;

    let incoming_zero = vec![0i32; w.st.map.num_provinces()];
    let mut incoming_80 = vec![0i32; w.st.map.num_provinces()];
    incoming_80[loc.index()] = 80;
    let mut incoming_40 = vec![0i32; w.st.map.num_provinces()];
    incoming_40[loc.index()] = 40;

    let dummy_field = vec![0u16; w.st.map.num_provinces()];
    let dummy_orders: Vec<Vec<u16>> = vec![];
    let rail = vec![0u8; w.st.map.num_provinces()];

    let fuel = vec![1_000_000i64; w.st.n_countries];

    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &w.logistics.supply_ratio,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &w.pools.fighters,
        &fuel,
        &w.state_grid.weather,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut unpinned,
    );
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_40,
        &w.logistics.supply_ratio,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &w.pools.fighters,
        &fuel,
        &w.state_grid.weather,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut pinned_light,
    );
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_80,
        &w.logistics.supply_ratio,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &w.pools.fighters,
        &fuel,
        &w.state_grid.weather,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut pinned_heavy,
    );

    assert!(unpinned.progress_m > 0, "Unpinned division should advance");
    assert!(pinned_light.progress_m > 0, "Lightly pinned division should advance slowly");
    assert!(unpinned.progress_m > pinned_light.progress_m, "Lightly pinned division advances slower than unpinned");
    assert_eq!(pinned_heavy.progress_m, 0, "Heavily pinned division (incoming >= 80) should be completely stalled");
}

#[test]
#[cfg_attr(all(feature = "real-data-tests", not(feature = "slow-tests")), ignore = "long real-data simulation: final acceptance only")]
fn command_power_and_tactical_directives_work() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();

    // 1. Command power starts at STARTING_COMMAND_POWER (0) and grows by the country's daily gain.
    assert_eq!(w.experience.command_power[ger as usize], 0);
    let gain = aoww_core::sim::world_country::command_power_gain(&w, ger as usize);
    for _ in 0..10 {
        crate::sim::world_day::step_day(&mut w);
    }
    assert_eq!(w.experience.command_power[ger as usize], gain * 10);
    // Enough for one directive (25.0) with 5.0 to spare.
    w.experience.command_power[ger as usize] = 5500;

    // 2. Issue ForceAttack directive via ArmyCommand::Directive
    let div_id = w.divisions.iter().find(|d| d.owner == ger).unwrap().id;
    let base_power = w.divisions.iter().find(|d| d.id == div_id).unwrap().combat_power();

    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::Directive {
            owner: CountryId(ger),
            divisions: vec![div_id],
            directive: TacticalDirective::ForceAttack,
        })],
    );

    // Command power deducted by 2500 (25.0 CP)
    assert_eq!(w.experience.command_power[ger as usize], 3000);

    let d = w.divisions.iter().find(|d| d.id == div_id).unwrap();
    assert_eq!(d.directive, TacticalDirective::ForceAttack);
    assert_eq!(d.directive.name(), "强攻突破");
    assert_eq!(TacticalDirective::LastStand.name(), "决死防守");
    // Force attack adds +25% combat power
    assert_eq!(d.combat_power(), base_power * 125 / 100);

    // 3. Directive expires after 7 days
    for _ in 0..6 {
        crate::sim::world_day::step_day(&mut w);
        let d = w.divisions.iter().find(|d| d.id == div_id).unwrap();
        assert_eq!(d.directive, TacticalDirective::ForceAttack);
    }
    crate::sim::world_day::step_day(&mut w); // 7th day
    let d = w.divisions.iter().find(|d| d.id == div_id).unwrap();
    assert_eq!(d.directive, TacticalDirective::None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn weather_seasons_and_attrition_work() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    // This regression isolates the legacy weather baseline; dynamic adaptation has dedicated tests.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).acclimatization_speed_gain = 0.0;
    let ger = data.tag("GER").unwrap();

    // 1. Seasonal weather variation across geography and dates
    // Start of game (Jan 1, 1936: winter): northern regions experience deep snow
    let has_snow = w.state_grid.weather.contains(&WeatherCondition::DeepSnow);
    assert!(has_snow, "Winter should generate DeepSnow in northern/mountain regions");

    // Spring thaw (April 15, 1936, day ~105): temperate land experiences mud (Rasputitsa)
    w.day = 105;
    update_weather(&mut w);
    let has_mud = w.state_grid.weather.contains(&WeatherCondition::Mud);
    assert!(has_mud, "Spring thaw should generate Mud in temperate plains/forests/marshes");

    // Summer (July 15, 1936, day ~196): deserts have heat, tropics have monsoon
    w.day = 196;
    update_weather(&mut w);
    let has_heat = w.state_grid.weather.contains(&WeatherCondition::DesertHeat);
    let has_monsoon = w.state_grid.weather.contains(&WeatherCondition::MonsoonRain);
    assert!(has_heat, "Summer should generate DesertHeat in desert provinces");
    assert!(has_monsoon, "Summer should generate MonsoonRain in tropical jungle provinces");

    // 2. Weather movement speed penalties
    // Mud: -50%, Deep Snow: -35%, Monsoon: -25%
    let loc = w.capital[ger as usize];
    let nbr = *w.st.map.neighbors(loc.index()).iter().find(|&&q| w.controller[q as usize] == ger).unwrap();

    let base_div = Division {
        id: 99998,
        owner: aoww_types::CountryId(ger),
        loc: loc.raw(),
        strength: FULL,
        org: FULL,
        kind: DivisionKind::Infantry,
        directive: TacticalDirective::None,
        directive_until_day: 0,
        template_id: 0,
        supply_lack: 0,
        supply_grace_left: 0,
        supply_attrition_carry: 0,
        acclimatization: [0.0; 2],
        planning: 0,
        exp: 0,
        rail_ready_hour: 0,
        progress_m: 0,
        next: nbr,
        manual: true,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        leader_attack: 0,
        leader_defense: 0,
        entrenchment: 0,
    };

    let incoming_zero = vec![0i32; w.st.map.num_provinces()];
    let dummy_field = vec![0u16; w.st.map.num_provinces()];
    let dummy_orders: Vec<Vec<u16>> = vec![];
    let rail = vec![0u8; w.st.map.num_provinces()];
    let no_fighters = vec![0i32; w.st.n_countries];
    let fuel = vec![1_000_000i64; w.st.n_countries];
    // Weather is the variable here: a fully supplied province adds no supply attrition.
    let full_supply = vec![1000u16; w.st.map.num_provinces()];

    let mut div_clear = base_div;
    let mut div_mud = base_div;
    let mut div_snow = base_div;
    let mut div_monsoon = base_div;

    let weather_clear = vec![WeatherCondition::Clear; w.st.map.num_provinces()];
    let weather_mud = vec![WeatherCondition::Mud; w.st.map.num_provinces()];
    let weather_snow = vec![WeatherCondition::DeepSnow; w.st.map.num_provinces()];
    let weather_monsoon = vec![WeatherCondition::MonsoonRain; w.st.map.num_provinces()];

    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &full_supply,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &no_fighters,
        &fuel,
        &weather_clear,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut div_clear,
    );
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &full_supply,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &no_fighters,
        &fuel,
        &weather_mud,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut div_mud,
    );
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &full_supply,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &no_fighters,
        &fuel,
        &weather_snow,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut div_snow,
    );
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &full_supply,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &no_fighters,
        &fuel,
        &weather_monsoon,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut div_monsoon,
    );

    assert!(div_clear.progress_m > 0);
    assert_eq!(div_mud.progress_m, div_clear.progress_m * 50 / 100, "Mud inflicts -50% speed penalty");
    assert_eq!(div_snow.progress_m, div_clear.progress_m * 65 / 100, "Deep snow inflicts -35% speed penalty");
    assert_eq!(div_monsoon.progress_m, div_clear.progress_m * 75 / 100, "Monsoon rain inflicts -25% speed penalty");

    // 3. Marching environmental attrition, once per province crossed (not every hour of the march)
    // Clear marching incurs 0 attrition; Mud incurs 3; DeepSnow incurs 4; Monsoon incurs 2
    for d in [&div_clear, &div_mud, &div_snow, &div_monsoon] {
        assert_eq!(d.strength, FULL, "one hour of marching costs nothing: the weather charges per province crossed");
    }
    let start = base_div.loc;
    for (div, weather) in [
        (&mut div_clear, &weather_clear),
        (&mut div_mud, &weather_mud),
        (&mut div_snow, &weather_snow),
        (&mut div_monsoon, &weather_monsoon),
    ] {
        for _ in 0..2000 {
            if div.loc != start {
                break;
            }
            move_one(
                &w.st,
                &w.buildings.infra_eff,
                &w.controller,
                &w.supply,
                &incoming_zero,
                &full_supply,
                &dummy_field,
                &dummy_orders,
                &rail,
                &w.wars,
                &no_fighters,
                &fuel,
                weather,
                &w.training_state.templates,
                (0, 0),
                false,
                div,
            );
        }
        assert_ne!(div.loc, start, "the division crossed its first province");
    }
    assert_eq!(div_clear.strength, FULL, "Clear marching takes 0 attrition");
    assert_eq!(div_mud.strength, FULL - 3, "Mud marching takes 3 strength attrition");
    assert_eq!(div_snow.strength, FULL - 4, "Deep snow marching takes 4 strength attrition");
    assert_eq!(div_monsoon.strength, FULL - 2, "Monsoon marching takes 2 strength attrition");

    // 4. Organization recovery modifiers in harsh climate
    let mut div_org_clear = base_div;
    div_org_clear.next = NO_HOP;
    div_org_clear.org = 500;
    let mut div_org_snow = div_org_clear;
    let mut div_org_heat = div_org_clear;

    let weather_heat = vec![WeatherCondition::DesertHeat; w.st.map.num_provinces()];

    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &full_supply,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &no_fighters,
        &fuel,
        &weather_clear,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut div_org_clear,
    );
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &full_supply,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &no_fighters,
        &fuel,
        &weather_snow,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut div_org_snow,
    );
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &full_supply,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &no_fighters,
        &fuel,
        &weather_heat,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut div_org_heat,
    );

    let clear_gain = div_org_clear.org - 500;
    let snow_gain = div_org_snow.org - 500;
    let heat_gain = div_org_heat.org - 500;
    assert_eq!(clear_gain, 25, "Base org regen is 25 in supply");
    assert_eq!(snow_gain, 25 * 60 / 100, "Deep snow reduces org recovery by 40%");
    assert_eq!(heat_gain, 25 * 80 / 100, "Desert heat reduces org recovery by 20%");

    // 5. Out-of-supply pocket starvation attrition
    let zero_supply = vec![0i32; w.st.map.num_provinces()];
    let mut div_pocket = base_div;
    div_pocket.next = NO_HOP;
    div_pocket.strength = FULL;
    div_pocket.org = 800;

    // Cut off: the shortage builds up at the game's rate, 15% an hour...
    let no_ratio = vec![0u16; w.st.map.num_provinces()];
    let mut fresh = div_pocket;
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &zero_supply,
        &incoming_zero,
        &no_ratio,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &no_fighters,
        &fuel,
        &weather_clear,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut fresh,
    );
    assert_eq!(fresh.supply_lack, 150, "supply shortage builds up gradually");
    assert_eq!(fresh.strength, FULL, "no starvation while some supply is left");
    // ...and once it has run out, the pocket starves.
    div_pocket.supply_lack = 1000;
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &zero_supply,
        &incoming_zero,
        &no_ratio,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &no_fighters,
        &fuel,
        &weather_clear,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut div_pocket,
    );
    // The game's attrition: OUT_OF_SUPPLY_ATTRITION 0.2 x ATTRITION_EQUIPMENT_LOSS_CHANCE
    // 0.005 of FULL an hour, and organisation capped at SUPPLY_ORG_MAX_CAP.
    assert_eq!(div_pocket.strength, FULL - 1, "a cut-off division loses equipment every hour");
    assert!(div_pocket.org <= FULL * 35 / 100, "and its organisation is capped: {}", div_pocket.org);

    // 5b. Supply grace period: troops carry 72 hours of rations before shortage builds up
    let mut grace_div = base_div;
    grace_div.supply_grace_left = 72;
    grace_div.supply_lack = 0;
    for _ in 0..24 {
        move_one(
            &w.st,
            &w.buildings.infra_eff,
            &w.controller,
            &zero_supply,
            &incoming_zero,
            &no_ratio,
            &dummy_field,
            &dummy_orders,
            &rail,
            &w.wars,
            &no_fighters,
            &fuel,
            &weather_clear,
            &w.training_state.templates,
            (0, 0),
            false,
            &mut grace_div,
        );
    }
    assert_eq!(grace_div.supply_grace_left, 48, "24h of grace consumed");
    assert_eq!(grace_div.supply_lack, 0, "No supply shortage while under grace period");
    for _ in 0..48 {
        move_one(
            &w.st,
            &w.buildings.infra_eff,
            &w.controller,
            &zero_supply,
            &incoming_zero,
            &no_ratio,
            &dummy_field,
            &dummy_orders,
            &rail,
            &w.wars,
            &no_fighters,
            &fuel,
            &weather_clear,
            &w.training_state.templates,
            (0, 0),
            false,
            &mut grace_div,
        );
    }
    assert_eq!(grace_div.supply_grace_left, 0, "Grace completely exhausted");
    assert_eq!(grace_div.supply_lack, 0, "Lack only starts after grace hits zero");
    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &zero_supply,
        &incoming_zero,
        &no_ratio,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &no_fighters,
        &fuel,
        &weather_clear,
        &w.training_state.templates,
        (0, 0),
        false,
        &mut grace_div,
    );
    assert_eq!(grace_div.supply_lack, 150, "Lack accumulates now that grace is gone");

    // 6. Tactical combat weather modifiers: Mud attack reduction and Deep Snow CAS reduction
    let fra = data.tag("FRA").unwrap();
    declare_war(&mut w, CountryId(ger), CountryId(fra));
    let front_p = (0..w.st.map.num_provinces())
        .find(|&p| w.controller[p] == fra && w.st.land[p] && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == ger));
    let p = front_p.expect("GER-FRA border required for actual CAS damage regression");
    {
        stage_battle(&mut w, p, ger, fra, 0, 0);
        let mut prov_str = vec![0i32; w.st.map.num_provinces()];
        for &q in w.st.map.neighbors(p) {
            if w.controller[q as usize] == ger {
                prov_str[q as usize] = 1000;
            }
        }
        let clear_cas = assessed_cas_battle_world(&w, p, ger, 40, &weather_clear, &fuel);
        let mud_cas = assessed_cas_battle_world(&w, p, ger, 40, &weather_mud, &fuel);
        let snow_cas = assessed_cas_battle_world(&w, p, ger, 40, &weather_snow, &fuel);
        assert!(
            clear_cas.air.wings[0].mission_efficiency > snow_cas.air.wings[0].mission_efficiency,
            "Daily regional blizzard assessment must reduce valid CAS sorties"
        );
        let out_clear = assessed_cas_battle_damage(&clear_cas, p, &prov_str);
        let out_mud = assessed_cas_battle_damage(&mud_cas, p, &prov_str);
        let out_snow = assessed_cas_battle_damage(&snow_cas, p, &prov_str);
        assert!(out_clear > out_mud, "Mud should reduce ground attack damage to defender");
        assert!(out_clear > out_snow, "Deep snow / blizzard should reduce CAS attack effectiveness");
    }

    // 7. Script trigger: has_weather
    let cap = w.capital[ger as usize];
    w.state_grid.weather[cap.index()] = WeatherCondition::Mud;
    let trigger_mud = crate::pdx::Script::from_block(&crate::pdx::parse("has_weather = mud").0, &Default::default());
    let trigger_snow = crate::pdx::Script::from_block(&crate::pdx::parse("has_weather = deep_snow").0, &Default::default());
    assert_eq!(crate::script::conditions::trigger(&w, &trigger_mud, ger), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &trigger_snow, ger), Some(false));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
#[cfg_attr(all(feature = "real-data-tests", not(feature = "slow-tests")), ignore = "long real-data simulation: final acceptance only")]
fn fortifications_and_entrenchment_work() {
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let fra = data.tag("FRA").unwrap();

    // 1. Historical Maginot Line and Forts Verification
    // State 28 (Alsace-Lorraine) historically has level 10 bunkers (Maginot Line)
    let alsace_state = w.st.states.iter().find(|s| s.id == 28);
    assert!(alsace_state.is_some(), "State 28 (Alsace-Lorraine) should exist");
    let alsace = alsace_state.unwrap();
    let has_level_10 = alsace.provinces.iter().any(|&p| w.buildings.land_forts.get(p as usize).copied().unwrap_or(0) == 10);
    assert!(has_level_10, "Alsace-Lorraine should feature level 10 bunkers on the Maginot Line");

    // Verify coastal bunkers exist in world
    let total_coastal_forts: u32 = w.buildings.coastal_forts.iter().map(|&lvl| lvl as u32).sum();
    assert!(total_coastal_forts > 0, "Coastal forts should be parsed from historical states");

    // 2. Tactical Combat Land Fort Penalty & CAS Mitigation
    let front_p = (0..w.st.map.num_provinces())
        .find(|&p| w.controller[p] == fra && w.st.land[p] && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == ger));
    if let Some(p) = front_p {
        stage_battle(&mut w, p, ger, fra, 0, 0);
        declare_war(&mut w, CountryId(ger), CountryId(fra));
        let mut prov_str = vec![0i32; w.st.map.num_provinces()];
        for &q in w.st.map.neighbors(p) {
            if w.controller[q as usize] == ger {
                prov_str[q as usize] = 1000;
            }
        }
        let mut cas_force = vec![0i32; w.st.n_countries];
        cas_force[ger as usize] = 400;

        let forts_none = vec![0u8; w.st.map.num_provinces()];
        let mut forts_level_5 = vec![0u8; w.st.map.num_provinces()];
        forts_level_5[p] = 5;
        let mut forts_level_10 = vec![0u8; w.st.map.num_provinces()];
        forts_level_10[p] = 10;

        let no_coastal = vec![0u8; w.st.map.num_provinces()];
        let no_entrench = vec![0u8; w.st.map.num_provinces()];

        let view_no_fort = View {
            st: &w.st,
            wars: &w.wars,
            controller: &w.controller,
            prov_def: &prov_str,
            soft_attack: &w.research.tech_soft_attack,
            defense: &w.research.tech_defense,

            cas: &cas_force,

            weather: &w.state_grid.weather,
            land_forts: &forts_none,
            coastal_forts: &no_coastal,
            prov_entrench: &no_entrench,
            zone_air_superiority: &w.war.zones.air_superiority,
            air_wings: &w.air.wings,
        };
        let view_fort_5 = View {
            st: &w.st,
            wars: &w.wars,
            controller: &w.controller,
            prov_def: &prov_str,
            soft_attack: &w.research.tech_soft_attack,
            defense: &w.research.tech_defense,

            cas: &cas_force,

            weather: &w.state_grid.weather,
            land_forts: &forts_level_5,
            coastal_forts: &no_coastal,
            prov_entrench: &no_entrench,
            zone_air_superiority: &w.war.zones.air_superiority,
            air_wings: &w.air.wings,
        };
        let view_fort_10 = View {
            st: &w.st,
            wars: &w.wars,
            controller: &w.controller,
            prov_def: &prov_str,
            soft_attack: &w.research.tech_soft_attack,
            defense: &w.research.tech_defense,

            cas: &cas_force,

            weather: &w.state_grid.weather,
            land_forts: &forts_level_10,
            coastal_forts: &no_coastal,
            prov_entrench: &no_entrench,
            zone_air_superiority: &w.war.zones.air_superiority,
            air_wings: &w.air.wings,
        };

        let out_no_fort = battle_hour(&w, &view_no_fort, p);
        let out_fort_5 = battle_hour(&w, &view_fort_5, p);
        let out_fort_10 = battle_hour(&w, &view_fort_10, p);

        assert!(out_no_fort.1 > out_fort_5.1, "Fort level 5 should reduce incoming damage");
        assert!(out_fort_5.1 > out_fort_10.1, "Fort level 10 (Maginot) should reduce incoming damage to 15%");

        // 3. Entrenchment Defense Boost in Combat
        let mut prov_str_e = prov_str.clone();
        prov_str_e[p] = 500;
        let mut prov_entrench_25 = vec![0u8; w.st.map.num_provinces()];
        prov_entrench_25[p] = 25;

        let view_entrench_0 = View {
            st: &w.st,
            wars: &w.wars,
            controller: &w.controller,
            prov_def: &prov_str_e,
            soft_attack: &w.research.tech_soft_attack,
            defense: &w.research.tech_defense,

            cas: &cas_force,

            weather: &w.state_grid.weather,
            land_forts: &forts_none,
            coastal_forts: &no_coastal,
            prov_entrench: &no_entrench,
            zone_air_superiority: &w.war.zones.air_superiority,
            air_wings: &w.air.wings,
        };
        let view_entrench_25 = View {
            st: &w.st,
            wars: &w.wars,
            controller: &w.controller,
            prov_def: &prov_str_e,
            soft_attack: &w.research.tech_soft_attack,
            defense: &w.research.tech_defense,

            cas: &cas_force,

            weather: &w.state_grid.weather,
            land_forts: &forts_none,
            coastal_forts: &no_coastal,
            prov_entrench: &prov_entrench_25,
            zone_air_superiority: &w.war.zones.air_superiority,
            air_wings: &w.air.wings,
        };

        let out_e0 = battle_hour(&w, &view_entrench_0, p);
        let out_e25 = battle_hour(&w, &view_entrench_25, p);
        assert!(
            out_e0.1 > out_e25.1,
            "Entrenchment should reduce the damage defenders take: {} vs {} ({:?} {:?})",
            out_e0.1,
            out_e25.1,
            out_e0.0.incoming,
            out_e25.0.incoming
        );

        // Fleet-based shore bombardment and coastal forts are covered in
        // naval_shore_combat_tests; country ship counts do not supply bombardment.
    }

    // 4. Division Entrenchment Growth and Reset
    let cap = w.capital[ger as usize];
    let stationary_inf = Division {
        id: 88881,
        owner: aoww_types::CountryId(ger),
        loc: cap.raw(),
        strength: FULL,
        org: FULL,
        kind: DivisionKind::Infantry,
        directive: TacticalDirective::None,
        directive_until_day: 0,
        template_id: 0,
        supply_lack: 0,
        supply_grace_left: 0,
        supply_attrition_carry: 0,
        acclimatization: [0.0; 2],
        planning: 0,
        exp: 0,
        rail_ready_hour: 0,
        progress_m: 0,
        next: NO_HOP,
        manual: true,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        leader_attack: 0,
        leader_defense: 0,
        entrenchment: 0,
    };
    w.divisions.push(stationary_inf);

    // Day 1: stationary infantry accumulates +2 entrenchment
    crate::sim::world_day::step_day(&mut w);
    let d = w.divisions.iter().find(|d| d.id == 88881).unwrap();
    assert_eq!(d.entrenchment, 2);

    // Engineer's 2 points plus nine infantry bonuses of 0.2 give 3.8 raw
    // points: with DIG_IN_FACTOR=0.02 the legacy 25% base caps at 33%.
    for _ in 0..15 {
        crate::sim::world_day::step_day(&mut w);
    }
    let d = w.divisions.iter().find(|d| d.id == 88881).unwrap();
    assert_eq!(d.entrenchment, 32, "sixteen days dig two percent per day");
    crate::sim::world_day::step_day(&mut w);
    let d = w.divisions.iter().find(|d| d.id == 88881).unwrap();
    assert_eq!(d.entrenchment, 33, "engineer and per-battalion bonuses set the cap");

    // Entrenchment resets when moving
    let nbr = *w.st.map.neighbors(cap.index()).iter().find(|&&q| w.controller[q as usize] == ger).unwrap();
    let d = w.divisions.iter_mut().find(|d| d.id == 88881).unwrap();
    d.next = nbr;
    d.progress_m = 100;
    let incoming_zero = vec![0i32; w.st.map.num_provinces()];
    let dummy_field = vec![0u16; w.st.map.num_provinces()];
    let dummy_orders: Vec<Vec<u16>> = vec![];
    let rail = vec![0u8; w.st.map.num_provinces()];
    let no_fighters = vec![0i32; w.st.n_countries];
    let fuel = vec![1_000_000i64; w.st.n_countries];

    move_one(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &incoming_zero,
        &w.logistics.supply_ratio,
        &dummy_field,
        &dummy_orders,
        &rail,
        &w.wars,
        &no_fighters,
        &fuel,
        &w.state_grid.weather,
        &w.training_state.templates,
        (0, 0),
        false,
        d,
    );
    assert_eq!(d.entrenchment, 0, "Entrenchment should immediately reset to 0 when moving");

    // 5. Script Triggers and Effects
    // In the state scope, so the war above (which may carry Alsace) cannot change the answer.
    let script_has_fort = crate::pdx::Script::from_block(&crate::pdx::parse("28 = { has_land_fort = yes }").0, &Default::default());
    assert_eq!(crate::script::conditions::trigger(&w, &script_has_fort, fra), Some(true), "Alsace-Lorraine has Maginot Line forts");

    // Script effect: add_land_fort
    let test_prov = cap.index();
    let before_fort = w.buildings.land_forts[test_prov];
    let add_fort_script = crate::pdx::Script::from_block(
        &crate::pdx::parse(&format!("add_land_fort = {{ province = {} level = 3 }}", test_prov)).0,
        &Default::default(),
    );
    crate::script::effect_dispatch::run_effects(&mut w, &add_fort_script, ger);
    assert_eq!(w.buildings.land_forts[test_prov], before_fort + 3, "add_land_fort should increase bunker level");

    // Script effect: add_building_construction bunker. Without `instant_build = yes` the levels
    // join the construction queue (engine rule); with it they are installed at once.
    let bunker_script = |instant: &str| {
        crate::pdx::Script::from_block(
            &crate::pdx::parse(&format!("add_building_construction = {{ type = bunker province = {test_prov} level = 2 {instant} }}")).0,
            &Default::default(),
        )
    };
    // Queued levels count against the same terrain admission, so each form starts from the same level.
    let mut queued = w.clone();
    let queued_before = queued.production.build_queue.iter().map(Vec::len).sum::<usize>();
    crate::script::effect_dispatch::run_effects(&mut queued, &bunker_script(""), ger);
    assert_eq!(queued.buildings.land_forts[test_prov], before_fort + 3, "a queued bunker construction does not build at once");
    assert_eq!(
        queued.production.build_queue.iter().map(Vec::len).sum::<usize>(),
        queued_before + 2,
        "both bunker levels are queued: {:?}",
        queued.event_queue.script_reward_failures
    );
    drop(queued);
    crate::script::effect_dispatch::run_effects(&mut w, &bunker_script("instant_build = yes"), ger);
    assert_eq!(
        w.buildings.land_forts[test_prov],
        before_fort + 5,
        "instant add_building_construction should increase bunker level: {:?}",
        w.event_queue.script_reward_failures
    );

    // 6. Fort degradation upon capture
    let target_prov = (0..w.st.map.num_provinces())
        .find(|&p| w.controller[p] == fra && w.st.land[p] && w.st.map.neighbors(p).iter().any(|&q| w.controller[q as usize] == ger));
    if let Some(p) = target_prov {
        declare_war(&mut w, CountryId(ger), CountryId(fra));
        w.buildings.land_forts[p] = 5;
        w.combat.pressure[p] = FULL; // already at full pressure so it captures in phase 1
        aoww_core::testkit::steps::rebuild_front(&mut w);
        aoww_core::testkit::steps::hours(&mut w);
        if w.controller[p] == ger {
            assert_eq!(w.buildings.land_forts[p], 4, "Capturing a fortified province should degrade bunker level by 1");
        }
    }
}

#[test]
fn combat_damage_awards_army_xp_with_country_modifier_and_cap() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap() as usize;
    let mut damage = vec![0i64; w.st.n_countries];
    damage[ger] = 1_000 * 1_000_000;
    apply_combat_army_experience(&mut w, &damage);
    assert_eq!(w.experience.army_experience[ger], 80, "1,000 manpower-equivalent loss at the vanilla scale is 0.8 XP");
    w.countries.country_mods[ger].army_experience_factor = 0.5;
    apply_combat_army_experience(&mut w, &damage);
    assert_eq!(w.experience.army_experience[ger], 200);
    damage[ger] = 10_000 * 1_000_000;
    apply_combat_army_experience(&mut w, &damage);
    assert_eq!(w.experience.army_experience[ger], 320, "combat XP obeys the vanilla 1.2 per-day cap");
    w.experience.army_experience[ger] = 49_990;
    apply_combat_army_experience(&mut w, &damage);
    assert_eq!(w.experience.army_experience[ger], 50_000);
}

/// The wiki's division-stat rules (`Land units`): armour and piercing mix the
/// best battalion with the average by `ARMOR_VS_AVERAGE` / `PEN_VS_AVERAGE`
/// (0.4), and hardness averages the line battalions only.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn division_armour_and_hardness_follow_the_game_rules() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let units = crate::units_data::load(&dir.join("common/units"));
    let eq = crate::equipment::load(&dir.join("common/units/equipment")).unwrap();
    let at = |a: &str| eq.best(a, 1939);
    let mixed = DivisionTemplate { kind: DivisionKind::Armor, tank_battalions: 4, infantry_battalions: 4, ..Default::default() };
    let s = mixed.stats(&units, at).unwrap();
    // Per-battalion armour: the tank battalions' best, the infantry's none.
    let tank_armor = units.get("light_armor").unwrap().need.keys().map(|a| at(a).armor).fold(0.0, f32::max);
    assert!(tank_armor > 0.0);
    let expected = 0.4 * tank_armor + 0.6 * (tank_armor * 4.0) / 8.0;
    assert!((s.armor - expected).abs() < 1e-3, "armour {} should be {expected}", s.armor);
    // Support companies do not count towards hardness.
    let base = DivisionTemplate::standard_infantry().stats(&units, at).unwrap();
    let plain = DivisionTemplate { infantry_battalions: 9, ..Default::default() };
    let with_support =
        DivisionTemplate { infantry_battalions: 9, engineer: true, recon: true, support_artillery: true, ..Default::default() };
    let a = template_combat(&plain, &base, &units, at).unwrap();
    let b = template_combat(&with_support, &base, &units, at).unwrap();
    assert_eq!(a.profile.hardness, b.profile.hardness, "support companies leave hardness alone");
}
