//! Intelligence coordination commands, persistence and daily continuation.
use aoww_core::pdx::Script;
use aoww_core::save::Bin;
use aoww_core::sim::intel_preparation::retire_country_intelligence;
use aoww_core::sim::intelligence_coordination::clear_intelligence_coordination_country;
use aoww_core::sim::intelligence_coordination::migrate_intelligence_coordination;
use aoww_core::sim::intelligence_coordination::reconcile_intelligence_coordination;
use aoww_core::sim::intelligence_coordination::state_intelligence_coordination;
use aoww_core::sim::intelligence_coordination::tick_ai_plan_sharing;
use aoww_core::sim::intelligence_coordination::{IntelligenceCountrySettings, SpymasterAppointment};
use aoww_core::sim::{Agency, Command, CountryId, WarMode, World};
use aoww_sim_intel::intelligence_coordination::set_agency_emblem;
use std::sync::Arc;
fn fixture() -> World {
    aoww_core::testkit::intelligence_coordination_world()
}
fn roundtrip(w: &World) -> World {
    let path = aoww_core::testkit::TempSave::new("intel-coordination");
    aoww_core::sim::save_state::save_to(w, &path).expect("fixture must be a valid complete current-format save");
    let bytes = std::fs::read(&path).unwrap();
    let mut loaded = w.clone();
    loaded.intel.coordination = Default::default();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).expect("full Header/load validation");
    aoww_core::sim::save_state::save_to(&loaded, &path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(w));
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(w));
    loaded
}
#[test]
fn appointment_real_command_pays_correct_treasury_and_owns_unique_country_office() {
    let mut w = fixture();
    roundtrip(&w);
    Arc::make_mut(&mut w.st).installed_dlcs.remove("Thunder at Our Gates");
    let pp = w.politics.political_power[0];
    let initiative = w.diplomacy.factions.initiative[0];
    assert!(aoww_core::sim::intelligence_coordination::can_set_spymaster(&w, CountryId(1), CountryId(1)).is_err());
    assert!(aoww_core::sim::intelligence_coordination::can_set_spymaster(&w, CountryId(0), CountryId(u16::MAX)).is_err());
    w.people.agency[1].as_mut().unwrap().upgrades[0].1 = 2;
    assert!(aoww_core::sim::intelligence_coordination::can_set_spymaster(&w, CountryId(0), CountryId(1)).is_err());
    w.people.agency[1].as_mut().unwrap().upgrades[0].1 = 3;
    w.politics.political_power[0] = 4999;
    let bytes = aoww_core::testkit::world_bytes(&w);
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 1 })],
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
    w.politics.political_power[0] = pp;
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 1 })],
    );
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), Some(1));
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 1), Some(1));
    assert_eq!(w.politics.political_power[0], pp - 5000);
    assert_eq!(w.diplomacy.factions.initiative[0], initiative);
    assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_cooldown_left(&w, 0), 180);
    let (block, _) = aoww_core::pdx::parse("is_spymaster = yes");
    let trigger = Script::from_block(&block, &Default::default());
    assert_eq!(aoww_core::script::conditions::trigger(&w, &trigger, 1), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &trigger, 0), Some(false));
    let bytes = aoww_core::testkit::world_bytes(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 1 }),
            Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 0 }),
        ],
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
    w.day += 180;
    let before = w.politics.political_power[0];
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 0 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 0 })],
    );
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 1), Some(0));
    assert_eq!(w.politics.political_power[0], before - 5000);
    roundtrip(&w);
    let mut dlc = fixture();
    Arc::make_mut(&mut dlc.st).installed_dlcs.insert("Thunder at Our Gates".into());
    let pp = dlc.politics.political_power[0];
    let fi = dlc.diplomacy.factions.initiative[0];
    aoww_core::testkit::assert_intelligence_matches_preview(
        &dlc,
        &Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut dlc,
        &[Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 1 })],
    );
    assert_eq!(dlc.politics.political_power[0], pp);
    assert_eq!(dlc.diplomacy.factions.initiative[0], fi - 1.0);
}
#[test]
fn native_weight_bands_floor_after_aggregate_and_feed_actual_recruitment_capacity() {
    let mut w = fixture();
    aoww_core::sim::intelligence_coordination::set_spymaster(&mut w, CountryId(0), CountryId(1)).unwrap();
    w.buildings.state_civ.fill(0);
    w.buildings.state_mil.fill(0);
    w.buildings.offsite_buildings.iter_mut().for_each(|r| *r = [0; 3]);
    for (factories, wanted) in [(0, 0.0), (9, 0.0), (10, 0.25), (49, 0.25), (50, 0.5)] {
        w.buildings.offsite_buildings[0][0] = factories;
        let rule = w.st.defines.spymaster.as_ref().unwrap();
        let weight = rule.member_slots.iter().rev().find(|r| factories as u32 >= r.1).unwrap().0;
        assert_eq!(weight, wanted);
        assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_extra_slots(&w, CountryId(1)), 0);
    }
    // Explicit synthetic weight 1.25 proves real consumer, not a UI-only flag.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).spymaster.as_mut().unwrap().member_slots = vec![(1.25, 0)];
    let ordinary = aoww_core::sim::operative_recruitment::operative_slot_capacity(&w, 0);
    assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_extra_slots(&w, CountryId(1)), 1);
    assert_eq!(aoww_core::sim::operative_recruitment::operative_slot_capacity(&w, 1), ordinary + 1);
    assert!(aoww_core::sim::cmd_intelligence::can_recruit_operative(&w, CountryId(1), 1).is_ok());
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(1), slot: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(1), slot: 1 })],
    );
    assert!(w.people.agency[1].as_ref().unwrap().operatives.iter().any(|o| o.slot == 1 && !o.ready));
    w.diplomacy.factions.leader[0] = None;
    assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_extra_slots(&w, CountryId(1)), 0);
    assert_eq!(aoww_core::sim::operative_recruitment::operative_slot_capacity(&w, 1), ordinary);
    assert!(aoww_core::sim::cmd_intelligence::can_recruit_operative(&w, CountryId(1), 1).is_err());
}
#[test]
fn office_membership_retirement_and_faction_successor_preserve_authority_and_cooldown() {
    let mut w = fixture();
    aoww_core::sim::intelligence_coordination::set_spymaster(&mut w, CountryId(0), CountryId(1)).unwrap();
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(1), true).unwrap();
    w.diplomacy.factions.leader[1] = None;
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), None);
    assert!(!aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1)));
    reconcile_intelligence_coordination(&mut w);
    assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_cooldown_left(&w, 0), 180);
    assert!(!w.intel.coordination.countries[1].share_plans);
    w.diplomacy.factions.leader[1] = Some(0);
    assert!(!aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1)));
    assert!(aoww_core::sim::intelligence_coordination::can_set_spymaster(&w, CountryId(0), CountryId(1)).is_err());
    retire_country_intelligence(&mut w, CountryId(1));
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), None);
    assert_eq!(w.intel.coordination.countries[1], IntelligenceCountrySettings::default());
    roundtrip(&w);
    let mut w = fixture();
    aoww_core::sim::intelligence_coordination::set_spymaster(&mut w, CountryId(0), CountryId(1)).unwrap();
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(0), true).unwrap();
    w.diplomacy.factions.leader[0] = Some(1);
    w.diplomacy.factions.leader[1] = Some(1);
    migrate_intelligence_coordination(&mut w, 0, 1);
    reconcile_intelligence_coordination(&mut w);
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), Some(1));
    assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_cooldown_left(&w, 1), 180);
    assert!(aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(0)));
    roundtrip(&w);
    clear_intelligence_coordination_country(&mut w, CountryId(1));
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), None);
}
#[test]
fn emblem_catalog_validation_projection_and_complete_save_are_real() {
    let mut w = fixture();
    let logos = aoww_core::sim::intelligence_coordination::agency_emblems(&w);
    assert_eq!(logos.len(), 2);
    for picture in ["", "../unexpected.png", "GFX_not_loaded"] {
        let bytes = aoww_core::testkit::world_bytes(&w);
        aoww_core::testkit::assert_intelligence_matches_preview(
            &w,
            &Command::Operations(aoww_core::sim::OperationsCommand::SetAgencyEmblem { owner: CountryId(0), picture: picture.into() }),
        );
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Operations(aoww_core::sim::OperationsCommand::SetAgencyEmblem { owner: CountryId(0), picture: picture.into() })],
        );
        assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
    }
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Operations(aoww_core::sim::OperationsCommand::SetAgencyEmblem { owner: CountryId(0), picture: logos[1].clone() })],
    );
    assert_eq!(aoww_core::sim::intelligence_coordination::agency_emblem(&w, CountryId(0)), Some(logos[1].as_str()));
    assert_eq!(aoww_core::sim::intelligence_coordination::agency_emblem(&w, CountryId(1)), None);
    roundtrip(&w);
    w.people.agency[0].as_mut().unwrap().created = false;
    assert!(aoww_core::sim::intelligence_coordination::can_set_agency_emblem(&w, CountryId(0), &logos[0]).is_err());
    assert!(aoww_core::sim::intelligence_coordination::can_set_agency_emblem(&w, CountryId(u16::MAX), &logos[0]).is_err());
}
#[test]
fn shared_overlay_requires_owner_consent_player_opt_in_and_current_nonhostile_faction() {
    let mut w = fixture();
    assert!(!aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, 0, CountryId(1)));
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Operations(aoww_core::sim::OperationsCommand::SetAlliedPlansVisible { owner: CountryId(0), enabled: true }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Operations(aoww_core::sim::OperationsCommand::SetAlliedPlansVisible { owner: CountryId(0), enabled: true })],
    );
    assert!(!aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, 0, CountryId(1)));
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Operations(aoww_core::sim::OperationsCommand::SetPlanSharing { owner: CountryId(1), enabled: true }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Operations(aoww_core::sim::OperationsCommand::SetPlanSharing { owner: CountryId(1), enabled: true })],
    );
    assert!(aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, 0, CountryId(1)));
    let foreign = w.army_command.battle_plans.iter().find(|p| p.owner == 1).unwrap().id;
    let _ = aoww_core::testkit::assert_world_unchanged!(
        w,
        aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::BattlePlan(aoww_core::sim::BattlePlanCommand::DeleteBattlePlan { owner: CountryId(0), plan_id: foreign })]
        )
    );
    roundtrip(&w);
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(1), false).unwrap();
    assert!(!aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, 0, CountryId(1)));
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(1), true).unwrap();
    w.diplomacy.factions.leader[1] = Some(1);
    assert!(!aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, 0, CountryId(1)));
    w.diplomacy.factions.leader[1] = Some(0);
    w.wars.declare(0, 1);
    assert!(!aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, 0, CountryId(1)));
    assert!(!aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, u16::MAX, CountryId(1)));
    assert!(!aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, 0, CountryId(u16::MAX)));
}
#[test]
fn ai_policy_shares_only_its_existing_plans_and_never_flips_player_opt_in() {
    let mut w = fixture();
    w.focus.manual[1] = false;
    tick_ai_plan_sharing(&mut w);
    assert!(aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1)));
    assert!(!aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(0)));
    assert!(!aoww_core::sim::intelligence_coordination::allied_plans_visible(&w, CountryId(0)));
    aoww_core::testkit::assert_world_unchanged!(w, tick_ai_plan_sharing(&mut w));
    w.army_command.battle_plans.retain(|p| p.owner != 1);
    tick_ai_plan_sharing(&mut w);
    assert!(!aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1)));
}
#[test]
fn full_header_resume_matches_one_and_eight_worker_real_daily_continuation() {
    let mut seed = fixture();
    aoww_core::sim::intelligence_coordination::set_spymaster(&mut seed, CountryId(0), CountryId(1)).unwrap();
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut seed, CountryId(1), true).unwrap();
    aoww_core::sim::intelligence_coordination::set_allied_plans_visible(&mut seed, CountryId(0), true).unwrap();
    let emblem = aoww_core::sim::intelligence_coordination::agency_emblems(&seed)[1].clone();
    set_agency_emblem(&mut seed, CountryId(0), &emblem).unwrap();
    roundtrip(&seed);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut a = seed.clone();
    let mut b = seed;
    for day in 0..4 {
        one.install(|| aoww_core::sim::world_day::step_day(&mut a));
        eight.install(|| aoww_core::sim::world_day::step_day(&mut b));
        assert_eq!(aoww_core::sim::world_day::checksum(&a), aoww_core::sim::world_day::checksum(&b));
        assert_eq!(aoww_core::testkit::world_bytes(&a), aoww_core::testkit::world_bytes(&b));
        if day == 1 {
            b = roundtrip(&b);
        }
    }
}
#[test]
fn malformed_coordination_payload_fails_structural_validation() {
    let mut w = fixture();
    w.intel.coordination.countries[0].emblem = Some("unloaded".into());
    let mut writer = Bin::writer();
    state_intelligence_coordination(&mut w, &mut writer);
    assert!(writer.written().is_err());
    let mut w = fixture();
    w.intel.coordination.appointments.push(SpymasterAppointment {
        leader: u16::MAX,
        country: Some(0),
        changed_day: 0,
        next_change_day: 180,
    });
    let mut writer = Bin::writer();
    state_intelligence_coordination(&mut w, &mut writer);
    assert!(writer.written().is_err());
    // Bypass the writer guard only to forge a corrupt component for the reader.
    let mut forged = fixture();
    forged.intel.coordination.countries.pop();
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    writer.item(&mut forged.intel.coordination);
    let mut reader = Bin::reader(writer.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    let mut target = fixture();
    state_intelligence_coordination(&mut target, &mut reader);
    assert!(reader.done().is_err());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native spymaster defines required")]
fn native_spymaster_parameters_are_loaded_without_guessed_formula() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let defines = aoww_core::defines::load(&root.join("common/defines")).unwrap();
    let rules = defines.spymaster.expect("native rules");
    assert_eq!((rules.min_upgrades, rules.cooldown_days, rules.pp_cost), (3, 180, 5000));
    assert_eq!(rules.initiative_cost, 1.0);
    assert_eq!(rules.member_slots, vec![(0.0, 0), (0.25, 10), (0.5, 50)]);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native countries, slots and agency definitions required")]
fn actual_native_member_weights_sum_before_floor_and_real_capacity_increases() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native data REQUIRED");
    let countries = ["ENG", "FRA", "GER", "ITA"].map(|tag| data.tag(tag).unwrap());
    let leader = countries[0];
    w.diplomacy.factions.leader.fill(None);
    for c in countries {
        w.diplomacy.factions.leader[c as usize] = Some(leader);
    }
    w.buildings.state_civ.fill(0);
    w.buildings.state_mil.fill(0);
    w.buildings.offsite_buildings.iter_mut().for_each(|r| *r = [0; 3]);
    w.buildings.offsite_buildings[countries[1] as usize][0] = 50;
    w.buildings.offsite_buildings[countries[2] as usize][1] = 50;
    w.buildings.offsite_buildings[countries[3] as usize][0] = 10;
    let upgrades =
        w.st.intel_data
            .upgrades
            .iter()
            .enumerate()
            .filter(|(_, u)| !u.new_operative_slots.is_empty())
            .take(3)
            .map(|(i, _)| (i as u16, 1))
            .collect::<Vec<_>>();
    assert_eq!(upgrades.len(), 3);
    w.people.agency[leader as usize] = Some(Agency { created: true, upgrades, ..Default::default() });
    w.politics.political_power[leader as usize] = 20_000;
    w.diplomacy.factions.initiative[leader as usize] = 10.0;
    let before = aoww_core::sim::operative_recruitment::operative_slot_capacity(&w, leader);
    aoww_core::sim::intelligence_coordination::set_spymaster(&mut w, CountryId(leader), CountryId(leader)).unwrap();
    assert_eq!(
        aoww_core::sim::intelligence_coordination::spymaster_extra_slots(&w, CountryId(leader)),
        1,
        ".5+.5+.25 floors after aggregate"
    );
    assert_eq!(
        aoww_core::sim::operative_recruitment::operative_slot_capacity(&w, leader),
        (before + 1).min(w.st.intel_data.lifecycle_rules.max_recruited as usize)
    );
}

#[test]
fn one_native_script_depart_rejoin_consumes_old_office_and_only_departing_members_consent() {
    let mut w = fixture();
    aoww_core::sim::intelligence_coordination::set_spymaster(&mut w, CountryId(0), CountryId(1)).unwrap();
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(0), true).unwrap();
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(1), true).unwrap();
    aoww_core::sim::intelligence_coordination::set_allied_plans_visible(&mut w, CountryId(0), true).unwrap();
    let before = w.diplomacy.factions.leader.clone();
    assert!(aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, 0, CountryId(1)));
    aoww_core::testkit::intelligence_coordination_same_script_rejoin(&mut w, 1);
    assert_eq!(w.diplomacy.factions.leader, before, "actual script must have left AND rejoined the original faction");
    assert!(!aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1)));
    assert!(aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(0)), "unrelated continuing member consent is untouched");
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), None);
    assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_cooldown_left(&w, 0), 180);
    assert!(
        aoww_core::sim::intelligence_coordination::can_set_spymaster(&w, CountryId(0), CountryId(1))
            .unwrap_err()
            .to_string()
            .contains("cooldown")
    );
    assert!(!aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, 0, CountryId(1)));
    w = roundtrip(&w);
    assert!(!aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1)));
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), None);
    assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_cooldown_left(&w, 0), 180);
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(1), true).unwrap();
    assert!(aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, 0, CountryId(1)), "a NEW explicit opt-in is accepted");
    w.day += 180;
    aoww_core::sim::intelligence_coordination::set_spymaster(&mut w, CountryId(0), CountryId(1)).unwrap();
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), Some(1));
}
#[test]
fn same_command_batch_leave_and_real_diplomatic_acceptance_do_not_restore_previous_grants() {
    use aoww_core::diplomacy::RequestKind;
    let mut w = fixture();
    aoww_core::sim::intelligence_coordination::set_spymaster(&mut w, CountryId(0), CountryId(1)).unwrap();
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(0), true).unwrap();
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(1), true).unwrap();
    aoww_core::sim::intelligence_coordination::set_allied_plans_visible(&mut w, CountryId(0), true).unwrap();
    w.session.human_country = Some(1);
    w.statecraft.world_tension.tension = 1000;
    let mut eligibility = w.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut eligibility,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LeaveFaction { owner: CountryId(1) })],
    );
    assert!(
        aoww_core::diplomacy::can_request(&eligibility, 0, 1, RequestKind::FactionInvite),
        "fixture must permit actual diplomatic invite"
    );
    let pp = w.politics.political_power[0];
    let fi = w.diplomacy.factions.initiative[0];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LeaveFaction { owner: CountryId(1) }),
            Command::Diplomacy(aoww_core::sim::DiplomacyCommand::SendDiplomaticRequest {
                owner: CountryId(0),
                target: 1,
                kind: RequestKind::FactionInvite,
            }),
            Command::Diplomacy(aoww_core::sim::DiplomacyCommand::RespondDiplomaticRequest {
                owner: CountryId(1),
                from: 0,
                kind: RequestKind::FactionInvite,
                accept: true,
            }),
            Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 1 }),
        ],
    );
    assert_eq!(w.diplomacy.factions.leader[1], Some(0), "real diplomacy must have rejoined within this one batch");
    assert!(!aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1)));
    assert!(aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(0)));
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), None);
    assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_cooldown_left(&w, 0), 180);
    assert_eq!(w.politics.political_power[0], pp);
    assert_eq!(w.diplomacy.factions.initiative[0], fi);
    assert!(!aoww_core::sim::intelligence_coordination::can_observe_shared_plan(&w, 0, CountryId(1)));
    roundtrip(&w);
}
#[test]
fn native_create_switch_and_dismantle_recreate_revoke_without_periodic_reconciliation() {
    for effect in [
        "POL = { create_faction = NewFaction } add_to_faction = POL",
        "dismantle_faction = yes create_faction = SameFaction add_to_faction = POL",
    ] {
        let mut w = fixture();
        assert_eq!(w.st.tags[1], "POL");
        aoww_core::sim::intelligence_coordination::set_spymaster(&mut w, CountryId(0), CountryId(1)).unwrap();
        aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(1), true).unwrap();
        let (block, warnings) = aoww_core::pdx::parse(effect);
        assert!(warnings.is_empty());
        aoww_core::script::effect_dispatch::run_effects(&mut w, &Script::from_block(&block, &Default::default()), 0);
        assert_eq!(w.diplomacy.factions.leader[1], Some(0));
        assert!(!aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1)));
        assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), None);
        assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_cooldown_left(&w, 0), 180);
        roundtrip(&w);
    }
}
#[test]
fn actual_departure_of_faction_leader_does_not_erase_paid_change_cooldown() {
    let mut w = fixture();
    aoww_core::sim::intelligence_coordination::set_spymaster(&mut w, CountryId(0), CountryId(1)).unwrap();
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(0), true).unwrap();
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(1), true).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::LeaveFaction { owner: CountryId(0) })],
    );
    assert_eq!(w.diplomacy.factions.leader[0], None);
    assert_eq!(w.diplomacy.factions.leader[1], None);
    assert_eq!(w.intel.coordination.appointments[0].country, None);
    let (block, _) = aoww_core::pdx::parse("create_faction = Recreated add_to_faction = POL");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &Script::from_block(&block, &Default::default()), 0);
    assert!(
        !aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(0))
            && !aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1))
    );
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), None);
    assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_cooldown_left(&w, 0), 180);
    roundtrip(&w);
}

