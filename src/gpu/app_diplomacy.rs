//! Faction, war, diplomacy, politics and occupation panel controls.
use super::*;
use crate::sim::CountryId;

impl App {
    /// A click in the faction panel: a member's flag shows that country in
    /// the diplomacy panel.
    pub(super) fn click_faction(&mut self, button: &str) -> bool {
        if self.panel.as_deref() != Some(faction_ui::PANEL) {
            return false;
        }
        if button.starts_with("ft_") {
            let view = crate::query::presentation::faction_panel(&crate::query::RULES, &self.world, &self.snap, &self.data, self.player);
            if let Some(action) = view.as_ref().and_then(|v| faction_ui::editor_click(button, &mut self.faction_editor, v)) {
                let command = match action {
                    faction_ui::EditorAction::Changed => None,
                    faction_ui::EditorAction::Commit => {
                        Some(self.faction_editor.commander.ok_or_else(|| "Choose an actual commander".to_owned()).and_then(|commander| {
                            crate::query::government::faction_theater_command(
                                &crate::query::RULES,
                                &self.world,
                                self.player,
                                self.faction_editor.theater,
                                commander,
                                self.faction_editor.members.iter().copied().collect(),
                                self.faction_editor.regions.iter().copied().collect(),
                            )
                        }))
                    }
                    faction_ui::EditorAction::Remove(id) => {
                        Some(crate::query::government::faction_theater_remove_command(&self.world, self.player, id))
                    }
                };
                if let Some(command) = command {
                    match command {
                        Ok(command) => {
                            self.sim.command(command);
                            self.faction_editor.open = false;
                            self.faction_editor.error = None;
                        }
                        Err(error) => {
                            self.faction_editor.error = Some(error.clone());
                            self.notice = Some((error, Instant::now()));
                        }
                    }
                }
                self.overlay_dirty = true;
                return true;
            }
        }
        if button == "leave_faction_button" {
            if !crate::query::presentation::faction_leave_allowed(&self.world, self.player) {
                self.notice = Some(("戰爭期間不能退出陣營".into(), Instant::now()));
            } else {
                self.sim
                    .command(crate::sim::Command::Diplomacy(crate::sim::DiplomacyCommand::LeaveFaction { owner: CountryId(self.player) }));
                self.notice = Some(("已退出陣營".into(), Instant::now()));
            }
            self.overlay_dirty = true;
            return true;
        }
        let Some(country) = faction_ui::click(button) else { return false };
        self.diplo_target = country;
        self.panel = Some(diplomacy_ui::PANEL.into());
        self.overlay_dirty = true;
        true
    }

    /// A click in the war overview: a participant's flag shows that country
    /// in the diplomacy panel.
    pub(super) fn click_war(&mut self, button: &str) -> bool {
        if self.panel.as_deref() != Some(war_ui::PANEL) {
            return false;
        }
        let Some(country) = war_ui::click(button) else { return false };
        self.diplo_target = country;
        self.panel = Some(diplomacy_ui::PANEL.into());
        self.overlay_dirty = true;
        true
    }

