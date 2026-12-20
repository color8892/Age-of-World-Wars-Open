//! Opinion modifier arithmetic. Amounts are kept raw: one opinion point is
//! [`RAW_PER_POINT`], so fractional decay accumulates without rounding.

/// Raw units in one opinion point.
pub const RAW_PER_POINT: i64 = 100_000;

/// An opinion template in raw units: its starting amount and the bounds every live amount stays in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Template {
    pub base: i64,
    pub lo: i64,
    pub hi: i64,
}

/// The template of a modifier worth `value` points with optional own bounds, falling back to
/// the trust bounds. `None` when a number does not fit a signed 16-bit opinion value or the
/// bounds are crossed; the starting amount is clamped into the bounds.
pub fn template(value: i32, min: Option<i32>, max: Option<i32>, default_min: i32, default_max: i32) -> Option<Template> {
    let lo = min.unwrap_or(default_min);
    let hi = max.unwrap_or(default_max);
    i16::try_from(value).ok()?;
    i16::try_from(lo).ok()?;
    i16::try_from(hi).ok()?;
    if lo > hi {
        return None;
    }
    Some(Template { base: value.clamp(lo, hi) as i64 * RAW_PER_POINT, lo: lo as i64 * RAW_PER_POINT, hi: hi as i64 * RAW_PER_POINT })
}

/// One monthly decay step: the amount moves `decay` toward zero without crossing it, then stays
/// in the template's bounds. `None` if the step leaves the signed 64-bit range.
pub fn decayed(raw: i64, decay: i64, template: Template) -> Option<i64> {
    let changed = if raw > 0 {
        raw.checked_sub(decay)?.max(0)
    } else if raw < 0 {
        raw.checked_add(decay)?.min(0)
    } else {
        0
    };
    Some(changed.clamp(template.lo, template.hi))
}

/// A live amount as it counts toward the opinion total: truncated to whole points, in thousandths.
pub fn whole_milli(raw: i64) -> i64 {
    raw / RAW_PER_POINT * 1000
}

#[cfg(test)]
#[path = "opinion_tests.rs"]
mod tests;
