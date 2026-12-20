use super::*;

pub(super) fn draw_network(
    ui: &mut Ui,
    canvas: &mut Image,
    view: &IntelligenceView,
    state: &IntelligenceUi,
    x: f32,
    mut y: f32,
    w: f32,
    panel: Rect,
) {
    // Network and operations against a target country.
    heading(ui, canvas, "ENGINE_INTEL_NETWORK", x, y, w);
    y += 32.0;
    let target = view.target.as_ref().map(|t| t.country);
    let target_name =
        target.map_or_else(|| ui.loc.text("ENGINE_INTEL_PICK_TARGET"), |_| crate::gpu::labels::country_name(&ui.loc, view.target.as_ref()));
    let target_rect = Rect { x, y, w: 250.0, h: 28.0 };
    btn(ui, canvas, "intel_target_button", &target_name, target_rect, true);
    let idle = view.idle_operatives;
    let net = view.network;
    let posted = view.network_posted;
    let selected = view.network_details.as_ref().and_then(|n| n.anchors.iter().find(|a| Some(a.state) == state.network_anchor));
    btn(
        ui,
        canvas,
        "intel_network_assign",
        &ui.loc.text("ENGINE_INTEL_ASSIGN"),
        Rect { x: x + 260.0, y, w: 120.0, h: 28.0 },
        view.can_assign_network && selected.is_some_and(|a| a.eligible),
    );
    btn(
        ui,
        canvas,
        "intel_network_recall",
        &ui.loc.text("ENGINE_INTEL_RECALL"),
        Rect { x: x + 386.0, y, w: (w - 386.0) / 2.0, h: 28.0 },
        posted,
    );
    btn(
        ui,
        canvas,
        "intel_network_quiet",
        if view.network_details.as_ref().is_some_and(|n| n.quiet) { "Resume network" } else { "Quiet network" },
        Rect { x: x + 386.0 + (w - 386.0) / 2.0, y, w: (w - 386.0) / 2.0, h: 28.0 },
        posted && view.network_details.as_ref().is_some_and(|n| !n.nodes.is_empty()),
    );
    y += 34.0;
    let anchor_rect = Rect { x, y, w, h: 26.0 };
    let label = selected
        .map_or_else(|| ui.loc.text("ENGINE_INTEL_PICK_ANCHOR"), |a| format!("{}  #{}  {:.1}%", ui.loc.resolve(&a.name), a.id, a.strength));
    btn(ui, canvas, "intel_anchor_button", &label, anchor_rect, view.network_details.is_some());
    y += 30.0;
    if let Some(network) = &view.network_details {
        let text = ui.loc.template(
            "ENGINE_INTEL_GEOGRAPHIC_COVERAGE",
            &[
                ("COVERAGE", &format!("{:.1}", network.coverage * 100.0)),
                ("STATES", &network.nodes.iter().filter(|n| n.target_controlled).count().to_string()),
            ],
        );
        line(ui, canvas, "hoi_14mbs", &text, x, y, w, TextAlign::Left);
        y += 20.0;
        let tokens = network
            .tokens
            .iter()
            .map(|t| match &t.targeted_modifier_error {
                Some(error) => format!("{} [unresolved: {error}]", ui.loc.resolve(&t.name)),
                None => ui.loc.resolve(&t.name),
            })
            .collect::<Vec<_>>()
            .join(" / ");
        let label = ui.loc.template("ENGINE_INTEL_TARGET_TOKENS", &[("TOKENS", if tokens.is_empty() { "—" } else { &tokens })]);
        line(ui, canvas, "hoi_14mbs", &label, x, y, w, TextAlign::Left);
        y += 20.0;
        if network.legacy_unlocated || !network.legacy_tokens.is_empty() {
            line(ui, canvas, "hoi_14mbs", &ui.loc.text("ENGINE_INTEL_LEGACY_UNBOUND"), x, y, w, TextAlign::Left);
            y += 20.0;
        }
    }
    let netbar = Rect { x: x + 10.0, y: y + 4.0, w: w - 80.0, h: 12.0 };
    bar(canvas, netbar, net as f32 / 100.0, [96, 168, 200, 255]);
    line(ui, canvas, "hoi_16mbs", &format!("{net}%"), netbar.x + netbar.w + 10.0, y, 60.0, TextAlign::Left);
    y += 26.0;

    if let Some(target) = target {
        let ops = &view.operations;
        let room = panel.y + panel.h - 40.0 - y;
        let per_page = aoww_types::cast::f32_to_usize((room / 88.0).floor()).clamp(1, 4);
        let first = state.op_scroll.min(ops.len().saturating_sub(per_page));
        for op in ops.iter().skip(first).take(per_page) {
            let index = op.index;
            let card = Rect { x, y, w, h: 82.0 };
            box_fill(canvas, card, INK);
            if !op.icon.is_empty() {
                ui.draw_sprite(canvas, &op.icon, 1, Rect { x: card.x + 8.0, y: card.y + 8.0, w: 64.0, h: 64.0 });
            }
            let tx = card.x + 82.0;
            line(ui, canvas, "hoi_18mbs", &op.key, tx, card.y + 6.0, card.w - 192.0, TextAlign::Left);
            btn(
                ui,
                canvas,
                &format!("intel_inspect_operation_{index}"),
                "ENGINE_INTEL_COSTS",
                Rect { x: card.x + card.w - 110.0, y: card.y + 5.0, w: 100.0, h: 24.0 },
                true,
            );
            let info = ui.loc.template(
                "ENGINE_INTEL_OP_INFO",
                &[
                    ("NET", &net.to_string()),
                    ("NEED_NET", &op.network_required.to_string()),
                    ("AGENTS", &idle.to_string()),
                    ("NEED_AGENTS", &op.operatives_required.to_string()),
                    ("RISK", &format!("{:.0}", op.risk_chance * 100.0)),
                    ("DAYS", &op.days.to_string()),
                ],
            );
            line(ui, canvas, "hoi_14mbs", &info, tx, card.y + 30.0, card.w - 92.0, TextAlign::Left);
            if let Some(days_left) = op.days_left {
                bar(
                    canvas,
                    Rect { x: tx, y: card.y + 50.0, w: card.w - 200.0, h: 10.0 },
                    1.0 - days_left as f32 / op.days.max(1) as f32,
                    [214, 178, 96, 255],
                );
                btn(
                    ui,
                    canvas,
                    &format!("intel_cancel_{index}_{target}"),
                    &ui.loc.text("ENGINE_INTEL_CANCEL_OP"),
                    Rect { x: card.x + card.w - 120.0, y: card.y + 46.0, w: 110.0, h: 26.0 },
                    op.can_cancel,
                );
                if op.preparation.as_ref().is_some_and(|p| !p.started) {
                    line(ui, canvas, "hoi_14mbs", "ENGINE_INTEL_PREPARATION_WAITING", tx, card.y + 62.0, card.w - 200.0, TextAlign::Left);
                }
            } else {
                let blocker = match &op.blocker {
                    Some(OperationBlocker::Token(token)) => {
                        Some(ui.loc.template("ENGINE_INTEL_NEEDS_TOKEN", &[("TOKEN", &ui.loc.resolve(token))]))
                    }
                    Some(OperationBlocker::AlreadyToken(token)) => {
                        Some(ui.loc.template("ENGINE_INTEL_ALREADY_TOKEN", &[("TOKEN", &ui.loc.resolve(token))]))
                    }
                    Some(OperationBlocker::Resistance) => Some(ui.loc.text("ENGINE_INTEL_NEEDS_RESISTANCE")),
                    None => op.reason.as_ref().map(|reason| ui.loc.template("ENGINE_INTEL_UNAVAILABLE", &[("TEXT", reason)])),
                };
                if let Some(text) = &blocker {
                    line(ui, canvas, "hoi_14mbs", text, tx, card.y + 52.0, card.w - 200.0, TextAlign::Left);
                }
                let is_covert = op.key == "operation_coordinated_strike";
                let can = op.can_prepare || is_covert;
                btn(
                    ui,
                    canvas,
                    &format!("intel_prepare_{index}"),
                    &ui.loc.text(if is_covert { "ENGINE_COVERT_SELECT" } else { "ENGINE_INTEL_PREPARE" }),
                    Rect { x: card.x + card.w - 120.0, y: card.y + 46.0, w: 110.0, h: 26.0 },
                    can,
                );
            }
            y += card.h + 6.0;
        }
        if first > 0 {
            btn(ui, canvas, "intel_ops_prev", &ui.loc.text("ENGINE_INTEL_PREV"), Rect { x, y, w: 150.0, h: 26.0 }, true);
        }
        if first + per_page < ops.len() {
            btn(ui, canvas, "intel_ops_next", &ui.loc.text("ENGINE_INTEL_NEXT"), Rect { x: x + w - 150.0, y, w: 150.0, h: 26.0 }, true);
        }
    }
    if state.choosing_target {
        draw_target_picker(ui, canvas, view, target_rect, state.target_page);
    }
    if state.choosing_anchor {
        draw_anchor_picker(ui, canvas, view, anchor_rect, state.anchor_page);
    }
}

