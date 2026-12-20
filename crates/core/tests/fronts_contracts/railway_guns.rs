#[cfg(test)]
mod tests {
    use aoww_core::sim::DivProfile;
    use aoww_core::sim::Division;
    use aoww_core::sim::DivisionKind;
    use aoww_core::sim::DivisionTemplate;
    use aoww_core::sim::EquipmentType;
    use aoww_core::sim::FULL;
    use aoww_core::sim::NO_HOP;
    use aoww_core::sim::NO_SLOT;
    use aoww_core::sim::NONE;
    use aoww_core::sim::RAIL_LAND;
    use aoww_core::sim::WarMode;
    use aoww_core::sim::WeatherCondition;
    use aoww_core::sim::World;
    use aoww_core::testkit::scenarios::ai_railway_guns;
    use aoww_core::testkit::scenarios::plan_orders;
    use aoww_sim_land::combat;
    use aoww_sim_land::railway_guns::RAILWAY_GUN_AI_DAYS;
    use aoww_sim_land::railway_guns::RAILWAY_GUN_AI_MIN_DIVISIONS;
    use aoww_world::helpers::RAILWAY_GUN_ATTACK_SCALE;
    use aoww_world::helpers::RAILWAY_GUN_DEFENSE;
    use aoww_world::helpers::RAILWAY_GUN_HARD_SHARE;
    use aoww_world::helpers::RAILWAY_GUN_HP;
    use aoww_world::helpers::RAILWAY_GUN_WIDTH;
    use aoww_world::helpers::SUPER_HEAVY_RAILWAY_GUN_HP;
    use aoww_world::helpers::railway_gun_profile;

    fn gun_world() -> Option<(World, u16)> {
        let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
        let c = data.tag("GER").unwrap();
        let mut t = DivisionTemplate { id: 2, name: "Railway gun".into(), ..Default::default() };
        t.set_layout_cells(&[(0, 0, "railway_gun")], &w.st.unit_data).unwrap();
        w.training_state.templates[c as usize][2] = t;
        aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(c));
        Some((w, c))
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; scripts/check.sh verify runs this test")]
    fn a_railway_gun_template_is_its_own_division_kind_with_the_engine_rule_numbers() {
        let Some((w, c)) = gun_world() else { return };
        let t = &w.training_state.templates[c as usize][2];
        assert_eq!(t.kind, DivisionKind::RailwayGun);
        assert_eq!(t.railway_guns(), 1);
        let slot = EquipmentType::RailwayGun.kit_slot().unwrap();
        let kit = t.equipment_costs_from(&w.st.unit_data);
        assert_eq!(kit[slot], 1, "one gun needs one railway gun equipment");
        assert_eq!(kit.iter().sum::<i64>(), 1, "and nothing else");
        let p = w.countries.template_combat[c as usize][2].unwrap().profile;
        assert_eq!(p.hp, RAILWAY_GUN_HP);
        assert_eq!(p.defense, RAILWAY_GUN_DEFENSE);
        assert!(p.soft_attack > 0.0 && p.hard_attack == p.soft_attack * RAILWAY_GUN_HARD_SHARE);
        assert_eq!(p.soft_attack, 25.0 * RAILWAY_GUN_ATTACK_SCALE, "the standard gun's railway_gun_attack is 25");
    }

    #[test]
    fn the_bombardment_modifier_is_a_known_country_modifier() {
        assert!(aoww_core::modifiers::CountryMods::supports("railway_gun_bombardment_factor"));
        let mut m = aoww_core::modifiers::CountryMods::default();
        m.add("railway_gun_bombardment_factor", 0.25);
        assert_eq!(m.railway_gun_bombardment_factor, 0.25);
    }