    /// A click in the diplomacy panel. Returns whether it was one.
    pub(super) fn click_diplomacy(&mut self, button: &str) -> bool {
        if self.panel.as_deref() != Some(diplomacy_ui::PANEL) {
            return false;
        }
        // Closing one country's details goes back to the list.
        if matches!(button, "close_button" | "close" | "back_button") && self.diplo_target != self.player {
            self.diplo_target = self.player;
            self.overlay_dirty = true;
            return true;
        }
        let Some(action) = diplomacy_ui::click(button) else { return false };
        let (owner, target) = (self.player, self.diplo_target);
        let f = self.snap.diplo.get(target as usize).copied().unwrap_or(0);
        match action {
            diplomacy_ui::Action::Embargo(enabled) => {
                let Some(country) = self.data.countries.get(usize::from(target)) else { return false };
                self.queue_player_ui_action(crate::player::Action::DiplomacyEmbargo { target: country.tag.clone(), enabled });
            }
            diplomacy_ui::Action::ImproveRelations(enabled) => {
                let Some(country) = self.data.countries.get(usize::from(target)) else { return false };
                self.queue_player_ui_action(crate::player::Action::DiplomacyImproveRelations { target: country.tag.clone(), enabled });
            }
            diplomacy_ui::Action::FactionSharing(folder) => {
                let command = crate::query::government::faction_sharing_toggle_command(&self.world, owner, &folder);
                match command {
                    Ok(command) => self.sim.command(command),
                    Err(error) => self.notice = Some((error, Instant::now())),
                }
            }
            diplomacy_ui::Action::FactionTheaterRemove(theater) => {
                match crate::query::government::faction_theater_remove_command(&self.world, owner, theater) {
                    Ok(command) => self.sim.command(command),
                    Err(error) => self.notice = Some((error, Instant::now())),
                }
            }
            diplomacy_ui::Action::BreakNonAggression => {
                match diplomacy_ui::nap_command(
                    crate::query::government::non_aggression_break_permission(&crate::query::RULES, &self.world, owner, target),
                    owner,
                    target,
                ) {
                    Ok(command) => {
                        self.sim.command(command);
                        self.notice = Some((self.ui.loc.text("ENGINE_NAP_QUEUED"), Instant::now()));
                    }
                    Err(reason) => self.notice = Some((diplomacy_ui::nap_refusal(&self.ui.loc, reason), Instant::now())),
                }
            }
            diplomacy_ui::Action::SendVolunteers => {
                let mut divisions = self.selected_units().map(|d| d.id).collect::<Vec<_>>();
                divisions.sort_unstable();
                match crate::query::government::volunteer_send_command(&crate::query::RULES, &self.world, owner, target, divisions) {
                    Ok(command) => {
                        self.sim.command(command);
                        self.notice = Some(("Volunteers queued".into(), Instant::now()));
                    }
                    Err(reason) => self.notice = Some((reason, Instant::now())),
                }
            }
            diplomacy_ui::Action::SendAirVolunteers => {
                match crate::query::government::air_volunteer_candidate(&self.world, owner, target) {
                    Some((wing, _)) => {
                        self.sim.command(crate::sim::Command::Operations(crate::sim::OperationsCommand::SendAirVolunteers {
                            owner: CountryId(owner),
                            target,
                            wing,
                        }));
                        self.notice = Some(("Air volunteers queued".into(), Instant::now()));
                    }
                    None => self.notice = Some(("No air wing can be sent".into(), Instant::now())),
                }
            }
            diplomacy_ui::Action::RecallAirVolunteers => {
                for wing in crate::query::government::air_volunteer_wings(&self.world, owner, target) {
                    self.sim.command(crate::sim::Command::Operations(crate::sim::OperationsCommand::RecallAirVolunteers {
                        owner: CountryId(owner),
                        wing,
                    }));
                }
                self.notice = Some(("Air volunteer recall queued".into(), Instant::now()));
            }
            diplomacy_ui::Action::KickFaction => {
                match crate::query::government::faction_kick_command(&crate::query::RULES, &self.world, owner, target) {
                    Ok(command) => {
                        self.sim.command(command);
                        self.notice = Some(("Faction removal queued".into(), Instant::now()));
                    }
                    Err(reason) => self.notice = Some((reason, Instant::now())),
                }
            }
            diplomacy_ui::Action::RecallVolunteers => {
                self.sim.command(crate::sim::Command::Operations(crate::sim::OperationsCommand::RecallVolunteers {
                    owner: CountryId(owner),
                    target,
                }));
                self.notice = Some(("Volunteer recall queued".into(), Instant::now()));
            }
            diplomacy_ui::Action::Justify if f & crate::sim::diplo::CAN_JUSTIFY != 0 => {
                self.sim.command(crate::sim::Command::Diplomacy(crate::sim::DiplomacyCommand::Justify { owner: CountryId(owner), target }))
            }
            diplomacy_ui::Action::CancelJustify => {
                self.sim.command(crate::sim::Command::Diplomacy(crate::sim::DiplomacyCommand::CancelJustify { owner: CountryId(owner) }))
            }
            diplomacy_ui::Action::Declare if f & crate::sim::diplo::CAN_DECLARE != 0 => self
                .sim
                .command(crate::sim::Command::Diplomacy(crate::sim::DiplomacyCommand::DeclareWar { owner: CountryId(owner), target })),
            diplomacy_ui::Action::Release { puppet } => {
                let command = crate::query::government::release_country_command(&self.world, owner, target, puppet);
                if let Some(command) = command {
                    self.sim.command(command);
                    self.notice = Some((if puppet { "已釋放為傀儡國" } else { "已釋放為獨立國家" }.into(), Instant::now()));
                } else {
                    self.notice = Some(("沒有可釋放的州".into(), Instant::now()));
                }
            }
            diplomacy_ui::Action::Guarantee => {
                if let Some((command, enabled)) = crate::query::government::guarantee_command(&self.world, owner, target) {
                    self.sim.command(command);
                    self.notice = Some((if enabled { "已提出獨立保障" } else { "已撤銷獨立保障" }.into(), Instant::now()));
                } else {
                    self.notice = Some(("需要 25 政治點數".into(), Instant::now()));
                }
            }
            diplomacy_ui::Action::CallAlly => {
                if let Some(command) = crate::query::government::call_ally_command(&crate::query::RULES, &self.world, owner, target) {
                    self.sim.command(command);
                    self.notice = Some(("已召集盟友參戰".into(), Instant::now()));
                }
            }
            diplomacy_ui::Action::Request(kind) => {
                if let Some(command) =
                    crate::query::government::diplomatic_request_command(&crate::query::RULES, &self.world, owner, target, kind)
                {
                    self.sim.command(command);
                    self.notice = Some(("外交請求已送出".into(), Instant::now()));
                } else {
                    self.notice = Some(("目前無法送出該外交請求".into(), Instant::now()));
                }
            }
            diplomacy_ui::Action::LendLease => {
                if let Some(command) = crate::query::government::lend_lease_command(&self.world, owner, target) {
                    self.sim.command(command);
                    self.notice = Some(("已發出租借：按庫存比例定期交付陸軍裝備".into(), Instant::now()));
                } else {
                    self.notice = Some(("目前無法租借（對方須在交戰，且我方有庫存裝備）".into(), Instant::now()));
                }
            }
            diplomacy_ui::Action::CancelLendLease => {
                self.sim.command(crate::sim::Command::Diplomacy(crate::sim::DiplomacyCommand::CancelLendLease {
                    owner: CountryId(owner),
                    target,
                }));
                self.notice = Some(("已停止租借".into(), Instant::now()));
            }
            diplomacy_ui::Action::MissileLendLease { model, amount, monthly, percent, daily } => {
                match crate::query::government::missile_lend_lease_command(
                    &crate::query::RULES,
                    &self.world,
                    owner,
                    target,
                    model,
                    amount,
                    monthly,
                    percent,
                    daily,
                ) {
                    Ok(command) => {
                        self.sim.command(command);
                        self.notice = Some(("已提交導彈租借請求，等待合約更新".into(), Instant::now()));
                    }
                    Err(reason) => self.notice = Some((reason, Instant::now())),
                }
            }
            diplomacy_ui::Action::RecallAttache => {
                self.sim.command(crate::sim::Command::Diplomacy(crate::sim::DiplomacyCommand::RecallAttache {
                    owner: CountryId(owner),
                    target,
                }));
                self.notice = Some(("已召回軍事顧問".into(), Instant::now()));
            }
            diplomacy_ui::Action::Respond { accept } => {
                if let Some(command) = crate::query::government::diplomatic_response_command(&self.world, owner, target, accept) {
                    self.sim.command(command);
                    self.notice = Some((if accept { "已接受外交請求" } else { "已拒絕外交請求" }.into(), Instant::now()));
                }
            }
            diplomacy_ui::Action::Incoming => self.notice = Some(("請選擇接受或拒絕這項請求".into(), Instant::now())),
            diplomacy_ui::Action::Justify => {
                self.notice = Some(("现在不能正当化战争目标（需要50政治点数，且没有进行中的正当化）".into(), Instant::now()))
            }
            diplomacy_ui::Action::Declare => self.notice = Some(("没有对这个国家的战争目标".into(), Instant::now())),
            diplomacy_ui::Action::Show(c) => {
                self.diplo_target = c;
                self.diplomacy.action_scroll = 0;
            }
        }
        self.overlay_dirty = true;
        true
    }