#[test]
fn repeated_native_add_without_departure_does_not_revoke_current_authorization() {
    let mut w = fixture();
    aoww_core::sim::intelligence_coordination::set_spymaster(&mut w, CountryId(0), CountryId(1)).unwrap();
    aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut w, CountryId(1), true).unwrap();
    let (block, _) = aoww_core::pdx::parse("add_to_faction = POL add_to_faction = POL");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &Script::from_block(&block, &Default::default()), 0);
    assert!(aoww_core::sim::intelligence_coordination::plans_shared(&w, CountryId(1)));
    assert_eq!(aoww_core::sim::intelligence_coordination::faction_spymaster(&w, 0), Some(1));
    assert_eq!(aoww_core::sim::intelligence_coordination::spymaster_cooldown_left(&w, 0), 180);
    roundtrip(&w);
}

#[test]
fn coordination_settings_try_apply_matches_the_preview() {
    use aoww_core::testkit::assert_intelligence_matches_preview as accepted;
    let mut w = fixture();
    w.people.agency[1].as_mut().unwrap().upgrades[0].1 = 3;
    assert!(
        !accepted(&w, &Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(1), country: 1 })),
        "not the faction leader"
    );
    assert!(accepted(&w, &Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 1 })));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 1 })],
    );
    assert!(
        !accepted(&w, &Command::Operations(aoww_core::sim::OperationsCommand::SetSpymaster { owner: CountryId(0), country: 1 })),
        "already spymaster"
    );
    let logos = aoww_core::sim::intelligence_coordination::agency_emblems(&w);
    let emblem = |picture: &str| {
        Command::Operations(aoww_core::sim::OperationsCommand::SetAgencyEmblem { owner: CountryId(0), picture: picture.into() })
    };
    assert!(!accepted(&w, &emblem("GFX_not_loaded")));
    assert!(accepted(&w, &emblem(&logos[1])));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[emblem(&logos[1])]);
    assert!(!accepted(&w, &emblem(&logos[1])), "same emblem");
    for owner in [0, 1] {
        for enabled in [true, false] {
            accepted(&w, &Command::Operations(aoww_core::sim::OperationsCommand::SetPlanSharing { owner: CountryId(owner), enabled }));
            accepted(
                &w,
                &Command::Operations(aoww_core::sim::OperationsCommand::SetAlliedPlansVisible { owner: CountryId(owner), enabled }),
            );
        }
    }
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Operations(aoww_core::sim::OperationsCommand::SetPlanSharing { owner: CountryId(1), enabled: true }),
            Command::Operations(aoww_core::sim::OperationsCommand::SetAlliedPlansVisible { owner: CountryId(0), enabled: true }),
        ],
    );
    assert!(
        !accepted(&w, &Command::Operations(aoww_core::sim::OperationsCommand::SetPlanSharing { owner: CountryId(1), enabled: true })),
        "already sharing"
    );
    assert!(
        !accepted(
            &w,
            &Command::Operations(aoww_core::sim::OperationsCommand::SetAlliedPlansVisible { owner: CountryId(0), enabled: true })
        ),
        "already visible"
    );
    assert!(accepted(&w, &Command::Operations(aoww_core::sim::OperationsCommand::SetPlanSharing { owner: CountryId(1), enabled: false })));
    assert!(accepted(
        &w,
        &Command::Operations(aoww_core::sim::OperationsCommand::SetAlliedPlansVisible { owner: CountryId(0), enabled: false })
    ));
    for slot in 0..4 {
        accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(0), slot }));
        accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot }));
    }
    for owner in [0, 1] {
        accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelAgencyCreation { owner: CountryId(owner) }));
        accepted(&w, &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelAgencyUpgrade { owner: CountryId(owner) }));
    }
}