pub(super) fn draw_country_intel(ui: &mut Ui, canvas: &mut Image, view: &IntelligenceView, x: f32, mut y: f32, w: f32) -> f32 {
    let Some(country) = &view.country_intel else {
        return y;
    };
    heading(ui, canvas, "ENGINE_INTEL_COUNTRY_TITLE", x, y, w);
    btn(
        ui,
        canvas,
        "intel_counts_open",
        &ui.loc.text("ENGINE_INTEL_COUNTS_OPEN"),
        Rect { x: x + w - 306.0, y, w: 150.0, h: 26.0 },
        view.target.is_some(),
    );
    btn(
        ui,
        canvas,
        "intel_research_open",
        &ui.loc.text("ENGINE_INTEL_RESEARCH_OPEN"),
        Rect { x: x + w - 150.0, y, w: 150.0, h: 26.0 },
        view.target.is_some(),
    );
    y += 30.0;
    let levels = country.intel.levels.map(|v| format!("{v:.1}"));
    let text = ui
        .loc
        .template("ENGINE_INTEL_COUNTRY_LEVELS", &[("CIV", &levels[0]), ("ARMY", &levels[1]), ("NAVY", &levels[2]), ("AIR", &levels[3])]);
    line(ui, canvas, "hoi_16mbs", &text, x, y, w, TextAlign::Left);
    y += 22.0;
    let factories = country.factories.iter().map(ToString::to_string).collect::<Vec<_>>().join(" / ");
    let text = ui.loc.template(
        "ENGINE_INTEL_COUNTRY_COUNTS",
        &[
            ("FACTORIES", &factories),
            ("DIVISIONS", &country.divisions.to_string()),
            ("SHIPS", &country.ships.to_string()),
            ("WINGS", &country.airwings.to_string()),
        ],
    );
    line(ui, canvas, "hoi_14mbs", &text, x, y, w, TextAlign::Left);
    y += 22.0;
    let source = |values: [f64; 4]| values.map(|v| format!("{v:.1}")).join(" / ");
    let text = ui.loc.template(
        "ENGINE_INTEL_COUNTRY_SHARING",
        &[("SHARED", &source(country.intel.alliance)), ("RECON", &source(country.intel.air_recon))],
    );
    line(ui, canvas, "hoi_14mbs", &text, x, y, w, TextAlign::Left);
    y += 22.0;
    let text = ui.loc.template(
        "ENGINE_INTEL_COUNTRY_SOURCES",
        &[
            ("RADAR", &source(country.intel.radar)),
            ("COMBAT", &source(country.intel.combat)),
            ("CAPTIVE", &source(country.intel.captured_operative)),
        ],
    );
    line(ui, canvas, "hoi_14mbs", &text, x, y, w, TextAlign::Left);
    y += 22.0;
    let text = ui.loc.template(
        "ENGINE_INTEL_NETWORK_TOKEN_SOURCES",
        &[("NETWORK", &source(country.intel.network)), ("TOKENS", &source(country.intel.operation_tokens))],
    );
    line(ui, canvas, "hoi_14mbs", &text, x, y, w, TextAlign::Left);
    y += 22.0;
    let rewards = ui.loc.template("ENGINE_INTEL_DIRECT_REWARDS", &[("LEVELS", &source(country.intel.operation_rewards))]);
    line(ui, canvas, "hoi_14mbs", &rewards, x, y, w, TextAlign::Left);
    y += 22.0;
    if !country.intel.operation_token_targets_known {
        line(ui, canvas, "hoi_14mbs", &ui.loc.text("ENGINE_INTEL_LEGACY_UNBOUND"), x, y, w, TextAlign::Left);
        y += 22.0;
    }
    if !country.intel.network_coverage_known {
        line(ui, canvas, "hoi_14mbs", &ui.loc.text("ENGINE_INTEL_NETWORK_GEOGRAPHY_UNKNOWN"), x, y, w, TextAlign::Left);
        y += 22.0;
    }
    y + 8.0
}

