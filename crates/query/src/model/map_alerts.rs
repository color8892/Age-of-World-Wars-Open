//! Map visibility and player alerts over read-only world and snapshot data.
use crate::view::{Snapshot, app::AlertCondition};
use aoww_types::NONE;
use aoww_world::World;
use std::collections::HashSet;

/// Bits: visible, front, player's planned border, enemy land along that front.
/// Visibility remains the original two-province flood from controlled provinces.
pub fn province_flags(w: &World, snap: &Snapshot, player: u16, fog: bool) -> Vec<u32> {
    let enemies: HashSet<u16> = snap.units.iter().filter(|u| u.owner == player && u.front != NONE).map(|u| u.front).collect();
    let map = &w.st.map;
    let on_front: Vec<bool> = (0..snap.controller.len())
        .map(|p| {
            !enemies.is_empty()
                && snap.controller.get(p).copied() == Some(player)
                && w.st.is_land(p)
                && map.neighbors(p).iter().any(|&q| snap.controller.get(q as usize).is_some_and(|c| enemies.contains(c)))
        })
        .collect();
    let n = snap.controller.len();
    let mut dist = vec![u8::MAX; n];
    let mut queue: Vec<u32> =
        (0..aoww_types::cast::to_u32(n)).filter(|&p| snap.controller.get(p as usize).copied() == Some(player)).collect();
    for &p in &queue {
        if let Some(d) = dist.get_mut(p as usize) {
            *d = 0;
        }
    }
    let mut head = 0;
    while let Some(&p_u32) = queue.get(head) {
        let p = p_u32 as usize;
        head += 1;
        let dist_p = dist.get(p).copied().unwrap_or(u8::MAX);
        if dist_p >= 2 {
            continue;
        }
        for &q in map.neighbors(p) {
            if let Some(slot) = dist.get_mut(q as usize)
                && *slot == u8::MAX
            {
                *slot = dist_p + 1;
                queue.push(q);
            }
        }
    }
    (0..n)
        .map(|p| {
            let enemy_land = snap.controller.get(p).is_some_and(|c| enemies.contains(c)) && w.st.is_land(p);
            let visible = !fog
                || dist.get(p).copied().unwrap_or(u8::MAX) != u8::MAX
                || aoww_sim_naval_air::air_recon::air_recon_visible(w, player, aoww_types::cast::to_u32(p));
            (visible as u32)
                | (snap.front.get(p).copied().unwrap_or(false) as u32) << 1
                | (on_front.get(p).copied().unwrap_or(false) as u32) << 2
                | (enemy_land as u32) << 3
        })
        .collect()
}

/// Alert conditions only; localisation, icons and dismissals belong to the app.
pub fn alerts(w: &World, snap: &Snapshot, player: u16, lost_30d: i64) -> Vec<AlertCondition> {
    let p = player as usize;
    let mut out = Vec::new();
    for request in w.diplomacy.pending_diplomacy.iter().filter(|r| r.to == player) {
        out.push(AlertCondition::Diplomacy {
            from: request.from,
            kind: request.kind as u8,
            country_key: w.st.tags.get(request.from as usize).cloned().unwrap_or_else(|| "?".into()),
            kind_key: request.kind.label(),
            days_left: request.expires.saturating_sub(w.day),
        });
    }
    let wars = snap.wars.get(p).copied().unwrap_or(0);
    if wars > 0 && lost_30d > 0 {
        out.push(AlertCondition::LosingWar { lost: lost_30d, wars });
    } else if wars > 0 {
        out.push(AlertCondition::War { wars });
    }
    let (divisions, strength) = snap.army.get(p).copied().unwrap_or((0, 1000));
    if divisions > 0 && strength < 900 && snap.equipment.get(p).copied().unwrap_or(0) < 1000 {
        out.push(AlertCondition::Equipment { divisions, strength_percent: strength / 10 });
    }
    let disconnected_hubs = w
        .st
        .map
        .supply_nodes
        .iter()
        .filter(|&&(_, q)| {
            snap.controller.get(q as usize) == Some(&player) && snap.rail_connected.get(q as usize) == Some(&aoww_world::helpers::RAIL_NONE)
        })
        .count();
    if disconnected_hubs > 0 {
        out.push(AlertCondition::Supply { disconnected_hubs });
    }
    out
}
