//! A cheap hasher for small integer keys; it lives in `aoww_world::id_hash`.
#[cfg(feature = "test-support")]
pub use aoww_world::id_hash::{IdBuild, IdHasher, IdSet};
#[cfg(feature = "test-support")]
pub type IdMap<K, V> = std::collections::HashMap<K, V, IdBuild>;
