use aoww_core::save::Bin;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::value_flags::COUNTRY;
use aoww_core::sim::value_flags::FlagInfo;
use aoww_core::sim::value_flags::FlagRecord;
use aoww_core::sim::value_flags::ResistanceMod;
use aoww_core::testkit::scenarios::add_victory_points;
use aoww_core::testkit::scenarios::set_flag_info;
use aoww_core::testkit::scenarios::state_value_flags;

fn world() -> World {
    let map = std::sync::Arc::new(aoww_core::testkit::grid_map(6, 3, 0));
    let data = aoww_core::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 20);
    aoww_core::sim::new_world(map, &data, WarMode::None, 1.0)
}

#[test]
fn flags_set_on_different_days_have_different_checksums() {
    let mut a = world();
    a.script_vars.flags[0].insert("dated".into());
    a.day = 1;
    set_flag_info(&mut a, COUNTRY, 0, "dated", None, None);
    let mut b = a.clone();
    b.day = 2;
    set_flag_info(&mut b, COUNTRY, 0, "dated", None, None);
    a.day = 10;
    b.day = 10;
    assert_ne!(
        aoww_core::sim::world_day::checksum(&a),
        aoww_core::sim::world_day::checksum(&b),
        "days/date conditions distinguish these worlds"
    );
}

#[test]
fn victory_point_changes_cannot_overflow_or_go_negative() {
    let mut a = world();
    add_victory_points(&mut a, 0, i32::MAX);
    add_victory_points(&mut a, 0, 1);
    assert_eq!(aoww_core::sim::value_flags::vp_of(&a, 0), i32::MAX);
    add_victory_points(&mut a, 0, i32::MIN);
    assert_eq!(aoww_core::sim::value_flags::vp_of(&a, 0), 0);
}

#[test]
fn script_state_rejects_invalid_metadata_on_read_and_write() {
    let mut a = world();
    a.script_vars.flags[0].insert("x".into());
    for (set_day, value) in [(0, f64::NAN), (0, f64::INFINITY), (1, 1.0)] {
        a.script_vars.flag_info.insert((COUNTRY, 0, "x".into()), FlagInfo { set_day, expires: None, value });
        let mut bin = Bin::writer();
        state_value_flags(&mut a, &mut bin);
        assert!(bin.written().is_err());
        let mut bin = Bin::writer();
        bin.header(&mut Default::default());
        bin.vec(&mut vec![FlagRecord { kind: COUNTRY, index: 0, name: "x".into(), set_day, expires: u32::MAX, value }]);
        bin.vec(&mut Vec::<(u32, i32)>::new());
        bin.vec(&mut Vec::<ResistanceMod>::new());
        let mut reader = Bin::reader(bin.written().unwrap());
        reader.header(&mut Default::default());
        state_value_flags(&mut a, &mut reader);
        assert!(reader.done().is_err());
    }
    a.script_vars.flag_info.clear();
    a.countries.vp_extra = vec![(0, 1), (0, 2)];
    let mut bin = Bin::writer();
    state_value_flags(&mut a, &mut bin);
    assert!(bin.written().is_err(), "duplicate provinces must not change the lookup meaning");
    a.countries.vp_extra.clear();
    a.occupation.resistance_mods = vec![ResistanceMod { occupied: 99, occupier: NONE, expires: u32::MAX, ..Default::default() }];
    let mut bin = Bin::writer();
    state_value_flags(&mut a, &mut bin);
    assert!(bin.written().is_err());
}

#[test]
fn daily_expiry_keeps_country_and_state_flags_distinct() {
    use aoww_sim_politics::value_flags::{STATE, flag_info_of, modify_flag_value, tick_value_flags};
    let mut w = world();
    w.day = 5;
    w.script_vars.flags[0].insert("shared".into());
    w.script_vars.state_flags[0].insert("shared".into());
    set_flag_info(&mut w, COUNTRY, 0, "shared", None, Some(1.0));
    set_flag_info(&mut w, STATE, 0, "shared", Some(7.0), Some(2.0));
    modify_flag_value(&mut w, STATE, 0, "shared", 2.0);
    w.occupation.resistance_mods.push(ResistanceMod { expires: 7, ..Default::default() });
    w.day = 6;
    tick_value_flags(&mut w);
    assert!(!w.script_vars.flags[0].contains("shared"));
    assert!(!w.script_vars.flag_info.contains_key(&(COUNTRY, 0, "shared".into())));
    assert!(w.script_vars.state_flags[0].contains("shared"));
    assert_eq!(flag_info_of(&w, STATE, 0, "shared").value, 9.0);
    assert_eq!(w.occupation.resistance_mods.len(), 1);
    w.day = 7;
    tick_value_flags(&mut w);
    assert!(!w.script_vars.state_flags[0].contains("shared"));
    assert!(!w.script_vars.flag_info.contains_key(&(STATE, 0, "shared".into())));
    assert!(w.occupation.resistance_mods.is_empty());
}
