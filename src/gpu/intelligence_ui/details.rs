use super::*;

pub(super) fn draw_details(
    ui: &mut Ui,
    canvas: &mut Image,
    view: &IntelligenceView,
    state: &IntelligenceUi,
    x: f32,
    mut y: f32,
    w: f32,
    panel: Rect,
) {
    if let Some(Detail::Country) = state.detail {
        draw_country_details(ui, canvas, view, state, x, y, w, panel);
        return;
    }
    if let Some(Detail::Operation(index)) = state.detail {
        draw_operation_details(ui, canvas, view, state, index, x, y, w, panel);
        return;
    }
    if let Some(Detail::Research(category)) = state.detail {
        draw_research_details(ui, canvas, view, state, category, x, y, w, panel);
        return;
    }
    let (name, nationalities, traits, effects, diagnostics) = match state.detail {
        Some(Detail::Operative(slot)) => match view.operatives.iter().find(|o| o.slot == slot) {
            Some(o) => (
                o.name.clone().unwrap_or_else(|| ui.loc.template("ENGINE_INTEL_SLOT", &[("N", &(slot as u16 + 1).to_string())])),
                &o.nationalities,
                &o.traits,
                &o.effects,
                &o.diagnostics,
            ),
            None => {
                btn(ui, canvas, "intel_details_close", "ENGINE_INTEL_BACK", Rect { x, y, w, h: 28.0 }, true);
                return;
            }
        },
        Some(Detail::Candidate(id)) => match view.candidates.iter().find(|c| c.id == id) {
            Some(c) => (c.name.clone(), &c.nationalities, &c.traits, &c.effects, &c.diagnostics),
            None => {
                btn(ui, canvas, "intel_details_close", "ENGINE_INTEL_BACK", Rect { x, y, w, h: 28.0 }, true);
                return;
            }
        },
        _ => return,
    };
    heading(ui, canvas, &name, x, y, w);
    y += 32.0;
    btn(ui, canvas, "intel_details_close", "ENGINE_INTEL_BACK", Rect { x: x + w - 110.0, y, w: 110.0, h: 28.0 }, true);
    let countries = nationalities.iter().map(|tag| ui.loc.resolve(tag)).collect::<Vec<_>>().join(" / ");
    line(
        ui,
        canvas,
        "hoi_16mbs",
        &ui.loc.template("ENGINE_INTEL_NATIONALITIES", &[("COUNTRIES", &countries)]),
        x,
        y + 3.0,
        w - 120.0,
        TextAlign::Left,
    );
    y += 36.0;
    if let Some(Detail::Operative(slot)) = state.detail
        && view.operatives.iter().find(|o| o.slot == slot).is_some_and(|o| {
            !matches!(
                o.status,
                OperativeStatus::Empty
                    | OperativeStatus::Recruiting { .. }
                    | OperativeStatus::Training(_)
                    | OperativeStatus::Captured { .. }
            )
        })
    {
        btn(ui, canvas, &format!("intel_mission_open_{slot}"), "ENGINE_OPERATIVE_MISSIONS", Rect { x, y, w: 220.0, h: 28.0 }, true);
        y += 34.0;
    }
    let mut rows = traits.iter().map(|id| ui.loc.resolve(id)).collect::<Vec<_>>();
    rows.extend(effects.iter().map(|e| {
        ui.loc.template(
            if e.supported { "ENGINE_INTEL_EFFECT_SUPPORTED" } else { "ENGINE_INTEL_EFFECT_UNSUPPORTED" },
            &[("TRAIT", &ui.loc.resolve(&e.trait_id)), ("MODIFIER", &ui.loc.resolve(&e.key)), ("VALUE", &format!("{:+.1}", e.value))],
        )
    }));
    rows.extend(diagnostics.iter().map(|d| ui.loc.template("ENGINE_INTEL_DIAGNOSTIC", &[("TEXT", d)])));
    if rows.is_empty() {
        rows.push(ui.loc.text("ENGINE_INTEL_NO_EFFECTS"));
    }
    let per_page = aoww_types::cast::f32_to_usize(((panel.y + panel.h - 50.0 - y) / 44.0).floor().max(1.0));
    let first = state.detail_scroll.min(rows.len().saturating_sub(per_page));
    for text in rows.iter().skip(first).take(per_page) {
        body_text(ui, canvas, text, Rect { x: x + 8.0, y, w: w - 16.0, h: 40.0 });
        y += 44.0;
    }
    btn(ui, canvas, "intel_details_prev", "ENGINE_INTEL_PREV", Rect { x, y, w: 150.0, h: 26.0 }, first > 0);
    btn(
        ui,
        canvas,
        "intel_details_next",
        "ENGINE_INTEL_NEXT",
        Rect { x: x + w - 150.0, y, w: 150.0, h: 26.0 },
        first + per_page < rows.len(),
    );
}

