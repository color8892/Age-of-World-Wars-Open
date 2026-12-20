//! Overlay popup lists for occupation, air wings, fleets, and naval yards.
use super::*;

impl App {
    pub(super) fn draw_occupation_picker(&mut self, canvas: &mut Image) {
        if matches!(self.panel.as_deref(), Some(occupation_ui::PANEL | state_ui::PANEL))
            && let Some(picker) = self.occupation_picker
            && let anchor_name = match (self.panel.as_deref(), picker) {
                (Some(state_ui::PANEL), occupation_ui::Picker::Country(c)) => format!("state_occupation_law_{c}"),
                (Some(state_ui::PANEL), occupation_ui::Picker::Template) => "state_garrison_template".to_owned(),
                (_, occupation_ui::Picker::Default) => "select_law_button".to_owned(),
                (_, occupation_ui::Picker::Country(c)) => format!("occupation_select_{c}"),
                (_, occupation_ui::Picker::Template) => "garrison_template_button".to_owned(),
            }
            && let Some(anchor) = self.ui.hits.iter().find(|h| h.name == anchor_name).map(|h| h.rect)
            && let Some(options) =
                crate::query::state_details::occupation_options(&crate::query::RULES, &self.world, self.player, picker.target())
        {
            occupation_ui::draw_picker(&mut self.ui, canvas, anchor, picker, &options, self.occupation_picker_page);
        }
    }

