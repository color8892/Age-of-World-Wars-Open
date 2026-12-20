//! Pixel-edge geometry shared by two adjacent land provinces. The map pixel
//! grid is immutable, so extracting these edges once lets the desktop draw a
//! front on the actual border without tracing it on every mouse move.

use crate::map::MapData;
use std::collections::HashMap;

pub type Point = (u16, u16);
pub type Edge = (Point, Point);

pub struct BorderGeometry {
    edges: HashMap<(u16, u16), Vec<Edge>>,
}

impl BorderGeometry {
    pub fn new(map: &MapData) -> Self {
        let mut edges: HashMap<(u16, u16), Vec<Edge>> = HashMap::new();
        let add = |edges: &mut HashMap<(u16, u16), Vec<Edge>>, a: u16, b: u16, segment: Edge| {
            if a == b
                || a == 0
                || b == 0
                || !map.defs.get(usize::from(a)).is_some_and(|d| matches!(d.kind, crate::map::ProvKind::Land))
                || !map.defs.get(usize::from(b)).is_some_and(|d| matches!(d.kind, crate::map::ProvKind::Land))
            {
                return;
            }
            edges.entry((a.min(b), a.max(b))).or_default().push(segment);
        };
        for y in 0..map.height {
            for x in 0..map.width {
                let Some(&a) = map.pixels.get(y * map.width + x) else { continue };
                if x + 1 < map.width
                    && let Some(&b) = map.pixels.get(y * map.width + x + 1)
                {
                    add(
                        &mut edges,
                        a,
                        b,
                        (
                            (aoww_types::cast::to_u16(x + 1), aoww_types::cast::to_u16(y)),
                            (aoww_types::cast::to_u16(x + 1), aoww_types::cast::to_u16(y + 1)),
                        ),
                    );
                }
                if y + 1 < map.height
                    && let Some(&b) = map.pixels.get((y + 1) * map.width + x)
                {
                    add(
                        &mut edges,
                        a,
                        b,
                        (
                            (aoww_types::cast::to_u16(x), aoww_types::cast::to_u16(y + 1)),
                            (aoww_types::cast::to_u16(x + 1), aoww_types::cast::to_u16(y + 1)),
                        ),
                    );
                }
            }
        }
        Self { edges }
    }

    pub fn between(&self, a: u32, b: u32) -> &[Edge] {
        if a > u16::MAX as u32 || b > u16::MAX as u32 {
            return &[];
        }
        self.edges.get(&(aoww_types::cast::to_u16(a.min(b)), aoww_types::cast::to_u16(a.max(b)))).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
#[path = "frontline_unit_tests.rs"]
mod tests;