pub(super) fn research_detail_rows(view: &IntelligenceView, loc: &crate::assets::loc::Loc, category: usize) -> Vec<String> {
    let Some(research) = view.foreign_research.as_ref() else {
        return vec![loc.text("ENGINE_INTEL_RESEARCH_UNAVAILABLE")];
    };
    let Some(count) = research.completed_counts.get(category) else {
        return vec![loc.text("ENGINE_INTEL_RESEARCH_UNAVAILABLE")];
    };
    let number = count.map_or_else(|| loc.text("ENGINE_INTEL_RESEARCH_UNKNOWN"), |n| n.to_string());
    let mut rows = vec![loc.template("ENGINE_INTEL_RESEARCH_COUNT", &[("COUNT", &number)])];
    for (items, row_key, empty_key, unknown_key) in [
        (
            &research.completed,
            "ENGINE_INTEL_RESEARCH_COMPLETED",
            "ENGINE_INTEL_RESEARCH_NONE_COMPLETED",
            "ENGINE_INTEL_RESEARCH_UNKNOWN_COMPLETED",
        ),
        (&research.current, "ENGINE_INTEL_RESEARCH_CURRENT", "ENGINE_INTEL_RESEARCH_NONE_CURRENT", "ENGINE_INTEL_RESEARCH_UNKNOWN_CURRENT"),
    ] {
        match items.get(category) {
            None | Some(None) => rows.push(loc.text(unknown_key)),
            Some(Some(names)) if names.is_empty() => rows.push(loc.text(empty_key)),
            Some(Some(names)) => rows.extend(names.iter().map(|id| loc.template(row_key, &[("NAME", &loc.resolve(id))]))),
        }
    }
    rows
}

