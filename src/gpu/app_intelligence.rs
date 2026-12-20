//! Officer, intelligence and doctrine panel controls.
use super::*;
use crate::sim::CountryId;

impl App {
    /// A click in the officer corps: open or close an office's candidate
    /// list, or appoint a character. Returns whether it was one.
    pub(super) fn click_officer(&mut self, button: &str) -> bool {
        if self.panel.as_deref() != Some(officer_ui::PANEL) {
            return false;
        }
        let Some(action) = officer_ui::click(button) else { return false };
        match action {
            officer_ui::Action::SpiritSlot(slot) => {
                if slot < crate::sim::MILITARY_SPIRIT_SLOTS.len() {
                    self.officers.spirit_slot = Some(slot);
                    self.officers.spirit_page = 0;
                    self.officers.picker = None;
                }
            }
            officer_ui::Action::SpiritPage(down) => {
                let count = self.officers.spirit_slot.and_then(|i| crate::sim::MILITARY_SPIRIT_SLOTS.get(i)).map_or(0, |&(cat, _)| {
                    crate::query::government::military_spirits(&crate::query::RULES, &self.world, self.player)
                        .iter()
                        .filter(|r| r.category == cat)
                        .count()
                });
                self.officers.spirit_page = if down {
                    (self.officers.spirit_page + 1).min(count.saturating_sub(1) / 4)
                } else {
                    self.officers.spirit_page.saturating_sub(1)
                };
            }
            officer_ui::Action::SpiritChoose(idea) => self.queue_player_ui_action(crate::player::Action::MilitarySpiritSet { idea }),
            officer_ui::Action::Toggle { slot, seat } => {
                self.officers.spirit_slot = None;
                self.officers.picker = if self.officers.picker == Some((slot, seat)) { None } else { Some((slot, seat)) };
                self.officers.scroll = 0;
            }
            officer_ui::Action::CycleTactic => {
                if let Some(tactic) = crate::query::government::next_preferred_tactic(&crate::query::RULES, &self.world, self.player) {
                    self.queue_player_ui_action(crate::player::Action::PreferredTacticSet { tactic });
                }
            }
            officer_ui::Action::RecruitLeader => self.queue_player_ui_action(crate::player::Action::ArmyLeaderRecruit),
            officer_ui::Action::RecruitNavyLeader => self.queue_player_ui_action(crate::player::Action::NavyLeaderRecruit),
            officer_ui::Action::OpenArmy => self.panel = Some(army_ui::PANEL.into()),
            officer_ui::Action::OpenNavy => self.panel = Some(navy_air_ui::NAVY_PANEL.into()),
            officer_ui::Action::OpenDoctrine(folder) => {
                self.doctrine_folder = folder;
                self.doctrine_bank_page = 0;
                self.doctrine_sub_page = 0;
                self.doctrine_picker = false;
                self.officers.picker = None;
                self.panel = Some(doctrine_ui::PANEL.into());
            }
            officer_ui::Action::Hire { character, advisor, seat } => {
                let offered = self.officers.picker.is_some_and(|(slot, selected_seat)| {
                    selected_seat == seat
                        && self.snap.advisor_slots.get(slot).is_some_and(|(name, _, candidates)| {
                            seat < crate::characters::CharacterData::seat_count(name) && candidates.contains(&(character, advisor))
                        })
                });
                if !offered {
                    self.notice = Some((self.ui.loc.text("当前顾问不可任命"), Instant::now()));
                } else if let Some(reason) =
                    crate::query::government::advisor_error(&crate::query::RULES, &self.world, self.player, character, advisor, seat)
                {
                    let message = match reason {
                        "not enough political power" => "政治点数不足",
                        "advisor requirements are not met" => "不滿足顧問任命條件",
                        "character already holds an advisor office" => "該角色已擔任顧問",
                        _ => "当前顾问不可任命",
                    };
                    self.notice = Some((self.ui.loc.text(message), Instant::now()));
                } else {
                    self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::SetAdvisor {
                        owner: CountryId(self.player),
                        character,
                        advisor,
                        seat,
                    }));
                }
                self.officers.picker = None;
            }
        }
        self.overlay_dirty = true;
        true
    }

    pub(super) fn click_intelligence(&mut self, button: &str) -> bool {
        // The map's native control works with any current panel.
        if button == "button_allied_plans" {
            self.queue_player_ui_action(crate::player::Action::AlliedPlansVisible {
                enabled: !crate::query::government::allied_plans_visible(&self.world, self.player),
            });
            self.overlay_dirty = true;
            return true;
        }
        if self.panel.as_deref() != Some(intelligence_ui::PANEL) {
            return false;
        }
        if let Some(slot) = button.strip_prefix("intel_mission_open_").and_then(|s| s.parse().ok()) {
            self.operative_mission_ui = Some(operative_missions_ui::OperativeMissionUi::open(
                slot,
                self.intelligence_ui.target,
                &crate::query::operative_missions::OperativeMissionQueries::new(&self.world, self.player),
            ));
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.operative_mission_ui.as_mut() {
            if button == "intel_mission_close" {
                self.operative_mission_ui = None;
            } else {
                match state.click(button, &crate::query::operative_missions::OperativeMissionQueries::new(&self.world, self.player)) {
                    Ok(Some(command)) => {
                        self.sim.command(command);
                        self.operative_mission_ui = None;
                    }
                    Ok(None) => {}
                    Err(reason) => self.notice = Some((self.ui.loc.text(operative_missions_ui::error_key(&reason)), Instant::now())),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        let Some(action) = intelligence_ui::click(button) else { return false };
        use crate::sim::Command;
        match action {
            intelligence_ui::Action::Coordination => {
                self.intelligence_ui.coordination = true;
                self.intelligence_ui.detail = None;
            }
            intelligence_ui::Action::CoordinationClose => self.intelligence_ui.coordination = false,
            intelligence_ui::Action::EmblemsPage(down) => {
                let count = crate::query::government::agency_emblems(&self.world).len();
                let page = &mut self.intelligence_ui.emblem_page;
                *page = if down { page.saturating_add(1).min(count.saturating_sub(1) / 4) } else { page.saturating_sub(1) };
            }
            intelligence_ui::Action::SpymastersPage(down) => {
                let count = crate::query::government::intelligence_coordination(&self.world, self.player).candidates.len();
                let page = &mut self.intelligence_ui.spymaster_page;
                *page = if down { page.saturating_add(1).min(count.saturating_sub(1) / 3) } else { page.saturating_sub(1) };
            }
            intelligence_ui::Action::Emblem(index) => {
                if let Some(picture) = crate::query::government::agency_emblems(&self.world).get(index).cloned() {
                    self.queue_player_ui_action(crate::player::Action::AgencyEmblemSet { picture });
                } else {
                    self.notice = Some((self.ui.loc.text("ENGINE_EMBLEM_STALE"), Instant::now()));
                }
            }
            intelligence_ui::Action::Spymaster(country) => {
                if let Some(country) = crate::query::government::country_tag(&self.world, country) {
                    self.queue_player_ui_action(crate::player::Action::SpymasterSet { country });
                } else {
                    self.notice = Some((self.ui.loc.text("ENGINE_SPYMASTER_STALE"), Instant::now()));
                }
            }
            intelligence_ui::Action::SharePlans => self.queue_player_ui_action(crate::player::Action::PlanSharingSet {
                enabled: !crate::query::government::plans_shared(&self.world, self.player),
            }),
            intelligence_ui::Action::ShowAlliedPlans => self.queue_player_ui_action(crate::player::Action::AlliedPlansVisible {
                enabled: !crate::query::government::allied_plans_visible(&self.world, self.player),
            }),
            intelligence_ui::Action::Tab(crypto) => {
                self.intelligence_ui.detail = None;
                self.intelligence_ui.crypto = crypto;
                self.intelligence_ui.recon = false;
                self.intelligence_ui.networks = false;
                self.intelligence_ui.choosing_target = false;
            }
            intelligence_ui::Action::Recon => {
                self.intelligence_ui.detail = None;
                self.intelligence_ui.recon = true;
                self.intelligence_ui.crypto = false;
                self.intelligence_ui.networks = false;
            }
            intelligence_ui::Action::Networks => {
                self.intelligence_ui.detail = None;
                self.intelligence_ui.networks = true;
                self.intelligence_ui.crypto = false;
                self.intelligence_ui.recon = false;
            }
            intelligence_ui::Action::Retire(slot) => {
                match crate::query::government::operative_retire_command(&self.world, self.player, slot) {
                    Ok(command) => {
                        self.sim.command(command);
                        self.intelligence_ui.detail = None;
                    }
                    Err(reason) => self.notice = Some((reason, Instant::now())),
                }
            }
            intelligence_ui::Action::OperativesScroll(down) => {
                let scroll = &mut self.intelligence_ui.operative_scroll;
                *scroll = if down { scroll.saturating_add(3) } else { scroll.saturating_sub(3) };
            }
            intelligence_ui::Action::InspectOperative(slot) => {
                self.intelligence_ui.detail = Some(intelligence_ui::Detail::Operative(slot));
                self.intelligence_ui.detail_scroll = 0;
            }
            intelligence_ui::Action::InspectCandidate(candidate) => {
                self.intelligence_ui.detail = Some(intelligence_ui::Detail::Candidate(candidate));
                self.intelligence_ui.detail_scroll = 0;
            }
            intelligence_ui::Action::InspectOperation(operation) => {
                self.intelligence_ui.detail = Some(intelligence_ui::Detail::Operation(operation));
                self.intelligence_ui.detail_scroll = 0;
            }
            intelligence_ui::Action::InspectCountry => {
                if self.intelligence_ui.target.is_some() {
                    self.intelligence_ui.detail = Some(intelligence_ui::Detail::Country);
                    self.intelligence_ui.detail_scroll = 0;
                }
            }
            intelligence_ui::Action::InspectResearch(category) => {
                if category < 4 && self.intelligence_ui.target.is_some() {
                    self.intelligence_ui.detail = Some(intelligence_ui::Detail::Research(category));
                    self.intelligence_ui.detail_scroll = 0;
                }
            }
            intelligence_ui::Action::CloseDetails => self.intelligence_ui.detail = None,
            intelligence_ui::Action::DetailsScroll(down) => {
                let scroll = &mut self.intelligence_ui.detail_scroll;
                *scroll = if down { scroll.saturating_add(1) } else { scroll.saturating_sub(1) };
            }
            intelligence_ui::Action::ReconScroll(down) => {
                let count = crate::query::government::air_recon_rows(&crate::query::RULES, &self.world, self.player).len();
                let scroll = &mut self.intelligence_ui.recon_scroll;
                *scroll = if down { scroll.saturating_add(6).min(count.saturating_sub(1) / 6 * 6) } else { scroll.saturating_sub(6) };
            }
            intelligence_ui::Action::TargetsPage(down) => {
                let last = crate::query::government::intelligence_target_last_page(&self.world, self.player);
                let page = &mut self.intelligence_ui.target_page;
                *page = if down { page.saturating_add(1).min(last) } else { page.saturating_sub(1) };
            }
            intelligence_ui::Action::Cipher(action) => {
                if let Some(target) = self.intelligence_ui.target {
                    if crate::query::government::cipher_command_allowed(&self.world, self.player, target, action) {
                        self.sim.command(Command::Intelligence(crate::sim::IntelligenceCommand::Cipher {
                            owner: CountryId(self.player),
                            target,
                            action,
                        }));
                        self.notice = Some((self.ui.loc.text("ENGINE_CRYPTO_ORDERED"), Instant::now()));
                    } else {
                        self.notice = Some((self.ui.loc.text("ENGINE_CRYPTO_DENIED"), Instant::now()));
                    }
                }
            }
            intelligence_ui::Action::Upgrade(upgrade) => {
                self.sim.command(Command::Intelligence(crate::sim::IntelligenceCommand::UpgradeAgency {
                    owner: CountryId(self.player),
                    upgrade,
                }));
            }
            intelligence_ui::Action::Create => {
                if crate::query::government::agency_absent(&self.snap, self.player) {
                    self.sim
                        .command(Command::Intelligence(crate::sim::IntelligenceCommand::CreateAgency { owner: CountryId(self.player) }));
                    self.notice = Some(("已開始建設情報機構，約需 30 天".into(), Instant::now()));
                } else {
                    self.notice = Some(("情報機構已建立或正在建設".into(), Instant::now()));
                }
            }
            intelligence_ui::Action::CancelCreation => {
                self.sim.command(Command::Intelligence(crate::sim::IntelligenceCommand::CancelAgencyCreation {
                    owner: CountryId(self.player),
                }));
                self.notice = Some(("已取消情報機構建設，民用工廠將釋放".into(), Instant::now()));
            }
            intelligence_ui::Action::CancelUpgrade => {
                self.sim
                    .command(Command::Intelligence(crate::sim::IntelligenceCommand::CancelAgencyUpgrade { owner: CountryId(self.player) }));
                self.notice = Some(("已取消情報機構升級，民用工廠將釋放".into(), Instant::now()));
            }
            intelligence_ui::Action::Hire(candidate) => {
                match crate::query::government::operative_hire_command(&crate::query::RULES, &self.world, self.player, candidate) {
                    Ok(command) => {
                        let name = crate::query::government::candidate_name(&self.world, self.player, candidate);
                        self.sim.command(command);
                        self.notice = Some((
                            format!("已提交招募{name}的請求，約需 {} 天", crate::query::government::recruitment_days(&self.world)),
                            Instant::now(),
                        ));
                    }
                    Err(reason) => self.notice = Some((reason, Instant::now())),
                }
            }
            intelligence_ui::Action::CandidatesScroll(down) => {
                let s = &mut self.intelligence_ui.candidate_scroll;
                *s = if down { *s + 1 } else { s.saturating_sub(1) };
            }
            intelligence_ui::Action::Recruit(slot) => {
                match crate::query::government::operative_recruit_command(&self.world, self.player, slot) {
                    Ok(command) => {
                        self.sim.command(command);
                        self.notice = Some((format!("已提交招募第 {} 個特工的請求", slot + 1), Instant::now()));
                    }
                    Err(reason) => self.notice = Some((reason, Instant::now())),
                }
            }
            intelligence_ui::Action::UpgradeOperativeSlot => {
                if let Some(upgrade) = crate::query::government::operative_slot_upgrade(&self.world) {
                    self.sim.command(Command::Intelligence(crate::sim::IntelligenceCommand::UpgradeAgency {
                        owner: CountryId(self.player),
                        upgrade,
                    }));
                    self.notice = Some(("已開始擴建一個特工位，約需 30 天".into(), Instant::now()));
                }
            }
            intelligence_ui::Action::AssignNetwork => {
                if let Some((target, state)) = self.intelligence_ui.target.zip(self.intelligence_ui.network_anchor) {
                    match crate::query::government::intelligence_network_command(&self.world, self.player, target, state) {
                        Ok(command) => {
                            self.sim.command(command);
                            self.notice = Some((format!("已提交向{}建立情報網的派遣請求", self.country_name(target)), Instant::now()));
                        }
                        Err(reason) => self.notice = Some((reason, Instant::now())),
                    }
                } else {
                    self.notice = Some(("請先選擇有效的情報目標和網路錨點".into(), Instant::now()));
                }
            }
            intelligence_ui::Action::RecallNetwork => {
                if let Some(target) = self.intelligence_ui.target {
                    self.sim.command(Command::Intelligence(crate::sim::IntelligenceCommand::RecallOperatives {
                        owner: CountryId(self.player),
                        target,
                    }));
                    self.notice = Some(("已提交召回該情報網特工的請求".into(), Instant::now()));
                }
            }
            intelligence_ui::Action::QuietNetwork => {
                if let Some(target) = self.intelligence_ui.target {
                    match crate::query::government::intelligence_quiet_network_command(&self.world, self.player, target) {
                        Ok(command) => self.sim.command(command),
                        Err(reason) => self.notice = Some((reason, Instant::now())),
                    }
                }
            }
            action @ (intelligence_ui::Action::CovertRegion
            | intelligence_ui::Action::CovertWing
            | intelligence_ui::Action::CovertMission) => {
                let view = crate::query::government::intelligence_panel(
                    &crate::query::RULES,
                    &self.world,
                    &self.snap,
                    self.player,
                    self.intelligence_ui.target,
                );
                self.intelligence_ui.cycle_covert(&view, &action);
            }
            intelligence_ui::Action::PrepareCovert(operation) => {
                let command =
                    intelligence_ui::coordinated_prepare_selection(&self.intelligence_ui).and_then(|(target, region, wing, mission)| {
                        crate::query::government::intelligence_coordinated_strike_command(
                            &crate::query::RULES,
                            &self.world,
                            &self.snap,
                            self.player,
                            target,
                            operation,
                            region,
                            wing,
                            mission,
                        )
                    });
                match command {
                    Ok(command) => {
                        self.sim.command(command);
                        self.intelligence_ui.covert_error = None;
                        self.notice = Some((self.ui.loc.text("ENGINE_COVERT_ORDERED"), Instant::now()));
                    }
                    Err(reason) => {
                        self.intelligence_ui.covert_error = Some(reason.clone());
                        self.notice = Some((self.ui.loc.text(&reason), Instant::now()));
                    }
                }
            }
            intelligence_ui::Action::Prepare(operation) => {
                if crate::query::government::is_coordinated_strike_operation(&self.world, operation) {
                    self.intelligence_ui.detail = Some(intelligence_ui::Detail::Operation(operation));
                    self.intelligence_ui.detail_scroll = 0;
                    self.overlay_dirty = true;
                    return true;
                }
                if let Some(target) = self.intelligence_ui.target {
                    match crate::query::government::intelligence_operation_command(
                        &crate::query::RULES,
                        &self.world,
                        &self.snap,
                        self.player,
                        target,
                        operation,
                    ) {
                        Ok(command) => {
                            self.sim.command(command);
                            self.notice = Some(("已提交準備情報行動的請求".into(), Instant::now()));
                        }
                        Err(reason) => self.notice = Some((reason, Instant::now())),
                    }
                }
            }
            intelligence_ui::Action::Cancel(operation, target) => {
                match crate::query::government::intelligence_cancel_command(&self.world, self.player, target, operation) {
                    Ok(command) => {
                        self.sim.command(command);
                        self.notice = Some(("已提交取消情報行動的請求".into(), Instant::now()));
                    }
                    Err(reason) => self.notice = Some((reason, Instant::now())),
                }
            }
            intelligence_ui::Action::OpsScroll(down) => {
                let s = &mut self.intelligence_ui.op_scroll;
                *s = if down { *s + 1 } else { s.saturating_sub(1) };
            }
            intelligence_ui::Action::ToggleTargets => self.intelligence_ui.choosing_target = !self.intelligence_ui.choosing_target,
            intelligence_ui::Action::ToggleAnchors => self.intelligence_ui.choosing_anchor = !self.intelligence_ui.choosing_anchor,
            intelligence_ui::Action::AnchorsPage(down) => {
                let page = &mut self.intelligence_ui.anchor_page;
                *page = if down { page.saturating_add(1) } else { page.saturating_sub(1) };
            }
            intelligence_ui::Action::SelectAnchor(state) => {
                self.intelligence_ui.network_anchor = Some(state);
                self.intelligence_ui.choosing_anchor = false;
            }
            intelligence_ui::Action::SelectTarget(target) => {
                if crate::query::government::snapshot_intelligence_target_allowed(&self.snap, self.player, target) {
                    self.intelligence_ui.select_target(target);
                }
                self.intelligence_ui.choosing_target = false;
            }
        }
        self.overlay_dirty = true;
        true
    }

    /// A click in the doctrine view: a folder tab switches the branch shown.
    /// A click in the doctrine view: a folder tab, the grand-doctrine prompt, or
    /// a doctrine from the list it opens.
    pub(super) fn click_doctrine(&mut self, button: &str) -> bool {
        if self.panel.as_deref() != Some(doctrine_ui::PANEL) {
            return false;
        }
        let Some(action) = doctrine_ui::click(button) else { return false };
        match action {
            doctrine_ui::Action::Folder(i) => {
                self.doctrine_folder = i;
                self.doctrine_bank_page = 0;
                self.doctrine_sub_page = 0;
                self.doctrine_picker = false;
            }
            doctrine_ui::Action::TogglePicker => self.doctrine_picker = !self.doctrine_picker,
            doctrine_ui::Action::SubPage(delta) => self.doctrine_sub_page = self.doctrine_sub_page.saturating_add_signed(delta as isize),
            doctrine_ui::Action::ChooseSub { track, doctrine } => {
                self.queue_player_ui_action(crate::player::Action::DoctrineSub { track, doctrine })
            }
            doctrine_ui::Action::BankPage(delta) => self.doctrine_bank_page = self.doctrine_bank_page.saturating_add_signed(delta as isize),
            doctrine_ui::Action::UseBank { track, amount } => {
                self.queue_player_ui_action(crate::player::Action::DoctrineUseBank { track, amount })
            }
            doctrine_ui::Action::Choose(id) => {
                self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::SetGrandDoctrine {
                    owner: CountryId(self.player),
                    doctrine: id,
                }));
                self.doctrine_picker = false;
                self.notice = Some(("已采用该大教条".into(), Instant::now()));
            }
        }
        self.overlay_dirty = true;
        true
    }
}