pub(super) fn draw_crypto(ui: &mut Ui, canvas: &mut Image, view: &IntelligenceView, state: &IntelligenceUi, x: f32, mut y: f32, w: f32) {
    heading(ui, canvas, "ENGINE_CRYPTO_TITLE", x, y, w);
    y += 36.0;
    let target = view.crypto_target.as_ref().map(|t| t.country);
    let label = target
        .map(|_| crate::gpu::labels::country_name(&ui.loc, view.crypto_target.as_ref()))
        .unwrap_or_else(|| ui.loc.text("ENGINE_INTEL_PICK_TARGET"));
    let anchor = Rect { x, y, w: 250.0, h: 28.0 };
    btn(ui, canvas, "intel_target_button", &label, anchor, true);
    y += 40.0;
    y = draw_country_intel(ui, canvas, view, x, y, w);
    let department = view.crypto_department;
    if !department {
        line(ui, canvas, "hoi_16mbs", "ENGINE_CRYPTO_LOCKED", x, y, w, TextAlign::Left);
        y += 30.0;
    }
    if let Some(cipher) = &view.cipher {
        let threshold = cipher.threshold;
        let points = cipher.points;
        let text = ui.loc.template(
            "ENGINE_CRYPTO_PROGRESS",
            &[("POINTS", &format!("{:.1}", points as f64 / 2.0)), ("TOTAL", &format!("{:.1}", threshold as f64 / 2.0))],
        );
        line(ui, canvas, "hoi_18mbs", &text, x, y, w, TextAlign::Left);
        y += 25.0;
        bar(canvas, Rect { x, y, w, h: 14.0 }, points as f32 / threshold.max(1) as f32, [110, 148, 89, 255]);
        y += 24.0;
        let daily_half_points = cipher.daily_half_points;
        let text = ui.loc.template("ENGINE_CRYPTO_RATE", &[("POINTS", &format!("{:.1}", daily_half_points as f64 / 2.0))]);
        line(ui, canvas, "hoi_16mbs", &text, x, y, w, TextAlign::Left);
        y += 24.0;
        let status = if cipher.active_days > 0 {
            ui.loc.template("ENGINE_CRYPTO_ACTIVE", &[("DAYS", &cipher.active_days.to_string())])
        } else {
            ui.loc.text(if cipher.working { "ENGINE_CRYPTO_WORKING" } else { "ENGINE_CRYPTO_PAUSED" })
        };
        line(ui, canvas, "hoi_16mbs", &status, x, y, w, TextAlign::Left);
        y += 28.0;
        for (i, (id, label)) in [
            ("intel_cipher_start", "ENGINE_CRYPTO_START"),
            ("intel_cipher_stop", "ENGINE_CRYPTO_STOP"),
            ("intel_cipher_activate", "ENGINE_CRYPTO_ACTIVATE"),
        ]
        .into_iter()
        .enumerate()
        {
            let Some(&allowed) = cipher.allowed.get(i) else { continue };
            btn(ui, canvas, id, label, Rect { x: x + i as f32 * (w / 3.0), y, w: w / 3.0 - 6.0, h: 28.0 }, allowed);
        }
        y += 40.0;
        line(ui, canvas, "hoi_16mbs", "ENGINE_CRYPTO_USE", x, y, w, TextAlign::Left);
        y += 32.0;
    }
    heading(ui, canvas, "ENGINE_CRYPTO_UPGRADES", x, y, w);
    y += 32.0;
    if let Some(elapsed) = view.crypto_upgrading_days {
        let text = ui.loc.template("ENGINE_INTEL_UPGRADING", &[("DAY", &elapsed.to_string()), ("DAYS", &view.upgrade_days.to_string())]);
        line(ui, canvas, "hoi_16mbs", &text, x, y + 5.0, w - 160.0, TextAlign::Left);
        btn(ui, canvas, "cancel_upgrade", "ENGINE_INTEL_CANCEL_UPGRADE", Rect { x: x + w - 150.0, y, w: 150.0, h: 28.0 }, true);
        y += 32.0;
    }
    for upgrade in &view.crypto_upgrades {
        if y + 30.0 > canvas.height as f32 - 22.0 {
            break;
        }
        let name = ui.loc.resolve(&upgrade.key);
        let label = format!("{name} {}/{}", upgrade.level, upgrade.levels);
        btn(ui, canvas, &format!("intel_crypto_upgrade_{}", upgrade.index), &label, Rect { x, y, w, h: 28.0 }, upgrade.enabled);
        y += 32.0;
    }
    if state.choosing_target {
        draw_target_picker(ui, canvas, view, anchor, state.target_page);
    }
}