pub(super) fn country_detail_rows(view: &IntelligenceView, loc: &crate::assets::loc::Loc) -> Vec<String> {
    let Some(country) = &view.country_intel else {
        return vec![loc.text("ENGINE_INTEL_COUNTRY_UNAVAILABLE")];
    };
    let c = &country.counts;
    let item = |name: &str, value: &dyn std::fmt::Display| format!("{}: {value}", loc.text(name));
    let mut rows = vec![
        item("ENGINE_INTEL_TRUCKS", &c.trucks),
        item("ENGINE_INTEL_TRAINS", &c.trains),
        item("ENGINE_INTEL_SUPPLY_FULFILLMENT", &c.supply),
        item("ENGINE_INTEL_ARMY_MANPOWER", &c.army_manpower),
        item("ENGINE_INTEL_FLEETS", &c.fleets),
        item("ENGINE_INTEL_TASKFORCES", &c.taskforces),
        item("ENGINE_INTEL_NAVY_MANPOWER", &c.navy_manpower),
        item("ENGINE_INTEL_AIR_MANPOWER", &c.air_manpower),
    ];
    for (label, counts) in [
        ("ENGINE_INTEL_TEMPLATE_UNITS", c.template_units.as_deref()),
        ("ENGINE_INTEL_ARMY_STOCKPILE", Some(c.army_stockpile.as_slice())),
        ("ENGINE_INTEL_SHIP_TYPES", c.ship_types.as_deref()),
        ("ENGINE_INTEL_PLANE_TYPES", Some(c.airwing_types.as_slice())),
    ] {
        match counts {
            None => rows.push(item(label, &loc.text("ENGINE_INTEL_RESEARCH_UNKNOWN"))),
            Some(types) => rows.extend(types.iter().map(|r| {
                let name = if label == "ENGINE_INTEL_PLANE_TYPES" {
                    match r.name.as_str() {
                        "fighter" => loc.text("ENGINE_INTEL_PLANE_FIGHTER"),
                        "cas" => loc.text("ENGINE_INTEL_PLANE_CAS"),
                        "strategic_bomber" => loc.text("ENGINE_INTEL_PLANE_BOMBER"),
                        "transport" => loc.text("ENGINE_INTEL_PLANE_TRANSPORT"),
                        "scout" => loc.text("ENGINE_INTEL_PLANE_SCOUT"),
                        _ => loc.resolve(&r.name),
                    }
                } else {
                    loc.resolve(&r.name)
                };
                format!("{} / {}: {}", loc.text(label), name, r.count)
            })),
        }
    }
    match &country.trade_amounts {
        None => rows.push(item("ENGINE_INTEL_TRADE_AMOUNTS", &loc.text("ENGINE_INTEL_RESEARCH_UNKNOWN"))),
        Some(trade) => rows.extend(crate::sim::res::NAMES.iter().enumerate().map(|(i, key)| {
            let imported = trade.imported.get(i).map_or_else(String::new, ToString::to_string);
            let exported = trade.exported.get(i).map_or_else(String::new, ToString::to_string);
            loc.template("ENGINE_INTEL_RESOURCE_TRADE", &[("RESOURCE", &loc.resolve(key)), ("IN", &imported), ("OUT", &exported)])
        })),
    }
    match &country.anti_air_reduction {
        None => rows.push(item("ENGINE_INTEL_AA_REDUCTION", &loc.text("ENGINE_INTEL_RESEARCH_UNKNOWN"))),
        Some(states) => rows.extend(states.iter().map(|(id, reduction)| {
            loc.template(
                "ENGINE_INTEL_STATE_AA",
                &[("STATE", &loc.resolve(&format!("STATE_{id}"))), ("REDUCTION", &format!("{:.1}", reduction * 100.0))],
            )
        })),
    }
    rows.push(item(
        "ENGINE_INTEL_NAVY_CATEGORIES",
        &country
            .navy_categories
            .as_ref()
            .map(|names| names.iter().map(|name| loc.resolve(name)).collect::<Vec<_>>().join(" / "))
            .unwrap_or_else(|| loc.text("ENGINE_INTEL_RESEARCH_UNKNOWN")),
    ));
    if country.raid_in_flight_warning {
        rows.push(loc.text("ENGINE_INTEL_RAID_WARNING"));
    }
    rows
}

pub(super) fn draw_country_details(
    ui: &mut Ui,
    canvas: &mut Image,
    view: &IntelligenceView,
    state: &IntelligenceUi,
    x: f32,
    mut y: f32,
    w: f32,
    panel: Rect,
) {
    heading(ui, canvas, "ENGINE_INTEL_COUNTRY_TITLE", x, y, w);
    y += 32.0;
    btn(ui, canvas, "intel_details_close", "ENGINE_INTEL_BACK", Rect { x: x + w - 110.0, y, w: 110.0, h: 28.0 }, true);
    y += 36.0;
    let rows = country_detail_rows(view, &ui.loc);
    let per_page = aoww_types::cast::f32_to_usize(((panel.y + panel.h - 70.0 - y) / 36.0).floor().max(1.0));
    let first = state.detail_scroll.min(rows.len().saturating_sub(per_page));
    for text in rows.iter().skip(first).take(per_page) {
        body_text(ui, canvas, text, Rect { x: x + 8.0, y, w: w - 16.0, h: 32.0 });
        y += 36.0;
    }
    btn(ui, canvas, "intel_details_prev", "ENGINE_INTEL_PREV", Rect { x, y, w: 150.0, h: 26.0 }, first > 0);
    btn(
        ui,
        canvas,
        "intel_details_next",
        "ENGINE_INTEL_NEXT",
        Rect { x: x + w - 150.0, y, w: 150.0, h: 26.0 },
        first + per_page < rows.len(),
    );
}

