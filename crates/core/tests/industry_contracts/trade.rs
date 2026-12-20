#[cfg(test)]
mod market_regression_tests {
    use aoww_core::sim::CountryId;
    use aoww_core::sim::{EquipmentType, World, res};
    use aoww_core::testkit::scenarios::resource_need;
    use aoww_core::testkit::scenarios::trade;
    use aoww_core::testkit::steps::declare_war;

    use aoww_core::testkit::market::market;

    #[test]
    fn market_accounts_reconcile_both_sides_and_preserve_ordinary_simulation() {
        let mut w = market();
        let host = aoww_core::sim::economy_rules();
        let economies = aoww_sim_economy::trade::economy_for_imports(&w, host);
        let expected: Vec<_> =
            economies.iter().enumerate().map(|(i, row)| aoww_sim_economy::trade::free_civs(&w, host, i as u16, row.1)).collect();
        assert_eq!(aoww_sim_economy::trade::free_civs_by_country(&w, host, &economies), expected);
        let mut ordinary = w.clone();
        trade(&mut ordinary);
        let accounts = aoww_sim_economy::trade::settle(&mut w, host);
        assert_eq!(aoww_core::testkit::world_bytes(&ordinary), aoww_core::testkit::world_bytes(&w));
        let books = &w.commerce.trade;
        let mut incoming = vec![[0; res::N]; accounts.len()];
        let mut outgoing = incoming.clone();
        let mut unmet = incoming.clone();
        for (buyer, account) in accounts.iter().enumerate() {
            let deals = &books.trades[buyer];
            assert_eq!(account.receipts.len(), deals.len());
            for (deal, row) in deals.iter().zip(&account.receipts) {
                assert!((0..=row.awarded).contains(&row.received));
                let r = deal.res as usize;
                incoming[buyer][r] += row.received;
                outgoing[deal.seller as usize][r] += row.received;
                unmet[buyer][r] += row.awarded - row.received;
            }
            assert_eq!(unmet[buyer], account.undelivered);
        }
        assert!(incoming.iter().flatten().any(|&n| n > 0));
        assert_eq!(incoming, books.res_imported);
        assert_eq!(outgoing, books.res_exported);
        for r in 0..res::N {
            assert_eq!(books.res_exported.iter().map(|row| row[r]).sum::<i32>(), books.res_imported.iter().map(|row| row[r]).sum::<i32>());
            for (c, account) in accounts.iter().enumerate() {
                let short = books.res_shortage[c][r] > 0.0;
                assert_eq!(account.stopped[r].is_some(), short, "{c} {r}");
                let required = account.lines.iter().map(|line| line.units[r]).sum::<i32>()
                    + account.naval[r]
                    + if r == res::COAL { account.energy_coal } else { 0 }
                    + if r == res::OIL { account.fuel_oil } else { 0 };
                assert_eq!(account.required[r], required);
            }
        }
    }

    #[test]
    fn observed_day_is_read_only_and_captures_the_actual_market_once() {
        use aoww_core::sim::world_day::{checksum, try_step_day_in_transaction, try_step_day_observed_in_transaction};
        let (mut observed, _) = aoww_core::testkit::synthetic_world(aoww_core::sim::WarMode::Chaos);
        let mut direct = observed.clone();
        let mut hashes = Vec::new();
        let mut settled = Vec::new();
        for threads in [1, 8] {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
            pool.install(|| {
                if threads == 1 {
                    try_step_day_in_transaction(&mut direct).unwrap();
                } else {
                    try_step_day_observed_in_transaction(
                        &mut observed,
                        &mut |name, w| hashes.push((name.to_string(), checksum(w))),
                        &mut |w, rows| {
                            assert_eq!(rows.len(), w.st.n_countries);
                            settled.push(checksum(w));
                        },
                    )
                    .unwrap();
                }
            });
        }
        assert_eq!(
            hashes.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
            [
                "start",
                "calendar",
                "planning",
                "market",
                "production",
                "sea_supply",
                "military",
                "supply",
                "hourly",
                "orders",
                "national_ai",
                "country",
                "cleanup",
                "boundary"
            ]
        );
        assert_eq!(settled, [hashes[3].1]);
        assert_eq!(hashes.last().unwrap().1, checksum(&direct));
        assert_eq!(aoww_core::testkit::world_bytes(&observed), aoww_core::testkit::world_bytes(&direct));
    }

