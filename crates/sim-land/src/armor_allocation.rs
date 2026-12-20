//! Mixed armour must be accounted by archetype, never by the shared Tanks pool.

use crate::LandHost;
use aoww_logistics::lots::EquipmentLots;
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::{FULL, KINDS, World};
use std::collections::{BTreeMap, BTreeSet};

pub fn armor_models(w: &World) -> BTreeMap<u32, String> {
    aoww_world::shared_reads::armor_models(&w.st, &w.equipment.equipment_designs)
}

pub fn mixed_armor_ready(w: &World, template: &DivisionTemplate, lots: &EquipmentLots) -> bool {
    let models = armor_models(w);
    template.armor_needs(&w.st.unit_data, FULL).iter().all(|(a, &need)| family_count(lots, &models, a) >= need)
}

pub fn family_count(lots: &EquipmentLots, models: &BTreeMap<u32, String>, family: &str) -> i64 {
    lots.0.iter().filter(|(id, _)| models.get(id).is_some_and(|a| a == family)).map(|(_, n)| *n).sum()
}

pub fn family_ratio(
    stock: &EquipmentLots,
    captured: &EquipmentLots,
    models: &BTreeMap<u32, String>,
    needs: &BTreeMap<String, i64>,
    foreign_ok: bool,
) -> f64 {
    needs.iter().filter(|(_, n)| **n > 0).fold(1.0_f64, |ratio, (a, &need)| {
        let available = family_count(stock, models, a).saturating_add(if foreign_ok { family_count(captured, models, a) } else { 0 });
        ratio.min(available as f64 / need as f64)
    })
}

pub fn draw_families(
    host: &dyn LandHost,
    stock: &mut [i64; KINDS],
    captured: &mut [i64; KINDS],
    named: &mut EquipmentLots,
    foreign: &mut EquipmentLots,
    models: &BTreeMap<u32, String>,
    needs: &BTreeMap<String, i64>,
    foreign_ok: bool,
) -> (i64, EquipmentLots) {
    draw_families_in_order(host, stock, captured, named, foreign, models, needs, foreign_ok, &[])
}

pub fn draw_families_in_order(
    host: &dyn LandHost,
    stock: &mut [i64; KINDS],
    captured: &mut [i64; KINDS],
    named: &mut EquipmentLots,
    foreign: &mut EquipmentLots,
    models: &BTreeMap<u32, String>,
    needs: &BTreeMap<String, i64>,
    foreign_ok: bool,
    order: &[u32],
) -> (i64, EquipmentLots) {
    let kinds: BTreeMap<_, _> = models.keys().map(|&id| (id, 3)).collect();
    let mut all = EquipmentLots::default();
    let mut total = 0;
    for (family, &need) in needs {
        let mut allowed: Vec<_> = models.iter().filter(|(_, a)| *a == family).map(|(&id, _)| id).collect();
        allowed.sort_by_key(|id| (order.iter().position(|m| m == id).unwrap_or(usize::MAX), *id));
        let mut left = need;
        for id in allowed {
            let allowed = BTreeSet::from([id]);
            let (n, lots) = host.draw_eligible(stock, captured, named, foreign, &kinds, 3, left, foreign_ok, &[id], true, &allowed);
            total += n;
            left -= n;
            all.merge(lots);
            if left == 0 {
                break;
            }
        }
    }
    (total, all)
}