    pub(super) fn draw_air_panel_popups(&mut self, canvas: &mut Image) {
        if self.panel.as_deref() != Some(navy_air_ui::AIR_PANEL) {
            return;
        }
        if self.air_picker
            && let Some(anchor) = self.ui.hits.iter().find(|h| h.name == "air_pick_wing").map(|h| h.rect)
        {
            let mut entries = Vec::new();
            match crate::query::client::air_deployment_reserves(&crate::query::RULES, &self.world, self.player) {
                Ok(rows) => {
                    for row in rows {
                        let role = match row.wing_type {
                            crate::sim::AirWingType::Fighter => 0,
                            crate::sim::AirWingType::CAS => 1,
                            crate::sim::AirWingType::StrategicBomber => 2,
                            crate::sim::AirWingType::Scout => 3,
                            crate::sim::AirWingType::Transport => 4,
                        };
                        let model = row.model.map_or_else(|| "anonymous".into(), |id| id.to_string());
                        let count = row.available.min(row.deploy_limit);
                        let name = if row.model.is_none() { self.ui.loc.text(&row.name) } else { row.name };
                        if count > 0 {
                            entries.push((
                                format!("air_create_batch_{role}_{model}_{count}"),
                                self.ui.loc.template("ENGINE_AIR_BATCH_DEPLOY", &[("NAME", &name), ("COUNT", &count.to_string())]),
                            ));
                        } else {
                            entries.push((String::new(), format!("{} · {}", name, self.ui.loc.text("ENGINE_AIR_UNIT_UNKNOWN"))));
                        }
                    }
                }
                Err(reason) => entries.push((String::new(), reason)),
            }
            entries.extend(
                crate::query::presentation::air_wing_picker(&self.world, self.player)
                    .into_iter()
                    .map(|(id, mission, count)| {
                        (format!("air_pick_{}", id), format!("{} · {}架", navy_air_ui::air_mission_name(mission), count))
                    })
                    .collect::<Vec<_>>(),
            );
            draw_toolbar_list(&mut self.ui, canvas, anchor, "选择机队", &entries);
        } else if let Some(id) = self.selected_air_wing
            && let Some(wing) = crate::query::presentation::air_wing_orders(&crate::query::RULES, &self.world, self.player, id)
            && let Some(anchor) = self.ui.hits.iter().find(|h| h.name == format!("air_wing_{id}")).map(|h| h.rect)
        {
            let mut entries: Vec<_> = wing
                .missions
                .iter()
                .map(|&(code, mission)| {
                    (
                        format!("air_mission_{code}"),
                        format!("{}{}", if wing.mission == mission { "● " } else { "   " }, navy_air_ui::air_mission_name(mission)),
                    )
                })
                .collect();
            entries.splice(0..0, navy_air_ui::operation_rows(&wing.assessment, &self.ui.loc));
            entries.insert(
                0,
                (
                    String::new(),
                    self.ui.loc.template(
                        "ENGINE_AIR_WING_EXPERIENCE",
                        &[
                            ("XP", &format!("{:.1}", wing.experience)),
                            ("LEVEL", &wing.experience_level.to_string()),
                            ("CAP", &format!("{:.0}", wing.training_max)),
                        ],
                    ),
                ),
            );
            if wing.fuel_shortfall {
                entries.insert(1, (String::new(), self.ui.loc.text("ENGINE_AIR_FUEL_SHORTFALL")));
            }
            if wing.airborne_planes > 0 {
                let text = if self.ui.loc.language.contains("chinese") {
                    format!(
                        "在途 {} 架 · 返航小時 {}",
                        wing.airborne_planes,
                        wing.recovery_hour.map_or("突襲返程".into(), |h| h.to_string())
                    )
                } else {
                    format!(
                        "Airborne {} · recovery hour {}",
                        wing.airborne_planes,
                        wing.recovery_hour.map_or("raid return".into(), |h| h.to_string())
                    )
                };
                entries.insert(1, (String::new(), text));
            }
            if let Some(fuel) = &wing.airport_fuel {
                let text = if self.ui.loc.language.contains("chinese") {
                    format!(
                        "機場燃料 {:.1}/{:.1}{}",
                        fuel.stored_micro as f64 / 1_000_000.0,
                        fuel.capacity_micro as f64 / 1_000_000.0,
                        if fuel.refill_pending { " · 待補充" } else { "" }
                    )
                } else {
                    format!(
                        "Airport fuel {:.1}/{:.1}{}",
                        fuel.stored_micro as f64 / 1_000_000.0,
                        fuel.capacity_micro as f64 / 1_000_000.0,
                        if fuel.refill_pending { " · refill pending" } else { "" }
                    )
                };
                entries.insert(1, (String::new(), text));
            }
            if let Some(day) = wing.completion_day {
                entries.insert(
                    1,
                    (
                        String::new(),
                        self.ui.loc.template(
                            "ENGINE_AIR_COMPLETION",
                            &[("DAY", &day.to_string()), ("COUNT", &format!("{:.1}", wing.completed_sorties))],
                        ),
                    ),
                );
            }
            if wing.mission != crate::sim::AirMission::None && wing.wing_type != crate::sim::AirWingType::Transport {
                entries.insert(
                    1,
                    (
                        String::new(),
                        self.ui.loc.template(
                            "ENGINE_AIR_MISSION_FUEL",
                            &[
                                ("COST", &wing.mission_fuel_estimate.map_or("?".into(), |f| format!("{f:.1}"))),
                                ("USED", &wing.mission_fuel_used.map_or("—".into(), |f| f.to_string())),
                            ],
                        ),
                    ),
                );
            }
            if let Some(carrier) = &wing.carrier {
                entries.insert(0, (String::new(), format!("艦載基地 {} · 甲板 {}/{}架", carrier.name, carrier.planes, carrier.capacity)));
            }
            entries.extend([
                ("air_target".into(), format!("指定目標區域 · {}", wing.target_zone.map_or("未指定".into(), |z| z.to_string()))),
                ("air_embark_menu".into(), format!("上艦／更換航母 · {}艘", wing.carrier_choices.len())),
                ("air_rebase".into(), if wing.carrier.is_some() { "返回陸地機場（點地圖）".into() } else { "迁移基地（点地图）".into() }),
                ("air_disband".into(), "解散机队，飞机回到后备".into()),
                ("air_batches_open".into(), self.ui.loc.text("ENGINE_AIR_BATCH_TITLE")),
                ("air_close".into(), "关闭任务列表".into()),
            ]);
            if self.air_carrier_picker {
                const PAGE: usize = 4;
                self.air_carrier_page = self.air_carrier_page.min(wing.carrier_choices.len().saturating_sub(1) / PAGE);
                entries = vec![("air_embark_close".into(), "返回機隊任務".into())];
                if let Some(carrier) = &wing.carrier {
                    entries.push((String::new(), format!("當前 {} · 甲板 {}/{}架", carrier.name, carrier.planes, carrier.capacity)));
                    if !carrier.naval_combat_air {
                        entries.push((String::new(), self.ui.loc.text("ENGINE_CARRIER_REGIONAL_ONLY")));
                    }
                    if carrier.mega_carrier {
                        entries.push((String::new(), self.ui.loc.text("ENGINE_CARRIER_LAND_AIRCRAFT")));
                    }
                    for &(stance, ratio) in &carrier.stance_choices {
                        entries.push((
                            format!("air_carrier_stance_{}_{}", carrier.ship, stance),
                            format!(
                                "{}攻擊出動 {:.0}% · 防禦 {:.0}%",
                                if carrier.offensive_stance == stance { "● " } else { "" },
                                ratio * 100.0,
                                (1.0 - ratio) * 100.0
                            ),
                        ));
                    }
                    if let (Some(general), Some(fighter)) = (carrier.generic_sortie, carrier.fighter_sortie) {
                        entries.push((
                            String::new(),
                            self.ui.loc.template(
                                "ENGINE_CARRIER_SORTIE_BASELINE",
                                &[
                                    ("GENERAL", &format!("{:.0}", general.efficiency() * 100.0)),
                                    ("FIGHTER", &format!("{:.0}", fighter.efficiency() * 100.0)),
                                ],
                            ),
                        ));
                    }
                    if let Some(hour) = carrier.last_cycle_hour {
                        entries.push((
                            String::new(),
                            format!(
                                "上輪小時 {hour} · 出動 {} · 損失 {} · 用油 {} · 間隔 {}h",
                                carrier.last_sorties, carrier.last_air_losses, carrier.last_fuel_used, carrier.cycle_hours
                            ),
                        ));
                        entries.push((
                            String::new(),
                            format!("本日航空實際艦體傷害 {:.1} · 擊沉 {} 艘", carrier.air_damage, carrier.air_sunk.len()),
                        ));
                        for (id, name) in &carrier.air_sunk {
                            entries.push((String::new(), format!("航空擊沉 {name}（#{id}）")));
                        }
                    }
                }
                if wing.carrier_choices.is_empty() {
                    entries.push((String::new(), "沒有可用甲板的本國航母".into()));
                }
                for carrier in wing.carrier_choices.iter().skip(self.air_carrier_page * PAGE).take(PAGE) {
                    let current = wing.carrier.as_ref().is_some_and(|base| base.ship == carrier.ship);
                    let key = if current || carrier.embark_blocked.is_some() {
                        String::new()
                    } else {
                        format!("air_embark_ship_{}", carrier.ship)
                    };
                    entries.push((
                        key,
                        format!("{}{} · 甲板 {}/{}架", if current { "● " } else { "" }, carrier.name, carrier.planes, carrier.capacity),
                    ));
                    entries.push((
                        String::new(),
                        carrier.embark_blocked.clone().unwrap_or_else(|| {
                            carrier.province.map_or("位置不可用".into(), |p| format!("位置省份 {p} · #{}", carrier.ship))
                        }),
                    ));
                }
                if self.air_carrier_page > 0 {
                    entries.push(("air_embark_prev".into(), "上一頁航母".into()));
                }
                if (self.air_carrier_page + 1) * PAGE < wing.carrier_choices.len() {
                    entries.push(("air_embark_next".into(), "下一頁航母".into()));
                }
            }
            if !self.air_carrier_picker {
                for (model, name, have) in wing.models {
                    entries.push((
                        format!("air_model_{model}"),
                        self.ui.loc.template("ENGINE_AIR_MODEL_ASSIGN", &[("NAME", &name), ("COUNT", &have.to_string())]),
                    ));
                }
            }
            let batches = wing
                .named_model_kinds
                .map(|count| self.ui.loc.template("ENGINE_AIR_MODEL_KINDS", &[("COUNT", &count.to_string())]))
                .unwrap_or_default();
            draw_toolbar_list(
                &mut self.ui,
                canvas,
                anchor,
                &navy_air_ui::air_wing_title(id, wing.name.as_deref(), wing.count, &batches),
                &entries,
            );
        }
    }

