#[cfg(test)]
#[test]
fn country_boolean_groups_exclude_negative_and_foreign_scope_tags() {
    let (block, warnings) = pdx::parse(
        "OR = { tag = ITA original_tag = RSI AND = { tag = RDS } } NOT = { tag = GER } any_country = { tag = FRA } tag = ITA tag != ENG",
    );
    assert!(warnings.is_empty());
    let mut tags = Vec::new();
    collect_country_tags(&block, &mut tags);
    assert_eq!(tags, ["ITA", "RSI", "RDS"]);
}
