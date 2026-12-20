use aoww_core::save::Bin;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs::grant_equipment_design;
use aoww_core::sim::sam_defence::probability;
use aoww_core::testkit::scenarios::commit_sam_interception;
use aoww_core::testkit::scenarios::missile_launch_assessment;
use aoww_core::testkit::scenarios::sam_committed_hits;
use aoww_core::testkit::scenarios::sam_defence_valid;
use aoww_core::testkit::scenarios::sam_intercept_volley;
use aoww_core::testkit::scenarios::sam_interception_reservation;
use aoww_core::testkit::scenarios::state_sam_defence;
use aoww_core::testkit::scenarios::tick_missile_strikes;
use aoww_core::testkit::steps::change_named_missile_stock;

fn fixture(aa: f64) -> (World, u32, u32, u32) {
    let (mut w, _, _, target, _) = crate::missiles_tests::fixture();
    let mut d = aoww_core::sim::equipment_designs::EquipmentDesign::default();
    d.plan.equipment = "sam_missile_equipment_1".into();
    let model = grant_equipment_design(&mut w, CountryId(1), d, &Default::default(), &Default::default(), 0).unwrap();
    w.equipment.equipment_designs[1].iter_mut().find(|d| d.id == model).unwrap().plan.stats.insert("air_attack".into(), aa);
    change_named_missile_stock(&mut w, CountryId(1), model, 3).unwrap();
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    w.buildings.state_rocket_sites[state] = 1;
    let launcher = aoww_core::sim::missiles::create_missile_launcher(&mut w, CountryId(1), Some(state as u32), None, 0).unwrap();
    aoww_core::sim::missiles::load_missile_launcher(&mut w, CountryId(1), launcher, model, 3).unwrap();
    let mut d = aoww_core::sim::equipment_designs::EquipmentDesign::default();
    d.plan.equipment = "guided_missile_equipment_1".into();
    let incoming = grant_equipment_design(&mut w, CountryId(0), d, &Default::default(), &Default::default(), 0).unwrap();
    w.strategic.next_missile_strike_id = 2;
    (w, launcher, incoming, target)
}

#[test]
fn native_unresolved_does_not_fire_and_commit_misses_spend_once() {
    let (mut w, launcher, incoming, target) = fixture(0.0);
    aoww_core::sim::sam_defence::set_sam_defence_launcher(&mut w, CountryId(1), launcher, true).unwrap();
    assert_eq!(sam_intercept_volley(&mut w, 0, 1, CountryId(0), target, incoming, 2, 24).unwrap(), 0);
    assert_eq!(w.strategic.missile_launchers.iter().find(|l| l.id == launcher).unwrap().count, 3);
    aoww_core::sim::sam_defence::set_sam_defence_policy(&mut w, CountryId(1), 1, &[EquipmentType::GuidedMissile as u8]).unwrap();
    assert_eq!(sam_intercept_volley(&mut w, 0, 1, CountryId(0), target, incoming, 2, 24).unwrap(), 0);
    assert_eq!(w.strategic.missile_launchers.iter().find(|l| l.id == launcher).unwrap().count, 1);
    assert_eq!(w.strategic.sam_interception_attempts.len(), 2);
    assert!(sam_defence_valid(&w), "exact day-end hour is valid");
    assert_eq!(sam_intercept_volley(&mut w, 0, 1, CountryId(0), target, incoming, 2, 24).unwrap(), 0);
    assert_eq!(w.strategic.missile_launchers.iter().find(|l| l.id == launcher).unwrap().count, 1);
    w.strategic.sam_interception_attempts[0].ordinal = 2;
    assert!(!sam_defence_valid(&w));
}