    #[test]
    fn idle_assignments_do_not_bid_for_factory_inputs() {
        let mut w = market();
        let r = res::TUNGSTEN;
        // Work above the physical capacity of one factory cannot buy supplies,
        // even when the saved assignment survived the loss of other states.
        w.buildings.state_mil.fill(0);
        w.buildings.offsite_buildings.fill(Default::default());
        let s = w.state_owner.iter().position(|&c| c == 1).unwrap();
        w.buildings.state_mil[s] = 1;
        w.production.production_lines[1][0].factories = 1;
        let working = resource_need(&w)[1][r];
        assert!(working > 0);
        w.production.production_lines[1][0].factories = 10;
        assert_eq!(resource_need(&w)[1][r], working);
        w.buildings.state_mil[s] = 0;
        trade(&mut w);
        assert_eq!(w.commerce.trade.res_need[1][r], 0);
        assert_eq!(w.commerce.trade.res_imported[1][r], 0);
        assert_eq!(w.production.production_lines[1][0].factories, 10);
    }

    #[test]
    fn automatic_orders_credit_manual_deliveries() {
        let mut w = market();
        let state = w.state_owner.iter().position(|&c| c == 2).unwrap();
        w.resources.state_resources[state][res::TUNGSTEN] = 200;
        w.production.production_lines[1][0].remaining = Some(8);
        assert_eq!(resource_need(&w)[1][res::TUNGSTEN], 8);
        aoww_core::testkit::scenarios::add_trade(&mut w, CountryId(1), CountryId(2), res::TUNGSTEN as u8);
        assert!(w.commerce.trade.trades[1][0].manual);
        // A retained contract remains in force when automation resumes.
        w.commerce.trade.trade_manual[1] = false;
        trade(&mut w);
        assert_eq!(w.commerce.trade.res_imported[1][res::TUNGSTEN], 8);
        assert_eq!(w.commerce.trade.res_exported[2][res::TUNGSTEN], 8);
        assert_eq!(w.commerce.trade.trades[1].len(), 1);
    }

    #[test]
    fn manual_trade_reclaims_ai_capacity_only_after_a_valid_request() {
        let mut w = market();
        let host = aoww_core::sim::economy_rules();
        let buy = |w: &mut World, resource| aoww_sim_economy::trade::add_trade(w, host, CountryId(0), CountryId(2), resource);
        let civ = aoww_sim_economy::trade::economy_for_imports(&w, host)[0].1;
        let capacity = aoww_sim_economy::trade::free_civs(&w, host, 0, civ);
        assert!(capacity > 0);
        buy(&mut w, res::TUNGSTEN as u8);
        let deal = &mut w.commerce.trade.trades[0][0];
        deal.manual = false;
        deal.factories = capacity.try_into().unwrap();
        w.commerce.trade.trade_manual[0] = false;
        assert_eq!(aoww_sim_economy::trade::free_civs(&w, host, 0, civ), 0);
        buy(&mut w, u8::MAX);
        assert!(!w.commerce.trade.trade_manual[0]);
        assert!(!w.commerce.trade.trades[0][0].manual);
        buy(&mut w, res::TUNGSTEN as u8);
        assert!(w.commerce.trade.trade_manual[0]);
        assert_eq!(w.commerce.trade.trades[0].len(), 1);
        assert_eq!(w.commerce.trade.trades[0][0].factories, 1);
        assert!(w.commerce.trade.trades[0][0].manual);
    }