pub(super) fn draw_research_details(
    ui: &mut Ui,
    canvas: &mut Image,
    view: &IntelligenceView,
    state: &IntelligenceUi,
    category: usize,
    x: f32,
    mut y: f32,
    w: f32,
    panel: Rect,
) {
    if category >= 4 {
        return;
    }
    heading(ui, canvas, "ENGINE_INTEL_RESEARCH_TITLE", x, y, w);
    y += 32.0;
    btn(ui, canvas, "intel_details_close", "ENGINE_INTEL_BACK", Rect { x: x + w - 110.0, y, w: 110.0, h: 28.0 }, true);
    let name = view
        .target
        .as_ref()
        .map(|_| crate::gpu::labels::country_name(&ui.loc, view.target.as_ref()))
        .unwrap_or_else(|| ui.loc.text("ENGINE_INTEL_PICK_TARGET"));
    line(ui, canvas, "hoi_16mbs", &name, x + 8.0, y + 5.0, w - 126.0, TextAlign::Left);
    y += 36.0;
    let labels =
        ["ENGINE_INTEL_RESEARCH_CIVILIAN", "ENGINE_INTEL_RESEARCH_ARMY", "ENGINE_INTEL_RESEARCH_NAVY", "ENGINE_INTEL_RESEARCH_AIR"];
    let width = (w - 18.0) / 4.0;
    for (index, key) in labels.into_iter().enumerate() {
        btn(
            ui,
            canvas,
            &format!("intel_research_category_{index}"),
            &ui.loc.text(key),
            Rect { x: x + index as f32 * (width + 6.0), y, w: width, h: 28.0 },
            index != category,
        );
    }
    y += 36.0;
    let rows = research_detail_rows(view, &ui.loc, category);
    let per_page = aoww_types::cast::f32_to_usize(((panel.y + panel.h - 86.0 - y) / 36.0).floor().max(1.0));
    let first = state.detail_scroll.min(rows.len().saturating_sub(per_page));
    for text in rows.iter().skip(first).take(per_page) {
        body_text(ui, canvas, text, Rect { x: x + 8.0, y, w: w - 16.0, h: 32.0 });
        y += 36.0;
    }
    btn(ui, canvas, "intel_details_prev", "ENGINE_INTEL_PREV", Rect { x, y, w: 150.0, h: 26.0 }, first > 0);
    btn(
        ui,
        canvas,
        "intel_details_next",
        "ENGINE_INTEL_NEXT",
        Rect { x: x + w - 150.0, y, w: 150.0, h: 26.0 },
        first + per_page < rows.len(),
    );
}