    #[test]
    fn a_railway_gun_profile_is_fragile_and_hits_hard() {
        let single = railway_gun_profile(25.0, 1, 0, 0.2);
        let infantry = DivProfile::fallback(DivisionKind::Infantry);
        assert!(single.defense < infantry.defense / 10.0 && single.hp < infantry.hp / 4.0);
        assert!(single.soft_attack < infantry.soft_attack, "one gun is less than a whole division");
        let two = railway_gun_profile(50.0, 2, 1, 0.4);
        assert_eq!(two.hp, RAILWAY_GUN_HP + SUPER_HEAVY_RAILWAY_GUN_HP);
        assert_eq!(two.width, 2.0 * RAILWAY_GUN_WIDTH);
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; scripts/check.sh verify runs this test")]
    fn an_ai_at_war_opens_a_railway_gun_line_once_researched_and_not_before() {
        let Some((mut w, c)) = gun_world() else { return };
        let enemy = w.st.tags.iter().position(|t| t == "POL").unwrap() as u16;
        let ci = c as usize;
        w.session.human_country = None;
        w.training_state.recruit_manual[ci] = false;
        w.production.build_manual[ci] = false;
        w.production.production_manual[ci] = false;
        w.focus.manual[ci] = false;
        w.wars.declare(c, enemy);
        w.day = RAILWAY_GUN_AI_DAYS * 10;
        let tech = w.st.tech.index("railway_gun").unwrap() as usize;
        w.research.researched[ci][tech] = false;
        let has_line = |w: &World| w.production.production_lines[ci].iter().any(|l| l.equipment_type == EquipmentType::RailwayGun);
        ai_railway_guns(&mut w);
        assert!(!has_line(&w), "no model before the research");
        w.research.researched[ci][tech] = true;
        ai_railway_guns(&mut w);
        if w.divisions.iter().filter(|d| d.owner == c).count() >= RAILWAY_GUN_AI_MIN_DIVISIONS {
            assert!(has_line(&w), "a big army at war builds a gun once it can");
        }
    }

    #[test]
    fn railway_gun_moves_on_frontline_rail_without_march_penalties_and_respects_no_rail() {
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        w.wars.declare(0, 1);
        let from = w.divisions.iter().find(|d| d.owner == 0).unwrap().loc;
        let to = w.st.map.neighbors(from as usize).iter().copied().find(|&p| w.controller[p as usize] == 0).unwrap();
        let enemy_nbr = w.st.map.neighbors(from as usize).iter().copied().find(|&p| p != to && w.st.land[p as usize]).unwrap();
        w.controller[enemy_nbr as usize] = aoww_types::CountryId(1);
        let n_provs = w.controller.len();
        let mut rail = vec![0u8; n_provs];
        rail[from as usize] = RAIL_LAND;
        rail[to as usize] = RAIL_LAND;
        let mut weather = vec![WeatherCondition::Clear; n_provs];
        weather[from as usize] = WeatherCondition::Mud;
        weather[to as usize] = WeatherCondition::Mud;
        let infra = vec![5i32; n_provs];
        let supply = vec![100i32; n_provs];
        let incoming = vec![0i32; n_provs];
        let supply_ratio = vec![1000u16; n_provs];
        let field = vec![u16::MAX; n_provs];
        let mut passage = vec![false; w.st.n_countries * w.st.n_countries];
        passage[0] = true;
        let mut gun = Division {
            id: 999_001,
            owner: aoww_types::CountryId(0),
            template_id: 0,
            kind: DivisionKind::RailwayGun,
            loc: from,
            next: to,
            manual: true,
            order_slot: NO_SLOT,
            org: FULL,
            strength: FULL,
            supply_lack: 0,
            ..Default::default()
        };
        let inputs = combat::MoveInputs {
            st: &w.st,
            infra: &infra,
            controller: &w.controller,
            supply: &supply,
            incoming: &incoming,
            supply_ratio: &supply_ratio,
            field: &field,
            orders: &[],
            rail: &rail,
            wars: &w.wars,
            weather: &weather,
            templates: &w.training_state.templates,
            passage: &passage,
            province_speed: &[],
            paradrops: &[],
            zone_air_superiority: &[],
            penalties: &[],
        };
        let unit = combat::MoveUnit { hour: 1, fuel_ratio: 1000, belligerent: 0, ..Default::default() };
        aoww_core::testkit::scenarios::move_division(&inputs, &mut gun, unit);
        assert!(gun.progress_m > 0, "railway gun moves along intact rail even next to an enemy");
        assert_eq!(gun.org, FULL, "rail move does not suffer foot-march org loss");

        // Respect `no_rail` controller penalty.
        let prev_progress = gun.progress_m;
        let penalties = [combat::ControllerPenalty { province: to, holder: 0, speed: 0.0, attrition: 0.0, no_rail: true }];
        let blocked_inputs = combat::MoveInputs { penalties: &penalties, ..inputs };
        aoww_core::testkit::scenarios::move_division(&blocked_inputs, &mut gun, unit);
        assert_eq!(gun.progress_m, prev_progress, "no_rail blocks railway gun movement");
    }

    #[test]
    fn railway_gun_plan_orders_routes_only_along_rail_and_rejects_off_rail_target() {
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        let from = w.divisions.iter().find(|d| d.owner == 0).unwrap().loc;
        // Find a 2-hop friendly rail detour where a direct neighbor has no rail, or at least
        // verify that next_hop_passage_rail only steps onto RAIL_LAND and plan_orders rejects off-rail targets.
        let nbrs: Vec<u32> = w.st.map.neighbors(from as usize).iter().copied().filter(|&p| w.controller[p as usize] == 0).collect();
        assert!(!nbrs.is_empty());
        let off_rail = nbrs[0];
        let on_rail = nbrs.iter().copied().find(|&p| p != off_rail).unwrap_or(off_rail);

        w.logistics.rail_connected.fill(0);
        w.logistics.rail_connected[from as usize] = RAIL_LAND;
        w.logistics.rail_connected[on_rail as usize] = RAIL_LAND;
        if on_rail != off_rail {
            w.logistics.rail_connected[off_rail as usize] = 0;
        }
        w.divisions.push(Division {
            id: 999_002,
            owner: aoww_types::CountryId(0),
            template_id: 0,
            kind: DivisionKind::RailwayGun,
            loc: from,
            order: on_rail,
            next: NO_HOP,
            front: aoww_types::CountryId(NONE),
            manual: true,
            order_slot: NO_SLOT,
            org: FULL,
            strength: FULL,
            ..Default::default()
        });
        plan_orders(&mut w);
        let gun = w.divisions.iter().find(|d| d.id == 999_002).unwrap();
        assert_eq!(gun.next, on_rail, "railway gun routes onto connected RAIL_LAND target");

        if on_rail != off_rail {
            let gun_mut = w.divisions.iter_mut().find(|d| d.id == 999_002).unwrap();
            gun_mut.order = off_rail;
            gun_mut.next = NO_HOP;
            plan_orders(&mut w);
            let gun = w.divisions.iter().find(|d| d.id == 999_002).unwrap();
            assert_eq!(gun.order, NO_HOP, "railway gun refuses off-rail manual order");
            assert_eq!(gun.next, NO_HOP);
        }
    }
}
