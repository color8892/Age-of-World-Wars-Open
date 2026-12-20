use aoww_core::sim::PeaceParticipant;
use aoww_core::sim::PeacePending;
use aoww_core::sim::PeaceRules;
use aoww_core::testkit::scenarios::grant_turn;

#[test]
fn turn_distribution_is_bounded() {
    let r = PeaceRules::default();
    let mut p = PeacePending { participants: vec![PeaceParticipant { allocation: 100., ..Default::default() }], ..Default::default() };
    for i in 0..10 {
        p.turn = i;
        grant_turn(&mut p, &r);
    }
    assert_eq!(p.participants[0].granted, 100.);
}
#[test]
fn early_minor_boost_never_issues_extra_total_allocation() {
    let r = PeaceRules::default();
    let mut p = PeacePending {
        participants: vec![
            PeaceParticipant { allocation: 1., ..Default::default() },
            PeaceParticipant { allocation: 999., ..Default::default() },
        ],
        ..Default::default()
    };
    grant_turn(&mut p, &r);
    assert_eq!(p.participants[0].granted, 1.);
    assert_eq!(p.participants[1].granted, 199.8);
}

#[cfg(test)]
mod conference_tests {
    use aoww_core::sim::Command;
    use aoww_core::sim::CountryId;
    use aoww_core::sim::Fleet;
    use aoww_core::sim::PeaceAction;
    use aoww_core::sim::PeaceBid;
    use aoww_core::sim::PeaceCommand;
    use aoww_core::sim::PeaceParticipant;
    use aoww_core::sim::PeacePending;
    use aoww_core::sim::WarContribution;
    use aoww_core::sim::WarMode;
    use aoww_core::sim::World;
    use aoww_core::sim::lend_lease::set_game_rule;
    use aoww_core::sim::unit_fuel;
    use aoww_core::testkit::diplomacy::finish_peace_conference;
    use aoww_core::testkit::scenarios::apply_peace;
    use aoww_core::testkit::scenarios::record_peace_capture;
    use aoww_core::testkit::steps::apply_command;
    use aoww_core::testkit::steps::autonomy_rank;
    use aoww_sim_politics::peace::peace_state_value;
    use std::sync::Arc;
    #[test]
    fn actual_subject_conference_retains_native_share_and_transfers_snapshot_once() {
        let mut data = aoww_core::testkit::grid_data(24, 6, &["AAA", "BBB", "CCC", "DDD"], 2, 2);
        data.autonomy_states = vec![aoww_core::game_data::AutonomyStateDef {
            id: "test_subject".into(),
            peace_score_ratio_transferred_to_overlord: 0.1,
            ..Default::default()
        }];
        data.game_rules =
            Arc::new(aoww_core::game_rules::from_texts(&["peace_score_to_overlord={default={name=YES} option={name=NO}}".into()], &[]));
        let mut original = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
        original.war.peace_conference = true;
        original.diplomacy.subjects.overlord[2] = Some(0);
        original.diplomacy.subjects.overlord[3] = Some(2);
        original.diplomacy.subjects.autonomy_state[2] = "test_subject".into();
        original.diplomacy.subjects.autonomy_state[3] = "test_subject".into();
        for (actor, score) in [(0, 20.0), (2, 100.0), (3, 200.0)] {
            original.wars.declare(actor, 1);
            original.war.war_contribution.push(WarContribution { actor, enemy: 1, score });
        }
        for (option, expected) in [("YES", [30.0, 110.0, 180.0]), ("NO", [20.0, 100.0, 200.0])] {
            let mut w = original.clone();
            assert!(set_game_rule(&mut w, "peace_score_to_overlord", option));
            assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, 1));
            let conference = &w.war.peace_pending[0];
            assert_eq!(conference.participants.iter().map(|p| p.country).collect::<Vec<_>>(), [0, 2, 3]);
            assert_eq!(conference.participants.iter().map(|p| p.contribution).collect::<Vec<_>>(), expected);
            assert_eq!(conference.participants.iter().map(|p| p.contribution).sum::<f64>(), 320.0);
            let before = conference.participants.clone();
            assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, 1));
            assert_eq!(
                w.war.peace_pending[0].participants.iter().map(|p| p.contribution).collect::<Vec<_>>(),
                before.iter().map(|p| p.contribution).collect::<Vec<_>>()
            );
        }
        let mut missing = original.clone();
        missing.diplomacy.subjects.autonomy_state[2] = "unknown_tier".into();
        assert!(aoww_core::testkit::steps::hold_peace_conference(&mut missing, 1));
        assert!(missing.war.peace_pending.is_empty(), "unknown tier cannot invent a transfer ratio");
        let mut absent_master = original;
        absent_master.wars.end(0, 1);
        assert!(aoww_core::testkit::steps::hold_peace_conference(&mut absent_master, 1));
        assert_eq!(
            absent_master.war.peace_pending[0].participants.iter().map(|p| (p.country, p.contribution)).collect::<Vec<_>>(),
            [(2, 120.0), (3, 180.0)]
        );
    }
    fn fixture() -> (World, u32) {
        let data = aoww_core::testkit::grid_data(18, 6, &["GER", "POL", "FRA"], 2, 2);
        let mut w = aoww_core::sim::new_world(std::sync::Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
        let s = w.state_owner.iter().position(|&c| c == 1).unwrap() as u32;
        w.war.peace_pending.push(PeacePending {
            defeated: 1,
            defeated_countries: vec![1],
            winner: 0,
            deadline: 30,
            states: vec![s],
            participants: vec![
                PeaceParticipant { country: 0, allocation: 10000., granted: 10000., ..Default::default() },
                PeaceParticipant { country: 2, allocation: 10000., granted: 10000., ..Default::default() },
            ],
            ..Default::default()
        });
        (w, s)
    }
    #[test]
    fn serde_peace_world_roundtrip_and_continuation_preserve_pending_bids() {
        let (mut w, state) = fixture();
        w.wars.declare(0, 1);
        w.wars.declare(2, 1);
        w.war.peace_conference = true;
        w.war.peace_pending[0].limited_pairs = Some(vec![(0, 1), (1, 2)]);
        w.war.peace_pending[0].limited_contexts = vec![(0, 1, 0), (1, 2, 0)];
        w.war.war_contribution.push(WarContribution { actor: 0, enemy: 1, score: 12.125 });
        aoww_core::sim::peace::peace_demand(&mut w, 1, 0, state, 0, PeaceAction::Take).unwrap();
        let path = aoww_core::testkit::TempSave::new("serde-peace");
        let before = aoww_core::sim::world_day::checksum(&w);
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "serialization changed the running conference");
        let mut restored = w.clone();
        restored.war.peace_pending.clear();
        restored.war.war_contribution.clear();
        aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
        assert_eq!(aoww_core::testkit::world_bytes(&restored), aoww_core::testkit::world_bytes(&w));
        aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
        aoww_core::sim::peace::peace_submit(&mut restored, 1, 0);
        aoww_core::sim::world_day::step_day(&mut w);
        aoww_core::sim::world_day::step_day(&mut restored);
        assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
        assert_eq!(aoww_core::testkit::world_bytes(&restored), aoww_core::testkit::world_bytes(&w));
    }
    #[test]
    fn peace_final_extinction_loses_only_dead_fleet_buffer_and_saves_immediately() {
        let (mut w, _) = fixture();
        let defeated = 1u16;
        let survivor = 2u16;
        let mut fleet_ids = Vec::new();
        for owner in [defeated, survivor] {
            let id = w.naval.fleet_registry.next_fleet_id;
            w.naval.fleet_registry.next_fleet_id += 1;
            w.naval.fleet_registry.fleets.push(Fleet {
                id,
                owner,
                base_prov: w.capital[owner as usize].raw(),
                screens: 1,
                ..Default::default()
            });
            w.pools.ships[owner as usize] += 1;
            fleet_ids.push(id);
        }
        let [dead_fleet, live_fleet] = [fleet_ids[0], fleet_ids[1]];
        for (owner, id, stored) in [(defeated, dead_fleet, 7_000_000), (survivor, live_fleet, 11_000_000)] {
            w.logistics.unit_fuel_buffers.push(unit_fuel::UnitFuelBuffer {
                branch: 1,
                owner,
                id,
                capacity_micro: stored,
                stored_micro: stored,
                transferred_micro: stored,
                last_refill_hour: Some(0),
                ..Default::default()
            });
        }
        w.logistics.unit_fuel_buffers.sort_by_key(|b| (b.branch, b.owner, b.id));
        w.logistics.unit_fuel_last_hour = Some(0);
        w.pools.max_fuel[survivor as usize] = 1_000;
        w.pools.fuel[survivor as usize] = 17;
        w.air.fuel_carry[survivor as usize] = 250_000;
        let survivor_pool = (w.pools.fuel[survivor as usize], w.air.fuel_carry[survivor as usize]);
        let mut partial = w.clone();
        let retained_state = partial.war.peace_pending[0].states[0];
        assert!(partial.state_owner.iter().filter(|&&owner| owner == defeated).count() > 1);
        partial.war.peace_pending[0].bids.push(PeaceBid {
            bidder: 0,
            recipient: 0,
            state: retained_state,
            settled: true,
            ..Default::default()
        });
        finish_peace_conference(&mut partial, defeated);
        assert!(partial.alive[defeated as usize]);
        let retained = partial.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.id == dead_fleet).unwrap();
        assert_eq!(
            (retained.stored_micro, retained.lost_micro),
            (7_000_000, 0),
            "a defeated country that keeps land retains its actual fleet oil"
        );
        let losing_states: Vec<u32> =
            w.state_owner.iter().enumerate().filter_map(|(s, &owner)| (owner == defeated).then_some(s as u32)).collect();
        w.war.peace_pending[0].states = losing_states.clone();
        w.war.peace_pending[0].bids = losing_states
            .into_iter()
            .map(|state| PeaceBid { bidder: 0, recipient: 0, state, settled: true, ..Default::default() })
            .collect();

        finish_peace_conference(&mut w, defeated);
        assert!(!w.alive[defeated as usize]);
        assert!(w.alive[survivor as usize]);
        let dead = w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.id == dead_fleet).unwrap();
        assert_eq!((dead.stored_micro, dead.lost_micro), (0, 7_000_000));
        let live = w.logistics.unit_fuel_buffers.iter().find(|b| b.branch == 1 && b.id == live_fleet).unwrap();
        assert_eq!((live.stored_micro, live.lost_micro), (11_000_000, 0));
        assert_eq!((w.pools.fuel[survivor as usize], w.air.fuel_carry[survivor as usize]), survivor_pool);
        let path = aoww_core::testkit::TempSave::new("peace-fleet-fuel");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let mut resumed = w.clone();
        resumed.logistics.unit_fuel_buffers.clear();
        aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
        assert_eq!(resumed.logistics.unit_fuel_buffers, w.logistics.unit_fuel_buffers);
        assert_eq!(aoww_core::testkit::world_bytes(&resumed), aoww_core::testkit::world_bytes(&w));
    }
    #[test]
    fn demands_reserve_once_and_contests_require_paid_rebid() {
        let (mut w, s) = fixture();
        let cost = aoww_core::sim::peace::peace_cost(&w, 1, 0, s, 0, PeaceAction::Take).unwrap();
        aoww_core::sim::peace::peace_demand(&mut w, 1, 0, s, 0, PeaceAction::Take).unwrap();
        aoww_core::sim::peace::peace_demand(&mut w, 1, 0, s, 0, PeaceAction::Take).unwrap();
        assert_eq!(w.war.peace_pending[0].participants[0].spent, cost);
        aoww_core::sim::peace::peace_demand(&mut w, 1, 2, s, 2, PeaceAction::Take).unwrap();
        aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
        aoww_core::sim::peace::peace_submit(&mut w, 1, 2);
        assert!(w.war.peace_pending[0].bids.iter().all(|b| !b.settled && b.cost == 0.));
        assert_eq!(w.war.peace_pending[0].participants[0].spent, 0.);
        aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
        aoww_core::sim::peace::peace_submit(&mut w, 1, 2);
        assert!(w.war.peace_pending[0].bids.iter().all(|b| !b.settled));
        aoww_core::sim::peace::peace_demand(&mut w, 1, 0, s, 0, PeaceAction::Take).unwrap();
        aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
        aoww_core::sim::peace::peace_submit(&mut w, 1, 2);
        assert!(w.war.peace_pending[0].bids.iter().any(|b| b.bidder == 0 && b.settled));
    }
    #[test]
    fn an_uncontested_claim_can_be_challenged_and_refunds_once() {
        let (mut w, s) = fixture();
        aoww_core::sim::peace::peace_demand(&mut w, 1, 0, s, 0, PeaceAction::Take).unwrap();
        aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
        aoww_core::sim::peace::peace_submit(&mut w, 1, 2);
        let challenge = aoww_core::sim::peace::peace_cost(&w, 1, 2, s, 2, PeaceAction::Take).unwrap();
        assert!(challenge > peace_state_value(&w, s as usize));
        aoww_core::sim::peace::peace_demand(&mut w, 1, 2, s, 2, PeaceAction::Take).unwrap();
        aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
        aoww_core::sim::peace::peace_submit(&mut w, 1, 2);
        assert!(w.war.peace_pending[0].bids.iter().all(|b| !b.settled));
        let spent = w.war.peace_pending[0].participants[1].spent;
        aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
        aoww_core::sim::peace::peace_submit(&mut w, 1, 2);
        assert_eq!(w.war.peace_pending[0].participants[1].spent, spent);
    }
    #[test]
    fn puppet_and_liberation_apply_only_at_treaty_completion() {
        for action in [PeaceAction::Puppet, PeaceAction::Liberate] {
            let (mut w, s) = fixture();
            w.diplomacy.subjects.overlord[1] = Some(2);
            w.diplomacy.subjects.autonomy_freedom[1] = 8765;
            w.diplomacy.subjects.autonomy_freedom_remainder[1] = 123;
            w.diplomacy.factions.leader[0] = Some(0);
            w.diplomacy.factions.leader[1] = Some(1);
            w.diplomacy.factions.leader[2] = Some(1);
            aoww_core::testkit::scenarios::set_state_core(&mut w, s as usize, CountryId(2), true);
            assert!(
                aoww_core::sim::peace::peace_cost(&w, 1, 0, s, 2, action).is_none(),
                "a winning participant cannot be puppeted or liberated"
            );
            aoww_core::sim::peace::peace_demand(&mut w, 1, 0, s, 1, action).unwrap();
            let other = w.state_owner.iter().enumerate().find(|&(i, &owner)| owner == 1 && i != s as usize).unwrap().0 as u32;
            w.war.peace_pending[0].states.push(other);
            let conflicting = if action == PeaceAction::Puppet { PeaceAction::Liberate } else { PeaceAction::Puppet };
            assert!(
                aoww_core::sim::peace::peace_demand(&mut w, 1, 2, other, 1, conflicting).is_err(),
                "distinct state bids cannot overwrite one country's disposition"
            );
            if action == PeaceAction::Puppet {
                assert!(
                    aoww_core::sim::peace::peace_demand(&mut w, 1, 2, other, 1, action).is_err(),
                    "distinct states cannot establish competing overlords"
                );
            }
            assert_eq!(w.diplomacy.subjects.overlord[1], Some(2));
            aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
            aoww_core::sim::peace::peace_submit(&mut w, 1, 2);
            finish_peace_conference(&mut w, 1);
            assert_eq!(w.state_owner[s as usize], 1);
            assert_eq!(
                w.diplomacy.subjects.autonomy_freedom[1],
                if action == PeaceAction::Puppet {
                    (autonomy_rank(&w, "autonomy_puppet").unwrap() * 10000.0).round() as u16
                } else {
                    10000
                }
            );
            assert_eq!(w.diplomacy.subjects.autonomy_freedom_remainder[1], 0);
            assert_eq!(w.diplomacy.factions.leader[1], if action == PeaceAction::Puppet { Some(0) } else { None });
            assert_ne!(w.diplomacy.factions.leader[2], Some(1), "the old faction must no longer name the recipient as leader");
            assert_eq!(w.diplomacy.subjects.overlord[1], if action == PeaceAction::Puppet { Some(0) } else { None });
        }
    }
    #[test]
    fn submitting_twice_does_not_issue_another_turn() {
        let (mut w, _) = fixture();
        aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
        aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
        assert_eq!(w.war.peace_pending[0].turn, 0);
        aoww_core::sim::peace::peace_submit(&mut w, 1, 2);
        assert_eq!(w.war.peace_pending[0].turn, 1);
        let granted = w.war.peace_pending[0].participants[0].granted;
        aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
        aoww_core::sim::peace::peace_submit(&mut w, 1, 0);
        assert_eq!(w.war.peace_pending[0].turn, 1);
        assert_eq!(w.war.peace_pending[0].participants[0].granted, granted);
        assert!(
            aoww_core::sim::peace::peace_validate_command(
                &w,
                &Command::Peace(aoww_core::sim::PeaceCommand::PeaceSubmit { owner: CountryId(0), defeated: 1 })
            )
            .is_err()
        );
        let done = Command::Peace(aoww_core::sim::PeaceCommand::PeaceDone { owner: CountryId(0), defeated: 1 });
        assert!(aoww_core::sim::peace::peace_validate_command(&w, &done).is_ok(), "a submitted negotiator may exit while waiting");
        apply_command(&mut w, &done).unwrap();
        assert!(w.war.peace_pending[0].participants[0].done);
        assert_eq!(w.war.peace_pending[0].turn, 1);
    }
    #[test]
    fn all_done_finishes_without_automatic_extra_demands() {
        let (mut w, s) = fixture();
        for x in &mut w.war.peace_pending[0].participants {
            x.done = true;
            x.submitted = true;
        }
        aoww_core::testkit::steps::tick_peace_conferences(&mut w);
        assert!(w.war.peace_pending.is_empty());
        assert_eq!(w.state_owner[s as usize], 1);
        let (mut pending, state) = fixture();
        aoww_core::sim::peace::peace_demand(&mut pending, 1, 0, state, 0, PeaceAction::Take).unwrap();
        aoww_core::sim::peace::peace_submit(&mut pending, 1, 0);
        apply_peace(&mut pending, &PeaceCommand::PeaceDone { owner: CountryId(0), defeated: 1 }).unwrap();
        apply_peace(&mut pending, &PeaceCommand::PeaceDone { owner: CountryId(2), defeated: 1 }).unwrap();
        assert!(pending.war.peace_pending.is_empty(), "the final explicit exit closes immediately");
        aoww_core::testkit::steps::tick_peace_conferences(&mut pending);
        assert_eq!(pending.state_owner[state as usize], 0, "the final exit resolves existing paid demands before closing");
    }
    #[test]
    fn automatic_and_submitted_claims_use_the_same_settlement() {
        let (mut automatic, s) = fixture();
        automatic.war.peace_pending[0].participants[1].done = true;
        let mut manual = automatic.clone();
        aoww_core::sim::peace::peace_demand(&mut manual, 1, 0, s, 0, PeaceAction::Take).unwrap();
        aoww_core::sim::peace::peace_submit(&mut manual, 1, 0);
        aoww_core::testkit::steps::tick_peace_conferences(&mut automatic);
        assert_eq!(automatic.war.peace_pending[0].bids[0].cost, manual.war.peace_pending[0].bids[0].cost);
        assert_eq!(automatic.war.peace_pending[0].participants[0].spent, manual.war.peace_pending[0].participants[0].spent);
        finish_peace_conference(&mut automatic, 1);
        finish_peace_conference(&mut manual, 1);
        assert_eq!(automatic.state_owner, manual.state_owner);
    }
    #[test]
    fn capture_score_is_not_farmable_between_allies() {
        let (mut w, s) = fixture();
        w.wars.declare(0, 1);
        w.wars.declare(2, 1);
        let p = w.st.states[s as usize].capital;
        record_peace_capture(&mut w, 0, 1, p);
        record_peace_capture(&mut w, 2, 1, p);
        assert_eq!(w.war.war_capture_credit.len(), 1);
        assert_eq!(w.war.war_contribution.len(), 1);
    }
}

#[cfg(test)]
mod intelligence_faction_succession_tests {
    use aoww_core::sim::CountryId;
    use aoww_core::testkit::scenarios::peace_clear_faction;
    #[test]
    fn actual_peace_faction_cleanup_migrates_continuing_members_without_revoking_them() {
        let mut w = aoww_core::testkit::intelligence_coordination_world();
        aoww_core::sim::intelligence_coordination::set_spymaster(&mut w, CountryId(0), CountryId(1)).unwrap();
        aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(0), true).unwrap();
        aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(1), true).unwrap();
        peace_clear_faction(&mut w, CountryId(0));
        assert_eq!(w.diplomacy.factions.leader[0], None);
        assert_eq!(w.diplomacy.factions.leader[1], Some(1));
        assert!(!aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(0)));
        assert!(aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1)));
        assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 1), Some(1));
        assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_cooldown_left(&w, 1), 180);
    }
}
