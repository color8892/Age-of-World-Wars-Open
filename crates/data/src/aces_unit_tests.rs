use super::*;

#[test]
fn kinds_read_types_chance_and_effect() {
    let d = from_texts(&["modifiers = { a = { type = { fighter cas } chance = 0.9 effect = { air_attack_factor = 0.03 } } b = { type = strategic_bomber chance = 0.4 effect = { air_range_factor = 0.06 } } }".into()]);
    assert_eq!(d.kind("a").unwrap().types, ["fighter", "cas"]);
    assert_eq!(d.kind("b").unwrap().types, ["strategic_bomber"]);
    assert_eq!(d.kind("a").unwrap().effect, [("air_attack_factor".to_owned(), 0.03)]);
    assert!((d.kind("b").unwrap().chance - 0.4).abs() < 1e-6);
}
