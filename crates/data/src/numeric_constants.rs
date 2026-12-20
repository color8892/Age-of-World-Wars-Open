//! Shared numeric `@constant` extraction for Paradox script blocks.

#[cfg(test)]
#[path = "numeric_constants_tests.rs"]
mod tests;

use crate::pdx::Block;
use std::collections::HashMap;

/// Top-level numeric `@constants`, in source order; the last valid value wins.
pub fn numeric_constants<'a>(root: &Block<'a>) -> HashMap<&'a str, f64> {
    let mut map = HashMap::new();
    extend_numeric_constants(root, &mut map);
    map
}

/// Inner blocks extend the same map after their file-level constants.
pub fn extend_numeric_constants<'a>(root: &Block<'a>, map: &mut HashMap<&'a str, f64>) {
    for item in &root.items {
        if let Some(key) = item.key
            && key.starts_with('@')
            && let Some(value) = item.value.as_str().and_then(|s| s.parse().ok())
        {
            map.insert(key, value);
        }
    }
}
