//! Equipment market forms backed by the core's eligibility projection and player receipts.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::player::{Action, ActionRequest};
use crate::sim::EquipmentType;
use crate::view::economy_ui::EquipmentMarketPanel;

const ROWS: usize = 7;
#[cfg(test)]
#[path = "market_model_tests.rs"]
mod model_tests;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Buy,
    Sell,
    Contracts,
}

pub struct MarketUi {
    pub tab: Tab,
    pub page: usize,
    pub amount: u32,
    pub factories: u8,
    pub price: u8,
    pub inventory: Option<(EquipmentType, u32, bool)>,
    pub selected_offer: Option<(u16, EquipmentType, u32, bool)>,
    pub pending: bool,
}

impl Default for MarketUi {
    fn default() -> Self {
        Self { tab: Tab::Buy, page: 0, amount: 1, factories: 1, price: 1, inventory: None, selected_offer: None, pending: false }
    }
}

fn fill(canvas: &mut Image, r: Rect, color: [u8; 4]) {
    for y in aoww_types::cast::f32_to_u32(r.y.max(0.0))..aoww_types::cast::f32_to_u32((r.y + r.h).max(0.0)).min(canvas.height) {
        for x in aoww_types::cast::f32_to_u32(r.x.max(0.0))..aoww_types::cast::f32_to_u32((r.x + r.w).max(0.0)).min(canvas.width) {
            let at = ((y * canvas.width + x) * 4) as usize;
            if let Some(dst) = canvas.rgba.get_mut(at..at + 4) {
                dst.copy_from_slice(&color);
            }
        }
    }
}

fn text(ui: &mut Ui, canvas: &mut Image, label: &str, r: Rect) {
    ui.draw_text(canvas, "hoi_16mbs", label, r, TextAlign::Left, false);
}

fn button(ui: &mut Ui, canvas: &mut Image, id: &str, label: &str, r: Rect, enabled: bool) {
    fill(
        canvas,
        r,
        if !enabled {
            [36, 36, 34, 255]
        } else if ui.hovered.as_deref() == Some(id) {
            [90, 82, 60, 255]
        } else {
            [65, 62, 48, 255]
        },
    );
    text(ui, canvas, label, Rect { x: r.x + 6.0, y: r.y + 4.0, w: r.w - 12.0, h: r.h - 8.0 });
    if enabled {
        ui.hits.push(Hit { name: id.into(), rect: r });
    }
}

