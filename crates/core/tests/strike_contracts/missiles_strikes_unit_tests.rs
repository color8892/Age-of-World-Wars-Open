use crate::missiles_tests::fixture;
use aoww_core::sim::NONE;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs::EquipmentDesign;
use aoww_core::sim::equipment_designs::grant_equipment_design;
use aoww_core::sim::missiles_strikes::MissileResult;
use aoww_core::testkit::scenarios::has_due_missile;
use aoww_core::testkit::scenarios::missile_launch_assessment;
use aoww_core::testkit::scenarios::missile_strikes_valid;
use aoww_core::testkit::scenarios::next_missile_arrival;
use aoww_core::testkit::scenarios::tick_missile_strikes;
use aoww_core::testkit::steps::change_named_missile_stock;
use aoww_types::CountryId;

fn add_conventional_model(w: &mut World, owner: u16, equipment: &str) -> u32 {
    let mut design = EquipmentDesign { name: equipment.into(), ..Default::default() };
    design.plan.equipment = equipment.into();
    grant_equipment_design(w, CountryId(owner), design, &Default::default(), &Default::default(), 0).unwrap()
}

fn setup_conventional_launcher(w: &mut World, owner: u16, equipment: &str, count: u32) -> (u32, u32) {
    let model = add_conventional_model(w, owner, equipment);
    change_named_missile_stock(w, CountryId(owner), model, count.into()).unwrap();
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == CountryId(owner)).unwrap();
    w.buildings.state_rocket_sites[state] = w.buildings.state_rocket_sites[state].max(2);
    let launcher = aoww_core::sim::missiles::create_missile_launcher(w, CountryId(owner), Some(state as u32), None, 1).unwrap();
    aoww_core::sim::missiles::load_missile_launcher(w, CountryId(owner), launcher, model, count).unwrap();
    (model, launcher)
}

#[test]
fn missile_production_start_error_validates_owner_equipment_tech_and_factories() {
    let (mut w, _, _, _, _) = fixture();

    assert!(
        aoww_core::sim::missiles_strikes::missile_production_start_error(&w, CountryId(u16::MAX), "guided_missile_equipment_1", 1)
            .is_some()
    );
    w.alive[0] = false;
    assert!(aoww_core::sim::missiles_strikes::missile_production_start_error(&w, CountryId(0), "guided_missile_equipment_1", 1).is_some());
    w.alive[0] = true;

    assert!(aoww_core::sim::missiles_strikes::missile_production_start_error(&w, CountryId(0), "nonexistent_missile", 1).is_some());
    assert!(aoww_core::sim::missiles_strikes::missile_production_start_error(&w, CountryId(0), "guided_missile_equipment", 1).is_some());
    assert!(aoww_core::sim::missiles_strikes::missile_production_start_error(&w, CountryId(0), "guided_missile_equipment_1", 0).is_some());
    assert!(
        aoww_core::sim::missiles_strikes::missile_production_start_error(&w, CountryId(0), "guided_missile_equipment_1", 500).is_some()
    );

    w.research.researched[0].fill(false);
    assert!(aoww_core::sim::missiles_strikes::missile_production_start_error(&w, CountryId(0), "guided_missile_equipment_1", 1).is_some());
    w.research.researched[0].fill(true);

    assert_eq!(aoww_core::sim::missiles_strikes::missile_production_start_error(&w, CountryId(0), "guided_missile_equipment_1", 1), None);
    assert_eq!(
        aoww_core::sim::missiles_strikes::missile_production_start_error(&w, CountryId(0), "ballistic_missile_equipment_1", 1),
        None
    );
}

#[test]
fn missile_conventional_mission_distinguishes_guided_ballistic_and_non_conventional() {
    let (mut w, nuclear_model, _, _, _) = fixture();
    let guided = add_conventional_model(&mut w, 0, "guided_missile_equipment_1");
    let ballistic = add_conventional_model(&mut w, 0, "ballistic_missile_equipment_1");
    let sam = add_conventional_model(&mut w, 0, "sam_missile_equipment_1");

    assert_eq!(aoww_core::sim::missiles_strikes::missile_conventional_mission(&w, guided), Some(0));
    assert_eq!(aoww_core::sim::missiles_strikes::missile_conventional_mission(&w, ballistic), Some(1));
    assert_eq!(aoww_core::sim::missiles_strikes::missile_conventional_mission(&w, nuclear_model), None);
    assert_eq!(aoww_core::sim::missiles_strikes::missile_conventional_mission(&w, sam), None);
    assert_eq!(aoww_core::sim::missiles_strikes::missile_conventional_mission(&w, 999_999), None);
}