    #[test]
    fn an_unresearched_line_does_not_invent_ai_demand_but_manual_orders_still_trade() {
        let mut w = market();
        w.research.researched[1].fill(false);
        assert!(
            aoww_core::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(1), EquipmentType::Artillery)
                .is_err()
        );
        assert_eq!(resource_need(&w)[1][res::TUNGSTEN], 0);
        trade(&mut w);
        assert_eq!(w.commerce.trade.res_imported[1][res::TUNGSTEN], 0);
        aoww_core::testkit::scenarios::add_trade(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(2), res::TUNGSTEN as u8);
        trade(&mut w);
        assert_eq!(w.commerce.trade.res_imported[0][res::TUNGSTEN], 8);
        assert_eq!(w.commerce.trade.res_imported[1][res::TUNGSTEN], 0);
    }

    #[test]
    fn a_country_short_of_a_resource_offers_none_of_it() {
        let mut w = market();
        let need = resource_need(&w)[1][res::TUNGSTEN];
        let s = w.state_owner.iter().position(|&owner| owner == 1).unwrap();
        w.resources.state_resources[s][res::TUNGSTEN] = need / 2;
        let production = aoww_core::testkit::scenarios::resource_production(&w);
        assert!(production[1][res::TUNGSTEN] > 0 && production[1][res::TUNGSTEN] < need);
        let (offers, extra) = aoww_sim_economy::trade::market_offers(&w, aoww_core::sim::economy_rules(), &production);
        assert_eq!(offers[1][res::TUNGSTEN] + extra[1][res::TUNGSTEN], 0, "a short country exports none of what it needs");
        let surplus = production[2][res::TUNGSTEN] - resource_need(&w)[2][res::TUNGSTEN];
        assert!(offers[2][res::TUNGSTEN] > 0 && offers[2][res::TUNGSTEN] + extra[2][res::TUNGSTEN] <= surplus);
    }

    #[test]
    fn a_fuel_store_below_its_reserve_asks_for_oil_and_buys_it() {
        let mut w = market();
        let state = w.state_owner.iter().position(|&c| c == 2).unwrap();
        w.resources.state_resources[state][res::OIL] = 200;
        w.pools.max_fuel.fill(200_000);
        w.pools.fuel.fill(100_000);
        trade(&mut w);
        assert_eq!(w.commerce.trade.res_need[1][res::OIL], 0, "a store at its reserve asks for none");
        assert_eq!(w.commerce.trade.res_imported[1][res::OIL], 0);
        // 14,400 short of the reserve over 30 days, at 48 fuel a unit of oil.
        w.pools.fuel[1] = 85_600;
        assert_eq!(resource_need(&w)[1][res::OIL], 10);
        w.pools.fuel[1] = 85_599;
        assert_eq!(resource_need(&w)[1][res::OIL], 11, "a part of a unit counts as one");
        trade(&mut w);
        let bought = w.commerce.trade.res_imported[1][res::OIL];
        assert!(bought > 0, "{bought}");
        let before = w.pools.fuel[1];
        aoww_core::testkit::steps::production(&mut w);
        assert!(w.pools.fuel[1] >= before + i64::from(bought) * 48, "the oil becomes fuel");
        // A seller short itself keeps what its own store asks for.
        w.pools.fuel[2] = 0;
        let production = aoww_core::testkit::scenarios::resource_production(&w);
        let (offers, extra) = aoww_sim_economy::trade::market_offers(&w, aoww_core::sim::economy_rules(), &production);
        assert!(offers[2][res::OIL] + extra[2][res::OIL] <= production[2][res::OIL] - resource_need(&w)[2][res::OIL]);
    }

    #[test]
    fn the_resource_penalty_follows_the_size_of_the_shortage() {
        let mut w = market();
        let penalty = |w: &World| w.production.production_lines[1][0].penalty;
        w.commerce.trade.res_shortage[1][res::TUNGSTEN] = 0.01;
        for _ in 0..5 {
            aoww_core::testkit::scenarios::production(&mut w);
        }
        assert_eq!(penalty(&w), 10, "a 1% shortage costs 1% of output, not half of it");
        w.commerce.trade.res_shortage[1][res::TUNGSTEN] = 0.2;
        aoww_core::testkit::scenarios::production(&mut w);
        assert_eq!(penalty(&w), 60, "it rises towards a larger shortage at the daily step");
        for _ in 0..10 {
            aoww_core::testkit::scenarios::production(&mut w);
        }
        assert_eq!(penalty(&w), 200);
        w.commerce.trade.res_shortage[1][res::TUNGSTEN] = 0.9;
        for _ in 0..10 {
            aoww_core::testkit::scenarios::production(&mut w);
        }
        assert_eq!(penalty(&w), 500, "the penalty is capped at half the output");
        w.commerce.trade.res_shortage[1][res::TUNGSTEN] = 0.0;
        aoww_core::testkit::scenarios::production(&mut w);
        assert_eq!(penalty(&w), 450, "and recovers by the daily step");
    }

    #[test]
    fn manual_contract_stops_when_either_party_dies_or_war_begins() {
        for case in 0..3 {
            let mut w = market();
            aoww_core::testkit::scenarios::add_trade(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(2), res::TUNGSTEN as u8);
            match case {
                0 => declare_war(&mut w, CountryId(0), CountryId(2)),
                1 => w.alive[2] = false,
                _ => w.alive[0] = false,
            }
            trade(&mut w);
            assert!(w.commerce.trade.trades[0].is_empty());
            assert_eq!(w.commerce.trade.res_imported[0][res::TUNGSTEN], 0);
            assert_eq!(aoww_sim_economy::trade::trade_civs(&w, 0), 0);
        }
    }

    #[test]
    fn manual_delivery_is_capped_when_seller_output_falls() {
        let mut w = market();
        aoww_core::testkit::scenarios::add_trade(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(2), res::TUNGSTEN as u8);
        for resources in &mut w.resources.state_resources {
            resources[res::TUNGSTEN] = 0;
        }
        let s = w.state_owner.iter().position(|&owner| owner == 2).unwrap();
        w.resources.state_resources[s][res::TUNGSTEN] = 12;
        trade(&mut w);
        assert_eq!(w.commerce.trade.trades[0][0].factories, 1, "the contract survives reduced output");
        assert_eq!(w.commerce.trade.res_imported[0][res::TUNGSTEN], 3);
        assert_eq!(w.commerce.trade.res_exported[2][res::TUNGSTEN], 3);
        assert_eq!(w.commerce.trade.res_imported[1][res::TUNGSTEN], 0);
    }

    #[test]
    fn a_contract_shrinks_to_the_deals_its_seller_still_fills_and_ends_with_nothing() {
        let mut w = market();
        for resources in &mut w.resources.state_resources {
            resources[res::TUNGSTEN] = 0;
        }
        let s = w.state_owner.iter().position(|&owner| owner == 2).unwrap();
        w.resources.state_resources[s][res::TUNGSTEN] = 64;
        aoww_core::testkit::scenarios::add_trade(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(2), res::TUNGSTEN as u8);
        aoww_core::testkit::scenarios::add_trade(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(2), res::TUNGSTEN as u8);
        assert_eq!(aoww_sim_economy::trade::trade_civs(&w, 0), 2);
        w.resources.state_resources[s][res::TUNGSTEN] = 32;
        trade(&mut w);
        assert_eq!(w.commerce.trade.trades[0][0].factories, 1, "the buyer stops paying for the deal that no longer ships");
        assert_eq!(w.commerce.trade.res_imported[0][res::TUNGSTEN], 8);
        w.resources.state_resources[s][res::TUNGSTEN] = 0;
        trade(&mut w);
        assert!(w.commerce.trade.trades[0].is_empty(), "a contract that delivers nothing ends");
        assert_eq!(aoww_sim_economy::trade::trade_civs(&w, 0), 0);
    }

    #[test]
    fn export_deals_add_civilian_factories_everywhere_but_the_import_budget() {
        let mut w = market();
        aoww_core::testkit::scenarios::add_trade(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(2), res::TUNGSTEN as u8);
        let (all, budget) = (aoww_core::testkit::scenarios::economy(&w), aoww_core::testkit::scenarios::economy_for_imports(&w));
        assert_eq!(all[2], (budget[2].0, budget[2].1 + 1, budget[2].2), "the seller earns a factory per deal");
        assert_eq!((all[0], all[1]), (budget[0], budget[1]), "a buyer pays in `free_civs`, not here");
    }

    #[test]
    fn overlord_contract_uses_private_share_before_public_supply() {
        let mut w = market();
        w.diplomacy.subjects.overlord[2] = Some(0);
        w.diplomacy.subjects.autonomy_state[2] = "autonomy_puppet".into();
        aoww_core::testkit::scenarios::add_trade(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(2), res::TUNGSTEN as u8);
        trade(&mut w);
        assert_eq!(w.commerce.trade.res_imported[0][res::TUNGSTEN], 8);
        assert_eq!(w.commerce.trade.res_imported[1][res::TUNGSTEN], 8, "public supply remains available");
        assert_eq!(w.commerce.trade.res_exported[2][res::TUNGSTEN], 16);
    }
}

