//! Fixture export and audits of saves produced by real desktop clicks.
use super::Agency;
use super::EquipmentType;
use super::WarMode;
use super::targeted_decisions;
use crate::sim::CountryId;
use crate::sim::targeted_decisions::targeted_mission_eligibility;
use crate::targeted_decision_candidates::TargetId;

const FRAME: &str = "small_plane_airframe_1";
const CATEGORY: &str = "CHI_political_power_struggle";
const MISSION: &str = "WTT_pay_for_support_from_warlord_PP";

#[test]
#[ignore = "exports dedicated desktop acceptance fixtures"]
fn cloud_desktop_export_fixtures() {
    let out = std::path::PathBuf::from(std::env::var_os("AOWW_CLOUD_DESKTOP_DIR").expect("fixture directory"));
    std::fs::create_dir_all(&out).unwrap();
    let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("real game data");
    let eng = data.tag("ENG").unwrap();
    w.people.agency[eng as usize] = Some(Agency { created: true, ..Default::default() });
    assert!(w.intel.recruitment.pool().candidate_count(eng) > 3);
    crate::sim::save_state::save_to(&w, &out.join("intel-fixture.aoww")).unwrap();

    let ger = data.tag("GER").unwrap();
    for (i, t) in w.st.tech.techs.iter().enumerate() {
        if t.enables.iter().any(|e| e == FRAME) || t.enables_modules.iter().any(|m| m == "light_mg_2x" || m == "engine_1_1x") {
            w.research.researched[ger as usize][i] = true;
        }
    }
    w.air.experience[ger as usize] = 5_000;
    crate::sim::save_state::save_to(&w, &out.join("aircraft-fixture.aoww")).unwrap();

    let mut advisor = w.clone();
    advisor.politics.political_power[ger as usize] = 50_000;
    crate::sim::save_state::save_to(&advisor, &out.join("advisor-fixture.aoww")).unwrap();
    let chi = data.tag("CHI").unwrap();
    let yun = data.tag("YUN").unwrap();
    let shx = data.tag("SHX").unwrap();
    // The selectable mission is visible only to a challenger. The 1936 history
    // initially gives CHI the leadership, so stage a rival leader for this case.
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &crate::testkit::strict_script("save_global_event_target_as = WTT_current_china_leader"),
        data.tag("PRC").unwrap(),
    );
    assert!(w.st.targeted_decisions.find_record(CATEGORY, MISSION).unwrap().selectable_mission);
    // This mission is activated by script in the content. Fixture setup supplies
    // the instances; completion is performed only by UI clicks.
    // SHX already timed out into its active outcome where days_remove=0 lasts 1 day.
    for (target, state, timer) in [(yun, 0, 120), (shx, 1, 1)] {
        crate::testkit::seed_targeted_runtime(&mut w, chi, CATEGORY, MISSION, TargetId::Country(target), state, timer);
    }
    assert_eq!(targeted_mission_eligibility(&mut w, chi, CATEGORY, MISSION, TargetId::Country(yun)), Ok(()));
    assert_eq!(
        targeted_mission_eligibility(&mut w, chi, CATEGORY, MISSION, TargetId::Country(shx)),
        Err(targeted_decisions::TargetedMissionError::NotActive)
    );
    crate::sim::save_state::save_to(&w, &out.join("targeted-fixture.aoww")).unwrap();
}