pub(super) fn draw_anchor_picker(ui: &mut Ui, canvas: &mut Image, view: &IntelligenceView, anchor: Rect, page: usize) {
    let Some(network) = &view.network_details else {
        return;
    };
    let per_page = 12;
    let page = page.min(network.anchors.len().saturating_sub(1) / per_page);
    let count = network.anchors.iter().skip(page * per_page).take(per_page).count();
    let height = 60.0 + count as f32 * 25.0;
    let y = (anchor.y - height - 4.0).clamp(0.0, (canvas.height as f32 - height).max(0.0));
    box_fill(canvas, Rect { x: anchor.x, y, w: anchor.w, h: height }, [18, 20, 24, 250]);
    line(ui, canvas, "hoi_16mbs", &ui.loc.text("ENGINE_INTEL_PICK_ANCHOR"), anchor.x + 8.0, y + 5.0, anchor.w - 16.0, TextAlign::Left);
    for (i, a) in network.anchors.iter().skip(page * per_page).take(per_page).enumerate() {
        let label = format!("#{} {}  {:.1}%  {:?}", a.id, ui.loc.resolve(&a.name), a.strength, a.slots);
        btn(
            ui,
            canvas,
            &format!("intel_anchor_{}", a.state),
            &label,
            Rect { x: anchor.x + 6.0, y: y + 28.0 + i as f32 * 25.0, w: anchor.w - 12.0, h: 23.0 },
            a.eligible,
        );
    }
    let bottom = y + height - 28.0;
    btn(
        ui,
        canvas,
        "intel_anchors_prev",
        &ui.loc.text("ENGINE_INTEL_PREV"),
        Rect { x: anchor.x + 6.0, y: bottom, w: 100.0, h: 24.0 },
        page > 0,
    );
    btn(
        ui,
        canvas,
        "intel_anchors_next",
        &ui.loc.text("ENGINE_INTEL_NEXT"),
        Rect { x: anchor.x + anchor.w - 106.0, y: bottom, w: 100.0, h: 24.0 },
        (page + 1) * per_page < network.anchors.len(),
    );
}

