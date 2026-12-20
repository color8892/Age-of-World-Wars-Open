//! Lend-lease editor projection: own holdings/catalog only; authoritative order preflight.
use crate::view::lend_lease_ui::*;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_logistics::lend_lease::LEND_LEASE_FUEL;
use aoww_logistics::lend_lease::LendLeaseLine;
use aoww_world::World;

pub fn panel(bindings: &crate::Bindings, w: &World, owner: u16, target: u16) -> LendLeasePanel {
    let mut p = LendLeasePanel { owner, target, ..Default::default() };
    if owner as usize >= w.st.n_countries || target as usize >= w.st.n_countries {
        return p;
    }
    p.target_tag = w.st.tags.get(target as usize).cloned().unwrap_or_default();
    p.blocked = aoww_sim_economy::lend_lease::can_lend_lease(w, aoww_types::CountryId(owner), aoww_types::CountryId(target))
        .err()
        .map(|e| e.message().to_owned());
    if let Some(l) = aoww_sim_economy::lend_lease::lend_lease(w, aoww_types::CountryId(owner), aoww_types::CountryId(target)) {
        p.active = true;
        p.current = l
            .lines
            .iter()
            .filter_map(|l| {
                Some(LendLeaseTerm {
                    equipment: if l.kind == LEND_LEASE_FUEL { "fuel".into() } else { EquipmentType::from_u8(l.kind)?.id().into() },
                    model: l.model,
                    amount: l.amount,
                    share: l.percent,
                    frequency: if l.daily {
                        "daily"
                    } else if l.monthly {
                        "monthly"
                    } else {
                        "once"
                    }
                    .into(),
                })
            })
            .collect();
    }
    let own = owner as usize;
    let reserves = aoww_sim_naval_air::air_navy::reserves(w);
    let Some(r) = reserves.get(own) else {
        return p;
    };
    for kind in EquipmentType::ALL.into_iter().filter(|k| aoww_sim_economy::lend_lease_kind(*k as u8).is_some() && !k.is_missile()) {
        let stock = kind
            .stock_slot()
            .map(|s| w.equipment.stockpiles.get(own).and_then(|sp| sp.get(s)).copied().unwrap_or(0))
            .unwrap_or_else(|| match kind {
                EquipmentType::Fighter => r.fighters as i64,
                EquipmentType::Cas => r.cas as i64,
                EquipmentType::Bomber => r.bombers as i64,
                EquipmentType::Transport => r.transports as i64,
                EquipmentType::Scout => r.scouts as i64,
                _ => 0,
            });
        p.choices.push(LendLeaseChoice {
            equipment: kind.id().into(),
            model: 0,
            name: "ENGINE_LL_ANY_MODEL".into(),
            stock: stock.max(0),
            share_allowed: true,
            blocked: None,
        });
    }
    let mut ids: std::collections::BTreeSet<u32> = w.equipment.equipment_designs.get(own).into_iter().flatten().map(|d| d.id).collect();
    ids.extend(w.equipment.named_inventory.stock.get(own).into_iter().flat_map(|s| s.0.keys().copied()));
    ids.extend(w.equipment.named_inventory.captured.get(own).into_iter().flat_map(|s| s.0.keys().copied()));
    ids.extend(w.production.production_lines.get(own).into_iter().flatten().map(|l| l.design_id).filter(|&id| id > 0));
    ids.extend(p.current.iter().map(|l| l.model).filter(|&id| id > 0));
    // Foreign designs are visible only when this sender physically owns that model.
    if let Some(stock) = w.air.air_service.aircraft_service.country_stock(owner) {
        ids.extend(stock.named.keys().copied());
    }
    for model in ids {
        let Some(d) = aoww_sim_economy::equipment_inventory::equipment_design_any(w, model).filter(|d| d.plan.complete) else { continue };
        let Some(kind) = d.kind.filter(|k| aoww_sim_economy::lend_lease_kind(*k as u8).is_some() && !k.is_missile()) else { continue };
        if kind.stock_slot().is_none()
            && (aoww_air_service::usable_stat("air_attack", d.equipment_stat("air_attack").unwrap_or(0.0)).is_err()
                || !["air_defence", "air_agility", "maximum_speed"]
                    .into_iter()
                    .all(|key| d.equipment_stat(key).is_some_and(|v| aoww_air_service::usable_stat(key, v).is_ok())))
        {
            continue;
        }
        let stock = w.equipment.named_inventory.stock.get(own).and_then(|s| s.0.get(&model)).copied().unwrap_or(0)
            + w.equipment.named_inventory.captured.get(own).and_then(|s| s.0.get(&model)).copied().unwrap_or(0)
            + w.air.air_service.aircraft_service.named_stock(owner, model) as i64;
        p.choices.push(LendLeaseChoice {
            equipment: kind.id().into(),
            model,
            name: d.name.clone(),
            stock: stock.max(0),
            share_allowed: true,
            blocked: None,
        });
    }
    for m in crate::query::government::missile_lend_lease_rows(bindings, w, owner, target) {
        p.choices.push(LendLeaseChoice {
            equipment: m.equipment,
            model: m.model,
            name: m.name,
            stock: m.stock as i64,
            share_allowed: true,
            blocked: m.blocked,
        });
    }
    p.choices.push(LendLeaseChoice {
        equipment: "fuel".into(),
        model: 0,
        name: "fuel".into(),
        stock: w.pools.fuel.get(own).copied().unwrap_or(0).max(0),
        share_allowed: false,
        blocked: None,
    });
    p
}

/// Preflight the complete draft using precisely the same native line semantics as player actions.
pub fn validate(bindings: &crate::Bindings, w: &World, owner: u16, target: u16, terms: &[LendLeaseTerm]) -> Result<(), String> {
    if terms.is_empty() || terms.len() > 100 {
        return Err("ENGINE_LL_INVALID".into());
    }
    let lines: Result<Vec<_>, String> = terms
        .iter()
        .map(|t| {
            let kind = if t.equipment == "fuel" {
                LEND_LEASE_FUEL
            } else {
                EquipmentType::from_id(&t.equipment).ok_or("ENGINE_LL_INVALID")? as u8
            };
            let (monthly, daily) = match t.frequency.as_str() {
                "once" => (false, false),
                "monthly" => (true, false),
                "daily" => (true, true),
                _ => return Err("ENGINE_LL_INVALID".into()),
            };
            Ok(LendLeaseLine { kind, model: t.model, amount: t.amount, percent: t.share, monthly, daily, ..Default::default() })
        })
        .collect();
    aoww_sim_economy::lend_lease::check_lend_lease_offer(
        w,
        bindings.economy,
        aoww_types::CountryId(owner),
        aoww_types::CountryId(target),
        &lines?,
    )
    .map_err(|e| e.message().to_owned())
}