    /// A click in the world-tension window. Returns whether it was one.
    pub(super) fn click_tension(&mut self, button: &str) -> bool {
        if self.panel.as_deref() != Some(tension_ui::PANEL) {
            return false;
        }
        let Some(action) = tension_ui::click(button) else { return false };
        match action {
            tension_ui::Action::Sort(key) => self.tension.sort_by(key),
            tension_ui::Action::ShowWars => {
                // The engine draws the wars in its own window; go there.
                self.panel = Some(war_ui::PANEL.into());
                self.notice = Some(("当前战争见战争概览窗口".into(), Instant::now()));
            }
        }
        self.overlay_dirty = true;
        true
    }

    /// A click in the politics panel or its law picker. Returns whether it was one.
    pub(super) fn click_politics(&mut self, button: &str) -> bool {
        if self.panel.as_deref() != Some(politics_ui::PANEL) {
            return false;
        }
        if politics_ui::UNSUPPORTED.contains(&button) {
            if button == "manage_occupied_button" {
                self.panel = Some(occupation_ui::PANEL.into());
            } else {
                self.notice = Some(("该功能尚未实现".into(), Instant::now()));
            }
            self.overlay_dirty = true;
            return true;
        }
        let Some(action) = politics_ui::click(button, &self.politics) else { return false };
        match action {
            politics_ui::Action::ToggleSubjects => {
                self.politics.subjects_open = !self.politics.subjects_open;
                self.politics.subject_scroll = 0;
                if self.politics.subjects_open {
                    self.politics.picker = None;
                    self.politics.advisor_picker = None;
                    self.politics.exiles_open = false;
                }
            }
            politics_ui::Action::ToggleExiles => {
                self.politics.exiles_open = !self.politics.exiles_open;
                self.politics.exile_scroll = 0;
                if self.politics.exiles_open {
                    self.politics.picker = None;
                    self.politics.advisor_picker = None;
                    self.politics.subjects_open = false;
                }
            }
            politics_ui::Action::ExilesBackground => {}
            politics_ui::Action::ExileAirPicker(country) => {
                self.politics.exile_air_picker = country;
                self.politics.exile_air_page = 0;
            }
            politics_ui::Action::ExileAirPage(next) => {
                let choices = self
                    .politics
                    .exile_air_picker
                    .map(|c| {
                        crate::query::government::exile_air_recruitment_choices(&crate::query::RULES, &self.world, self.player, c).len()
                    })
                    .unwrap_or(0);
                self.politics.exile_air_page = if next {
                    (self.politics.exile_air_page + 1).min(choices.saturating_sub(1) / 9)
                } else {
                    self.politics.exile_air_page.saturating_sub(1)
                };
            }
            politics_ui::Action::RecruitExileAir { country, choice } => {
                if let Some(selected) =
                    crate::query::government::exile_air_recruitment_choices(&crate::query::RULES, &self.world, self.player, country)
                        .get(choice)
                {
                    match crate::query::government::exile_air_command(
                        &crate::query::RULES,
                        &self.world,
                        self.player,
                        country,
                        selected.base_state,
                        selected.wing_type,
                        selected.count,
                    ) {
                        Ok(command) => {
                            self.sim.command(command);
                            self.politics.exile_air_picker = None;
                        }
                        Err(error) => self.notice = Some((error, Instant::now())),
                    }
                }
            }
            politics_ui::Action::EquipExile(exile) => {
                if self.politics.exiles_open {
                    let name = country_name(&self.ui.loc, &self.world, exile);
                    match crate::query::government::equip_exile_check(&crate::query::RULES, &self.world, self.player, exile) {
                        Ok(()) => {
                            self.sim.command(crate::sim::Command::Diplomacy(crate::sim::DiplomacyCommand::EquipExile {
                                owner: CountryId(self.player),
                                exile: CountryId(exile),
                            }));
                            self.notice_loc("NOTICE_EXILE_EQUIPPED", &[("NAME", name.as_str())]);
                        }
                        Err(crate::sim::EquipExileError::NotHosted) => {
                            self.notice = Some((self.ui.loc.text("NOTICE_EXILE_NOT_HOSTED"), Instant::now()))
                        }
                        Err(crate::sim::EquipExileError::Legitimacy) => {
                            self.notice_loc("NOTICE_EXILE_EQUIP_LEGITIMACY", &[("NAME", name.as_str())])
                        }
                        Err(crate::sim::EquipExileError::NothingNeeded) => {
                            self.notice_loc("NOTICE_EXILE_EQUIP_NONE", &[("NAME", name.as_str())])
                        }
                    }
                }
            }
            politics_ui::Action::ReinstateExile(exile) => {
                if self.politics.exiles_open {
                    let (check, host) = crate::query::government::reinstate_exile_check(&self.world, self.player, exile);
                    match check {
                        Ok(()) => {
                            self.sim.command(crate::sim::Command::Diplomacy(crate::sim::DiplomacyCommand::ReinstateExile {
                                owner: CountryId(self.player),
                                exile: CountryId(exile),
                            }));
                            let name = country_name(&self.ui.loc, &self.world, exile);
                            self.notice_loc("NOTICE_EXILE_REINSTATED", &[("NAME", name.as_str())]);
                        }
                        Err(crate::sim::ReinstateExileError::Capitulated) => {
                            let name = country_name(&self.ui.loc, &self.world, exile);
                            let text = self.ui.loc.template("GIE_REINSTATE_DISABLED_CAPITULATED", &[("NAMEADJ", name.as_str())]);
                            self.notice = Some((text, Instant::now()));
                        }
                        Err(crate::sim::ReinstateExileError::NotHosted) => match host.filter(|_| exile == self.player) {
                            Some(host) => {
                                let host = country_name(&self.ui.loc, &self.world, host);
                                self.notice_loc("NOTICE_EXILE_NOT_HOST", &[("HOST", host.as_str())]);
                            }
                            None => self.notice = Some((self.ui.loc.text("NOTICE_EXILE_NOT_HOSTED"), Instant::now())),
                        },
                    }
                }
            }
            politics_ui::Action::ShowSubject(country) => {
                if self.politics.subjects_open && crate::query::government::is_subject(&self.world, self.player, country) {
                    self.diplo_target = country;
                    self.panel = Some(diplomacy_ui::PANEL.into());
                    self.politics.subjects_open = false;
                    self.diplomacy.action_scroll = 0;
                }
            }
            politics_ui::Action::ChangeSubjectAutonomy { country, increase } => {
                if !self.politics.subjects_open {
                    self.notice = Some((self.ui.loc.text("NOTICE_AUTONOMY_NOT_SUBJECT"), Instant::now()));
                } else {
                    // The core query checks the live subject scope without copying the world.
                    match crate::query::government::subject_autonomy_change(
                        &crate::query::RULES,
                        &self.world,
                        self.player,
                        country,
                        increase,
                    ) {
                        Ok((tier, cost)) => {
                            self.sim.command(crate::sim::Command::Diplomacy(crate::sim::DiplomacyCommand::ChangeSubjectAutonomy {
                                owner: CountryId(self.player),
                                subject: CountryId(country),
                                increase,
                            }));
                            let tier = self.ui.loc.resolve(&tier);
                            self.notice_loc(
                                "NOTICE_AUTONOMY_QUEUED",
                                &[("TIER", tier.as_str()), ("COST", &format!("{:.1}", cost as f64 / 100.0))],
                            );
                        }
                        Err(crate::sim::AutonomyChangeError::NotSubject) => {
                            self.notice = Some((self.ui.loc.text("NOTICE_AUTONOMY_NOT_SUBJECT"), Instant::now()));
                        }
                        Err(crate::sim::AutonomyChangeError::NoAdjacentTier) => {
                            self.notice = Some((self.ui.loc.text("NOTICE_AUTONOMY_NO_TIER"), Instant::now()));
                        }
                        Err(crate::sim::AutonomyChangeError::ScriptCondition) => {
                            self.notice = Some((self.ui.loc.text("NOTICE_AUTONOMY_CONDITION"), Instant::now()));
                        }
                        Err(crate::sim::AutonomyChangeError::FreedomScore) => {
                            self.notice = Some((self.ui.loc.text("NOTICE_AUTONOMY_SCORE"), Instant::now()));
                        }
                        Err(crate::sim::AutonomyChangeError::Cooldown(days)) => {
                            self.notice_loc("NOTICE_AUTONOMY_COOLDOWN", &[("DAYS", &days.to_string())]);
                        }
                        Err(crate::sim::AutonomyChangeError::PoliticalPower { required, available }) => {
                            self.notice_loc(
                                "NOTICE_AUTONOMY_PP",
                                &[
                                    ("NEED", &format!("{:.1}", required as f64 / 100.0)),
                                    ("HAVE", &format!("{:.1}", available as f64 / 100.0)),
                                ],
                            );
                        }
                    }
                }
            }
            politics_ui::Action::SubjectsBackground => {}
            politics_ui::Action::Picker(g) => {
                self.politics.picker = g;
                self.politics.advisor_picker = None;
            }
            politics_ui::Action::AdvisorPicker(seat) => {
                self.politics.advisor_picker = seat;
                self.politics.advisor_scroll = 0;
                self.politics.picker = None;
            }
            politics_ui::Action::HireAdvisor { character, advisor, seat } => {
                let offered = self.politics.advisor_picker == Some(seat)
                    && crate::query::government::advisor_offered(&self.snap, character, advisor, seat);
                if !offered {
                    self.notice = Some((self.ui.loc.text("当前顾问不可任命"), Instant::now()));
                } else if let Some(reason) =
                    crate::query::government::advisor_error(&crate::query::RULES, &self.world, self.player, character, advisor, seat)
                {
                    let message = match reason {
                        "not enough political power" => "政治點數不足",
                        "advisor requirements are not met" => "顧問任命條件尚未滿足",
                        "character already holds an advisor office" => "此人物已任職其他顧問席位",
                        _ => "目前無法任命這名顧問",
                    };
                    self.notice = Some((message.into(), Instant::now()));
                } else {
                    self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::SetAdvisor {
                        owner: CountryId(self.player),
                        character,
                        advisor,
                        seat,
                    }));
                    self.notice = Some(("已提交顧問任命".into(), Instant::now()));
                }
                self.politics.advisor_picker = None;
            }
            politics_ui::Action::SetLaw(idea) => {
                let (ok, current) = crate::query::government::law_selection(&self.snap, self.player, &idea);
                if ok && !current {
                    self.sim
                        .command(crate::sim::Command::Country(crate::sim::CountryCommand::SetLaw { owner: CountryId(self.player), idea }));
                    self.politics.picker = None;
                } else if !current {
                    self.notice = Some(("现在不能采用这项法案".into(), Instant::now()));
                }
            }
        }
        self.overlay_dirty = true;
        true
    }

    pub(super) fn occupation_notice(&self, chinese: &str, english: &str) -> String {
        (if self.ui.loc.language.contains("chinese") { chinese } else { english }).to_owned()
    }

    pub(super) fn submit_occupation(&mut self, command: crate::sim::Command, pending: occupation_ui::Pending) {
        if self.occupation_pending.is_some() {
            self.notice = Some((self.occupation_notice("請等待上一項命令的結果", "Wait for the previous order's result"), Instant::now()));
            return;
        }
        self.sim.command(command);
        let barrier = self.sim.barrier();
        self.occupation_pending = Some((pending, barrier));
        self.notice = Some((
            self.occupation_notice("命令已提交，等待模擬確認", "Order submitted; waiting for simulation confirmation"),
            Instant::now(),
        ));
        self.overlay_dirty = true;
    }

    pub(super) fn refresh_occupation_pending(&mut self) {
        if self.screen != frontend::Screen::Game {
            self.occupation_pending = None;
            return;
        }
        let Some((pending, ticket)) = self.occupation_pending else { return };
        let world = {
            let published = self.sim.published.lock().unwrap_or_else(|e| e.into_inner());
            if published.completed_ticket < ticket {
                return;
            }
            Arc::clone(&published.world)
        };
        self.occupation_pending = None;
        let state = match pending {
            occupation_ui::Pending::Repairs { province, .. } => {
                crate::query::state_details::state_live_details(&crate::query::RULES, &world, self.player, province)
            }
            _ => None,
        };
        let options = match pending {
            occupation_ui::Pending::Law { target, .. } => {
                crate::query::state_details::occupation_options(&crate::query::RULES, &world, self.player, target)
            }
            occupation_ui::Pending::Template { .. } => {
                crate::query::state_details::occupation_options(&crate::query::RULES, &world, self.player, None)
            }
            _ => None,
        };
        let applied = occupation_ui::pending_complete(pending, state.as_ref(), options.as_ref());
        let message = if applied {
            match pending {
                occupation_ui::Pending::Repairs { .. } => {
                    self.occupation_notice("本州修復佇列已更新", "This state's repair queue has updated")
                }
                occupation_ui::Pending::Law { .. } => self.occupation_notice("佔領法已更新", "Occupation law has updated"),
                occupation_ui::Pending::Template { .. } => {
                    self.occupation_notice("全國駐軍編制已更新", "Country garrison template has updated")
                }
            }
        } else {
            self.occupation_notice("無法確認命令結果，請更新當前面板", "Unable to confirm the order; refresh this panel")
        };
        self.notice = Some((message, Instant::now()));
        self.overlay_dirty = true;
    }

    pub(super) fn click_occupation(&mut self, button: &str) -> bool {
        let state_panel = self.panel.as_deref() == Some(state_ui::PANEL);
        let occupation_panel = self.panel.as_deref() == Some(occupation_ui::PANEL);
        if !state_panel && !occupation_panel {
            return false;
        }
        if state_panel && button == "state_details_background" {
            return true;
        }
        if state_panel && matches!(button, "state_buildings_prev" | "state_buildings_next") {
            let count =
                crate::query::state_details::state_live_details(&crate::query::RULES, &self.world, self.player, self.state_view_prov)
                    .and_then(|s| s.buildings)
                    .map_or(1, |rows| rows.len().div_ceil(state_ui::BUILDING_PAGE_SIZE).max(1));
            self.state_detail_page = if button == "state_buildings_prev" {
                self.state_detail_page.saturating_sub(1)
            } else {
                self.state_detail_page.saturating_add(1).min(count - 1)
            };
        } else if state_panel && matches!(button, "state_convert_to_mil" | "state_convert_to_civ") {
            if let Some(view) =
                crate::query::state_details::state_live_details(&crate::query::RULES, &self.world, self.player, self.state_view_prov)
            {
                self.queue_player_ui_action(crate::player::Action::FactoryConvert {
                    state: view.id,
                    to_military: button == "state_convert_to_mil",
                    count: 1,
                });
            } else {
                self.notice = Some((self.occupation_notice("當前州不可用", "Current state unavailable"), Instant::now()));
            }
        } else if state_panel && button == "state_repair" {
            if let Some(view) =
                crate::query::state_details::state_live_details(&crate::query::RULES, &self.world, self.player, self.state_view_prov)
            {
                if let Some(command) = crate::query::state_details::state_repair_command(&view, self.player) {
                    let rows = view.buildings.as_deref().unwrap_or(&[]);
                    self.submit_occupation(
                        command,
                        occupation_ui::Pending::Repairs {
                            province: view.province,
                            queued_before: rows.iter().map(|r| r.queued_repairs).sum(),
                            damage_before: rows.iter().map(|r| r.damaged_thousandths).sum(),
                        },
                    );
                } else {
                    let reason = view.repair_error.as_deref().unwrap_or("repair unavailable");
                    self.notice =
                        Some((format!("{}: {reason}", self.occupation_notice("無法修復本州", "Cannot repair this state")), Instant::now()));
                }
            } else {
                self.notice = Some((self.occupation_notice("當前州不可用", "Current state unavailable"), Instant::now()));
            }
        } else if occupation_panel && button == "resistance_tab_button" {
            self.occupation_tab = occupation_ui::Tab::Resistance;
        } else if occupation_panel && button == "compliance_tab_button" {
            self.occupation_tab = occupation_ui::Tab::Compliance;
        } else if (occupation_panel && button == "garrison_template_button") || (state_panel && button == "state_garrison_template") {
            let eligible = !state_panel
                || crate::query::state_details::state_live_details(&crate::query::RULES, &self.world, self.player, self.state_view_prov)
                    .is_some_and(|s| s.occupation.is_some());
            if eligible && crate::query::state_details::occupation_options(&crate::query::RULES, &self.world, self.player, None).is_some() {
                let picker = occupation_ui::Picker::Template;
                self.occupation_picker = (self.occupation_picker != Some(picker)).then_some(picker);
                self.occupation_picker_page = 0;
            } else {
                self.notice = Some((self.occupation_notice("駐軍選擇當前不可用", "Garrison choices unavailable"), Instant::now()));
            }
        } else if occupation_panel && button == "select_law_button" {
            let picker = occupation_ui::Picker::Default;
            self.occupation_picker = (self.occupation_picker != Some(picker)).then_some(picker);
            self.occupation_picker_page = 0;
        } else if let Some(country) =
            (if state_panel { button.strip_prefix("state_occupation_law_") } else { button.strip_prefix("occupation_select_") })
                .and_then(|s| s.parse::<u16>().ok())
        {
            let eligible = !state_panel
                || crate::query::state_details::state_live_details(&crate::query::RULES, &self.world, self.player, self.state_view_prov)
                    .is_some_and(|s| s.occupation.is_some_and(|o| o.country == country));
            if eligible
                && crate::query::state_details::occupation_options(&crate::query::RULES, &self.world, self.player, Some(country)).is_some()
            {
                let picker = occupation_ui::Picker::Country(country);
                self.occupation_picker = (self.occupation_picker != Some(picker)).then_some(picker);
                self.occupation_picker_page = 0;
            } else {
                self.notice = Some((self.occupation_notice("佔領法選擇當前不可用", "Occupation law choices unavailable"), Instant::now()));
            }
        } else if button == "occupation_picker_close" {
            self.occupation_picker = None;
        } else if button == "occupation_picker_background" {
            return true;
        } else if matches!(button, "occupation_picker_prev" | "occupation_picker_next") {
            if let Some(picker) = self.occupation_picker
                && let Some(options) =
                    crate::query::state_details::occupation_options(&crate::query::RULES, &self.world, self.player, picker.target())
            {
                let pages = occupation_ui::picker_page_count(picker, &options);
                self.occupation_picker_page = if button == "occupation_picker_prev" {
                    self.occupation_picker_page.saturating_sub(1)
                } else {
                    self.occupation_picker_page.saturating_add(1).min(pages - 1)
                };
            }
        } else if button.starts_with("occupation_law_") || button.starts_with("occupation_template_") {
            let Some(picker) = self.occupation_picker else { return true };
            let options = crate::query::state_details::occupation_options(&crate::query::RULES, &self.world, self.player, picker.target());
            let dispatch = options.as_ref().and_then(|options| {
                if picker == occupation_ui::Picker::Template {
                    let index = button.strip_prefix("occupation_template_")?.parse::<u8>().ok()?;
                    let choice = options.templates.iter().find(|t| t.index == index && t.error.is_none())?;
                    let command = crate::query::state_details::garrison_command(options, self.player, index)?;
                    Some((command, occupation_ui::Pending::Template { index, template_id: choice.template_id }))
                } else {
                    let law = button.strip_prefix("occupation_law_")?.parse::<u16>().ok()?;
                    let command = crate::query::state_details::law_command(options, self.player, law)?;
                    Some((command, occupation_ui::Pending::Law { target: picker.target(), law }))
                }
            });
            self.occupation_picker = None;
            if let Some((command, pending)) = dispatch {
                self.submit_occupation(command, pending);
            } else {
                self.notice = Some((
                    self.occupation_notice("此項目已不可用，請重新選擇", "Choice is no longer available; reopen the picker"),
                    Instant::now(),
                ));
            }
        } else {
            return false;
        }
        self.overlay_dirty = true;
        true
    }
}