fn kind_name(ui: &Ui, kind: EquipmentType) -> String {
    ui.loc.resolve(kind.id())
}
fn model_label(ui: &Ui, kind: EquipmentType, model: u32, name: Option<&str>) -> String {
    let kind = kind_name(ui, kind);
    if model == 0 { kind } else { format!("{kind} · {} #{model}", name.unwrap_or("?")) }
}
fn pool_label(ui: &Ui, kind: EquipmentType, model: u32, name: Option<&str>, captured: bool) -> String {
    let label = model_label(ui, kind, model, name);
    if captured { format!("{label} ({})", ui.loc.text("ENGINE_MARKET_CAPTURED")) } else { label }
}
/// Row IDs keep the old form for own stock; captured rows end in `_c`.
fn pool_suffix(captured: bool) -> &'static str {
    if captured { "_c" } else { "" }
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &MarketUi, panel: &EquipmentMarketPanel) {
    ui.hits.clear();
    let r = Rect { x: 20.0, y: 72.0, w: (canvas.width as f32 - 40.0).min(1000.0), h: (canvas.height as f32 - 100.0).min(600.0) };
    fill(canvas, r, [25, 29, 27, 255]);
    ui.hits.push(Hit { name: "market_window".into(), rect: r });
    text(ui, canvas, &ui.loc.text("ENGINE_MARKET_TITLE"), Rect { x: r.x + 12.0, y: r.y + 6.0, w: r.w - 80.0, h: 26.0 });
    button(ui, canvas, "market_close", "X", Rect { x: r.x + r.w - 48.0, y: r.y + 4.0, w: 38.0, h: 28.0 }, true);
    for (i, (id, key)) in
        [("market_buy", "ENGINE_MARKET_BUY"), ("market_sell", "ENGINE_MARKET_SELL"), ("market_contracts", "ENGINE_MARKET_CONTRACTS")]
            .into_iter()
            .enumerate()
    {
        button(
            ui,
            canvas,
            id,
            &ui.loc.text(key),
            Rect { x: r.x + 12.0 + i as f32 * 155.0, y: r.y + 40.0, w: 145.0, h: 30.0 },
            !state.pending,
        );
    }
    let status = ui.loc.template(
        if panel.open { "ENGINE_MARKET_STATUS" } else { "ENGINE_MARKET_CLOSED" },
        &[("FREE", &panel.free_factories.to_string()), ("MAX", &panel.max_factories.to_string())],
    );
    text(ui, canvas, &status, Rect { x: r.x + 12.0, y: r.y + 77.0, w: r.w - 24.0, h: 24.0 });
    if state.tab != Tab::Contracts {
        let count = ui.loc.template("ENGINE_MARKET_AMOUNT", &[("N", &state.amount.to_string())]);
        text(ui, canvas, &count, Rect { x: r.x + 12.0, y: r.y + 109.0, w: 185.0, h: 26.0 });
        for (i, (id, label)) in [
            ("market_less100", "-100"),
            ("market_less10", "-10"),
            ("market_less1", "-1"),
            ("market_more1", "+1"),
            ("market_more10", "+10"),
            ("market_more100", "+100"),
        ]
        .into_iter()
        .enumerate()
        {
            button(ui, canvas, id, label, Rect { x: r.x + 195.0 + i as f32 * 62.0, y: r.y + 105.0, w: 58.0, h: 30.0 }, !state.pending);
        }
        if state.tab == Tab::Buy {
            let label = ui.loc.template("ENGINE_MARKET_FACTORY_COUNT", &[("N", &state.factories.to_string())]);
            text(ui, canvas, &label, Rect { x: r.x + 12.0, y: r.y + 143.0, w: 230.0, h: 25.0 });
            for (id, label, x) in [("market_factory_less", "-1", 245.0), ("market_factory_more", "+1", 310.0)] {
                button(ui, canvas, id, label, Rect { x: r.x + x, y: r.y + 138.0, w: 60.0, h: 30.0 }, !state.pending);
            }
        } else {
            let price_key = match state.price {
                0 => "ENGINE_MARKET_LOW",
                1 => "ENGINE_MARKET_NORMAL",
                _ => "ENGINE_MARKET_HIGH",
            };
            button(
                ui,
                canvas,
                "market_price",
                &ui.loc.text(price_key),
                Rect { x: r.x + 12.0, y: r.y + 138.0, w: 180.0, h: 30.0 },
                !state.pending,
            );
        }
    }
    let n = match state.tab {
        Tab::Buy => panel.offers.len(),
        Tab::Sell => panel.inventory.len(),
        Tab::Contracts => panel.contracts.len(),
    };
    let capacity = aoww_types::cast::f32_to_usize((r.h - 270.0).max(44.0) / 44.0).clamp(1, ROWS);
    let page = state.page.min(n.saturating_sub(1) / capacity);
    let start = page * capacity;
    for (line, index) in (start..n.min(start + capacity)).enumerate() {
        let y = r.y + 184.0 + line as f32 * 44.0;
        let (id, label, enabled) = match state.tab {
            Tab::Buy => {
                let Some(o) = panel.offers.get(index) else { continue };
                let label = ui.loc.template(
                    "ENGINE_MARKET_OFFER_ROW",
                    &[
                        ("TAG", &o.seller_tag),
                        ("KIND", &pool_label(ui, o.kind, o.model, o.model_name.as_deref(), o.captured)),
                        ("N", &o.amount.to_string()),
                        ("PRICE", &format!("{:.1}", o.unit_price as f64 / 100.0)),
                    ],
                );
                (format!("market_offer_{}_{}_{}{}", o.seller, o.kind as u8, o.model, pool_suffix(o.captured)), label, !state.pending)
            }
            Tab::Sell => {
                let Some(stock) = panel.inventory.get(index) else { continue };
                let label = ui.loc.template(
                    "ENGINE_MARKET_STOCK_ROW",
                    &[
                        ("KIND", &pool_label(ui, stock.kind, stock.model, stock.model_name.as_deref(), stock.captured)),
                        ("STOCK", &stock.stock.to_string()),
                        ("OFFER", &stock.offered.to_string()),
                    ],
                );
                (format!("market_stock_{}_{}{}", stock.kind as u8, stock.model, pool_suffix(stock.captured)), label, !state.pending)
            }
            Tab::Contracts => {
                let Some(c) = panel.contracts.get(index) else { continue };
                let label = ui.loc.template(
                    "ENGINE_MARKET_CONTRACT_ROW",
                    &[
                        ("ID", &c.id.to_string()),
                        ("SELLER", &c.seller),
                        ("BUYER", &c.buyer),
                        ("KIND", &model_label(ui, c.kind, c.model, c.model_name.as_deref())),
                        ("PRICE", &format!("{:.1}", c.unit_price as f64 / 100.0)),
                        ("LEFT", &c.remaining.to_string()),
                        ("DELIVERED", &c.delivered.to_string()),
                        ("SUNK", &c.sunk.to_string()),
                        ("FACTORIES", &c.factories.to_string()),
                        ("DAY", &c.next_delivery.to_string()),
                    ],
                );
                (format!("market_cancel_{}", c.id), label, c.cancellable && !state.pending)
            }
        };
        button(ui, canvas, &id, &label, Rect { x: r.x + 12.0, y, w: r.w - 24.0, h: 40.0 }, enabled);
    }
    let y = r.y + r.h - 76.0;
    button(ui, canvas, "market_prev", "<", Rect { x: r.x + 12.0, y, w: 44.0, h: 28.0 }, page > 0 && !state.pending);
    button(ui, canvas, "market_next", ">", Rect { x: r.x + 65.0, y, w: 44.0, h: 28.0 }, start + capacity < n && !state.pending);
    text(ui, canvas, &format!("{}/{}", page + 1, n.div_ceil(capacity).max(1)), Rect { x: r.x + 120.0, y, w: 80.0, h: 28.0 });
    if state.tab == Tab::Buy {
        let offer = panel.offers.iter().find(|o| state.selected_offer == Some((o.seller, o.kind, o.model, o.captured)));
        let reason = offer.and_then(|o| o.blocked.as_deref()).unwrap_or(if offer.is_some() {
            "ENGINE_MARKET_READY"
        } else {
            "ENGINE_MARKET_SELECT"
        });
        button(
            ui,
            canvas,
            "market_purchase",
            &ui.loc.text(reason),
            Rect { x: r.x + 215.0, y, w: r.w - 227.0, h: 30.0 },
            offer.is_some_and(|o| o.blocked.is_none()) && !state.pending,
        );
    } else if state.tab == Tab::Sell {
        let selected = panel.inventory.iter().any(|o| Some((o.kind, o.model, o.captured)) == state.inventory);
        button(
            ui,
            canvas,
            "market_publish",
            &ui.loc.text(if state.amount == 0 { "ENGINE_MARKET_REMOVE" } else { "ENGINE_MARKET_PUBLISH" }),
            Rect { x: r.x + 215.0, y, w: r.w - 227.0, h: 30.0 },
            panel.open && selected && !state.pending,
        );
    }
    if state.pending {
        text(ui, canvas, &ui.loc.text("ENGINE_MARKET_PENDING"), Rect { x: r.x + 12.0, y: r.y + r.h - 36.0, w: r.w - 24.0, h: 26.0 });
    }
}

