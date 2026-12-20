//! Pure selected-fleet refuel rows; source choice is explicit and authoritative.
use crate::player::Action;
use crate::sim::SeaRefuelPanel;
fn oil(v: u64) -> String {
    format!("{}.{:06}", v / 1_000_000, v % 1_000_000)
}
#[derive(Default)]
pub struct SeaRefuelUi {
    pub fleet: u32,
    pub port: Option<u32>,
    pub fuel: u64,
    pub page: usize,
    pub confirm: bool,
    pub reviewed: Option<crate::sim::SeaRefuelQuote>,
    pub error: Option<String>,
}
impl SeaRefuelUi {
    pub fn open(panel: &SeaRefuelPanel) -> Self {
        Self { fleet: panel.fleet, fuel: panel.suggested_fuel, ..Default::default() }
    }
    fn body(&self, p: &SeaRefuelPanel, busy: bool) -> Vec<(String, String)> {
        let mut r = vec![
            (
                String::new(),
                if p.capacity_resolved {
                    format!("燃油 {}/{} · 本次請求 {}", oil(p.stored_micro), oil(p.capacity_micro), self.fuel)
                } else {
                    format!("group油帳 {}；實體受油來源／容量未解明", oil(p.stored_micro))
                },
            ),
            ("searf_less".into(), "請求燃油 −1".into()),
            ("searf_more".into(), "請求燃油 +1".into()),
            ("searf_fill".into(), format!("改為預計缺額 {}", p.suggested_fuel)),
        ];
        r.push((String::new(), format!("供油港：{}", self.port.map_or("尚未選擇".into(), |p| p.to_string()))));
        if let Some(q) = &p.quote {
            r.push((String::new(), format!("實裝 {} 燃油 · 保留 {} 艘真運輸船", oil(q.fuel_micro), q.convoys)));
            r.push((
                String::new(),
                format!("單程 {:.1} km / 約 {}h · 範圍 {:.1} km", q.distance_m as f64 / 1000.0, q.eta_hours, q.range_m as f64 / 1000.0),
            ));
            r.push((String::new(), "出返航佔用；途中可能損失船／油；自耗依convoy模型為0".into()));
            r.push((
                if busy { String::new() } else { (if self.confirm { "searf_launch" } else { "searf_review" }).into() },
                (if busy {
                    "提交中，等待權威收據"
                } else if self.confirm {
                    "確認發貨：扣上列油並保留船"
                } else {
                    "檢查並確認發貨"
                })
                .into(),
            ));
        }
        if let Some(e) = &p.refusal {
            r.push((String::new(), format!("不能發貨：{e}")));
        }
        if let Some(e) = &self.error {
            r.push((String::new(), format!("拒絕：{e}")));
        }
        if self.confirm {
            r.push(("searf_back".into(), "返回選擇，不發貨".into()));
        } else {
            for port in &p.ports {
                r.push((
                    format!("searf_port_{}", port.province),
                    format!(
                        "{}港 {} ({}){}",
                        if self.port == Some(port.province) { "● " } else { "" },
                        port.province,
                        port.controller_tag,
                        port.refusal.as_ref().map_or(String::new(), |e| format!(" · {e}"))
                    ),
                ));
            }
            if p.ports.is_empty() {
                r.push((String::new(), "沒有具本國／盟國港權的已建海軍基地".into()));
            }
        }
        for v in p.voyages.iter().rev().take(3) {
            r.push((
                String::new(),
                format!(
                    "航程#{} 油：在途{} 交付{} 損失{} 返還{}",
                    v.id,
                    oil(v.cargo_micro),
                    oil(v.delivered_micro),
                    oil(v.lost_micro),
                    oil(v.returned_micro)
                ),
            ));
            r.push((String::new(), format!("船：在途{} 損失{} 釋放{} · {}", v.convoys, v.lost_convoys, v.released_convoys, v.reason)));
            if v.finished_hour.is_none() && !v.returning {
                r.push((
                    if busy { String::new() } else { format!("searf_cancel_{}", v.id) },
                    "取消此航程：實體返航，抵港後才退款／釋船".into(),
                ));
            }
        }
        // Toolbar labels are single-line: keep the full cost/refusal readable
        // through explicit pages rather than silently clipping long native text.
        r.into_iter()
            .flat_map(|(id, label)| {
                let chars = label.chars().collect::<Vec<_>>();
                let mut lines = chars
                    .chunks(26)
                    .enumerate()
                    .map(|(i, c)| (if i == 0 { id.clone() } else { String::new() }, c.iter().collect::<String>()))
                    .collect::<Vec<_>>();
                if lines.is_empty() {
                    lines.push((id, String::new()));
                }
                lines
            })
            .collect()
    }
    pub fn rows(&self, p: &SeaRefuelPanel, busy: bool, per_page: usize) -> Vec<(String, String)> {
        let body = self.body(p, busy);
        let per_page = per_page.max(1);
        let pages = body.len().div_ceil(per_page).max(1);
        let page = self.page.min(pages - 1);
        let mut rows = vec![
            ("searf_close".into(), "關閉補油列表".into()),
            ("searf_prev".into(), format!("上一頁 · {}/{}", page + 1, pages)),
            ("searf_next".into(), "下一頁（含供油港與航程）".into()),
        ];
        rows.extend(body.into_iter().skip(page * per_page).take(per_page));
        rows
    }
    pub fn click(&mut self, p: &SeaRefuelPanel, id: &str, busy: bool, per_page: usize) -> Result<Option<Action>, String> {
        if p.fleet != self.fleet {
            return Err("selected task force changed".into());
        }
        let last = self.body(p, busy).len().div_ceil(per_page.max(1)).saturating_sub(1);
        if id == "searf_prev" {
            self.page = self.page.min(last).saturating_sub(1);
            return Ok(None);
        }
        if id == "searf_next" {
            self.page = self.page.min(last).saturating_add(1).min(last);
            return Ok(None);
        }
        if busy {
            return Err("waiting for authoritative command receipt".into());
        }
        match id {
            "searf_less" => self.fuel = self.fuel.saturating_sub(1),
            "searf_more" => self.fuel = self.fuel.checked_add(1).ok_or("fuel amount exhausted")?,
            "searf_fill" => self.fuel = p.suggested_fuel,
            "searf_back" => self.confirm = false,
            "searf_review" | "searf_launch" => {
                if p.selected_port != self.port || p.requested_fuel != self.fuel {
                    return Err("quote input changed; refresh before confirmation".into());
                }
                let q = p.quote.as_ref().ok_or_else(|| p.refusal.clone().unwrap_or_else(|| "quote unavailable".into()))?;
                if q.source_port != self.port.ok_or("select a source port explicitly")? {
                    return Err("source port changed".into());
                }
                if id == "searf_launch" {
                    if !self.confirm || self.reviewed.as_ref() != Some(q) {
                        self.confirm = false;
                        return Err("quote changed or not confirmed; review the displayed cost first".into());
                    }
                    self.confirm = false;
                    self.reviewed = None;
                    return Ok(Some(Action::FleetRefuel {
                        fleet_id: self.fleet,
                        source_port: q.source_port,
                        fuel: self.fuel,
                        expected: Some(q.clone()),
                    }));
                }
                self.confirm = true;
                self.reviewed = Some(q.clone());
            }
            _ => {
                if let Some(port) = id.strip_prefix("searf_port_") {
                    let port = port.parse::<u32>().map_err(|_| "invalid source port")?;
                    let entry = p.ports.iter().find(|r| r.province == port).ok_or("source port is not in the authoritative list")?;
                    self.port = Some(port);
                    self.confirm = false;
                    if let Some(e) = &entry.refusal {
                        return Err(e.clone());
                    }
                } else if let Some(id) = id.strip_prefix("searf_cancel_") {
                    let id = id.parse::<u64>().map_err(|_| "invalid voyage")?;
                    if !p.voyages.iter().any(|v| v.id == id && v.finished_hour.is_none() && !v.returning) {
                        return Err("owned outbound voyage unavailable".into());
                    }
                    return Ok(Some(Action::FleetRefuelCancel { id }));
                } else {
                    return Err("unknown sea-refuel control".into());
                }
            }
        }
        if id != "searf_review" {
            self.confirm = false;
            self.reviewed = None;
        }
        self.page = 0;
        self.error = None;
        Ok(None)
    }
}

#[cfg(all(test, feature = "real-data-tests"))]
#[path = "sea_refuel_ui_unit_tests.rs"]
mod tests;
