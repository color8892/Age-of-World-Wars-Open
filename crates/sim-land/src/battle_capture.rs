//! Equipment captured in a won land battle, and the front line the hourly battles keep between
//! hours (reserves).

use crate::LandHost;
use crate::support_companies::support_of;
use crate::volunteers::volunteer_belligerent;
use aoww_data::modifiers::CountryMods;
use aoww_logistics::lots::EquipmentBatchKey;
use aoww_save::Bin;
use aoww_types::{CountryId, Pairs};
use aoww_world::{FULL, KINDS, NONE, World};
use std::collections::BTreeMap;

pub fn capture_share(
    country_mods: &[CountryMods],
    base_capture_equipment_ratio: f32,
    captor: u16,
    fought_here: Option<&(f32, u32)>,
) -> i64 {
    let division = fought_here.map_or(0.0, |&(sum, n)| sum / n.max(1) as f32);
    let cap_mod = country_mods.get(captor as usize).map_or(0.0, |m| m.equipment_capture);
    let ratio = base_capture_equipment_ratio + cap_mod + division;
    aoww_types::cast::f32_to_i64((ratio * 1000.0).round()).clamp(0, 1000)
}

pub fn state_front_line(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.army_command.front_line);
    if w.army_command.front_line.pairs().any(|pair| pair[0] >= pair[1]) {
        b.fail("invalid front line");
    }
}

pub fn settle_battle_capture(w: &mut World, host: &dyn LandHost, lost: &[i32], fought: &[u32]) {
    if lost.iter().all(|&l| l <= 0) {
        return;
    }
    let mut fighters: BTreeMap<(u32, u16), (f32, u32)> = BTreeMap::new();
    for (d, &province) in w.divisions.iter().zip(fought) {
        if province != u32::MAX && d.strength > 0 && (d.owner.index()) < w.st.n_countries {
            let e = fighters.entry((province, volunteer_belligerent(w, d))).or_default();
            e.0 += support_of(w, d).equipment_capture;
            e.1 += 1;
        }
    }
    let kinds = host.named_equipment_kinds(w);
    let mut taken: BTreeMap<(u16, usize), i64> = BTreeMap::new();
    let mut taken_named: BTreeMap<(u16, u32), i64> = BTreeMap::new();
    let mut taken_origins: BTreeMap<(u16, u32, u16), i64> = BTreeMap::new();
    let mut taken_properties = BTreeMap::<(u16, EquipmentBatchKey), i128>::new();
    for (i, d) in w.divisions.iter().enumerate() {
        let (strength_lost, province) = (lost.get(i).copied().unwrap_or(0), fought.get(i).copied().unwrap_or(u32::MAX));
        if strength_lost <= 0 || province == u32::MAX {
            continue;
        }
        let winner = w.controller.get(province as usize).copied().unwrap_or(CountryId(NONE));
        let belligerent = volunteer_belligerent(w, d);
        if winner == NONE || winner.index() >= w.st.n_countries || winner == belligerent || !w.wars.at_war(belligerent, winner.raw()) {
            continue;
        }
        let share = aoww_types::cast::f64_to_i64(
            (host.direct_state_capture_share(
                w,
                province,
                winner,
                capture_share(
                    &w.countries.country_mods,
                    w.st.defines.base_capture_equipment_ratio,
                    winner.raw(),
                    fighters.get(&(province, winner.raw())),
                ) as f64
                    / 1000.0,
            ) * 1000.0)
                .round(),
        );
        if share == 0 {
            continue;
        }
        let mut before = *d;
        before.strength = (d.strength + strength_lost).min(FULL);
        let (held_before, held_now) = (host.division_equipment_held(w, &before), host.division_equipment_held(w, d));
        let mut gone: [i64; KINDS] =
            core::array::from_fn(|k| (held_before.get(k).copied().unwrap_or(0) - held_now.get(k).copied().unwrap_or(0)).max(0));
        for (k, &n) in gone.iter().enumerate() {
            if n > 0 {
                *taken.entry((winner.raw(), k)).or_default() += n * share;
            }
        }
        if let Some(a) = w.equipment.named_inventory.divisions.get(&d.id) {
            let now = d.strength.clamp(0, a.strength);
            for (&model, &count) in &a.lots.0 {
                let Some(&k) = kinds.get(&model) else { continue };
                let Some(gone_k) = gone.get_mut(k) else { continue };
                let lost_lots = count - aoww_types::cast::to_i64(i128::from(count) * i128::from(now) / i128::from(a.strength.max(1)));
                let n = lost_lots.min(*gone_k).max(0);
                *gone_k -= n;
                if n > 0 {
                    *taken_named.entry((winner.raw(), model)).or_default() += n * share;
                    let mut source = a.lots.clone();
                    let subset = source.take_model_subset(model, n, count);
                    for ((_, sender), pieces) in subset.1 {
                        *taken_origins.entry((winner.raw(), model, sender)).or_default() += pieces * share;
                    }
                    for (key, pieces) in subset.2 {
                        *taken_properties.entry((winner.raw(), key)).or_default() += pieces as i128 * share as i128;
                    }
                }
            }
            let mut source = a.lots.clone();
            for (slot, (&hb, &g)) in held_before.iter().zip(gone.iter()).enumerate() {
                let named: i64 = a.lots.0.iter().filter(|(id, _)| kinds.get(id) == Some(&slot)).map(|(_, n)| *n).sum();
                let anonymous = (hb - named).max(0);
                let subset = source.take_anonymous_properties(slot, g.min(anonymous), anonymous);
                for (key, pieces) in subset.2 {
                    *taken_properties.entry((winner.raw(), key)).or_default() += pieces as i128 * share as i128;
                }
            }
        }
    }
    for ((winner, k), numerator) in taken {
        if let Some(slot) = w.equipment.captured_row_mut(winner as usize).and_then(|r| r.get_mut(k)) {
            *slot += numerator / 1000;
        }
    }
    for ((winner, model), numerator) in taken_named {
        let n = numerator / 1000;
        if n > 0
            && let Some(cap) = w.equipment.named_captured_mut(winner as usize)
        {
            *cap.0.entry(model).or_default() += n;
        }
    }
    for ((winner, model, sender), numerator) in taken_origins {
        let count = numerator / 1000;
        if count > 0
            && let Some(cap) = w.equipment.named_captured_mut(winner as usize)
        {
            *cap.1.entry((model, sender)).or_default() += count;
        }
    }
    for ((winner, key), numerator) in taken_properties {
        let count = aoww_types::cast::to_i64(numerator / 1000);
        if count > 0
            && let Some(cap) = w.equipment.named_captured_mut(winner as usize)
        {
            *cap.2.entry(key).or_default() += count;
        }
    }
}
