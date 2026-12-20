use super::*;

#[test]
fn trust_bounds_parse_from_diplomacy_and_are_independent_of_opinion_bounds() {
    let defaults = Defines::default();
    let mut sections = Sections::new();
    parse_defines(
        "NDefines.NDiplomacy.MIN_OPINION_VALUE=-120\nNDefines.NDiplomacy.MAX_OPINION_VALUE=140\nNDefines.NDiplomacy.MIN_TRUST_VALUE=-32768\nNDefines.NDiplomacy.MAX_TRUST_VALUE=32767\nNDefines.NAir.MIN_TRUST_VALUE=-1\nNDefines.NMilitary.MAX_TRUST_VALUE=1",
        &mut sections,
    );

    let d = from_sections(&sections).unwrap();
    assert_eq!((d.opinion_min, d.opinion_max), (-120, 140));
    assert_eq!((d.trust_min, d.trust_max), (-32768, 32767));
    assert_ne!((d.trust_min, d.trust_max), (d.opinion_min, d.opinion_max));

    let mut absent = Sections::new();
    parse_defines("NDefines.NDiplomacy.MIN_OPINION_VALUE=-120", &mut absent);
    let absent = from_sections(&absent).unwrap();
    assert_eq!((absent.trust_min, absent.trust_max), (defaults.trust_min, defaults.trust_max));
}

#[test]
fn trust_bounds_preserve_full_legal_i32_sources_for_checked_consumers() {
    let mut sections = Sections::new();
    parse_defines("NDefines.NDiplomacy.MIN_TRUST_VALUE=-2147483648\nNDefines.NDiplomacy.MAX_TRUST_VALUE=2147483647", &mut sections);

    let d = from_sections(&sections).unwrap();
    assert_eq!(d.trust_min, i32::MIN);
    assert_eq!(d.trust_max, i32::MAX);
}
