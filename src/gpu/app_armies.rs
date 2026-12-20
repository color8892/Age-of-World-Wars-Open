//! Army organization, deployment, designers and unit order controls.
use super::*;
use crate::sim::CountryId;

impl App {
    /// The army panel's own section: creating armies, appointing commanders,
    /// setting their plans and disbanding them. Returns whether the click was
    /// one of these.
    pub(super) fn click_armies(&mut self, button: &str) -> bool {
        use crate::view::app::{ArmyAddition, ArmyGroupJoin, GeneralAppointment};
        let player = self.player;
        let selected: Vec<u32> = self.selection.to_vec();
        match button {
            "army_list_prev" => {
                self.army_scroll = self.army_scroll.saturating_sub(1);
                self.overlay_dirty = true;
                true
            }
            "army_list_next" => {
                let count = crate::query::app::army_count(&self.world, player);
                self.army_scroll = (self.army_scroll + 1).min(count.saturating_sub(1));
                self.overlay_dirty = true;
                true
            }
            "army_new" => {
                let n = crate::query::app::army_count(&self.world, player) + 1;
                self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::CreateArmyWithDivisions {
                    owner: CountryId(player),
                    name: format!("第 {n} 军团"),
                    divisions: selected,
                }));
                self.notice = Some(("已新建軍團".into(), Instant::now()));
                self.overlay_dirty = true;
                true
            }
            "army_medal_award" => {
                let Some(&div_id) = selected.first() else {
                    self.notice = Some(("請先在地圖上選中要授予勳章的師".into(), Instant::now()));
                    return true;
                };
                if let Some(medal) = crate::query::app::next_available_medal(&crate::query::RULES, &self.world, player, div_id) {
                    self.queue_player_ui_action(crate::player::Action::MedalAward { division: div_id, medal });
                    self.overlay_dirty = true;
                } else {
                    self.notice = Some(("當前沒有可授予該師的新勳章".into(), Instant::now()));
                }
                true
            }
            b if b.starts_with("army_add_") => {
                if let Ok(id) = b.trim_start_matches("army_add_").parse::<u32>() {
                    match crate::query::app::army_addition(&self.world, player, id, &selected) {
                        ArmyAddition::MissingArmy => {}
                        ArmyAddition::EmptySelection => {
                            self.notice = Some((self.ui.loc.text("ENGINE_ARMY_SELECT_DIVISIONS"), Instant::now()));
                        }
                        ArmyAddition::NoEligibleDivisions => {
                            self.notice = Some((self.ui.loc.text("ENGINE_ARMY_NO_ELIGIBLE_DIVISIONS"), Instant::now()));
                        }
                        ArmyAddition::AlreadyMembers => {
                            self.notice = Some((self.ui.loc.text("ENGINE_ARMY_ALREADY_MEMBER"), Instant::now()));
                        }
                        ArmyAddition::Capacity { after, capacity, added } => {
                            let current_after = after.to_string();
                            self.notice = Some((
                                self.ui.loc.template(
                                    "ENGINE_ARMY_CAPACITY_REJECTED",
                                    &[("CURRENT", &current_after), ("CAPACITY", &capacity.to_string()), ("ADD", &added.to_string())],
                                ),
                                Instant::now(),
                            ));
                        }
                        ArmyAddition::Ready { divisions: eligible, added } => {
                            self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::AddToArmy {
                                owner: CountryId(player),
                                army_id: id,
                                divisions: eligible,
                            }));
                            self.notice = Some((
                                self.ui.loc.template("ENGINE_ARMY_DIVISIONS_ADDED", &[("COUNT", &added.to_string())]),
                                Instant::now(),
                            ));
                            self.overlay_dirty = true;
                        }
                    }
                }
                true
            }
            b if b.starts_with("army_remove_") => {
                if let Some(id) = b.trim_start_matches("army_remove_").parse::<u32>().ok()
                    && let Some(members) = crate::query::app::army_removal(&self.world, player, id, &selected)
                {
                    if members.is_empty() {
                        self.notice = Some(("請先選中這個軍團的師".into(), Instant::now()));
                    } else {
                        self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::RemoveFromArmy {
                            owner: CountryId(player),
                            divisions: members,
                        }));
                        self.notice = Some(("選中師已移出此軍團".into(), Instant::now()));
                        self.overlay_dirty = true;
                    }
                }
                true
            }
            b if b.starts_with("army_general_") => {
                if let Ok(id) = b.trim_start_matches("army_general_").parse::<u32>() {
                    self.army_picking = if self.army_picking == Some(id) { None } else { Some(id) };
                    self.general_scroll = 0;
                    self.group_picking = None;
                    self.marshal_picking = None;
                    self.overlay_dirty = true;
                }
                true
            }
            "group_new" => {
                let n = crate::query::app::army_group_count(&self.world, player) + 1;
                self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::CreateArmyGroup {
                    owner: CountryId(player),
                    name: format!("第{n}集团军"),
                }));
                self.notice = Some((format!("已新建第{n}集團軍"), Instant::now()));
                self.overlay_dirty = true;
                true
            }
            b if b.starts_with("army_group_") => {
                if let Ok(id) = b.trim_start_matches("army_group_").parse::<u32>() {
                    self.group_picking = if self.group_picking == Some(id) { None } else { Some(id) };
                    self.other_picker_scroll = 0;
                    self.army_picking = None;
                    self.marshal_picking = None;
                    self.overlay_dirty = true;
                }
                true
            }
            b if b.starts_with("army_pick_group_") => {
                // army_pick_group_<army>_<group>
                let rest = b.trim_start_matches("army_pick_group_");
                if let Some((army, group)) = rest.split_once('_')
                    && let (Ok(army), Ok(group)) = (army.parse::<u32>(), group.parse::<u32>())
                {
                    let verdict = crate::query::app::army_group_join(&self.world, player, army, group);
                    let army_exists = !matches!(verdict, ArmyGroupJoin::MissingArmy);
                    let joined = match verdict {
                        ArmyGroupJoin::AlreadyMember => true,
                        ArmyGroupJoin::Ready => {
                            self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::AddArmiesToGroup {
                                owner: CountryId(player),
                                group_id: group,
                                armies: vec![army],
                            }));
                            true
                        }
                        ArmyGroupJoin::MissingArmy | ArmyGroupJoin::Rejected => false,
                    };
                    self.notice = Some((
                        if joined {
                            "軍團已編入集團軍".into()
                        } else if !army_exists {
                            "軍團不存在".into()
                        } else {
                            "編入被拒絕：集團軍已滿".into()
                        },
                        Instant::now(),
                    ));
                    self.group_picking = None;
                    self.overlay_dirty = true;
                }
                true
            }
            b if b.starts_with("army_ungroup_") => {
                if let Ok(id) = b.trim_start_matches("army_ungroup_").parse::<u32>() {
                    self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::RemoveArmyFromGroup {
                        owner: CountryId(player),
                        army_id: id,
                    }));
                    self.notice = Some(("軍團已脫離集團軍".into(), Instant::now()));
                    self.group_picking = None;
                    self.overlay_dirty = true;
                }
                true
            }
            b if b.starts_with("group_marshal_") => {
                if let Ok(id) = b.trim_start_matches("group_marshal_").parse::<u32>() {
                    self.marshal_picking = if self.marshal_picking == Some(id) { None } else { Some(id) };
                    self.other_picker_scroll = 0;
                    self.army_picking = None;
                    self.group_picking = None;
                    self.overlay_dirty = true;
                }
                true
            }
            b if b.starts_with("group_pick_marshal_") => {
                // group_pick_marshal_<group>_<character>
                let rest = b.trim_start_matches("group_pick_marshal_");
                if let Some((group, ch)) = rest.split_once('_')
                    && let (Ok(group), Ok(ch)) = (group.parse::<u32>(), ch.parse::<u32>())
                {
                    let valid_marshal = crate::query::app::marshal_candidate(&self.world, player, ch);
                    if !valid_marshal {
                        self.notice = Some(("只有本國已招募的元帥才能統轄集團軍".into(), Instant::now()));
                    } else {
                        self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::SetGroupMarshal {
                            owner: CountryId(player),
                            group_id: group,
                            marshal: Some(ch),
                        }));
                        self.notice = Some(("元帥已統轄集團軍".into(), Instant::now()));
                    }
                    self.marshal_picking = None;
                    self.overlay_dirty = true;
                }
                true
            }
            b if b.starts_with("group_clear_marshal_") => {
                if let Ok(id) = b.trim_start_matches("group_clear_marshal_").parse::<u32>() {
                    self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::SetGroupMarshal {
                        owner: CountryId(player),
                        group_id: id,
                        marshal: None,
                    }));
                    self.marshal_picking = None;
                    self.notice = Some(("已解除元帥任命".into(), Instant::now()));
                    self.overlay_dirty = true;
                }
                true
            }
            b if b.starts_with("group_disband_") => {
                if let Ok(id) = b.trim_start_matches("group_disband_").parse::<u32>() {
                    self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::DeleteArmyGroup {
                        owner: CountryId(player),
                        group_id: id,
                    }));
                    self.notice = Some(("集團軍已解散，軍團保留".into(), Instant::now()));
                    self.overlay_dirty = true;
                }
                true
            }
            "army_picker_prev" => {
                self.general_scroll = self.general_scroll.saturating_sub(12);
                self.overlay_dirty = true;
                true
            }
            "group_picker_prev" | "marshal_picker_prev" => {
                self.other_picker_scroll = self.other_picker_scroll.saturating_sub(8);
                self.overlay_dirty = true;
                true
            }
            "group_list_prev" => {
                self.group_list_scroll = self.group_list_scroll.saturating_sub(1);
                self.overlay_dirty = true;
                true
            }
            "group_list_next" => {
                let count = crate::query::app::army_group_count(&self.world, player);
                self.group_list_scroll = (self.group_list_scroll + 1).min(count.saturating_sub(1));
                self.overlay_dirty = true;
                true
            }
            "group_picker_next" | "marshal_picker_next" => {
                let army_view = crate::query::army_panel(&crate::query::RULES, &self.world, player);
                let armies = army_ui::build_armies(&self.ui, &army_view);
                let count = if button == "group_picker_next" { armies.groups.len() } else { armies.marshals.len() };
                self.other_picker_scroll = (self.other_picker_scroll + 8).min(count.saturating_sub(8));
                self.overlay_dirty = true;
                true
            }
            "army_picker_next" => {
                let army_view = crate::query::army_panel(&crate::query::RULES, &self.world, player);
                let count = army_ui::build_armies(&self.ui, &army_view).generals.len();
                self.general_scroll = (self.general_scroll + 12).min(count.saturating_sub(12));
                self.overlay_dirty = true;
                true
            }
            b if b.starts_with("army_clear_general_") => {
                if let Ok(id) = b.trim_start_matches("army_clear_general_").parse::<u32>() {
                    self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::SetArmyGeneral {
                        owner: CountryId(player),
                        army_id: id,
                        general: None,
                    }));
                    self.army_picking = None;
                    self.notice = Some(("已解除將領任命".into(), Instant::now()));
                    self.overlay_dirty = true;
                }
                true
            }
            b if b.starts_with("army_pick_general_") => {
                // army_pick_general_<army>_<character>
                let rest = b.trim_start_matches("army_pick_general_");
                if let Some((army, ch)) = rest.split_once('_')
                    && let (Ok(army), Ok(ch)) = (army.parse::<u32>(), ch.parse::<u32>())
                {
                    match crate::query::app::general_appointment(&self.world, player, army, ch) {
                        GeneralAppointment::Invalid => {
                            self.notice = Some((self.ui.loc.text("ENGINE_ARMY_INVALID_COMMANDER"), Instant::now()));
                        }
                        GeneralAppointment::Capacity { current, capacity } => {
                            self.notice = Some((
                                self.ui.loc.template(
                                    "ENGINE_ARMY_GENERAL_CAPACITY_REJECTED",
                                    &[("CURRENT", &current.to_string()), ("CAPACITY", &capacity.to_string())],
                                ),
                                Instant::now(),
                            ));
                        }
                        GeneralAppointment::Ready => {
                            self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::SetArmyGeneral {
                                owner: CountryId(player),
                                army_id: army,
                                general: Some(ch),
                            }));
                            self.army_picking = None;
                            self.notice = Some((self.ui.loc.text("ENGINE_ARMY_GENERAL_APPOINTED"), Instant::now()));
                            self.overlay_dirty = true;
                        }
                    }
                }
                true
            }
            b if b.starts_with("army_promote_leader_") => {
                if let Ok(ch) = b.trim_start_matches("army_promote_leader_").parse::<u32>() {
                    self.queue_player_ui_action(crate::player::Action::ArmyLeaderPromote { character: ch });
                    self.overlay_dirty = true;
                }
                true
            }
            b if b.starts_with("army_front_") => {
                if let Ok(id) = b.trim_start_matches("army_front_").parse::<u32>() {
                    self.unit_map_order = Some(UnitMapOrder::ArmyFront(id));
                    self.notice = Some(("點選敵國領土以設定邊境計畫（Esc 取消）".into(), Instant::now()));
                }
                true
            }
            b if b.starts_with("army_move_") => {
                if let Ok(id) = b.trim_start_matches("army_move_").parse::<u32>() {
                    self.unit_map_order = Some(UnitMapOrder::ArmyMove(id));
                    self.notice = Some(("點選目標省份以設定移動計畫（Esc 取消）".into(), Instant::now()));
                }
                true
            }
            b if b.starts_with("army_exec_") => {
                if let Ok(id) = b.trim_start_matches("army_exec_").parse::<u32>() {
                    let plan = crate::query::app::army_plan_executing(&self.world, player, id);
                    let now = plan.unwrap_or(false);
                    if plan.is_some() {
                        self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::SetArmyPlanExecuting {
                            owner: CountryId(player),
                            army_id: id,
                            executing: !now,
                        }));
                        self.notice = Some((if now { "計畫已暫停" } else { "計畫執行中" }.into(), Instant::now()));
                    } else {
                        self.notice = Some(("該軍團還沒有計畫".into(), Instant::now()));
                    }
                    self.overlay_dirty = true;
                }
                true
            }
            b if b.starts_with("army_exercise_") => {
                if let Some(id) = b.trim_start_matches("army_exercise_").parse::<u32>().ok()
                    && let Some(exercising) = crate::query::app::army_exercising(&self.world, player, id)
                {
                    let exercising = !exercising;
                    self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::SetArmyExercise {
                        owner: CountryId(player),
                        army_id: id,
                        exercising,
                    }));
                    self.notice = Some((if exercising { "軍團開始操練；作戰計畫已暫停" } else { "軍團停止操練" }.into(), Instant::now()));
                    self.overlay_dirty = true;
                }
                true
            }
            b if b.starts_with("army_disband_") => {
                if let Ok(id) = b.trim_start_matches("army_disband_").parse::<u32>() {
                    self.sim
                        .command(crate::sim::Command::Army(crate::sim::ArmyCommand::DeleteArmy { owner: CountryId(player), army_id: id }));
                    self.army_picking = None;
                    self.notice = Some(("軍團已解散，部隊交還 AI".into(), Instant::now()));
                    self.overlay_dirty = true;
                }
                true
            }
            _ => false,
        }
    }

    /// A click in the deployment panel or its template list. Returns whether it was one.
    pub(super) fn click_deployment(&mut self, button: &str) -> bool {
        if self.deploy.colonial.is_some() {
            if self.player_ui_actions.busy() {
                return true;
            }
            self.deploy.colonial = Some(crate::query::government::colonial_recruitment_panel(&self.world, self.player));
            match deployment_ui::colonial_click(&mut self.deploy, button) {
                Ok(Some(request)) => self.queue_player_ui_action(request.action),
                Ok(None) => {}
                Err(error) => self.notice = Some((error, Instant::now())),
            }
            self.overlay_dirty = true;
            return true;
        }
        if self.panel.as_deref() != Some(deployment_ui::PANEL) {
            return false;
        }
        if button == "open_designer_button" || button.starts_with("edit_template_") {
            let source = button.strip_prefix("edit_template_").and_then(|n| n.parse::<u8>().ok());
            let template = source
                .and_then(|i| self.snap.templates.get(self.player as usize)?.get(i as usize))
                .cloned()
                .unwrap_or_else(crate::sim::DivisionTemplate::standard_infantry);
            self.designer = Some(division_designer_ui::DesignerUi::new(source, template, deployment_ui::PANEL));
            self.panel = Some(division_designer_ui::PANEL.into());
            self.overlay_dirty = true;
            return true;
        }
        let Some(action) = deployment_ui::click(button) else { return false };
        let owner = self.player;
        match action {
            deployment_ui::Action::OpenColonial => {
                self.sim.paused.store(true, Ordering::Relaxed);
                self.deploy.colonial = Some(crate::query::government::colonial_recruitment_panel(&self.world, self.player));
            }
            deployment_ui::Action::Recruit(template) => {
                let count = if self.shift() { 5 } else { 1 };
                self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::Recruit {
                    owner: CountryId(owner),
                    template,
                    count,
                }));
            }
            deployment_ui::Action::CancelTraining(index) => self
                .sim
                .command(crate::sim::Command::Economy(crate::sim::EconomyCommand::CancelTraining { owner: CountryId(owner), index })),
            deployment_ui::Action::CancelRun(index, count) => {
                for _ in 0..count {
                    self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::CancelTraining {
                        owner: CountryId(owner),
                        index,
                    }));
                }
            }
            deployment_ui::Action::SetPriority(index, count, priority) => {
                self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::SetTrainingPriority {
                    owner: CountryId(owner),
                    index,
                    count,
                    priority,
                }));
            }
            deployment_ui::Action::SetLocation(index, count) => {
                self.unit_map_order = Some(UnitMapOrder::TrainingDeploy(index, count));
                self.notice = Some((self.ui.loc.text("ENGINE_CHOOSE_DEPLOY_STATE_NOTICE"), Instant::now()));
            }
            deployment_ui::Action::ResizeTrainingRun(index, count, increase) => {
                self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::ResizeTrainingRun {
                    owner: CountryId(owner),
                    index,
                    count,
                    increase,
                }));
            }
        }
        self.overlay_dirty = true;
        true
    }

    pub(super) fn click_designer(&mut self, button: &str) -> bool {
        if self.panel.as_deref() != Some(division_designer_ui::PANEL) {
            return false;
        }
        if button == "designer_save_copy" {
            // A copy is a new template under a marked name; the original stays.
            let suffix = self.ui.loc.text("ENGINE_DESIGNER_COPY_SUFFIX");
            let Some(state) = self.designer.as_mut() else { return false };
            if state.source.is_none() {
                return true;
            }
            state.source = None;
            state.draft.name.push_str(&suffix);
            return self.click_designer("save_button");
        }
        let queries = crate::query::designers::DivisionSnapshotQueries::new(&self.world, &self.snap, &self.data, self.player);
        let Some(state) = self.designer.as_mut() else { return false };
        if let Some(policy) = state.models.as_mut() {
            if matches!(button, "designer_model_back" | "close_button" | "close") {
                state.models = None;
            } else {
                match policy.click(&crate::query::designers::DesignerQueries::new(&self.world, self.player), button) {
                    Ok(Some(command)) => {
                        self.sim.command(command);
                        state.models = None;
                        self.notice = Some((self.ui.loc.text("ENGINE_MODEL_SUBMITTED"), Instant::now()));
                    }
                    Err(key) => self.notice = Some((self.ui.loc.text(key), Instant::now())),
                    Ok(None) => {}
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        match button {
            "designer_models_open" => {
                match template_equipment_ui::PolicyUi::open(
                    &crate::query::designers::DesignerQueries::new(&self.world, self.player),
                    state.source,
                    &state.draft,
                ) {
                    Ok(policy) => {
                        state.models = Some(policy);
                        state.editing_name = false;
                    }
                    Err(key) => self.notice = Some((self.ui.loc.text(key), Instant::now())),
                }
            }
            "close_button" | "close" => {
                self.panel = Some(state.return_panel.into());
                self.designer = None;
            }
            "save_button" | "save_and_deploy_button" => {
                if queries.support_over_limit(&state.draft) {
                    self.notice = Some(("支援连最多五格，请先移除多余的连".into(), Instant::now()));
                } else if !state.valid() {
                    self.notice = Some(("编制需要名称和至少一个战斗营".into(), Instant::now()));
                } else {
                    if let Some(unit) = queries.newly_locked_subunit(&state.draft, state.source) {
                        self.notice = Some((format!("尚未解鎖兵種：{unit}"), Instant::now()));
                        self.overlay_dirty = true;
                        return true;
                    }
                    let cost = queries.save_cost(&state.draft, state.source);
                    let Some(cost) = cost else {
                        self.notice = Some(("編制已變化，請重新開啟編輯器".into(), Instant::now()));
                        self.overlay_dirty = true;
                        return true;
                    };
                    if !queries.experience_available(cost) {
                        self.notice = Some((format!("陸軍經驗不足：需要 {cost} 點"), Instant::now()));
                        self.overlay_dirty = true;
                        return true;
                    }
                    let template = state.draft.clone();
                    if let Some(index) = state.source {
                        self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::UpdateTemplate {
                            owner: CountryId(self.player),
                            index,
                            template,
                        }));
                    } else {
                        self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::CreateTemplate {
                            owner: CountryId(self.player),
                            template,
                        }));
                    }
                    // `save_and_deploy`: on to the deployment panel, where the
                    // new template can be trained; plain save goes back.
                    let deploy = button == "save_and_deploy_button";
                    let back = if deploy { deployment_ui::PANEL } else { state.return_panel };
                    self.notice = Some((if deploy { "编制已保存，可在部署面板征召" } else { "编制已保存" }.into(), Instant::now()));
                    self.panel = Some(back.into());
                    self.designer = None;
                }
            }
            "cancel_button" => {
                // The game's cancel: drop the draft and go back.
                self.panel = Some(state.return_panel.into());
                self.designer = None;
            }
            b if b.starts_with("priority_button_") => {
                // The strip's three settings; the notice is the only feedback
                // (the simulation does not order reinforcements by it yet).
                if let Some(n) = b.trim_start_matches("priority_button_").parse::<u8>().ok().filter(|n| (1..=3).contains(n)) {
                    state.set_priority(n - 1);
                    let level = self.ui.loc.text(state.draft.priority_label());
                    self.notice_loc("编制优先级：$LEVEL$", &[("LEVEL", &level)]);
                }
            }
            "foreign_equipment_allowed_button" => {
                state.toggle_foreign_equipment();
                let text = if state.draft.foreign_equipment { "允许使用外国装备" } else { "不允许使用外国装备" };
                self.notice = Some((text.into(), Instant::now()));
            }
            "reset_button" => {
                let original = queries.original(state.source);
                state.reset(original);
            }
            "delete_button" => {
                // Only a free template can be deleted: one a division or a
                // training entry uses stays (the simulation enforces the same
                // rule, this is the visible answer).
                if let Some(index) = state.source {
                    // The snapshot's training list is the player's own queue.
                    let used = queries.in_use(index);
                    if used {
                        self.notice = Some(("無法刪除：仍有部隊在使用該編制".into(), Instant::now()));
                    } else {
                        self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::DeleteTemplate {
                            owner: CountryId(self.player),
                            index,
                        }));
                        self.notice = Some(("編制已刪除".into(), Instant::now()));
                        self.panel = Some(state.return_panel.into());
                        self.designer = None;
                    }
                }
            }
            "duplicate_button" => {
                state.source = None;
                state.draft.name.push_str(" 副本");
            }
            "designer_name" => state.editing_name = true,
            "designer_tab_line" => {
                state.equipment_view = false;
                state.line_cell = None;
                state.editing_name = false;
            }
            "designer_tab_equipment" => {
                state.equipment_view = true;
                state.line_cell = None;
                state.equipment_page = 0;
                state.editing_name = false;
            }
            "designer_equipment_prev" => state.equipment_page = state.equipment_page.saturating_sub(1),
            "designer_equipment_next" => state.equipment_page += 1,
            "designer_line_prev" => state.line_page = state.line_page.saturating_sub(1),
            "designer_line_next" => state.line_page += 1,
            "designer_support_prev" => state.support_page = state.support_page.saturating_sub(1),
            "designer_support_next" => {
                state.support_page = (state.support_page + 1).min((crate::query::designers::SUPPORT_NAMES.len() - 1) / 14)
            }
            "designer_line_cancel" => state.line_cell = None,
            b if b.starts_with("designer_cell_") => {
                if let Some(cell) = b.strip_prefix("designer_cell_").and_then(|n| n.parse::<usize>().ok()).filter(|&c| c < 25) {
                    state.line_cell = Some(cell);
                    state.line_page = 0;
                    state.editing_name = false;
                }
            }
            b if b.starts_with("designer_line_") => {
                if let Some(code) = b.strip_prefix("designer_line_").and_then(|n| n.parse().ok())
                    && let Err(reason) = state.choose_line_from(code, &queries)
                {
                    self.notice = Some((self.ui.loc.text(reason).to_owned(), Instant::now()));
                }
            }
            b if b.starts_with("designer_plus_") => {
                if let Some(i) = b.strip_prefix("designer_plus_").and_then(|n| n.parse().ok()) {
                    state.adjust(i, 1);
                }
            }
            b if b.starts_with("designer_minus_") => {
                if let Some(i) = b.strip_prefix("designer_minus_").and_then(|n| n.parse().ok()) {
                    state.adjust(i, -1);
                }
            }
            b if b.starts_with("designer_support_") => {
                if let Some(i) = b.strip_prefix("designer_support_").and_then(|n| n.parse().ok()) {
                    if !queries.support_edit_unlocked(&state.draft, state.source, i) {
                        self.notice = Some(("支援连尚未解锁".into(), Instant::now()));
                    } else if !state.toggle_support(i) {
                        self.notice = Some(("支援连最多五格，请先移除一个连".into(), Instant::now()));
                    }
                }
            }
            _ => return false,
        }
        self.overlay_dirty = true;
        true
    }

    pub(super) fn issue_fleet_hold(&mut self, fleet_id: u32) {
        let stay = self.keys.contains(&KeyCode::ControlLeft) || self.keys.contains(&KeyCode::ControlRight);
        let command =
            crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetFleetHold { owner: CountryId(self.player), fleet_id, stay });
        match crate::query::client::naval_validate_command(&crate::query::RULES, &self.world, &command) {
            Ok(()) => {
                self.sim.command(command);
                self.unit_map_order = None;
                self.notice = Some((if stay { "已提交原地待命" } else { "已提交返最近港待命" }.into(), Instant::now()));
            }
            Err(reason) => self.notice = Some((reason, Instant::now())),
        }
        self.overlay_dirty = true;
    }
    pub(super) fn click_unit_orders(&mut self, button: &str) -> bool {
        if self.panel.as_deref() == Some(navy_air_ui::AIR_PANEL) {
            if button == "air_pick_wing" {
                self.air_picker = !self.air_picker;
                self.selected_air_wing = None;
                self.air_carrier_picker = false;
            } else if let Some(rest) = button.strip_prefix("air_create_batch_") {
                let fields: Vec<_> = rest.split('_').collect();
                let &[kind_str, model_str, count_str] = fields.as_slice() else {
                    return false;
                };
                let kind = match kind_str {
                    "0" => crate::sim::AirWingType::Fighter,
                    "1" => crate::sim::AirWingType::CAS,
                    "2" => crate::sim::AirWingType::StrategicBomber,
                    "3" => crate::sim::AirWingType::Scout,
                    "4" => crate::sim::AirWingType::Transport,
                    _ => return false,
                };
                let model = if model_str == "anonymous" {
                    None
                } else {
                    match model_str.parse::<u32>() {
                        Ok(id) => Some(id),
                        Err(_) => return false,
                    }
                };
                let Ok(count) = count_str.parse::<u32>() else {
                    return false;
                };
                let available = crate::query::client::air_deployment_reserves(&crate::query::RULES, &self.world, self.player)
                    .ok()
                    .is_some_and(|rows| {
                        rows.iter().any(|r| {
                            r.wing_type == kind && r.model == model && count > 0 && count <= r.available && count <= r.deploy_limit
                        })
                    });
                if available {
                    self.unit_map_order = Some(UnitMapOrder::AirDeployBatch(kind, model, count));
                    self.air_picker = false;
                    self.notice_loc("NOTICE_DEPLOY_AIRCRAFT", &[("COUNT", &count.to_string())]);
                } else {
                    self.notice = Some((self.ui.loc.text("ENGINE_AIR_BATCH_STOCK"), Instant::now()));
                }
            } else if matches!(
                button,
                "air_create_fighter" | "air_create_cas" | "air_create_scout" | "air_create_bomber" | "air_create_transport"
            ) {
                let wing_type = match button {
                    "air_create_fighter" => crate::sim::AirWingType::Fighter,
                    "air_create_bomber" => crate::sim::AirWingType::StrategicBomber,
                    "air_create_transport" => crate::sim::AirWingType::Transport,
                    "air_create_scout" => crate::sim::AirWingType::Scout,
                    _ => crate::sim::AirWingType::CAS,
                };
                let available = crate::query::client::air_deploy_reserve(&self.world, self.player, wing_type);
                if available > 0 {
                    self.unit_map_order = Some(UnitMapOrder::AirDeploy(wing_type));
                    self.air_picker = false;
                    self.notice_loc("NOTICE_DEPLOY_AIRCRAFT", &[("COUNT", &available.min(100).to_string())]);
                } else {
                    self.notice = Some(("没有可用的后备飞机".into(), Instant::now()));
                }
            } else if let Some(id) =
                button.strip_prefix("air_pick_").or_else(|| button.strip_prefix("air_wing_")).and_then(|s| s.parse::<u32>().ok())
            {
                self.selected_air_wing = if self.selected_air_wing == Some(id) { None } else { Some(id) };
                self.air_picker = false;
                self.air_carrier_picker = false;
                self.air_carrier_page = 0;
                self.unit_map_order = None;
            } else if let Some(id) = self.selected_air_wing {
                let Some(wing) = crate::query::client::air_wing_order(&self.world, self.player, id) else { return false };
                if let Some(code) = button.strip_prefix("air_mission_").and_then(|s| s.parse::<u8>().ok()) {
                    if let Some((_, mission)) = crate::query::presentation::air_wing_missions(&crate::query::RULES, &self.world, id)
                        .into_iter()
                        .find(|&(n, _)| n == code)
                    {
                        self.sim.command(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission {
                            owner: CountryId(self.player),
                            wing_id: id,
                            mission,
                            target_zone: wing.target_zone,
                        }));
                    }
                } else if let Some(model) = button.strip_prefix("air_model_").and_then(|s| s.parse::<u32>().ok()) {
                    self.sim.command(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::AssignAircraftModels {
                        owner: CountryId(self.player),
                        wing_id: id,
                        batches: vec![(Some(model), wing.count)],
                    }));
                } else if let Some((ship, stance)) = button
                    .strip_prefix("air_carrier_stance_")
                    .and_then(|s| s.split_once('_'))
                    .and_then(|(ship, stance)| Some((ship.parse::<u64>().ok()?, stance.parse::<u8>().ok()?)))
                {
                    if let Ok(command) =
                        crate::query::presentation::carrier_stance_command(&crate::query::RULES, &self.world, self.player, ship, stance)
                    {
                        self.sim.command(command);
                    }
                } else if let Some(ship) = button.strip_prefix("air_embark_ship_").and_then(|s| s.parse::<u64>().ok()) {
                    let command = crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::EmbarkAirWing {
                        owner: CountryId(self.player),
                        wing_id: id,
                        ship,
                    });
                    match crate::query::client::player_operation_validate(&crate::query::RULES, &self.world, &command) {
                        Ok(()) => {
                            self.sim.command(command);
                            self.air_carrier_picker = false;
                            self.unit_map_order = None;
                            self.notice = Some((format!("已提交機隊上艦 · 航母 #{ship}"), Instant::now()));
                        }
                        Err(reason) => self.notice = Some((reason, Instant::now())),
                    }
                } else {
                    match button {
                        "air_embark_menu" => {
                            self.air_carrier_picker = true;
                            self.air_carrier_page = 0;
                            self.unit_map_order = None;
                        }
                        "air_embark_close" => self.air_carrier_picker = false,
                        "air_embark_prev" => self.air_carrier_page = self.air_carrier_page.saturating_sub(1),
                        "air_embark_next" => self.air_carrier_page = self.air_carrier_page.saturating_add(1),
                        "air_target" => {
                            self.unit_map_order = Some(UnitMapOrder::AirTarget(id));
                            self.notice = Some(("点击地图上的目标地区；Esc 取消".into(), Instant::now()));
                        }
                        "air_rebase" => {
                            self.unit_map_order = Some(UnitMapOrder::AirRebase(id));
                            let (own, hosted) =
                                crate::query::client::player_air_base_counts(&crate::query::RULES, &self.world, self.player);
                            self.notice_loc("ENGINE_AIR_REBASE_PICK", &[("OWN", &own.to_string()), ("ALLIED", &hosted.to_string())]);
                        }
                        "air_disband" => {
                            self.sim.command(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::DisbandAirWing {
                                owner: CountryId(self.player),
                                wing_id: id,
                            }));
                            self.selected_air_wing = None;
                            self.air_carrier_picker = false;
                            self.unit_map_order = None;
                        }
                        "air_close" => {
                            self.selected_air_wing = None;
                            self.air_carrier_picker = false;
                            self.unit_map_order = None;
                        }
                        _ => return false,
                    }
                }
            } else {
                return false;
            }
            self.overlay_dirty = true;
            return true;
        }
        if self.panel.as_deref() == Some(navy_air_ui::NAVY_PANEL) {
            if button.starts_with("naval_") {
                let yard = crate::query::presentation::naval_yard(&crate::query::RULES, &self.world, self.player);
                let command = if let Some(i) = button.strip_prefix("naval_design_").and_then(|s| s.parse::<usize>().ok()) {
                    yard.designs.get(i).and_then(|d| {
                        if let Some(ship) = self.naval_yard_ship {
                            Some(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::RefitNamedShip {
                                owner: CountryId(self.player),
                                ship,
                                hull: d.hull.clone(),
                                variant: d.variant.clone(),
                                dockyards: self.naval_yard_dockyards,
                            }))
                        } else {
                            self.naval_yard_port.or_else(|| yard.ports.first().map(|p| p.0)).map(|port| {
                                crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::BuildNamedShip {
                                    owner: CountryId(self.player),
                                    hull: d.hull.clone(),
                                    variant: d.variant.clone(),
                                    name: format!("{} {}-{}-{}", d.name, self.date.0, self.date.1, self.date.2),
                                    port,
                                    dockyards: self.naval_yard_dockyards,
                                })
                            })
                        }
                    })
                } else if let Some(id) = button.strip_prefix("naval_pause_").and_then(|s| s.parse::<u64>().ok()) {
                    yard.work.iter().find(|q| q.id == id).map(|q| {
                        crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetNavalWorkPaused {
                            owner: CountryId(self.player),
                            id,
                            paused: !q.paused,
                        })
                    })
                } else if let Some(id) = button.strip_prefix("naval_cancel_").and_then(|s| s.parse::<u64>().ok()) {
                    Some(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::CancelNavalWork { owner: CountryId(self.player), id }))
                } else if let Some(ship) = button.strip_prefix("naval_repair_").and_then(|s| s.parse::<u64>().ok()) {
                    yard.ships.iter().find(|s| s.id == ship).map(|s| {
                        crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetNamedRepairPaused {
                            owner: CountryId(self.player),
                            ship,
                            paused: !s.repair_paused,
                        })
                    })
                } else if let Some(ship) = button.strip_prefix("naval_ship_").and_then(|s| s.parse::<u64>().ok()) {
                    self.naval_yard_ship = Some(ship);
                    self.naval_yard_page = 0;
                    None
                } else {
                    match button {
                        "naval_yard_menu" => {
                            self.naval_yard_open = !self.naval_yard_open;
                            self.selected_fleet = None;
                            self.fleet_picker = false;
                            None
                        }
                        "naval_yard_prev" => {
                            self.naval_yard_page = self.naval_yard_page.saturating_sub(9);
                            None
                        }
                        "naval_yard_next" => {
                            self.naval_yard_page += 9;
                            None
                        }
                        "naval_work_less" => {
                            self.naval_yard_dockyards = self.naval_yard_dockyards.saturating_sub(1).max(1);
                            None
                        }
                        "naval_work_more" => {
                            self.naval_yard_dockyards = self.naval_yard_dockyards.saturating_add(1).min(yard.dockyards.max(1));
                            None
                        }
                        "naval_ship_clear" => {
                            self.naval_yard_ship = None;
                            self.naval_yard_page = 0;
                            None
                        }
                        "naval_port_next" => {
                            let index =
                                yard.ports.iter().position(|p| Some(p.0) == self.naval_yard_port).map_or(0, |i| (i + 1) % yard.ports.len());
                            self.naval_yard_port = yard.ports.get(index).map(|p| p.0);
                            None
                        }
                        "naval_repair_less" => Some(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetNavalRepairLimit {
                            owner: CountryId(self.player),
                            limit: yard.repair_limit.saturating_sub(1),
                        })),
                        "naval_repair_more" => Some(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetNavalRepairLimit {
                            owner: CountryId(self.player),
                            limit: yard.repair_limit.saturating_add(1),
                        })),
                        _ => return false,
                    }
                };
                if let Some(command) = command {
                    match crate::query::client::naval_validate_command(&crate::query::RULES, &self.world, &command) {
                        Ok(()) => {
                            self.sim.command(command);
                            self.notice = Some(("已提交船塢操作".into(), Instant::now()));
                        }
                        Err(reason) => self.notice = Some((reason, Instant::now())),
                    }
                }
                self.overlay_dirty = true;
                return true;
            }
            if button == "fleet_new_menu" {
                self.fleet_picker = !self.fleet_picker;
                self.selected_fleet = None;
                self.unit_map_order = None;
            } else if matches!(button, "fleet_create_surface" | "fleet_create_sub") {
                let submarines = button == "fleet_create_sub";
                let available = crate::query::client::fleet_deploy_reserve(&crate::query::RULES, &self.world, self.player, submarines);
                if available > 0 {
                    self.unit_map_order = Some(UnitMapOrder::FleetDeploy(submarines));
                    self.fleet_picker = false;
                    self.notice_loc("NOTICE_DEPLOY_SHIPS", &[("COUNT", &available.min(10).to_string())]);
                } else {
                    self.notice = Some(("没有可用的后备舰船".into(), Instant::now()));
                }
            } else if let Some(id) = button.strip_prefix("fleet_select_").and_then(|s| s.parse::<u32>().ok()) {
                self.selected_fleet = if self.selected_fleet == Some(id) { None } else { Some(id) };
                self.naval_ship_scroll = 0;
                self.fleet_picker = false;
                self.unit_map_order = None;
            } else if let Some(id) = self.selected_fleet {
                let Some(fleet) = crate::query::client::fleet_order(&self.world, self.player, id) else { return false };
                if let Some(code) = button.strip_prefix("fleet_mission_").and_then(|s| s.parse::<u8>().ok()) {
                    if let Some(&(_, mission)) = crate::query::presentation::naval_missions().iter().find(|&&(n, _)| n == code) {
                        if mission == crate::sim::NavalMission::Hold {
                            self.issue_fleet_hold(id);
                        } else {
                            self.sim.command(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission {
                                owner: CountryId(self.player),
                                fleet_id: id,
                                mission,
                                target_zone: fleet.target_zone,
                            }));
                        }
                    }
                } else if let Some(ship) = button.strip_prefix("fleet_reserve_ship_").and_then(|s| s.parse::<u64>().ok()) {
                    self.sim.command(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::TransferNamedShips {
                        owner: CountryId(self.player),
                        ships: vec![ship],
                        target: None,
                    }));
                } else {
                    match button {
                        "fleet_ships_prev" => {
                            self.naval_ship_scroll = self.naval_ship_scroll.saturating_sub(5);
                        }
                        "fleet_ships_next" => {
                            self.naval_ship_scroll += 5;
                        }
                        "fleet_split_named" => {
                            if let Some(command) =
                                crate::query::client::named_fleet_split(&crate::query::RULES, &self.world, self.player, id)
                            {
                                self.sim.command(command);
                            }
                        }
                        "fleet_target" => {
                            self.unit_map_order = Some(UnitMapOrder::FleetTarget(id));
                            self.notice = Some(("点击地图上的目标海域；Esc 取消".into(), Instant::now()));
                        }
                        "fleet_rebase" => {
                            self.unit_map_order = Some(UnitMapOrder::FleetRebase(id));
                            self.notice = Some(("点击本国沿海港口；Esc 取消".into(), Instant::now()));
                        }
                        "fleet_disband" => {
                            self.sim.command(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::DisbandFleet {
                                owner: CountryId(self.player),
                                fleet_id: id,
                            }));
                            self.selected_fleet = None;
                            self.unit_map_order = None;
                        }
                        "fleet_close" => {
                            self.selected_fleet = None;
                            self.unit_map_order = None;
                        }
                        _ => return false,
                    }
                }
            } else {
                return false;
            }
            self.overlay_dirty = true;
            return true;
        }
        false
    }

    pub(super) fn refresh_army_abilities(&mut self) {
        if !self.army_abilities.open {
            return;
        }
        if (self.snap.player_event.is_some() || self.snap.operative_event.is_some())
            || crate::query::presentation::peace_pending(&self.world, self.player).is_some()
        {
            self.army_abilities.open = false;
            return;
        }
        if self.army_abilities.version.is_some() && self.army_abilities.view.owner != self.player {
            self.army_abilities = army_abilities_ui::ArmyAbilitiesUi { open: true, dirty: true, ..Default::default() };
        }
        if self.army_abilities.pending.is_some() && self.army_abilities.version == Some(self.seen_version) {
            return;
        }
        if self.army_abilities.dirty || self.army_abilities.version != Some(self.seen_version) {
            let view = crate::query::army_abilities::panel(&crate::query::RULES, &self.world, self.player);
            self.army_abilities.refresh(view, self.seen_version, &self.ui.loc);
        }
    }

    pub(super) fn click_army_abilities(&mut self, button: &str) -> bool {
        if !self.army_abilities.handle_action(button) {
            return self.army_abilities.open;
        }
        if let Some(request) = self.army_abilities.requested.take() {
            let army_abilities_ui::Pending::Activate { scope, ref ability } = request;
            match crate::query::army_abilities::activate_command(&crate::query::RULES, &self.world, self.player, scope, ability) {
                Ok(command) => {
                    self.sim.command(command);
                    self.army_abilities.pending = Some(request);
                    self.army_abilities.dirty = true;
                }
                Err(reason) => self.army_abilities.feedback = reason,
            }
        }
        self.overlay_dirty = true;
        true
    }
}
