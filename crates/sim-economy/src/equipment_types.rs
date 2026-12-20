use super::res;
pub use aoww_logistics::equipment_types::{BASIC_KINDS, EquipmentType, KINDS, TankClass};

/// A full kit holding only the basic slots, in `EquipmentType` order.
pub fn kit_from_basic(basic: [i64; BASIC_KINDS]) -> [i64; KINDS] {
    let mut kit = [0; KINDS];
    kit[..BASIC_KINDS].copy_from_slice(&basic);
    kit
}

/// Resources one unit of `kind` costs, from its archetype in
/// `common/units/equipment` (all zero when it lists none).
pub fn resource_cost(kind: EquipmentType, equipment: &aoww_data::equipment::EquipmentData) -> [i32; res::N] {
    equipment.archetypes.get(kind.archetype()).copied().unwrap_or([0; res::N])
}