    pub(super) fn draw_navy_panel_popups(&mut self, canvas: &mut Image) {
        if self.panel.as_deref() != Some(navy_air_ui::NAVY_PANEL) {
            return;
        }
        self.draw_fleet_popup(canvas);
        self.draw_naval_yard_popup(canvas);
    }

    fn draw_fleet_popup(&mut self, canvas: &mut Image) {
        if self.fleet_picker
            && let Some(anchor) = self.ui.hits.iter().find(|h| h.name == "fleet_new_menu").map(|h| h.rect)
        {
            let reserve = crate::query::presentation::military_reserves(&self.world, self.player);
            let entries = [
                ("fleet_create_surface".into(), format!("水面艦隊 · 後備{}艘", reserve.ships.max(0))),
                ("fleet_create_sub".into(), format!("潛艇艦隊 · 後備{}艘", reserve.submarines.max(0))),
            ];
            draw_toolbar_list(&mut self.ui, canvas, anchor, "新建舰队", &entries);
        } else if let Some(id) = self.selected_fleet
            && let Some(fleet) = crate::query::presentation::fleet_orders(&self.world, self.player, id)
            && let Some(anchor) = self.ui.hits.iter().find(|h| h.name == format!("fleet_select_{id}")).map(|h| h.rect)
        {
            let reserve = crate::query::presentation::military_reserves(&self.world, self.player);
            let mut entries: Vec<_> = navy_air_ui::naval_missions()
                .iter()
                .map(|&(code, mission)| {
                    (
                        format!("fleet_mission_{code}"),
                        format!(
                            "{}{}",
                            if fleet.mission == mission { "● " } else { "   " },
                            if mission == crate::sim::NavalMission::Hold {
                                "返最近港待命 [h] · Ctrl+點選／Ctrl+h 原地"
                            } else {
                                navy_air_ui::naval_mission_name(mission)
                            }
                        ),
                    )
                })
                .collect();
            if fleet.mission == crate::sim::NavalMission::Hold {
                entries.push((String::new(), navy_air_ui::fleet_hold_status(fleet.hold.as_ref())));
            }
            entries.extend(naval_policy_ui::fleet_rows(
                &crate::query::naval_policy::panel(&crate::query::RULES, &self.world, self.player),
                id,
                &self.ui.loc,
            ));
            entries.extend([
                ("fleet_target".into(), format!("指定海域 · {}", fleet.target_zone.map_or("未指定".into(), |z| z.to_string()))),
                ("fleet_rebase".into(), "迁移港口（点地图）".into()),
                ("fleet_create_surface".into(), format!("新建水面艦隊 · 後備{}艘", reserve.ships.max(0))),
                ("fleet_create_sub".into(), format!("新建潛艇艦隊 · 後備{}艘", reserve.submarines.max(0))),
                ("fleet_disband".into(), "解散舰队，舰船回到后备".into()),
                ("fleet_close".into(), "关闭任务列表".into()),
            ]);
            if fleet.has_named_fleet {
                let ships = &fleet.ships;
                if fleet.split_ships.is_some() {
                    entries.push(("fleet_split_named".into(), self.ui.loc.text("ENGINE_FLEET_SPLIT")));
                }
                if self.naval_ship_scroll > 0 {
                    entries.push(("fleet_ships_prev".into(), self.ui.loc.text("ENGINE_SHIPS_PREV")));
                }
                if self.naval_ship_scroll + 5 < ships.len() {
                    entries.push(("fleet_ships_next".into(), self.ui.loc.text("ENGINE_SHIPS_NEXT")));
                }
                for s in ships.iter().skip(self.naval_ship_scroll).take(5) {
                    entries.push((
                        format!("fleet_reserve_ship_{}", s.id),
                        self.ui.loc.template(
                            "ENGINE_SHIP_RESERVE",
                            &[("NAME", &s.name), ("HP", &format!("{:.0}", s.hp)), ("MAX", &format!("{:.0}", s.hp_max))],
                        ),
                    ));
                }
            }
            entries.insert(0, ("fleet_refuel_open".into(), "海上補油：選供油港／檢查成本／查看航程".into()));
            if let Some(state) = self.sea_refuel_ui.as_ref().filter(|s| s.fleet == id) {
                let per_page = aoww_types::cast::f32_to_usize(((canvas.height as f32 - 109.0) / 25.0).floor()).clamp(1, 12);
                let rows = match crate::query::client::sea_refuel_panel(
                    &crate::query::RULES,
                    &self.world,
                    self.player,
                    id,
                    state.port,
                    state.fuel,
                ) {
                    Ok(panel) => state.rows(&panel, self.player_ui_actions.busy(), per_page),
                    Err(error) => vec![("searf_close".into(), "關閉補油列表".into()), (String::new(), error)],
                };
                let width = (canvas.width as f32 - 8.0).clamp(1.0, 520.0);
                draw_toolbar_list_width(
                    &mut self.ui,
                    canvas,
                    anchor,
                    &format!("海上補油 · 艦隊 {} (ID {id})", id as u64 + 1),
                    &rows,
                    width,
                );
            } else {
                draw_toolbar_list(
                    &mut self.ui,
                    canvas,
                    anchor,
                    &format!("艦隊 {} · {}艘", id + 1, fleet.capitals + fleet.screens + fleet.submarines),
                    &entries,
                );
            }
        }
    }