pub(super) fn draw_target_picker(ui: &mut Ui, canvas: &mut Image, view: &IntelligenceView, anchor: Rect, page: usize) {
    let width = 236.0;
    let row_h = 22.0;
    let last_page = view.targets.len().saturating_sub(1) / 17;
    let page = page.min(last_page);
    let targets: Vec<(u16, String)> =
        view.targets.iter().skip(page * 17).take(17).map(|c| (c.country, crate::gpu::labels::country_name(&ui.loc, Some(c)))).collect();
    let height = 60.0 + row_h * targets.len() as f32;
    let x = (anchor.x + anchor.w - width).clamp(0.0, (canvas.width as f32 - width).max(0.0));
    let y = (anchor.y - height - 4.0).clamp(0.0, (canvas.height as f32 - height).max(0.0));
    box_fill(canvas, Rect { x, y, w: width, h: height }, [18, 20, 24, 250]);
    box_fill(canvas, Rect { x, y, w: width, h: 1.0 }, [142, 119, 76, 255]);
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        "ENGINE_INTEL_PICK_TARGET",
        Rect { x: x + 7.0, y: y + 5.0, w: width - 14.0, h: 20.0 },
        crate::assets::gui::TextAlign::Left,
        false,
    );
    for (i, (country, name)) in targets.iter().enumerate() {
        let r = Rect { x: x + 4.0, y: y + 28.0 + i as f32 * row_h, w: width - 8.0, h: row_h };
        let id = format!("intel_target_{country}");
        if ui.hovered.as_deref() == Some(id.as_str()) {
            box_fill(canvas, r, [76, 67, 49, 255]);
        }
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            name,
            Rect { x: r.x + 5.0, y: r.y + 4.0, w: r.w - 10.0, h: 17.0 },
            crate::assets::gui::TextAlign::Left,
            false,
        );
        ui.hits.push(Hit { name: id, rect: r });
    }
    let at = y + height - 28.0;
    btn(ui, canvas, "intel_targets_prev", "<", Rect { x: x + 4.0, y: at, w: 36.0, h: 24.0 }, page > 0);
    line(ui, canvas, "hoi_16mbs", &format!("{}/{}", page + 1, last_page + 1), x + 44.0, at + 4.0, width - 88.0, TextAlign::Centre);
    btn(ui, canvas, "intel_targets_next", ">", Rect { x: x + width - 40.0, y: at, w: 36.0, h: 24.0 }, page < last_page);
}

