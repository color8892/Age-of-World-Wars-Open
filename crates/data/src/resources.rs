//! Resource parsing; stable indices and metadata come from the vocabulary crate.
use aoww_types::cast;

use crate::pdx::Block;
pub use aoww_types::res::*;

/// The `resources = { ... }` block of `common/resources/00_resources.txt`.
pub fn parse_resources(root: &Block) -> ResourceData {
    let mut out = ResourceData { cic: [0.125; N], convoys: [0.1; N] };
    let Some(block) = root.get_block("resources") else { return out };
    for ((cic, convoys), name) in out.cic.iter_mut().zip(out.convoys.iter_mut()).zip(NAMES.iter()) {
        let Some(b) = block.get_block(name) else { continue };
        *cic = cast::f64_to_f32(b.get_f64("cic").unwrap_or(0.125));
        *convoys = cast::f64_to_f32(b.get_f64("convoys").unwrap_or(0.1));
    }
    out
}

/// A state history `resources` block, as the counts (missing = 0).
pub fn parse(block: Option<&Block>) -> [i32; N] {
    let mut out = [0; N];
    if let Some(b) = block {
        for (slot, name) in out.iter_mut().zip(NAMES.iter()) {
            *slot = cast::wrap_i64_to_i32(b.get_i64(name).unwrap_or(0));
        }
    }
    out
}

#[cfg(test)]
#[path = "resources_unit_tests.rs"]
mod tests;
