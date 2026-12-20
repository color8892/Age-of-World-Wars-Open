use crate::sim::{Fleet, NavalMission, World};
/// Positive voyage fixtures explicitly provide fleet coverage; gate failures use separate tests.
pub fn seed_route_control(w: &mut World, owner: u16, from: &[u32], target: u32) {
    let st = std::sync::Arc::make_mut(&mut w.st);
    if st.num_sea_zones == 0 {
        st.num_sea_zones = 1;
        st.prov_sea_zone.fill(0);
        st.sea_zone_air_zone = vec![0];
    }
    let mut zones = std::collections::BTreeSet::new();
    for &source in from {
        let route = crate::sea_route::find(&st.map, &[source], &[target]).expect("positive fixture needs a physical route");
        for &p in route.provinces.iter().skip(1).take(route.provinces.len() - 2) {
            zones.insert(st.prov_sea_zone[p as usize]);
        }
    }
    w.pools.fuel[owner as usize] = 10000;
    for z in zones {
        assert!((z as usize) < st.num_sea_zones);
        w.naval.fleet_registry.fleets.push(Fleet {
            id: 100000 + z as u32,
            owner,
            base_prov: from[0],
            target_zone: Some(z),
            mission: NavalMission::StrikeForce,
            screens: 1,
            ..Default::default()
        });
    }
}
