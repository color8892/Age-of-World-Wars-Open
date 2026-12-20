//! Modifier inputs kept as script numbers (docs/scripting.md#script-numbers): decimal tokens
//! are read straight into fixed-point values; reconstructing them from f32 would lose digits.
use super::numeric::SCALE;
use crate::pdx;
use std::collections::{BTreeMap, HashMap};

/// Missing keys and present but unresolved values have different meanings.
/// This is source metadata, not a serialized country modifier cache.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FixedModifiers {
    values: BTreeMap<String, Option<i64>>,
}

impl FixedModifiers {
    /// Native text parser retains the first declaration's token; a later
    /// declaration reports a duplicate without replacing that record. Error
    /// recovery outside ordinary unique decimal inputs is not emulated here.
    pub fn constants_from_block<'a>(block: &pdx::Block<'a>) -> HashMap<&'a str, &'a str> {
        let mut out = HashMap::new();
        for item in &block.items {
            if let Some(key) = item.key.filter(|key| key.starts_with('@')) {
                out.entry(key).or_insert(item.value.as_str().unwrap_or(""));
            }
        }
        out
    }
    /// Script catalogs retain their scalar token strings too. Runtime scoped
    /// variables are unresolved here; they are not ordinary constants.
    pub fn acceptance_from_script(script: &pdx::Script) -> Self {
        let mut out = Self::default();
        for item in &script.items {
            let Some(key) = item.key.as_deref().filter(|key| key.ends_with("_acceptance")) else {
                continue;
            };
            out.values.insert(key.to_owned(), item.value.as_str().and_then(decimal_raw));
        }
        out
    }
    /// Broader retained native inputs. Unlike the legacy acceptance API,
    /// starting_compliance requires an original, unsubstituted Script token.
    pub fn native_from_script(script: &pdx::Script) -> Self {
        let mut out = Self::default();
        for item in &script.items {
            let Some(key) = item.key.as_deref().filter(|key| native_key(key)) else {
                continue;
            };
            let token = if key == "starting_compliance" { item.value.original_scalar() } else { item.value.as_str() };
            out.values.insert(key.to_owned(), token.and_then(decimal_raw));
        }
        out
    }

    /// Retain ordinary native source tokens before float/constant normalization.
    pub fn native_from_block(block: &pdx::Block, constants: &HashMap<&str, &str>) -> Self {
        Self::from_block_with_keys(block, constants, native_key)
    }

    /// Retain generated ideology acceptance keys before any float conversion.
    /// The consumer must still select an actual registered ideology group.
    #[cfg(test)]
    pub fn acceptance_from_block(block: &pdx::Block, constants: &HashMap<&str, &str>) -> Self {
        Self::from_block_with_keys(block, constants, |key| key.ends_with("_acceptance"))
    }

    fn from_block_with_keys(block: &pdx::Block, constants: &HashMap<&str, &str>, include: impl Fn(&str) -> bool) -> Self {
        let mut out = Self::default();
        for item in &block.items {
            let Some(key) = item.key.filter(|key| include(key)) else {
                continue;
            };
            let raw = item.value.as_str().and_then(|token| {
                let token = constants.get(token).copied().unwrap_or(token);
                decimal_raw(token)
            });
            // CModifier's ordinary entry reader replaces the same key; do not
            // sum repeated definitions inside a single source block.
            out.values.insert(key.to_owned(), raw);
        }
        out
    }

    /// Outer None is absence; Some(None) is an unresolved source expression.
    pub fn get(&self, key: &str) -> Option<Option<i64>> {
        self.values.get(key).copied()
    }

    /// A legacy/partial source map must not hide an unrepresented contribution
    /// behind another contribution that did retain its raw token.
    /// Marks a represented native key as having an unresolved contribution.
    pub fn mark_unresolved(&mut self, key: &str) {
        if native_key(key) {
            self.values.insert(key.to_owned(), None);
        }
    }
    /// Records a resolved fixed-point value for a represented native key.
    pub fn resolve_raw(&mut self, key: &str, value: i64) {
        if native_key(key) {
            self.values.insert(key.to_owned(), Some(value));
        }
    }

    /// Merge already parsed contributions, truncating each scaled source
    /// before adding. Masks/source eligibility are
    /// the caller's responsibility. Overflow remains unknown, never wrapped.
    pub fn accumulate_scaled(&mut self, source: &Self, scale_raw: i64) {
        for (key, value) in &source.values {
            let increment = value.and_then(|raw| raw.checked_mul(scale_raw)).map(|raw| raw / SCALE);
            let destination = self.values.entry(key.clone()).or_insert(Some(0));
            *destination = destination.and_then(|old| increment.and_then(|add| old.checked_add(add)));
        }
    }
}

fn native_key(key: &str) -> bool {
    key.ends_with("_acceptance")
        || key == "starting_compliance"
        || key == "weekly_manpower"
        || matches!(
            key,
            "army_spirit_category_type_cost_factor" | "navy_spirit_category_type_cost_factor" | "air_spirit_category_type_cost_factor"
        )
}

/// The engine's one script-number parser (docs/scripting.md#script-numbers): an optional sign,
/// decimal digits without a leading zero, and an optional fraction. The value is
/// `whole × 100000` plus the first five fraction digits; further digits are dropped, which
/// truncates toward zero. Anything else, or a value outside `i64`, is `None`.
pub fn decimal_raw(token: &str) -> Option<i64> {
    let (negative, digits) = match token.as_bytes().first()? {
        b'-' => (true, &token[1..]),
        b'+' => (false, &token[1..]),
        _ => (false, token),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty()
        || (whole.len() > 1 && whole.starts_with('0'))
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    // A wider intermediate admits the negative i64 endpoint; the result must fit i64.
    let whole = whole.parse::<i128>().ok()?;
    let mut part = 0i128;
    for index in 0..5 {
        part = part * 10 + fraction.as_bytes().get(index).map_or(0, |b| (b - b'0') as i128);
    }
    let magnitude = whole.checked_mul(SCALE as i128)?.checked_add(part)?;
    i64::try_from(if negative { -magnitude } else { magnitude }).ok()
}

#[cfg(test)]
#[path = "modifiers_fixed_tests.rs"]
mod tests;
