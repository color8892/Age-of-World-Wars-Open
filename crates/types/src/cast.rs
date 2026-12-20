//! Checked integer narrowing for values that must fit the target type.
//!
//! `x as u16` silently wraps when `x` is too large, which turns a bad id or count
//! into a different, valid-looking one. `cast::to_u16(x)` returns the identical value
//! whenever it fits and panics (at the caller, via `#[track_caller]`) when it does not.

use std::fmt::Display;

macro_rules! narrowing {
    ($($name:ident => $target:ty),* $(,)?) => {$(
        #[track_caller]
        pub fn $name<S: Copy + Display>(value: S) -> $target
        where
            $target: TryFrom<S>,
        {
            match <$target>::try_from(value) {
                Ok(narrowed) => narrowed,
                Err(_) => panic!("{value} does not fit in {}", stringify!($target)),
            }
        }
    )*};
}

narrowing! {
    to_u8 => u8,
    to_u16 => u16,
    to_u32 => u32,
    to_i16 => i16,
    to_i32 => i32,
    to_i64 => i64,
    to_u64 => u64,
    to_usize => usize,
}

/// Float to integer conversions with the exact semantics of `as`: truncate toward zero,
/// saturate at the target's bounds, and map NaN to 0. They exist so that intentionally
/// lossy float rounding is named at the call site instead of hidden in a bare `as`.
macro_rules! float_to_int {
    ($($name:ident: $source:ty => $target:ty),* $(,)?) => {$(
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        pub fn $name(value: $source) -> $target {
            value as $target
        }
    )*};
}

float_to_int! {
    f64_to_i32: f64 => i32,
    f64_to_i64: f64 => i64,
    f64_to_u32: f64 => u32,
    f64_to_u64: f64 => u64,
    f64_to_i8: f64 => i8,
    f64_to_u8: f64 => u8,
    f64_to_u16: f64 => u16,
    f64_to_usize: f64 => usize,
    f32_to_i32: f32 => i32,
    f32_to_i64: f32 => i64,
    f32_to_u32: f32 => u32,
    f32_to_u64: f32 => u64,
    f32_to_i8: f32 => i8,
    f32_to_u8: f32 => u8,
    f32_to_u16: f32 => u16,
    f32_to_usize: f32 => usize,
}

/// `f64` to `f32` with the exact semantics of `as` (round to nearest, overflow to infinity).
#[allow(clippy::cast_possible_truncation)]
pub fn f64_to_f32(value: f64) -> f32 {
    value as f32
}

/// Integer conversions with the exact semantics of `as` (two's-complement wrap or
/// truncation of high bits). They name a deliberately unchecked narrowing so that
/// out-of-range input keeps its historical result instead of panicking.
macro_rules! wrapping {
    ($($name:ident: $source:ty => $target:ty),* $(,)?) => {$(
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_possible_wrap)]
        pub fn $name(value: $source) -> $target {
            value as $target
        }
    )*};
}

wrapping! {
    wrap_i64_to_i32: i64 => i32,
    wrap_i64_to_u32: i64 => u32,
    wrap_i64_to_u16: i64 => u16,
    wrap_i64_to_u8: i64 => u8,
    wrap_i32_to_u8: i32 => u8,
    wrap_i32_to_u16: i32 => u16,
}

#[cfg(test)]
#[path = "cast_unit_tests.rs"]
mod tests;