#[test]
fn missile_launch_assessment_and_launch_enforce_rules_and_reset_empty_launcher() {
    let (mut w, _, nuclear_launcher, target, _) = fixture();
    let (_, conv_launcher) = setup_conventional_launcher(&mut w, 0, "ballistic_missile_equipment_1", 2);

    // Nuclear launcher cannot fire a conventional strike.
    assert!(missile_launch_assessment(&w, CountryId(0), nuclear_launcher, target, 1).is_err());

    // Invalid target states: friendly, unowned, or at peace.
    let friendly = w.capital[0].raw();
    assert!(missile_launch_assessment(&w, CountryId(0), conv_launcher, friendly, 1).is_err());
    let saved_controller = w.controller[target as usize];
    w.controller[target as usize] = CountryId(NONE);
    assert!(missile_launch_assessment(&w, CountryId(0), conv_launcher, target, 1).is_err());
    w.controller[target as usize] = saved_controller;

    // Invalid launcher / amount checks.
    assert!(missile_launch_assessment(&w, CountryId(1), conv_launcher, target, 1).is_err());
    assert!(missile_launch_assessment(&w, CountryId(0), conv_launcher, target, 0).is_err());
    assert!(missile_launch_assessment(&w, CountryId(0), conv_launcher, target, 3).is_err());

    // Valid launch of all 2 missiles empties the launcher and clears its model.
    let (travel, mission, payload_micro) = missile_launch_assessment(&w, CountryId(0), conv_launcher, target, 2).unwrap();
    assert_eq!(mission, 1);
    assert!(travel.hours >= 1);
    assert!(payload_micro > 0);

    let strike_id = aoww_core::sim::missiles_strikes::launch_missiles(&mut w, CountryId(0), conv_launcher, target, 2).unwrap();
    assert_eq!(strike_id, 1);
    assert_eq!(w.strategic.next_missile_strike_id, 2);
    let launcher_state = w.strategic.missile_launchers.iter().find(|l| l.id == conv_launcher).unwrap();
    assert_eq!(launcher_state.count, 0);
    assert_eq!(launcher_state.model, 0);
    assert_eq!(w.strategic.missile_strikes.len(), 1);
}

#[test]
fn next_missile_arrival_and_has_due_missile_track_due_hours() {
    let (mut w, _, _, target, _) = fixture();
    let (_, conv_launcher) = setup_conventional_launcher(&mut w, 0, "ballistic_missile_equipment_1", 1);

    assert_eq!(next_missile_arrival(&w, 0), None);
    assert!(!has_due_missile(&w, 0));

    aoww_core::sim::missiles_strikes::launch_missiles(&mut w, CountryId(0), conv_launcher, target, 1).unwrap();
    let due = w.strategic.missile_strikes[0].due_hour;
    assert_eq!(next_missile_arrival(&w, due - 1), Some(due));
    assert!(!has_due_missile(&w, due - 1));
    assert_eq!(next_missile_arrival(&w, due), None);
    assert!(has_due_missile(&w, due));
}

#[test]
fn tick_missile_strikes_applies_payload_damage_thresholds_and_skips_duplicates() {
    let (mut w, _, _, target, _) = fixture();
    let (_, launcher) = setup_conventional_launcher(&mut w, 0, "ballistic_missile_equipment_1", 4);
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();

    // Launch 1 missile, then clone into 4 synthetic strikes with controlled payloads.
    aoww_core::sim::missiles_strikes::launch_missiles(&mut w, CountryId(0), launcher, target, 1).unwrap();
    let template = w.strategic.missile_strikes.pop().unwrap();
    let due = template.due_hour;

    w.buildings.land_forts[target as usize] = 2;
    w.buildings.state_mil[state] = 5;
    w.buildings.state_mil_damage[state] = 0;
    w.buildings.state_civ[state] = 5;
    w.buildings.state_civ_damage[state] = 0;

    // 1) Payload >= 50: fort + military (not civ).
    let mut high = template.clone();
    high.id = 10;
    high.payload_micro = 60_000_000;
    w.strategic.missile_strikes.push(high);
    tick_missile_strikes(&mut w, due);
    let r_high = w.strategic.missile_history.iter().find(|r| r.strike.id == 10).unwrap();
    assert_eq!((r_high.fort_levels, r_high.military_levels, r_high.civilian_levels), (1, 1, 0));
    assert_eq!(w.buildings.land_forts[target as usize], 1);
    assert_eq!(w.buildings.state_mil[state], 4);
    assert_eq!(w.buildings.state_civ[state], 5);

    // 2) Payload in [40, 50): military only, no fort.
    let mut mid = template.clone();
    mid.id = 11;
    mid.payload_micro = 45_000_000;
    w.strategic.missile_strikes.push(mid);
    tick_missile_strikes(&mut w, due);
    let r_mid = w.strategic.missile_history.iter().find(|r| r.strike.id == 11).unwrap();
    assert_eq!((r_mid.fort_levels, r_mid.military_levels, r_mid.civilian_levels), (0, 1, 0));
    assert_eq!(w.buildings.land_forts[target as usize], 1);
    assert_eq!(w.buildings.state_mil[state], 3);

    // 3) Payload in [20, 40): civilian only.
    let mut low = template.clone();
    low.id = 12;
    low.payload_micro = 25_000_000;
    w.strategic.missile_strikes.push(low);
    tick_missile_strikes(&mut w, due);
    let r_low = w.strategic.missile_history.iter().find(|r| r.strike.id == 12).unwrap();
    assert_eq!((r_low.fort_levels, r_low.military_levels, r_low.civilian_levels), (0, 0, 1));
    assert_eq!(w.buildings.state_civ[state], 4);

    // 4) Payload < 20: zero structural damage.
    let mut tiny = template.clone();
    tiny.id = 13;
    tiny.payload_micro = 10_000_000;
    w.strategic.missile_strikes.push(tiny);
    tick_missile_strikes(&mut w, due);
    let r_tiny = w.strategic.missile_history.iter().find(|r| r.strike.id == 13).unwrap();
    assert_eq!((r_tiny.fort_levels, r_tiny.military_levels, r_tiny.civilian_levels), (0, 0, 0));

    // 5) Duplicate id already in missile_history is ignored idempotently.
    let dup = template;
    let mut dup_existing = dup.clone();
    dup_existing.id = 10;
    w.strategic.missile_strikes.push(dup_existing);
    let before_len = w.strategic.missile_history.len();
    tick_missile_strikes(&mut w, due);
    assert_eq!(w.strategic.missile_history.len(), before_len);
}

