use super::*;

fn parsed(raw: &str) -> super::super::Defines {
    let mut sections = super::super::Sections::new();
    super::super::parse_defines(&format!("NDefines.NGame.{INTERFACE_KEY} = {raw}"), &mut sections);
    super::super::from_sections(&sections).unwrap()
}

#[test]
fn decision_runtime_interface_days_truncate_toward_zero() {
    for (raw, expected) in [("13", 13), ("13.9", 13), ("-13.9", -13), ("-0.9", 0), ("0.123456", 0), ("1.3e1", 13)] {
        assert_eq!(parsed(raw).decision_runtime.interface_days, Some(expected), "{raw}");
    }
}

#[test]
fn decision_runtime_interface_days_outside_the_day_range_are_unknown_not_wrapped() {
    for (raw, expected) in [("2147483647", i32::MAX), ("2147483647.9", i32::MAX), ("-2147483648", i32::MIN)] {
        assert_eq!(parsed(raw).decision_runtime.interface_days, Some(expected), "{raw}");
    }
    for raw in ["2147483648", "4294967296", "-2147483649", "9223372036854775808", "1e100", "NaN", "inf", "-inf"] {
        assert_eq!(parsed(raw).decision_runtime.interface_days, None, "{raw}");
    }
}

#[test]
fn decision_runtime_loaded_absence_and_invalid_sources_are_unknown_not_synthetic_default() {
    assert_eq!(super::super::Defines::default().decision_runtime.interface_days, Some(13));
    assert_eq!(super::super::from_sections(&Default::default()).unwrap().decision_runtime.interface_days, None);
    for raw in ["true", "missing_value", "'13'", "\"13\"", "13 + 2", "13+2", "{ 13 }", "(13)", "0xD"] {
        assert_eq!(parsed(raw).decision_runtime.interface_days, None, "{raw}");
    }
}

#[test]
fn decision_runtime_nested_dotted_overrides_and_invalid_last_values_are_preserved() {
    let mut sections = super::super::Sections::new();
    super::super::parse_defines(&format!("NDefines = {{ NGame = {{ {INTERFACE_KEY}=9, OTHER=4, }} }}"), &mut sections);
    assert_eq!(super::super::from_sections(&sections).unwrap().decision_runtime.interface_days, Some(9));
    super::super::parse_defines(&format!("NDefines.NGame.{INTERFACE_KEY}=-4.9 -- comment\nNDefines.NGame.OTHER=5"), &mut sections);
    assert_eq!(super::super::from_sections(&sections).unwrap().decision_runtime.interface_days, Some(-4));
    for raw in ["'13'", "13 + 2", "{ 13 }"] {
        super::super::parse_defines(&format!("NDefines.NGame.{INTERFACE_KEY}={raw}"), &mut sections);
        assert_eq!(super::super::from_sections(&sections).unwrap().decision_runtime.interface_days, None, "{raw}");
    }
    assert_eq!(sections["NGAME"]["OTHER"], "5", "this key's source checks leave other define semantics alone");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn decision_runtime_installed_ngame_interface_default_is_loaded_as_thirteen() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    let source = crate::pdx::read_text(&dir.join("common/defines/00_defines.lua")).unwrap();
    let mut sections = super::super::Sections::new();
    super::super::parse_defines(&source, &mut sections);
    assert_eq!(sections["NGAME"][INTERFACE_KEY], "13");
    assert_eq!(super::super::from_sections(&sections).unwrap().decision_runtime.interface_days, Some(13));
}
