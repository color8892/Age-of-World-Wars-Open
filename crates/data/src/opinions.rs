//! Opinion modifier definitions (`common/opinion_modifiers`). Canonical i32
//! inputs store their signed low16, including source-order duration writes.
//! Signed decay is retained as raw fixed units per calendar-month update.
use crate::pdx;
use std::{collections::HashMap, path::Path};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpinionExtra {
    /// Display adapter: nonnegative raw decay truncated to thousandths.
    pub decay_milli: u32,
    /// Signed raw /100000 amount per calendar-month update. None is reserved
    /// for synthetic/legacy definitions represented only by decay_milli.
    pub decay_raw: Option<i64>,
    /// Effective template bounds, including runtime MIN/MAX_TRUST_VALUE defaults.
    pub min_trust: Option<i32>,
    pub max_trust: Option<i32>,
    pub trade: bool,
    /// `target = yes`: the modifier belongs to the target of the diplomatic action.
    pub target: bool,
}

/// (values, positive timers in days, extras). Unsupported input is retained as
/// value None; no partial timer/extra is published for that definition.
pub type Loaded = (HashMap<String, Option<i32>>, HashMap<String, u32>, HashMap<String, OpinionExtra>);

fn signed16(value: &pdx::Value<'_>) -> Option<i16> {
    let token = value.as_str()?;
    let digits = token.strip_prefix('-').or_else(|| token.strip_prefix('+')).unwrap_or(token);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) || (digits.len() > 1 && digits.starts_with('0')) {
        return None;
    }
    token.parse::<i32>().ok().map(|n| aoww_types::cast::wrap_i32_to_u16(n).cast_signed())
}

pub fn load(dir: &Path) -> Loaded {
    let defaults = crate::defines::Defines::default();
    load_with_trust_bounds(dir, defaults.trust_min, defaults.trust_max)
}

/// Use the already loaded runtime trust defaults, independently of the final
/// aggregate opinion caps. Canonical i32 input copies its low16; native
/// CRT prefix/overflow and malformed-file recovery are outside this adapter.
pub fn load_with_trust_bounds(dir: &Path, min: i32, max: i32) -> Loaded {
    let mut out = HashMap::new();
    let mut durations = HashMap::new();
    let mut extras = HashMap::new();
    let default_bounds = (aoww_types::cast::wrap_i32_to_u16(min).cast_signed(), aoww_types::cast::wrap_i32_to_u16(max).cast_signed());
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (out, durations, extras);
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
    paths.sort();
    for path in paths {
        let Ok(text) = pdx::read_text(&path) else {
            continue;
        };
        let (root, _) = pdx::parse(&text);
        let Some(defs) = root.get_block("opinion_modifiers") else {
            continue;
        };
        for item in &defs.items {
            let (Some(id), Some(block)) = (item.key, item.value.as_block()) else {
                continue;
            };
            let (mut lo, mut hi) = default_bounds;
            let mut supported = true;
            let mut value = 0i16;
            let mut duration = -1i16;
            let mut extra = OpinionExtra { decay_raw: Some(0), ..Default::default() };
            for field in &block.items {
                if field.op != pdx::Op::Eq {
                    supported = false;
                    continue;
                }
                match field.key {
                    Some("value" | "min_trust" | "max_trust" | "days" | "months" | "years") => {
                        let Some(n) = signed16(&field.value) else {
                            supported = false;
                            continue;
                        };
                        match field.key {
                            Some("value") => value = n,
                            Some("min_trust") => lo = n,
                            Some("max_trust") => hi = n,
                            Some("days") => duration = n,
                            Some("months" | "years") => {
                                let scale = if field.key == Some("months") { 30 } else { 365 };
                                // The signed16 operand is promoted for the
                                // multiply, then the native store copies low16.
                                duration = aoww_types::cast::wrap_i32_to_u16(i32::from(n) * scale).cast_signed();
                            }
                            _ => unreachable!(),
                        }
                    }
                    Some("decay") => match field.value.as_str().and_then(crate::modifiers::ordinary_constant_raw) {
                        Some(raw) => {
                            extra.decay_raw = Some(raw);
                            extra.decay_milli = u32::try_from(raw / 100).unwrap_or(0);
                        }
                        None => supported = false,
                    },
                    Some("trade" | "target") => match field.value.as_str() {
                        Some("yes" | "no") => {
                            let yes = field.value.as_str() == Some("yes");
                            if field.key == Some("trade") {
                                extra.trade = yes;
                            } else {
                                extra.target = yes;
                            }
                        }
                        _ => supported = false,
                    },
                    _ => supported = false,
                }
            }
            // Do not impose Rust clamp's inverted-range panic or invent native
            // malformed-bound recovery. Metadata from an overwritten ID is removed.
            supported &= lo <= hi;
            durations.remove(id);
            extras.remove(id);
            let amount = if supported {
                extra.min_trust = Some(i32::from(lo));
                extra.max_trust = Some(i32::from(hi));
                if duration > 0 {
                    durations.insert(id.to_owned(), u32::from(duration.unsigned_abs()));
                }
                extras.insert(id.to_owned(), extra);
                Some(i32::from(value.clamp(lo, hi)))
            } else {
                None
            };
            out.insert(id.to_owned(), amount);
        }
    }
    (out, durations, extras)
}

#[cfg(test)]
#[path = "opinions_tests.rs"]
mod tests;
