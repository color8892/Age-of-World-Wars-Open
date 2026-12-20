use super::*;

#[test]
fn parties_parse_and_unknown_is_neutral() {
    assert_eq!(Ideology::parse(Some("fascism")), Ideology::Fascism);
    assert_eq!(Ideology::parse(Some("democratic")), Ideology::Democratic);
    assert_eq!(Ideology::parse(Some("monarchism")), Ideology::Neutrality);
    assert_eq!(Ideology::parse(None), Ideology::Neutrality);
    assert_eq!(Ideology::Democratic.aggression(), 0);
    assert_eq!(Ideology::Democratic.tension_needed(), i32::MAX);
}
