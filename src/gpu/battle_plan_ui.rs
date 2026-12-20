//! Battle-plan drawing state and player requests; the core checks every finished order.
use crate::player::Action;
use crate::sim::LineKind;
use crate::view::app::BattlePlanLineView;

pub struct PlanDraw {
    pub kind: LineKind,
    pub points: Vec<u32>,
    pub path: Vec<u32>,
    pub enemy: Option<u16>,
    pub drag_anchor: Option<u32>,
    pub parent: Option<u32>,
}

impl PlanDraw {
    pub fn new(kind: LineKind) -> Self {
        Self { kind, points: Vec::new(), path: Vec::new(), enemy: None, drag_anchor: None, parent: None }
    }

    /// Only front lines use border hover/drag; other kinds retain clicked points.
    pub fn uses_border(&self) -> bool {
        self.kind == LineKind::Front
    }

    /// A fallback is a connected path; an area is the exact set of clicked provinces.
    /// Core preflight rejects foreign provinces and disconnected fallback routes.
    pub fn preview_points(&self, point: u32) -> Vec<u32> {
        let mut points = self.points.clone();
        if self.kind == LineKind::AreaDefense {
            if !points.contains(&point) {
                points.push(point);
            }
        } else if points.last() != Some(&point) {
            points.push(point);
        }
        points
    }

    /// Deterministic explicit choice, including automatic-nearest as the first option.
    /// Stale or foreign choices disappear from the published owned-plan projection.
    pub fn cycle_parent(&mut self, lines: &[BattlePlanLineView]) -> bool {
        if !self.kind.is_advance() {
            return false;
        }
        let mut ids: Vec<_> = lines.iter().filter(|p| matches!(p.kind, LineKind::Front | LineKind::Offensive)).map(|p| p.id).collect();
        ids.sort_unstable();
        ids.dedup();
        self.parent = match self.parent {
            None => ids.first().copied(),
            Some(current) => ids.iter().position(|&id| id == current).and_then(|at| ids.get(at + 1).copied()),
        };
        true
    }

    /// Advances inherit their root's divisions even if a selection remains on screen.
    /// Do not display success until Runner has returned the authoritative receipt.
    pub fn action(&self, selection: &[u32]) -> Action {
        Action::BattlePlanCreate {
            line_kind: match self.kind {
                LineKind::Front => "front",
                LineKind::Fallback => "fallback",
                LineKind::Offensive => "offensive",
                LineKind::Spearhead => "spearhead",
                LineKind::AreaDefense => "area_defense",
            }
            .into(),
            points: self.points.clone(),
            divisions: if self.kind.is_advance() { Vec::new() } else { selection.to_vec() },
            parent: if self.kind.is_advance() { self.parent } else { None },
        }
    }
}

#[cfg(test)]
#[path = "battle_plan_ui_unit_tests.rs"]
mod tests;