pub(super) fn covert_selection<'a>(
    view: &'a IntelligenceView,
    state: &IntelligenceUi,
) -> Option<&'a crate::view::government::CoordinatedStrikeChoiceView> {
    view.coordinated_strike
        .as_ref()?
        .choices
        .iter()
        .find(|r| Some(r.region) == state.covert_region && Some(r.wing) == state.covert_wing && r.mission == state.covert_mission)
}

pub(super) fn draw_covert_controls(
    ui: &mut Ui,
    canvas: &mut Image,
    view: &IntelligenceView,
    state: &IntelligenceUi,
    x: f32,
    mut y: f32,
    w: f32,
) -> f32 {
    let covert = view.coordinated_strike.as_ref();
    let choices = covert.map(|c| c.choices.as_slice()).unwrap_or(&[]);
    let region = state
        .covert_region
        .map(|r| ui.loc.template("ENGINE_COVERT_REGION", &[("REGION", &r.to_string())]))
        .unwrap_or_else(|| ui.loc.text("ENGINE_COVERT_PICK_REGION"));
    btn(ui, canvas, "intel_covert_region", &region, Rect { x, y, w: w * 0.55 - 4.0, h: 28.0 }, !choices.is_empty());
    btn(
        ui,
        canvas,
        "intel_covert_mission",
        if state.covert_mission == 0 { "ENGINE_COVERT_PORT" } else { "ENGINE_COVERT_NAVAL" },
        Rect { x: x + w * 0.55 + 4.0, y, w: w * 0.45 - 4.0, h: 28.0 },
        true,
    );
    y += 34.0;
    let selected = covert_selection(view, state);
    let wing = selected
        .map(|r| ui.loc.template("ENGINE_COVERT_WING", &[("WING", &r.wing.to_string()), ("PLANES", &r.planes.to_string())]))
        .unwrap_or_else(|| ui.loc.text("ENGINE_COVERT_PICK_WING"));
    btn(
        ui,
        canvas,
        "intel_covert_wing",
        &wing,
        Rect { x, y, w, h: 28.0 },
        choices.iter().any(|r| Some(r.region) == state.covert_region && r.mission == state.covert_mission),
    );
    y += 34.0;
    if let Some(reason) = state.covert_error.as_ref().or_else(|| selected.and_then(|r| r.reason.as_ref())) {
        body_text(ui, canvas, &ui.loc.text(reason), Rect { x, y, w, h: 40.0 });
        y += 44.0;
    } else if selected.is_none() {
        body_text(ui, canvas, &ui.loc.text("ENGINE_COVERT_NO_SOURCE"), Rect { x, y, w, h: 40.0 });
        y += 44.0;
    }
    y
}