    fn draw_naval_yard_popup(&mut self, canvas: &mut Image) {
        if self.naval_yard_open
            && let Some(anchor) = self.ui.hits.iter().find(|h| h.name == "naval_yard_menu").map(|h| h.rect)
        {
            let yard = crate::query::presentation::naval_yard(&crate::query::RULES, &self.world, self.player);
            let port = self.naval_yard_port.or_else(|| yard.ports.first().map(|p| p.0));
            let mut entries = vec![
                (
                    String::new(),
                    format!(
                        "船塢 {} · 上日使用 {} · 當前維修計畫 {} · 上限 {}",
                        yard.dockyards,
                        yard.daily_used,
                        yard.ships.iter().map(|s| s.repair_dockyards).sum::<u32>(),
                        yard.repair_limit
                    ),
                ),
                ("naval_port_next".into(), format!("交付港 {:?} · 點選更換", port)),
                ("naval_repair_less".into(), "維修船塢上限 -1".into()),
                ("naval_repair_more".into(), "維修船塢上限 +1".into()),
                ("naval_ship_clear".into(), format!("建造模式 / 改裝艦艇 {:?}", self.naval_yard_ship)),
            ];
            entries.extend([
                ("naval_work_less".into(), format!("建造/改裝船塢 {} · -1", self.naval_yard_dockyards)),
                ("naval_work_more".into(), "建造/改裝船塢 +1".into()),
            ]);
            let mut rows = Vec::new();
            for (i, d) in yard.designs.iter().enumerate() {
                rows.push((
                    format!("naval_design_{i}"),
                    format!(
                        "{} {} · {:.0} IC · 上限{}船塢",
                        if self.naval_yard_ship.is_some() { "改裝" } else { "建造" },
                        d.name,
                        d.cost,
                        d.max_dockyards
                    ),
                ));
            }
            for q in &yard.work {
                rows.push((
                    String::new(),
                    format!(
                        "#{} {} {:.0}/{:.0} IC · 上日產出船塢 {}/{} · {}",
                        q.id, q.name, q.progress, q.cost, q.allocated, q.dockyards, q.status
                    ),
                ));
                rows.extend(naval_policy_ui::scuttle_rows(
                    &crate::query::naval_policy::panel(&crate::query::RULES, &self.world, self.player),
                    q.id,
                    self.nav_scuttle_confirm,
                    &self.ui.loc,
                ));
                if q.status != "completed" {
                    rows.push((format!("naval_pause_{}", q.id), format!("{} #{}", if q.paused { "恢復" } else { "暫停" }, q.id)));
                    rows.push((format!("naval_cancel_{}", q.id), format!("取消 #{}（已用IC不返還）", q.id)));
                }
            }
            entries.extend(naval_policy_ui::port_rows(
                &crate::query::naval_policy::panel(&crate::query::RULES, &self.world, self.player),
                self.naval_yard_port,
                &self.ui.loc,
            ));
            for s in &yard.ships {
                rows.push((
                    format!("naval_ship_{}", s.id),
                    format!("改裝選擇 #{} {} · {} · {:.0}/{:.0} HP", s.id, s.name, s.hull, s.hp, s.hp_max),
                ));
                if let Some(reason) = &s.support.source_refusal {
                    rows.push((String::new(), format!("支援來源不可用：{reason}")));
                }
                if let Some((org, max)) = s.support.organisation {
                    rows.push((
                        String::new(),
                        format!(
                            "組織度 {:.1}/{:.1} · 支援 {:.0}% / 維修支援 {:.0}% · 來源 {:?}",
                            org,
                            max,
                            s.support.general_ratio * 100.0,
                            s.support.repair_ratio * 100.0,
                            s.support.sources
                        ),
                    ));
                }
                if let Some((crew, needed)) = s.support.crew {
                    rows.push((String::new(), format!("支援船員 {crew}/{needed}")));
                }
                if s.support.general_capacity > 0.0 || s.support.repair_capacity > 0.0 {
                    rows.push((
                        String::new(),
                        format!("支援容量 {:.0} · 維修支援容量 {:.0}", s.support.general_capacity, s.support.repair_capacity),
                    ));
                }
                if s.support.repair_ratio > 0.0
                    && let Some(reason) = &s.support.recovery_refusal
                {
                    rows.push((String::new(), format!("救援不可用：{reason}")));
                }
                rows.push((
                    String::new(),
                    format!(
                        "經驗 {:.1}% · 等級 {}/5 · 訓練上限 {:.0}%",
                        s.experience * 100.0,
                        s.experience_level + 1,
                        s.training_max * 100.0
                    ),
                ));
                rows.push((
                    format!("naval_repair_{}", s.id),
                    format!("{}維修 · {} · {}船塢", if s.repair_paused { "恢復" } else { "暫停" }, s.status, s.repair_dockyards),
                ));
            }
            let start = self.naval_yard_page.min(rows.len().saturating_sub(1));
            entries.extend(rows.into_iter().skip(start).take(9));
            entries.extend([
                ("naval_yard_prev".into(), "上一頁".into()),
                ("naval_yard_next".into(), "下一頁".into()),
                ("naval_yard_menu".into(), "關閉船塢".into()),
            ]);
            draw_toolbar_list_width(&mut self.ui, canvas, anchor, "逐艦建造 / 改裝 / 維修", &entries, 660.0);
        }
    }
}