#[test]
fn changed_target_or_ammunition_reservation_is_atomic() {
    let (mut w, launcher, incoming, target) = fixture(1.0);
    aoww_core::sim::sam_defence::set_sam_defence_policy(&mut w, CountryId(1), 1, &[EquipmentType::GuidedMissile as u8]).unwrap();
    aoww_core::sim::sam_defence::set_sam_defence_launcher(&mut w, CountryId(1), launcher, true).unwrap();
    let reservation = sam_interception_reservation(&w, 0, 1, 0, CountryId(0), target, incoming, 1, 24).unwrap().unwrap();
    w.controller[target as usize] = aoww_types::CountryId(0);
    assert!(commit_sam_interception(&mut w, reservation).is_err());
    assert_eq!(w.strategic.missile_launchers.iter().find(|l| l.id == launcher).unwrap().count, 3);
    assert!(w.strategic.sam_interception_attempts.is_empty());
    w.controller[target as usize] = aoww_types::CountryId(1);
    let reservation = sam_interception_reservation(&w, 0, 1, 0, CountryId(0), target, incoming, 1, 24).unwrap().unwrap();
    aoww_core::sim::missiles::unload_missile_launcher(&mut w, CountryId(1), launcher, 1).unwrap();
    assert!(commit_sam_interception(&mut w, reservation).is_err());
    assert_eq!(w.strategic.missile_launchers.iter().find(|l| l.id == launcher).unwrap().count, 2);
    assert_eq!(sam_intercept_volley(&mut w, 0, 1, CountryId(0), target, incoming, 1, 24).unwrap(), 1);
    assert_eq!(w.strategic.missile_launchers.iter().find(|l| l.id == launcher).unwrap().count, 1);
}

#[test]
fn probability_units_are_strict_and_sam_cannot_attack() {
    for value in [f64::NAN, f64::INFINITY, -0.1, 25.0] {
        assert!(probability(1, value).is_err());
    }
    assert!(probability(0, 0.25).is_err());
    assert_eq!(probability(1, 0.25).unwrap(), 0.25);
    let (w, launcher, _, target) = fixture(0.25);
    assert!(missile_launch_assessment(&w, CountryId(1), launcher, target, 1).is_err());
    assert_eq!(
        aoww_core::sim::missiles_strikes::missile_conventional_mission(
            &w,
            w.strategic.missile_launchers.iter().find(|l| l.id == launcher).unwrap().model
        ),
        None
    );
}

#[test]
fn actual_conventional_arrival_is_intercepted_once_and_rejects_legacy_save() {
    let (mut w, defence, incoming, target) = fixture(1.0);
    let launch = w.strategic.missile_launchers.iter().find(|l| l.owner == 0).unwrap().id;
    aoww_core::sim::missiles::unload_missile_launcher(&mut w, CountryId(0), launch, 10).unwrap();
    change_named_missile_stock(&mut w, CountryId(0), incoming, 2).unwrap();
    aoww_core::sim::missiles::load_missile_launcher(&mut w, CountryId(0), launch, incoming, 2).unwrap();
    aoww_core::sim::sam_defence::set_sam_defence_policy(&mut w, CountryId(1), 1, &[EquipmentType::GuidedMissile as u8]).unwrap();
    aoww_core::sim::sam_defence::set_sam_defence_launcher(&mut w, CountryId(1), defence, true).unwrap();
    let strike = aoww_core::sim::missiles_strikes::launch_missiles(&mut w, CountryId(0), launch, target, 2).unwrap();
    let due = w.strategic.missile_strikes.iter().find(|s| s.id == strike).unwrap().due_hour;
    w.day = due.div_ceil(24) as u32;
    tick_missile_strikes(&mut w, due);
    let result = w.strategic.missile_history.iter().find(|r| r.strike.id == strike).unwrap();
    assert_eq!(result.effective_payload_micro, 0);
    assert_eq!(sam_committed_hits(&w, 0, strike as u64), 2);
    assert_eq!(w.strategic.missile_launchers.iter().find(|l| l.id == defence).unwrap().count, 1);
    tick_missile_strikes(&mut w, due);
    assert_eq!(w.strategic.sam_interception_attempts.len(), 2);
    assert!(sam_defence_valid(&w));
    let before = w.strategic.sam_interception_attempts.clone();
    let mut b = Bin::checksum_writer();
    state_sam_defence(&mut w, &mut b);
    assert!(b.written().is_ok());
    assert_eq!(w.strategic.sam_interception_attempts, before);
    w.strategic.sam_interception_attempts[0].incoming_amount = 1;
    assert!(!sam_defence_valid(&w));
}
