//! One source-labelled carrier sortie adapter for regional and naval-battle launch paths.
//! The additive combination is the existing naval-battle model, not original-executable proof.
use crate::NavalAirHost;
use crate::naval_admiral_traits::naval_ship_trait_modifiers;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::CountryId;
pub use aoww_types::outcomes::CarrierSortieModifiers;
use aoww_world::World;
use aoww_world::types::AirWingType;
pub fn carrier_sortie_modifiers(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    ship: u64,
    kind: AirWingType,
) -> Option<CarrierSortieModifiers> {
    let s = w.naval.runtime.ship(ShipId(ship))?;
    if s.owner != owner
        || s.status == ShipStatus::Sunk
        || s.hp <= 0.0
        || w.alive.get(owner.index()) != Some(&true)
        || crate::carrier_aircraft::carrier_deck_capacity(w, host, ship) == 0
    {
        return None;
    }
    let m = w.countries.country_mods.get(owner.index())?;
    let traits = naval_ship_trait_modifiers(w, host, ship);
    let bonus = |key: &str| traits.get(key).copied().unwrap_or(0.0);
    let fighter = kind == AirWingType::Fighter;
    Some(CarrierSortieModifiers {
        base_efficiency: w.st.defines.carrier_sortie_efficiency,
        country_general: m.carrier_sortie_efficiency,
        admiral_general: bonus("sortie_efficiency"),
        country_fighter: if fighter { m.carrier_fighter_sortie_efficiency } else { 0.0 },
        ship_experience: if fighter { crate::naval_ships::naval_ship_fighter_sortie_experience(w, host, ship) } else { 0.0 },
        admiral_fighter: if fighter { bonus("fighter_sortie_efficiency") } else { 0.0 },
    })
}
