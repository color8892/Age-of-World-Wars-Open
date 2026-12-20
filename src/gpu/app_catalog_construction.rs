//! Catalog construction uses revision-checked player actions and core quotes.
use super::*;

impl App {
    pub(super) fn click_catalog_construction(&mut self, button: &str) -> bool {
        use construction_ui::Action as A;
        let Some(action) = construction_ui::click(button) else {
            return false;
        };
        match action {
            A::CatalogOpen => {
                self.construction.catalog_open = !self.construction.catalog_open;
                self.construction.catalog_page = 0;
                self.construction.catalog_queue = false;
                self.construction.picking = None;
                self.construction.railway_start = None;
                self.unit_map_order = None;
            }
            A::CatalogQueue => {
                self.construction.catalog_queue = !self.construction.catalog_queue;
                self.construction.catalog_page = 0;
            }
            A::CatalogPage(next) => {
                let panel = crate::query::catalog_construction::panel(
                    &crate::query::RULES,
                    &self.world,
                    self.player,
                    self.construction.catalog_province,
                    true,
                );
                let total = if self.construction.catalog_queue { panel.projects.len() } else { panel.choices.len() };
                let pages = total.div_ceil(construction_ui::CATALOG_PAGE_SIZE).max(1);
                self.construction.catalog_page = if next {
                    (self.construction.catalog_page + 1).min(pages - 1)
                } else {
                    self.construction.catalog_page.saturating_sub(1)
                };
            }
            A::CatalogInfo(i) => {
                let panel = crate::query::catalog_construction::panel(
                    &crate::query::RULES,
                    &self.world,
                    self.player,
                    self.construction.catalog_province,
                    true,
                );
                if let Some(row) = panel.choices.get(i) {
                    let ready = construction_ui::catalog_text(&self.ui, "Available", "可執行");
                    let text = format!(
                        "{} · {}: {} · {}: {} · {}/{}",
                        self.ui.loc.resolve(&row.id),
                        construction_ui::catalog_text(&self.ui, "Build", "建造"),
                        row.build_error.as_deref().unwrap_or(ready),
                        construction_ui::catalog_text(&self.ui, "Repair damaged buildings in this state", "修復本州受損建築"),
                        row.repair_error.as_deref().unwrap_or(ready),
                        row.build_cost.map_or_else(|| "?".into(), |v| v.to_string()),
                        row.repair_cost.map_or_else(|| "?".into(), |v| v.to_string())
                    );
                    self.notice = Some((text, Instant::now()));
                }
            }
            A::CatalogBuild(_) | A::CatalogRepair(_) | A::CatalogUp(_) | A::CatalogDown(_) | A::CatalogCancel(_) => {
                if self.player_ui_actions.busy() {
                    self.notice = Some((
                        construction_ui::catalog_text(&self.ui, "Please wait for the current action", "請等待當前操作完成").into(),
                        Instant::now(),
                    ));
                    return true;
                }
                if !self.construction.catalog_open
                    || self.construction.catalog_revision != Some(crate::query::client::player_command_revision(&self.world))
                {
                    self.notice = Some((
                        construction_ui::catalog_text(
                            &self.ui,
                            "Construction changed; review the panel again",
                            "建造狀態已改變，請重新查看面板",
                        )
                        .into(),
                        Instant::now(),
                    ));
                    self.overlay_dirty = true;
                    return true;
                }
                let panel = crate::query::catalog_construction::panel(
                    &crate::query::RULES,
                    &self.world,
                    self.player,
                    self.construction.catalog_province,
                    true,
                );
                let request = match action {
                    A::CatalogBuild(i) => panel.choices.get(i).map(|row| match &row.build_error {
                        Some(error) => Err(error.clone()),
                        None => Ok(crate::player::Action::ConstructionBuild {
                            state: row.state_id,
                            province: (row.province != 0).then_some(row.province),
                            building: row.id.clone(),
                            count: if self.shift() { 5 } else { 1 },
                        }),
                    }),
                    A::CatalogRepair(i) => panel.choices.get(i).map(|row| match &row.repair_error {
                        Some(error) => Err(error.clone()),
                        None => Ok(crate::player::Action::StateRepairs { state: row.state_id }),
                    }),
                    A::CatalogUp(i) => panel
                        .projects
                        .iter()
                        .find(|r| r.index == i)
                        .map(|_| Ok(crate::player::Action::ConstructionCatalogMove { index: i, up: true })),
                    A::CatalogDown(i) => panel
                        .projects
                        .iter()
                        .find(|r| r.index == i)
                        .map(|_| Ok(crate::player::Action::ConstructionCatalogMove { index: i, up: false })),
                    A::CatalogCancel(i) => panel
                        .projects
                        .iter()
                        .find(|r| r.index == i)
                        .map(|_| Ok(crate::player::Action::ConstructionCatalogCancel { index: i })),
                    _ => None,
                };
                match request {
                    Some(Ok(action)) => self.queue_player_ui_action(action),
                    Some(Err(error)) => self.notice = Some((error, Instant::now())),
                    None => {
                        self.notice = Some((
                            construction_ui::catalog_text(&self.ui, "Construction entry is no longer available", "建造項目已改變").into(),
                            Instant::now(),
                        ))
                    }
                }
            }
            _ => return false,
        }
        self.overlay_dirty = true;
        true
    }
}
