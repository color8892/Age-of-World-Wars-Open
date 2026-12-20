use super::{extend_numeric_constants, numeric_constants};
use std::collections::HashMap;

#[test]
fn numeric_constants_keep_last_valid_value_and_inner_precedence() {
    let (root, errors) = crate::pdx::parse("@a=1 @a=2 @a=invalid @b=8 technologies={@a=4 @a=5 @b=3}");
    assert!(errors.is_empty());
    let mut values = numeric_constants(&root);
    assert_eq!(values, HashMap::from([("@a", 2.0), ("@b", 8.0)]));
    extend_numeric_constants(root.get_block("technologies").unwrap(), &mut values);
    assert_eq!(values, HashMap::from([("@a", 5.0), ("@b", 3.0)]));
}

#[test]
fn ignores_unmarked_keys_and_nested_values() {
    let (root, errors) = crate::pdx::parse("a=2 child={ @a=1 } @b={ value=3 }");
    assert!(errors.is_empty());
    assert!(numeric_constants(&root).is_empty());
}

#[test]
fn invalid_inner_constant_preserves_outer_value() {
    let (root, errors) = crate::pdx::parse("@a=2 child={ @a=invalid @b=-3 }");
    assert!(errors.is_empty());
    let mut values = numeric_constants(&root);
    extend_numeric_constants(root.get_block("child").unwrap(), &mut values);
    assert_eq!(values, HashMap::from([("@a", 2.0), ("@b", -3.0)]));
}