#[cfg(test)]
mod consumer_goods_tests {
    use aoww_core::sim::{Trade, WarMode, res};
    #[cfg(test)]
    use aoww_core::testkit::scenarios::construction_budget;
    use aoww_core::testkit::scenarios::consumer_goods_factories;
    use aoww_core::testkit::scenarios::free_civs_without_intel;

    #[test]
    fn consumer_goods_count_military_and_damaged_factories_without_export_income() {
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        w.buildings.state_civ.fill(0);
        w.buildings.state_mil.fill(0);
        w.buildings.state_civ_damage.fill(0);
        w.buildings.state_mil_damage.fill(0);
        w.buildings.offsite_buildings.fill([0; 3]);
        let state = (0..w.st.states.len())
            .find(|&s| {
                aoww_core::sim::world_map_state::state_holder(&w, s) == 0
                    && aoww_core::sim::world_map_state::state_has_core(&w, aoww_core::sim::CountryId(0), s)
            })
            .unwrap();
        w.buildings.state_civ[state] = 20;
        w.buildings.state_mil[state] = 20;
        w.buildings.state_civ_damage[state] = 5;
        w.buildings.state_mil_damage[state] = 5;
        w.countries.country_mods[0].consumer_goods = 0.4;
        w.countries.country_mods[0].consumer_goods_set = true;
        w.countries.country_mods[0].consumer_goods_factor = -0.5;
        assert_eq!(consumer_goods_factories(&w, 0), 10);
        w.commerce.trade.trades[1].push(Trade { seller: 0, res: res::STEEL as u8, factories: 25, manual: true, sea: false });
        assert_eq!(consumer_goods_factories(&w, 0), 10, "earned trade factories do not enter the physical base");
        assert_eq!(
            construction_budget(&w, 0, 20).0,
            free_civs_without_intel(&w, 0, 20).max(0),
            "construction and trade share the consumer goods charge"
        );
        w.countries.country_mods[0].consumer_goods = 0.0;
        assert_eq!(consumer_goods_factories(&w, 0), 5, "explicit zero law still respects the native minimum fraction");
    }
}