pub(super) fn draw_operation_details(
    ui: &mut Ui,
    canvas: &mut Image,
    view: &IntelligenceView,
    state: &IntelligenceUi,
    index: usize,
    x: f32,
    mut y: f32,
    w: f32,
    panel: Rect,
) {
    let Some(op) = view.operations.iter().find(|op| op.index == index) else {
        btn(ui, canvas, "intel_details_close", "ENGINE_INTEL_BACK", Rect { x, y, w, h: 28.0 }, true);
        return;
    };
    heading(ui, canvas, &op.key, x, y, w);
    y += 32.0;
    btn(ui, canvas, "intel_details_close", "ENGINE_INTEL_BACK", Rect { x: x + w - 110.0, y, w: 110.0, h: 28.0 }, true);
    line(ui, canvas, "hoi_18mbs", "ENGINE_INTEL_COSTS", x, y + 3.0, w - 120.0, TextAlign::Left);
    y += 36.0;
    let is_covert = op.key == "operation_coordinated_strike";
    if is_covert {
        y = draw_covert_controls(ui, canvas, view, state, x, y, w);
    }
    let mut rows = Vec::new();
    if is_covert && let Some(covert) = &view.coordinated_strike {
        for result in &covert.results {
            let status = ui.loc.text(match result.status {
                0 => "ENGINE_COVERT_PREPARING",
                1 => "ENGINE_COVERT_RUNNING",
                2 => "ENGINE_COVERT_COMPLETE",
                _ => "ENGINE_COVERT_FAILED",
            });
            rows.push(ui.loc.template(
                "ENGINE_COVERT_RESULT_SOURCE",
                &[
                    ("STATUS", &status),
                    ("REGION", &result.region.to_string()),
                    ("WING", &result.wing.to_string()),
                    ("LEFT", &result.remaining.to_string()),
                ],
            ));
            rows.push(ui.loc.template(
                "ENGINE_COVERT_RESULT_METRICS",
                &[
                    ("ATTACKS", &result.attacks.to_string()),
                    ("FUEL", &format!("{:.1}", result.fuel_micro as f64 / 1_000_000.0)),
                    ("DAMAGE", &format!("{:.1}", result.hull_damage)),
                ],
            ));
            if !result.failure.is_empty() {
                rows.push(result.failure.clone());
            }
        }
    }
    if let Some(p) = &op.preparation {
        rows.push(ui.loc.template("ENGINE_INTEL_COST_FACTOR", &[("FACTOR", &format!("{:.1}", p.factor))]));
        rows.push(ui.loc.text(if p.legacy_paid {
            "ENGINE_INTEL_LEGACY_PAID"
        } else if p.started {
            "ENGINE_INTEL_PREPARATION_READY"
        } else {
            "ENGINE_INTEL_PREPARATION_WAITING"
        }));
        for phase in &p.phases {
            rows.push(ui.loc.template("ENGINE_INTEL_COST_PHASE", &[("PHASE", &ui.loc.resolve(phase))]));
        }
        for (id, required, collected, available, refundable) in &p.equipment {
            rows.push(ui.loc.template(
                "ENGINE_INTEL_COST_EQUIPMENT",
                &[
                    ("EQUIPMENT", &ui.loc.resolve(id)),
                    ("REQUIRED", &required.to_string()),
                    ("COLLECTED", &collected.to_string()),
                    ("AVAILABLE", &available.to_string()),
                ],
            ));
            if *refundable {
                rows.push(ui.loc.text("ENGINE_INTEL_COST_RETURNS"));
            }
        }
        for (amount, total, remaining) in &p.factory_work {
            rows.push(ui.loc.template(
                "ENGINE_INTEL_COST_FACTORIES",
                &[("FACTORIES", &amount.to_string()), ("TOTAL", &total.to_string()), ("REMAINING", &remaining.to_string())],
            ));
        }
        rows.push(ui.loc.template("ENGINE_INTEL_COST_ALLOCATED", &[("FACTORIES", &p.allocated_factories.to_string())]));
        if let Some(ideology) = &p.coup_ideology {
            rows.push(ui.loc.template(
                "ENGINE_INTEL_COUP_LOCK",
                &[("IDEOLOGY", &ui.loc.resolve(ideology)), ("STATE", &ui.loc.resolve(&format!("STATE_{}", p.coup_state.unwrap_or(0))))],
            ));
        }
        if op.days_left.is_some() {
            rows.push(ui.loc.text(if p.refund_all_on_cancel {
                "ENGINE_INTEL_COST_CANCEL_REFUND"
            } else {
                "ENGINE_INTEL_COST_CANCEL_CONSUMED"
            }));
        }
    }
    if let Some(reason) = op.preparation_error.as_ref().or(op.reason.as_ref().filter(|_| op.days_left.is_none() && !is_covert)) {
        rows.push(ui.loc.template("ENGINE_INTEL_UNAVAILABLE", &[("TEXT", reason)]));
    }
    let per_page = aoww_types::cast::f32_to_usize(((panel.y + panel.h - 86.0 - y) / 44.0).floor().max(1.0));
    let first = state.detail_scroll.min(rows.len().saturating_sub(per_page));
    for text in rows.iter().skip(first).take(per_page) {
        body_text(ui, canvas, text, Rect { x: x + 8.0, y, w: w - 16.0, h: 40.0 });
        y += 44.0;
    }
    btn(ui, canvas, "intel_details_prev", "ENGINE_INTEL_PREV", Rect { x, y, w: 150.0, h: 26.0 }, first > 0);
    btn(
        ui,
        canvas,
        "intel_details_next",
        "ENGINE_INTEL_NEXT",
        Rect { x: x + w - 150.0, y, w: 150.0, h: 26.0 },
        first + per_page < rows.len(),
    );
    y += 32.0;
    if let Some(target) = view.target.as_ref().map(|t| t.country) {
        if op.days_left.is_some() {
            btn(ui, canvas, &format!("intel_cancel_{index}_{target}"), "ENGINE_INTEL_CANCEL_OP", Rect { x, y, w, h: 28.0 }, op.can_cancel);
        } else if is_covert {
            let can = covert_selection(view, state).is_some_and(|r| r.reason.is_none());
            btn(ui, canvas, &format!("intel_covert_prepare_{index}"), "ENGINE_INTEL_PREPARE", Rect { x, y, w, h: 28.0 }, can);
        } else {
            btn(ui, canvas, &format!("intel_prepare_{index}"), "ENGINE_INTEL_PREPARE", Rect { x, y, w, h: 28.0 }, op.can_prepare);
        }
    }
}
