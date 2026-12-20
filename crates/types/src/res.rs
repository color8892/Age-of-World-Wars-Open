//! Resource indices, metadata and pure unit conversions.

pub const OIL: usize = 0;
pub const ALUMINIUM: usize = 1;
pub const RUBBER: usize = 2;
pub const TUNGSTEN: usize = 3;
pub const STEEL: usize = 4;
pub const CHROMIUM: usize = 5;
/// Coal: traded like the others, burned for energy (`NGame.ENERGY_RESOURCE`, v106).
pub const COAL: usize = 6;
/// Resources in every per-resource array.
pub const N: usize = 7;
/// Resources in saves before v106 (no coal).
pub const LEGACY_N: usize = 6;
pub const NAMES: [&str; N] = ["oil", "aluminium", "rubber", "tungsten", "steel", "chromium", "coal"];
/// Chinese names, in the same order.
pub const LABELS: [&str; N] = ["石油", "铝土", "橡胶", "钨", "钢", "铬", "煤"];
/// Resources exported while nobody buys them stay with the producer;
/// this share of production is offered on the market (`min_export`).
pub const DEFAULT_MIN_EXPORT: f32 = 0.25;

/// What `common/resources` says per resource: the civilian factories one
/// unit costs on the market (`cic`, 0.125 = 8 units per factory) and the
/// convoys shipping one unit over sea needs (`convoys`, 0.1).
#[derive(Debug, Clone, Copy)]
pub struct ResourceData {
    pub cic: [f32; N],
    pub convoys: [f32; N],
}

impl Default for ResourceData {
    fn default() -> Self {
        Self { cic: [0.125; N], convoys: [0.1; N] }
    }
}

impl ResourceData {
    /// Units one civilian factory buys of `r`, from its `cic`.
    pub fn units_per_factory(&self, r: usize) -> i32 {
        let cic = self.cic.get(r).copied().unwrap_or(0.125);
        crate::cast::f64_to_i32(f64::from((1.0 / cic.max(1e-6)).round()))
    }

    /// Convoys shipping one unit of `r` over sea needs.
    pub fn convoys_per_unit(&self, r: usize) -> f32 {
        self.convoys.get(r).copied().unwrap_or(0.1)
    }
}