#[cfg(test)]
mod industrial_infrastructure_tests {
    use aoww_core::country_ai::BuildingKind;
    use aoww_core::sim::CountryId;
    use aoww_core::sim::{FULL, WarMode, res};
    use aoww_core::testkit::scenarios::complete_project;
    use aoww_core::testkit::scenarios::repair_nuclear_building;
    use aoww_sim_economy::trade::industrial_infrastructure_resource_bonus;
    #[test]
    fn physical_industrial_keystone_completion_damage_repair_and_working_infra_resources() {
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        let state = (0..w.st.states.len())
            .find(|&s| {
                aoww_core::sim::world_map_state::state_holder(&w, s) == 0
                    && aoww_core::sim::world_map_state::state_has_core(&w, aoww_core::sim::CountryId(0), s)
            })
            .unwrap();
        let provinces = w.st.states[state].provinces.clone();
        let province = provinces[0];
        {
            let st = std::sync::Arc::make_mut(&mut w.st);
            for (name, frame) in [("energy_infrastructure", 30), ("industrial_infrastructure", 31)] {
                std::sync::Arc::make_mut(&mut st.buildings).defs.insert(
                    name.into(),
                    aoww_core::buildings::BuildingDef {
                        name: name.into(),
                        base_cost: 12_000,
                        icon_frame: frame,
                        state_max: 1,
                        shares_slots: true,
                        level_cap_group: "infrastructure_keystone".into(),
                        infrastructure_construction_effect: true,
                        state_modifiers: if name == "industrial_infrastructure" {
                            [("local_resource_gain_efficiency_per_infrastructure".into(), 0.10)].into()
                        } else {
                            Default::default()
                        },
                        ..Default::default()
                    },
                );
            }
            for &p in &provinces {
                st.infra[p as usize] = 2;
            }
        }
        w.buildings.state_civ[state] = 0;
        w.buildings.state_mil[state] = 0;
        w.buildings.state_dock[state] = 0;
        w.buildings.state_air_base[state] = 0;
        w.buildings.state_refinery[state] = 0;
        w.buildings.state_energy_infrastructure[state] = 0;
        w.buildings.state_industrial_infrastructure[state] = 0;
        w.production.build_queue.iter_mut().for_each(Vec::clear);
        for &p in &provinces {
            w.buildings.infra_bonus[p as usize] = 0;
            w.buildings.infra_damage[p as usize] = 0;
        }
        let gains = |w: &aoww_core::sim::World| {
            aoww_sim_economy::trade::resource_project_gains(w, aoww_core::sim::economy_rules(), CountryId(0), state)
        };
        w.resources.state_resources.fill([0; res::N]);
        w.resources.state_resources[state][res::STEEL] = 100;
        w.state_grid.state_eff[state] = FULL;
        assert_eq!(gains(&w).map(|row| row[res::STEEL]), [0, 20]);
        w.resources.resource_rights.push(aoww_core::sim::resource_effects::ResourceRight {
            grantor: 0,
            receiver: 1,
            state: state as u32,
            resources: 1 << res::STEEL,
        });
        assert_eq!(gains(&w).map(|row| row[res::STEEL]), [0, 0], "concessions belong to the receiver");
        w.resources.resource_rights.clear();
        assert_eq!(aoww_core::country_ai::queueable_levels(&w, 0, state as u32, province, BuildingKind::IndustrialInfrastructure), 1);
        assert!(complete_project(
            &mut w,
            0,
            aoww_core::country_ai::Project {
                state: state as u32,
                province,
                kind: BuildingKind::IndustrialInfrastructure,
                ..Default::default()
            }
        ));
        assert_eq!(aoww_core::country_ai::queueable_levels(&w, 0, state as u32, province, BuildingKind::EnergyInfrastructure), 0);
        assert!((industrial_infrastructure_resource_bonus(&w, state) - 0.2).abs() < 1e-9);
        w.resources.state_resources.fill([0; res::N]);
        w.resources.state_resources[state][res::STEEL] = 100;
        w.state_grid.state_eff[state] = FULL;
        assert_eq!(aoww_core::testkit::scenarios::resource_production(&w)[0][res::STEEL], 120);
        assert_eq!(gains(&w)[0][res::STEEL], 10);
        let mut capped = w.clone();
        for (cap, expected) in [(0, 0), (2, 0), (3, 10)] {
            std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut capped.st).buildings).defs.insert(
                "infrastructure".into(),
                aoww_core::buildings::BuildingDef { state_cap_known: true, state_max: cap, ..Default::default() },
            );
            assert_eq!(gains(&capped)[0][res::STEEL], expected);
        }
        let mut improved = w.clone();
        assert!(complete_project(
            &mut improved,
            0,
            aoww_core::country_ai::Project { state: state as u32, kind: BuildingKind::Infrastructure, ..Default::default() }
        ));
        assert_eq!(aoww_core::testkit::scenarios::resource_production(&improved)[0][res::STEEL], 130);
        for &p in &provinces {
            w.buildings.infra_damage[p as usize] = 1;
        }
        assert_eq!(aoww_core::testkit::scenarios::resource_production(&w)[0][res::STEEL], 110);
        aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, state, 0, BuildingKind::IndustrialInfrastructure, 1);
        assert_eq!(w.buildings.state_industrial_infrastructure[state], 0);
        assert_eq!(aoww_core::testkit::scenarios::resource_production(&w)[0][res::STEEL], 100);
        assert_eq!(
            aoww_core::country_ai::queueable_levels(&w, 0, state as u32, province, BuildingKind::EnergyInfrastructure),
            0,
            "damaged keystone still occupies its group"
        );
        assert!(repair_nuclear_building(&mut w, CountryId(0), state as u32, 0, BuildingKind::IndustrialInfrastructure));
        assert_eq!(aoww_core::testkit::scenarios::resource_production(&w)[0][res::STEEL], 110);
        let bytes = aoww_core::testkit::encode_world(&w).unwrap();
        let mut restored = w.clone();
        restored.buildings.state_industrial_infrastructure.fill(0);
        aoww_core::testkit::decode_world(&mut restored, bytes).unwrap();
        assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    }
}
