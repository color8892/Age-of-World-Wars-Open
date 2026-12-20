use crate::view::{
    Snapshot,
    presentation::{FleetHoldOrders, FleetOrders, LabelRegion, ShipOrders},
};
use aoww_world::{NONE, Static, World};

/// Country cells preceding the optional NATO symbol row in the counter atlas.
pub fn counter_country_count(w: &World) -> usize {
    w.st.n_countries
}

pub fn map_label_regions(w: &World, snap: &Snapshot) -> Vec<LabelRegion> {
    label_regions(&w.st, &snap.controller, &snap.capital)
}

pub fn map_province_at(w: &World, x: f32, z: f32) -> u32 {
    let map = &w.st.map;
    let x = aoww_types::cast::to_usize(aoww_types::cast::f32_to_i64(x.floor()).rem_euclid(aoww_types::cast::to_i64(map.width)));
    let z = aoww_types::cast::f32_to_i64(z.floor());
    if z < 0 || z >= aoww_types::cast::to_i64(map.height) {
        return 0;
    }
    map.pixels.get(aoww_types::cast::to_usize(z) * map.width + x).copied().unwrap_or(0) as u32
}

pub fn is_land(w: &World, province: usize) -> bool {
    w.st.is_land(province)
}

pub fn owned_unit_ids(snap: &Snapshot, player: u16) -> Vec<u32> {
    snap.units.iter().filter(|u| u.owner == player).map(|u| u.id).collect()
}

pub fn units_at(snap: &Snapshot, player: u16, province: u32) -> Vec<u32> {
    snap.units.iter().filter(|u| u.owner == player && u.loc == province).map(|u| u.id).collect()
}

pub fn held_provinces(snap: &Snapshot, player: u16) -> i64 {
    aoww_types::cast::to_i64(snap.controller.iter().filter(|&&c| c == player).count())
}

pub fn capital_position(w: &World, player: u16) -> Option<(f32, f32)> {
    let p = w.capital.get(player as usize).copied().filter(|&p| p != u32::MAX)?;
    w.st.map.centroid.get(p.index()).copied()
}

pub fn faction_leave_allowed(w: &World, player: u16) -> bool {
    !w.wars.any(player)
}

/// Territory components eligible for a map country label, in the original traversal order.
pub fn label_regions(st: &Static, controller: &[u16], capital: &[u32]) -> Vec<LabelRegion> {
    let map = &*st.map;
    let n = map.num_provinces().min(controller.len());
    let mut seen = vec![false; n];
    let mut comps: Vec<Vec<(u64, bool, Vec<u32>)>> = vec![Vec::new(); st.n_countries];
    let mut stack = Vec::new();
    for start in 0..n {
        let Some(&c) = controller.get(start) else {
            continue;
        };
        if seen.get(start).copied().unwrap_or(true) || c == NONE || !st.is_land(start) {
            continue;
        }
        let mut comp = Vec::new();
        let mut area = 0u64;
        if let Some(slot) = seen.get_mut(start) {
            *slot = true;
        }
        stack.push(aoww_types::cast::to_u32(start));
        while let Some(p) = stack.pop() {
            comp.push(p);
            area += map.pixel_count.get(p as usize).copied().unwrap_or(0) as u64;
            for &q in map.neighbors(p as usize) {
                let q = q as usize;
                if q < n && !seen.get(q).copied().unwrap_or(true) && controller.get(q).copied() == Some(c) && st.is_land(q) {
                    if let Some(slot) = seen.get_mut(q) {
                        *slot = true;
                    }
                    stack.push(aoww_types::cast::to_u32(q));
                }
            }
        }
        let cap = capital.get(c as usize).copied().unwrap_or(u32::MAX);
        let has_cap = comp.contains(&cap);
        if let Some(list) = comps.get_mut(c as usize) {
            list.push((area, has_cap, comp));
        }
    }
    let mut out = Vec::new();
    for (country, list) in comps.into_iter().enumerate() {
        let largest = list.iter().map(|x| x.0).max().unwrap_or(0);
        let home = list.iter().find(|x| x.1).map_or(largest, |x| x.0);
        let has_capital = list.iter().any(|x| x.1);
        let mut labelled = 0;
        for (area, has_cap, provinces) in list {
            let main = if has_capital { has_cap } else { area == largest };
            if main || (area as f64 >= 0.8 * home as f64 && area >= 20_000 && labelled < 3) {
                out.push(LabelRegion { country, provinces });
                labelled += 1;
            }
        }
    }
    out
}

pub fn fleet_orders(w: &World, player: u16, id: u32) -> Option<FleetOrders> {
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == player && f.id == id)?;
    let ships: Vec<_> = w
        .naval
        .fleets
        .get(&id)
        .into_iter()
        .flat_map(|&fid| w.naval.runtime.active_ships().filter(move |s| s.fleet == Some(fid)))
        .map(|s| ShipOrders { id: s.id.0, name: s.name.clone(), hp: s.hp, hp_max: s.hp_max })
        .collect();
    let split_ships = (ships.len() > 1)
        .then(|| ships.iter().take((fleet.capitals + fleet.screens + fleet.submarines) as usize / 2).map(|s| s.id).collect());
    Some(FleetOrders {
        id,
        base_prov: fleet.base_prov,
        target_zone: fleet.target_zone,
        mission: fleet.mission,
        capitals: fleet.capitals,
        screens: fleet.screens,
        submarines: fleet.submarines,
        ships,
        split_ships,
        has_named_fleet: w.naval.fleets.contains_key(&id),
        hold: w.naval.hold_orders.get(&id).map(|o| FleetHoldOrders { stay: o.stay, port: o.port, blocked: !o.stay && o.port.is_none() }),
    })
}

/// The screenshot fallback uses the snapshot's country range and live war state.
pub fn first_country_at_war(w: &World, snap: &Snapshot) -> Option<u16> {
    (0..aoww_types::cast::to_u16(snap.faction_leader.len())).find(|&c| w.wars.count(c) > 0)
}
