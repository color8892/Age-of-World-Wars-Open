//! The benchmark-only force multiplier keeps the plain start and repeats every starting force.

use crate::sim::WarMode;
use crate::sim::save_state::load_from;
use crate::sim::save_state::save_to;
use crate::sim::save_state::saved_state_hash;
use crate::sim::world_day::checksum;
use crate::sim::world_day::try_step_day;
use aoww_core::sim::stress::ForceScale;
use aoww_core::sim::stress::force_census;

#[test]
fn force_scale_one_is_the_plain_start_and_three_repeats_every_starting_force() {
    let (plain, data) = crate::testkit::coastal_world(WarMode::None);
    let map = plain.st.map.clone();
    let one = crate::sim::new_world_with_forces(map.clone(), &data, WarMode::None, 1.0, ForceScale::ONE);
    assert_eq!(saved_state_hash(&one), saved_state_hash(&plain), "scale 1 is the plain start");
    assert_eq!(checksum(&one), checksum(&plain));

    let mut big = crate::sim::new_world_with_forces(map, &data, WarMode::None, 1.0, ForceScale { air: 3, navy: 3 });
    let (base, scaled) = (force_census(&plain), force_census(&big));
    assert!(base.air_wings > 0 && base.fleets > 0, "the fixture starts with air wings and fleets: {base:?}");
    assert_eq!(scaled.air_wings, 3 * base.air_wings);
    assert_eq!(scaled.aircraft_in_wings, 3 * base.aircraft_in_wings);
    assert_eq!(scaled.fleets, 3 * base.fleets);
    assert_eq!(scaled.named_ships, 3 * base.named_ships);
    let (plain_reserve, big_reserve) = (crate::sim::air_navy::reserves(&plain), crate::sim::air_navy::reserves(&big));
    for c in 0..plain.st.n_countries {
        let (p, b) = (&plain.pools, &big.pools);
        assert_eq!(
            [b.fighters[c], b.cas[c], b.bombers[c], b.transports[c], b.scouts[c], b.ships[c], b.submarines[c]],
            [p.fighters[c], p.cas[c], p.bombers[c], p.transports[c], p.scouts[c], p.ships[c], p.submarines[c]].map(|n| 3 * n),
            "country {c}: every combat pool grows with its forces"
        );
        assert_eq!(b.convoys[c], p.convoys[c], "convoys are not repeated");
        let (pr, br) = (&plain_reserve[c], &big_reserve[c]);
        assert_eq!(
            [br.fighters, br.cas, br.bombers, br.transports, br.scouts, br.ships, br.submarines],
            [pr.fighters, pr.cas, pr.bombers, pr.transports, pr.scouts, pr.ships, pr.submarines].map(|n| 3 * n),
            "country {c}: the unassigned reserve scales with the pools"
        );
    }
    let mut wing_ids: Vec<u32> = big.air.wings.iter().map(|w| w.id).collect();
    wing_ids.sort_unstable();
    wing_ids.dedup();
    assert_eq!(wing_ids.len(), big.air.wings.len(), "repeated wings get fresh ids");
    assert!(big.air.wings.iter().all(|w| w.id < big.air.air_service.next_wing_id));
    let mut fleet_ids: Vec<u32> = big.naval.fleet_registry.fleets.iter().map(|f| f.id).collect();
    fleet_ids.sort_unstable();
    fleet_ids.dedup();
    assert_eq!(fleet_ids.len(), big.naval.fleet_registry.fleets.len(), "repeated fleets get fresh ids");
    assert!(big.naval.fleet_registry.fleets.iter().all(|f| f.id < big.naval.fleet_registry.next_fleet_id));

    // The world's own validators: a save/load round trip and a simulated day.
    let path = crate::testkit::TempSave::new("force-scale");
    save_to(&big, &path).unwrap();
    let mut loaded = plain.clone();
    load_from(&mut loaded, &path).unwrap();
    assert_eq!(checksum(&loaded), checksum(&big));
    try_step_day(&mut big).unwrap();
    assert!(big.naval.runtime.validate().is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires the native naval and air OOB files")]
fn real_start_navy_scale_registers_every_named_ship_twice_and_keeps_carrier_names_unique() {
    let Some((plain, data)) = crate::testkit::real_world(WarMode::None) else {
        return;
    };
    let big = crate::sim::new_world_with_forces(plain.st.map.clone(), data, WarMode::None, 1.0, ForceScale { air: 2, navy: 2 });
    let (base, scaled) = (force_census(&plain), force_census(&big));
    assert!(base.named_ships > 0, "the native naval OOB registers ships");
    assert_eq!(scaled.named_ships, 2 * base.named_ships);
    assert_eq!(scaled.fleets, 2 * base.fleets);
    assert!(scaled.air_wings > base.air_wings);
    for c in 0..plain.st.n_countries {
        assert_eq!(
            [big.pools.ships[c], big.pools.submarines[c]],
            [2 * plain.pools.ships[c], 2 * plain.pools.submarines[c]],
            "country {c}: the ship pools grow with the named ships"
        );
    }
    assert_eq!(
        big.naval.carrier_air_wings.len(),
        plain.naval.carrier_air_wings.len(),
        "original carriers keep unique names and their initial aircraft"
    );
    assert!(big.naval.runtime.validate().is_empty());
    let path = crate::testkit::TempSave::new("force-scale-real");
    save_to(&big, &path).unwrap();
    let mut loaded = plain.clone();
    load_from(&mut loaded, &path).unwrap();
    assert_eq!(checksum(&loaded), checksum(&big));
}
