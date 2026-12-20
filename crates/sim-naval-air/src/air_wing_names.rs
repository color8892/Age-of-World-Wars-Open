//! Explicit native wing labels follow a live WingId, not its current owner or model.
use crate::Bin;
pub use aoww_air_service::wing_policy::{AirWingName, air_wing_name_rows_valid};
use aoww_world::World;
pub fn air_wing_name(w: &World, wing: u32) -> Option<&str> {
    if !w.air.wings.iter().any(|a| a.id == wing) {
        return None;
    }
    w.air.wing_names.binary_search_by_key(&wing, |r| r.wing).ok().and_then(|i| w.air.wing_names.get(i)).map(|r| r.name.as_str())
}
/// After actual deletion only. Loading validates references without pruning corruption.
pub fn reconcile_air_wing_names(w: &mut World) {
    let wings = &w.air.wings;
    w.air.wing_names.retain(|r| wings.iter().any(|a| a.id == r.wing));
    w.air.reinforcement.retain(|r| wings.iter().any(|a| a.id == r.wing));
}

pub fn set_air_wing_name(w: &mut World, wing: u32, name: &str) -> Result<(), String> {
    if wing == 0 || name.trim().is_empty() || w.air.wings.iter().filter(|a| a.id == wing).count() != 1 {
        return Err("invalid explicit air wing name or identity".into());
    }
    let row = AirWingName { wing, name: name.into() };
    match w.air.wing_names.binary_search_by_key(&wing, |r| r.wing) {
        Ok(i) => {
            if let Some(slot) = w.air.wing_names.get_mut(i) {
                *slot = row;
            }
        }
        Err(i) => w.air.wing_names.insert(i, row),
    };
    Ok(())
}

fn world_air_wing_name_rows_valid(w: &World, rows: &[AirWingName]) -> bool {
    air_wing_name_rows_valid(rows, |wing| w.air.wings.iter().filter(|a| a.id == wing).count() == 1)
}

pub fn state_air_wing_names(w: &mut World, b: &mut Bin) {
    let mut names = w.air.wing_names.clone();
    b.vec(&mut names);
    if !b.is_err() && !world_air_wing_name_rows_valid(w, &names) {
        b.fail("invalid explicit air wing name references or order");
    }
    if !b.writing() && !b.is_err() {
        w.air.wing_names = names;
    }
}
