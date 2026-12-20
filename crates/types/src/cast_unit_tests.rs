use super::*;

#[test]
fn values_that_fit_are_unchanged() {
    assert_eq!(to_u16(65_535usize), 65_535u16);
    assert_eq!(to_u32(4_294_967_295u64), u32::MAX);
    assert_eq!(to_i32(2_147_483_647u32), i32::MAX);
    assert_eq!(to_u8(255usize), 255u8);
    assert_eq!(to_i64(9_223_372_036_854_775_807u64), i64::MAX);
}

#[test]
#[should_panic(expected = "65536 does not fit in u16")]
fn a_value_that_does_not_fit_panics_instead_of_wrapping() {
    to_u16(65_536usize);
}

#[test]
#[should_panic(expected = "2147483648 does not fit in i32")]
fn unsigned_to_signed_overflow_panics() {
    to_i32(2_147_483_648u32);
}

#[test]
fn float_conversions_match_as_semantics() {
    assert_eq!(f64_to_i32(-2.9), -2);
    assert_eq!(f64_to_i32(1e20), i32::MAX);
    assert_eq!(f64_to_i64(f64::NAN), 0);
    assert_eq!(f64_to_u32(-5.0), 0);
    assert_eq!(f64_to_f32(0.1), 0.1f32);
}

#[test]
fn narrow_float_and_wrapping_conversions_match_as_semantics() {
    assert_eq!(f64_to_u8(300.7), 255);
    assert_eq!(f64_to_u8(-1.0), 0);
    assert_eq!(f64_to_u16(65_535.9), 65_535);
    assert_eq!(f64_to_i8(-200.0), -128);
    assert_eq!(f64_to_u8(f64::NAN), 0);
    let x = 3.99_f32;
    assert_eq!(f64_to_u8(f64::from(x)), x as u8);
    assert_eq!(f32_to_u8(x), 3);
    assert_eq!(f32_to_i32(-2.9_f32), -2);
    assert_eq!(f32_to_u32(10.5_f32), 10);
    assert_eq!(f32_to_usize(4.9_f32), 4);
    assert_eq!(wrap_i64_to_i32(4_294_967_297), 1);
    assert_eq!(wrap_i64_to_u32(-1), u32::MAX);
    assert_eq!(wrap_i64_to_u16(65_537), 1);
    assert_eq!(wrap_i64_to_u8(-1), 255);
    assert_eq!(wrap_i32_to_u8(258), 2);
    assert_eq!(wrap_i32_to_u16(-1), u16::MAX);
}