#[test]
fn missile_strikes_valid_rejects_every_corrupted_invariant() {
    let (mut w, _, _, target, _) = fixture();
    let (_, launcher) = setup_conventional_launcher(&mut w, 0, "ballistic_missile_equipment_1", 2);
    aoww_core::sim::missiles_strikes::launch_missiles(&mut w, CountryId(0), launcher, target, 1).unwrap();
    assert!(missile_strikes_valid(&w));

    // next_missile_strike_id == 0
    {
        let mut bad = w.clone();
        bad.strategic.next_missile_strike_id = 0;
        assert!(!missile_strikes_valid(&bad));
    }

    // Strike id == 0 or >= next_missile_strike_id
    for bad_id in [0, w.strategic.next_missile_strike_id] {
        let mut bad = w.clone();
        bad.strategic.missile_strikes[0].id = bad_id;
        assert!(!missile_strikes_valid(&bad));
    }

    // Out-of-bounds owner / target / source / launcher
    {
        let mut bad = w.clone();
        bad.strategic.missile_strikes[0].owner = u16::MAX;
        assert!(!missile_strikes_valid(&bad));
    }
    {
        let mut bad = w.clone();
        bad.strategic.missile_strikes[0].target = u32::MAX;
        assert!(!missile_strikes_valid(&bad));
    }
    {
        let mut bad = w.clone();
        bad.strategic.missile_strikes[0].launcher = 0;
        assert!(!missile_strikes_valid(&bad));
    }

    // Payload == 0 or amount == 0
    {
        let mut bad = w.clone();
        bad.strategic.missile_strikes[0].payload_micro = 0;
        assert!(!missile_strikes_valid(&bad));
    }
    {
        let mut bad = w.clone();
        bad.strategic.missile_strikes[0].flight.amount = 0;
        assert!(!missile_strikes_valid(&bad));
    }

    // Travel / clock / distance mismatches
    {
        let mut bad = w.clone();
        bad.strategic.missile_strikes[0].due_hour += 1;
        assert!(!missile_strikes_valid(&bad));
    }
    {
        let mut bad = w.clone();
        bad.strategic.missile_strikes[0].travel.distance_km += 5.0;
        assert!(!missile_strikes_valid(&bad));
    }
    {
        let mut bad = w.clone();
        bad.strategic.missile_strikes[0].travel.range_km = Some(0.1);
        assert!(!missile_strikes_valid(&bad));
    }

    // Unsorted strikes or duplicate IDs across active and history
    {
        let mut bad = w.clone();
        let mut second = bad.strategic.missile_strikes[0].clone();
        second.id = 2;
        bad.strategic.next_missile_strike_id = 3;
        bad.strategic.missile_strikes.push(second);
        assert!(missile_strikes_valid(&bad));
        bad.strategic.missile_strikes.swap(0, 1);
        assert!(!missile_strikes_valid(&bad));
    }
    {
        let mut bad = w.clone();
        let strike = bad.strategic.missile_strikes[0].clone();
        bad.strategic.missile_history.push(MissileResult { strike, victim: 1, ..Default::default() });
        assert!(!missile_strikes_valid(&bad));
    }

    // Invalid history invariants: combined military + civilian > 1, or effective > payload
    w.day = 2;
    w.strategic.missile_strikes[0].launched_hour = 0;
    w.strategic.missile_strikes[0].due_hour = w.strategic.missile_strikes[0].travel.hours as u64;
    let valid_strike = w.strategic.missile_strikes.pop().unwrap();

    w.strategic.missile_history.push(MissileResult {
        strike: valid_strike.clone(),
        victim: 1,
        effective_payload_micro: valid_strike.payload_micro + 1,
        ..Default::default()
    });
    assert!(!missile_strikes_valid(&w));

    w.strategic.missile_history[0].effective_payload_micro = valid_strike.payload_micro;
    w.strategic.missile_history[0].military_levels = 1;
    w.strategic.missile_history[0].civilian_levels = 1;
    assert!(!missile_strikes_valid(&w));

    w.strategic.missile_history[0].civilian_levels = 0;
    assert!(missile_strikes_valid(&w));
}
