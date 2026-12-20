use super::*;
#[test]
fn naval_mines_dominance_adapter_reads_both_keys() {
    let sections = HashMap::from([(
        "NNAVY".into(),
        HashMap::from([
            ("NAVAL_DOMINANCE_MINES_PLANTING_BONUS".into(), "0.37".into()),
            ("NAVAL_DOMINANCE_MINES_SWEEPING_BONUS".into(), "0.61".into()),
        ]),
    )]);
    let mut rules = NavalMineRules::default();
    load_sections(&sections, &mut rules).unwrap();
    assert_eq!(rules.dominance_planting, 0.37);
    assert_eq!(rules.dominance_sweeping, 0.61);
}