pub fn click(state: &mut MarketUi, panel: &EquipmentMarketPanel, id: &str) -> Result<Option<ActionRequest>, String> {
    if state.pending {
        return Err("ENGINE_MARKET_PENDING".into());
    }
    match id {
        "market_buy" => {
            state.tab = Tab::Buy;
            state.page = 0;
            return Ok(None);
        }
        "market_sell" => {
            state.tab = Tab::Sell;
            state.page = 0;
            return Ok(None);
        }
        "market_contracts" => {
            state.tab = Tab::Contracts;
            state.page = 0;
            return Ok(None);
        }
        "market_prev" => {
            state.page = state.page.saturating_sub(1);
            return Ok(None);
        }
        "market_next" => {
            state.page = state.page.saturating_add(1);
            return Ok(None);
        }
        "market_less100" => {
            state.amount = state.amount.saturating_sub(100);
            return Ok(None);
        }
        "market_less10" => {
            state.amount = state.amount.saturating_sub(10);
            return Ok(None);
        }
        "market_less1" => {
            state.amount = state.amount.saturating_sub(1);
            return Ok(None);
        }
        "market_more1" => {
            state.amount = state.amount.saturating_add(1);
            return Ok(None);
        }
        "market_more10" => {
            state.amount = state.amount.saturating_add(10);
            return Ok(None);
        }
        "market_more100" => {
            state.amount = state.amount.saturating_add(100);
            return Ok(None);
        }
        "market_factory_less" => {
            state.factories = state.factories.saturating_sub(1).max(1);
            return Ok(None);
        }
        "market_factory_more" => {
            state.factories = state.factories.saturating_add(1).min(panel.max_factories.max(1));
            return Ok(None);
        }
        "market_price" => {
            state.price = (state.price + 1) % 3;
            return Ok(None);
        }
        _ => {}
    }
    if let Some(token) = id.strip_prefix("market_stock_") {
        let (token, captured) = token.strip_suffix("_c").map_or((token, false), |t| (t, true));
        let (kind, model) = token.split_once('_').unwrap_or((token, "0"));
        let kind = kind.parse::<u8>().ok().and_then(EquipmentType::from_u8).ok_or("ENGINE_MARKET_SELECT")?;
        let model = model.parse::<u32>().map_err(|_| "ENGINE_MARKET_SELECT")?;
        let row =
            panel.inventory.iter().find(|r| r.kind == kind && r.model == model && r.captured == captured).ok_or("ENGINE_MARKET_SELECT")?;
        state.inventory = Some((kind, model, captured));
        state.amount = row.offered;
        state.price = row.price;
        return Ok(None);
    }
    if let Some(token) = id.strip_prefix("market_offer_") {
        let (token, captured) = token.strip_suffix("_c").map_or((token, false), |t| (t, true));
        let (seller, kind) = token.split_once('_').ok_or("ENGINE_MARKET_SELECT")?;
        let seller = seller.parse::<u16>().map_err(|_| "ENGINE_MARKET_SELECT")?;
        let (kind, model) = kind.split_once('_').unwrap_or((kind, "0"));
        let kind = kind.parse::<u8>().ok().and_then(EquipmentType::from_u8).ok_or("ENGINE_MARKET_SELECT")?;
        let model = model.parse::<u32>().map_err(|_| "ENGINE_MARKET_SELECT")?;
        if !panel.offers.iter().any(|r| r.seller == seller && r.kind == kind && r.model == model && r.captured == captured) {
            return Err("ENGINE_MARKET_SELECT".into());
        }
        state.selected_offer = Some((seller, kind, model, captured));
        return Ok(None);
    }
    let action = match id {
        "market_purchase" => {
            let row = panel
                .offers
                .iter()
                .find(|o| state.selected_offer == Some((o.seller, o.kind, o.model, o.captured)))
                .ok_or("ENGINE_MARKET_SELECT")?;
            if let Some(error) = &row.blocked {
                return Err(error.clone());
            }
            Action::MarketBuy {
                seller: row.seller_tag.clone(),
                equipment: row.kind.id().into(),
                model: Some(row.model),
                amount: state.amount,
                factories: state.factories,
                captured: row.captured,
            }
        }
        "market_publish" => {
            if !panel.open {
                return Err("ENGINE_MARKET_ACCESS".into());
            }
            let (kind, model, captured) = state
                .inventory
                .filter(|&(kind, model, captured)| {
                    panel.inventory.iter().any(|r| r.kind == kind && r.model == model && r.captured == captured)
                })
                .ok_or("ENGINE_MARKET_SELECT")?;
            Action::MarketOffer {
                equipment: kind.id().into(),
                model: Some(model),
                amount: state.amount,
                price: match state.price {
                    0 => "low",
                    1 => "normal",
                    _ => "high",
                }
                .into(),
                captured,
            }
        }
        _ if id.starts_with("market_cancel_") => {
            let contract = id[14..].parse::<u32>().map_err(|_| "ENGINE_MARKET_SELECT")?;
            if !panel.contracts.iter().any(|c| c.id == contract && c.cancellable) {
                return Err("ENGINE_MARKET_SELECT".into());
            }
            Action::MarketCancel { contract }
        }
        _ => return Ok(None),
    };
    let hash = super::player_actions::action_hash(&action);
    Ok(Some(ActionRequest {
        command_id: format!("gui-market-{}-{}-{hash:016x}", panel.owner, panel.revision),
        player_revision: panel.revision,
        action,
    }))
}

#[cfg(test)]
#[path = "market_ui_unit_tests.rs"]
mod tests;