#[test]
#[ignore = "audits a save produced by desktop input"]
fn cloud_desktop_actual_save_matches_clicked_state() {
    let path = std::path::PathBuf::from(std::env::var_os("AOWW_CLOUD_DESKTOP_SAVE").expect("desktop save"));
    let stage = std::env::var("AOWW_CLOUD_DESKTOP_STAGE").expect("stage");
    let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("real game data");
    crate::sim::save_state::load_from(&mut w, &path).expect("desktop save loads");
    match stage.as_str() {
        "advisor-hired" => {
            let ger = data.tag("GER").unwrap();
            assert_eq!(w.day, 0);
            let (_, holders, _) = aoww_core::sim::world_country::advisor_slots(&w, CountryId(ger))
                .into_iter()
                .find(|row| row.0 == "political_advisor")
                .unwrap();
            let hired = holders.first().expect("first seat filled");
            let character = &w.people.character_data.characters[*hired as usize];
            let role = character
                .advisors
                .iter()
                .find(|a| a.slot == "political_advisor" && w.politics.ideas[ger as usize].contains(&a.token))
                .unwrap();
            assert_eq!(
                w.politics.political_power[ger as usize],
                50_000 - 100 * aoww_core::sim::world_country::advisor_cost(&w, CountryId(ger), role)
            );
        }
        "intel-recruiting" => {
            let eng = data.tag("ENG").unwrap();
            assert_eq!(w.day, 0);
            let list = w.intel.recruitment.in_flight_records(eng);
            assert_eq!(list.len(), 1, "double click must not recruit twice");
            assert_eq!(list[0].spec.name.as_ref().map(String::as_str), Some("Nancy Wake"));
            assert_eq!(list[0].days_left, 30);
            assert_eq!(list[0].slot, 0);
            assert!(w.people.agency[eng as usize].as_ref().unwrap().operatives.is_empty());
            assert_eq!(w.intel.recruitment.pool().candidate_count(eng), 3);
        }
        "intel-ready" => {
            let eng = data.tag("ENG").unwrap();
            assert!(w.day >= 30);
            assert_eq!(w.intel.recruitment.in_flight_count(eng), 0);
            let ops = &w.people.agency[eng as usize].as_ref().unwrap().operatives;
            assert_eq!(ops.len(), 1);
            assert!(ops[0].ready && ops[0].identity.is_some());
            assert_eq!(crate::sim::operative_recruitment::operative_name(&w, CountryId(eng), &ops[0]), Some("Nancy Wake"));
        }
        "aircraft-saved" | "aircraft-production" => {
            let ger = data.tag("GER").unwrap() as usize;
            assert_eq!(w.day, 0);
            assert_eq!(w.air.experience[ger], 4_400, "one model costs exactly 6 XP");
            let designs: Vec<_> = w.equipment.equipment_designs[ger].iter().filter(|d| d.name == "Desktop QA Fighter").collect();
            assert_eq!(designs.len(), 1);
            let d = designs[0];
            assert_eq!(d.plan.equipment, FRAME);
            assert_eq!(d.plan.modules.get("fixed_main_weapon_slot").map(String::as_str), Some("light_mg_2x"));
            assert_eq!(d.plan.ic_cost, 1_800);
            if stage == "aircraft-production" {
                let line = w.production.production_lines[ger]
                    .iter()
                    .find(|l| l.design_id == d.id)
                    .expect("desktop selected model on a production line");
                assert_eq!(line.equipment_type, EquipmentType::Fighter);
                assert_eq!(crate::sim::equipment_designs::line_profile(&w, ger, line).0, 1_800);
            }
        }
        "targeted-before" => {
            let chi = data.tag("CHI").unwrap();
            let yun = data.tag("YUN").unwrap();
            assert_eq!(w.day, 0);
            assert_eq!(w.statecraft.targeted.active[chi as usize].len(), 2);
            assert!(!w.script_vars.flags[yun as usize].contains("warlord_supports_CHI"));
            let event = w.st.events.index["wtt_political_warlord_support.21"];
            assert!(!w.event_queue.pending_events.iter().any(|e| e.1 == event && e.2 == yun));
            assert!(!w.event_queue.pending_hourly_events.iter().any(|e| e.1 == event && e.2 == yun));
        }
        "targeted-completed" => {
            let chi = data.tag("CHI").unwrap();
            let yun = data.tag("YUN").unwrap();
            let shx = data.tag("SHX").unwrap();
            assert_eq!(w.day, 0);
            assert_eq!(w.statecraft.targeted.active[chi as usize].len(), 2, "completion keeps both instances active for their day");
            let completed = crate::sim::targeted_runtime_state::targeted_runtime_instance(
                &w,
                CountryId(chi),
                CATEGORY,
                MISSION,
                TargetId::Country(yun),
            )
            .unwrap();
            assert_eq!((completed.state, completed.timer), (1, Some(1)), "manual command raises days_remove=0 to one day after callback");
            let timed_out = crate::sim::targeted_runtime_state::targeted_runtime_instance(
                &w,
                CountryId(chi),
                CATEGORY,
                MISSION,
                TargetId::Country(shx),
            )
            .unwrap();
            assert_eq!((timed_out.state, timed_out.timer), (1, Some(1)), "automatic timeout also raises days_remove=0 to one day");
            assert_eq!(
                targeted_mission_eligibility(&mut w, chi, CATEGORY, MISSION, TargetId::Country(yun)),
                Err(targeted_decisions::TargetedMissionError::NotActive)
            );
            assert!(w.script_vars.flags[yun as usize].contains("warlord_supports_CHI"));
            let event = w.st.events.index["wtt_political_warlord_support.21"];
            assert!(!w.event_queue.pending_events.iter().any(|e| e.1 == event && e.2 == yun));
            let mut matches = w.event_queue.pending_hourly_events.iter().filter(|e| e.1 == event && e.2 == yun);
            assert_eq!(matches.next(), Some(&(0, event, yun, chi)));
            assert_eq!(matches.next(), None);
        }
        "pilot-ui-fixed" => {
            let ger = data.tag("GER").unwrap() as usize;
            assert_eq!(w.day, 0);
            assert!(w.focus.current[ger].is_some(), "focus selected through the political panel");
            let used: u32 = w.production.production_lines[ger].iter().map(|l| l.factories).sum();
            assert_eq!(used, crate::sim::cmd_economy::military_factory_counts(&w)[ger]);
        }
        other => panic!("unknown desktop stage {other}"),
    }
    let saved = crate::sim::world_day::checksum(&w);
    // Immediate GUI reload invalidates outstanding commands. Predict the full
    // checksum with exactly that revision change, retaining every other byte.
    let journal = &mut w.session.player_command_journal;
    journal.set_revision(journal.revision.saturating_add(1).min(u64::MAX - 1));
    let reloaded = crate::sim::world_day::checksum(&w);
    println!("desktop audit passed: {stage}, day={}, checksum={saved:016x}, reloaded={reloaded:016x}", w.day);
}
