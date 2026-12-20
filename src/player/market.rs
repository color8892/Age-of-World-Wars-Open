//! Equipment market JSON uses the same owner/public projection as the GUI.
use crate::sim::World;
use serde_json::{Value, json};
#[cfg(test)]
#[path = "market_air_model_tests.rs"]
mod air_tests;

pub(super) fn query(w: &World, owner: u16, topic: &str) -> Vec<Value> {
    let panel = crate::query::market_ui::panel(&crate::query::RULES, w, owner, 1, 1);
    match topic {
        "market_inventory" => panel
            .inventory
            .iter()
            .map(|r| {
                json!({
                    "equipment": r.kind.id(), "model": r.model, "model_name": r.model_name,
                    "model_equipment": r.equipment, "stock": r.stock, "offered": r.offered, "price": r.price,
                    "available": panel.open
                })
            })
            .collect(),
        "market_offers" => panel
            .offers
            .iter()
            .map(|r| {
                json!({
                    "seller": r.seller_tag, "seller_id": r.seller, "equipment": r.kind.id(),
                    "model": r.model, "model_name": r.model_name, "model_equipment": r.equipment,
                    "amount": r.amount, "price": r.price, "unit_price": r.unit_price,
                    "available": r.blocked.is_none(), "blocked": r.blocked
                })
            })
            .collect(),
        "market_contracts" => panel
            .contracts
            .iter()
            .map(|r| {
                json!({
                    "contract": r.id, "seller": r.seller, "buyer": r.buyer, "equipment": r.kind.id(),
                    "model": r.model, "model_name": r.model_name, "model_equipment": r.equipment,
                    "unit_price": r.unit_price, "remaining": r.remaining, "delivered": r.delivered, "sunk": r.sunk,
                    "factories": r.factories, "next_delivery": r.next_delivery, "can_cancel": r.cancellable
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}