pub(super) fn draw_coordination(
    ui: &mut Ui,
    canvas: &mut Image,
    view: &IntelligenceView,
    state: &IntelligenceUi,
    x: f32,
    mut y: f32,
    w: f32,
    panel: Rect,
) {
    let c = &view.coordination;
    btn(ui, canvas, "intel_coordination_close", "ENGINE_INTEL_BACK", Rect { x, y, w: 160.0, h: 26.0 }, true);
    y += 30.0;
    let text = ui.loc.template(
        "ENGINE_SPYMASTER_STATUS",
        &[
            ("COUNTRY", c.spymaster_name.as_deref().unwrap_or("—")),
            ("DAYS", &c.cooldown_days.to_string()),
            ("SLOTS", &c.bonus_slots.to_string()),
        ],
    );
    line(ui, canvas, "hoi_16mbs", &text, x, y, w, TextAlign::Left);
    y += 38.0;
    let cost = ui.loc.template(
        "ENGINE_SPYMASTER_COST",
        &[
            ("PP", &c.pp_cost.map_or_else(|| "?".into(), |n| format!("{:.1}", n as f64 / 100.0))),
            ("FI", &c.initiative_cost.map_or_else(|| "?".into(), |n| n.to_string())),
        ],
    );
    line(ui, canvas, "hoi_16mbs", &cost, x, y, w, TextAlign::Left);
    y += 24.0;
    if c.candidates.is_empty() {
        line(ui, canvas, "hoi_16mbs", "ENGINE_SPYMASTER_NO_FACTION", x, y, w, TextAlign::Left);
        y += 28.0;
    }
    let start = state.spymaster_page.min(c.candidates.len().saturating_sub(1) / 3) * 3;
    for row in c.candidates.iter().skip(start).take(3) {
        if y + 50.0 > panel.y + panel.h - 40.0 {
            break;
        }
        let label = format!("{} ({}): {}", row.name, row.upgrades, ui.loc.text("ENGINE_SPYMASTER_APPOINT"));
        btn(ui, canvas, &format!("intel_spymaster_select_{}", row.country), &label, Rect { x, y, w, h: 24.0 }, row.available);
        y += 24.0;
        if let Some(reason) = &row.reason {
            line(ui, canvas, "hoi_16mbs", reason, x + 8.0, y, w - 16.0, TextAlign::Left);
        }
        y += 26.0;
    }
    btn(ui, canvas, "intel_spymasters_prev", "ENGINE_INTEL_PREV", Rect { x, y, w: 100.0, h: 24.0 }, start > 0);
    btn(
        ui,
        canvas,
        "intel_spymasters_next",
        "ENGINE_INTEL_NEXT",
        Rect { x: x + 108.0, y, w: 100.0, h: 24.0 },
        start + 3 < c.candidates.len(),
    );
    y += 32.0;
    let share = ui.loc.template(
        "ENGINE_PLAN_SHARING",
        &[("VALUE", &ui.loc.text(if c.share_plans { "ENGINE_INTEL_ENABLED" } else { "ENGINE_INTEL_DISABLED" }))],
    );
    btn(ui, canvas, "intel_share_plans", &share, Rect { x, y, w, h: 26.0 }, true);
    y += 30.0;
    let show = ui.loc.template(
        "ENGINE_ALLIED_PLAN_DISPLAY",
        &[
            ("VALUE", &ui.loc.text(if c.show_allied_plans { "ENGINE_INTEL_ENABLED" } else { "ENGINE_INTEL_DISABLED" })),
            ("N", &c.shared_plan_count.to_string()),
        ],
    );
    btn(ui, canvas, "intel_show_allied_plans", &show, Rect { x, y, w, h: 26.0 }, true);
    y += 32.0;
    line(ui, canvas, "hoi_16mbs", "ENGINE_EMBLEM_CATALOG", x, y, w, TextAlign::Left);
    y += 26.0;
    let start = state.emblem_page.min(c.emblems.len().saturating_sub(1) / 4) * 4;
    for (index, picture) in c.emblems.iter().enumerate().skip(start).take(4) {
        let r = Rect { x: x + (index - start) as f32 * (w / 4.0), y, w: w / 4.0 - 6.0, h: 76.0 };
        if r.y + r.h > panel.y + panel.h - 32.0 {
            break;
        }
        box_fill(canvas, r, if view.agency_picture.as_ref() == Some(picture) { [73, 102, 83, 255] } else { INK });
        ui.draw_sprite(canvas, picture, 1, Rect { x: r.x + 8.0, y: r.y + 4.0, w: 60.0, h: 60.0 });
        if c.emblem_editable {
            ui.hits.push(Hit { name: format!("intel_emblem_select_{index}"), rect: r });
        }
    }
    y += 82.0;
    if y + 24.0 <= panel.y + panel.h {
        btn(ui, canvas, "intel_emblems_prev", "ENGINE_INTEL_PREV", Rect { x, y, w: 100.0, h: 24.0 }, start > 0);
        btn(
            ui,
            canvas,
            "intel_emblems_next",
            "ENGINE_INTEL_NEXT",
            Rect { x: x + 108.0, y, w: 100.0, h: 24.0 },
            start + 4 < c.emblems.len(),
        );
    }
}
