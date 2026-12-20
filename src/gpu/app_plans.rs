//! Battle plan previews, path drawing and commit actions.
use super::*;

impl App {
    pub(super) fn draw_border_path(&self, canvas: &mut Image, path: &[u32], enemy: u16, color: [u8; 3]) {
        let Some((w, h)) = self.renderer.as_ref().map(|r| r.size()) else { return };
        let map_w = crate::query::app::map_geometry(&self.world).width as f32;
        let camera_x = self.camera.target.x;
        let transform = self.camera.view_proj();
        let project = |(x, z): frontline::Point| {
            let mut x = x as f32;
            x += ((camera_x - x) / map_w).round() * map_w;
            let c = transform * glam::Vec4::new(x, camera::WATER_HEIGHT + 1.0, z as f32, 1.0);
            (c.w > 0.0).then_some(Vec2::new((c.x / c.w * 0.5 + 0.5) * w as f32, (0.5 - c.y / c.w * 0.5) * h as f32))
        };
        for (p, q) in crate::query::app::plan_border_pairs(&self.world, path, enemy) {
            for &(a, b) in self.border_geom.between(p, q) {
                if let (Some(a), Some(b)) = (project(a), project(b))
                    && a.distance_squared(b) > 0.05
                {
                    draw_plan_line(canvas, &[a, b], color, false);
                }
            }
        }
    }

    /// The battle-plan lines to draw, projected to the screen: the player's
    /// plans and the one being drawn (with a leg to the cursor).
    pub(super) fn plan_lines(&self) -> Vec<(Vec<Vec2>, [u8; 3], bool)> {
        let mut out = Vec::new();
        for (owner, plan) in crate::query::app::visible_battle_plan_lines(&self.world, self.player) {
            if !plan.kind.is_advance() && plan.border_enemy.is_some() {
                continue;
            }
            let points: Vec<Vec2> = plan.path.iter().filter_map(|&p| self.project(p)).collect();
            out.push((
                points,
                if owner == self.player { plan_color(plan.kind, plan.active) } else { [80, 200, 235] },
                plan.kind.is_advance(),
            ));
        }
        if let Some(draw) = &self.plan_draw {
            if draw.enemy.is_some() && !draw.kind.is_advance() {
                return out;
            }
            let points: Vec<Vec2> = draw.path.iter().filter_map(|&p| self.project(p)).collect();
            out.push((points, plan_color(draw.kind, true), draw.kind.is_advance()));
        }
        out
    }

    /// The advance forecast of the player's offence plans, as dashed
    /// wavefronts: shown while Alt is held (all plans) or while the cursor is
    /// over a plan's line (that plan). Each province of a layer is joined to
    /// the nearest province of the layer before it; later layers fade.
    pub(super) fn forecast_lines(&self) -> Vec<(Vec<Vec2>, [u8; 3])> {
        let mut out = Vec::new();
        let hover = self.province_at(self.cursor);
        for forecast in crate::query::app::battle_plan_forecasts(&self.world, self.player, hover, self.alt()) {
            let steps = &forecast.layers;
            let mut prev: Vec<Vec2> = forecast.root_path.iter().filter_map(|&p| self.project(p)).collect();
            for (i, step) in steps.iter().enumerate() {
                let fade = 1.0 - i as f32 / (steps.len() as f32 + 1.0);
                let color = [
                    aoww_types::cast::f32_to_u8(255.0 * fade),
                    aoww_types::cast::f32_to_u8(200.0 * fade),
                    aoww_types::cast::f32_to_u8(90.0 * fade),
                ];
                let now: Vec<Vec2> = step.iter().filter_map(|&q| self.project(q)).collect();
                for &b in &now {
                    if let Some(&a) = prev.iter().min_by(|x, y| x.distance(b).total_cmp(&y.distance(b))) {
                        out.push((vec![a, b], color));
                    }
                }
                prev = now;
            }
        }
        out
    }

    /// The country whose border the cursor is touching. A click on either
    /// side of a land border resolves to the same opponent.
    pub(super) fn plan_target_at_cursor(&self) -> Option<(u16, u32)> {
        crate::query::app::plan_target(&self.world, self.player, self.province_at(self.cursor))
    }

    /// Preview the complete frontier, or the shortest partial chain from a
    /// right-drag anchor. The line is a chain of bordering provinces.
    pub(super) fn plan_preview_to_cursor(&mut self, partial: bool) {
        let Some(draw) = self.plan_draw.as_ref() else { return };
        if !draw.uses_border() {
            return;
        }
        let Some(preview) = crate::query::presentation::border_preview(
            &self.world,
            self.player,
            self.province_at(self.cursor),
            partial,
            draw.enemy,
            draw.drag_anchor,
        ) else {
            return;
        };
        let enemy = preview.enemy;
        let path = preview.path;
        if let Some(draw) = self.plan_draw.as_mut() {
            draw.enemy = Some(enemy);
            draw.points = path.clone().unwrap_or_default();
            draw.path = path.unwrap_or_default();
        }
        self.overlay_dirty = true;
    }

    /// While drawing an offensive line or spearhead: a click adds the province
    /// under the cursor to the line, joined to the last by a land route.
    pub(super) fn plan_add_point(&mut self) {
        let p = self.province_at(self.cursor);
        if p == 0 || !crate::query::presentation::is_land(&self.world, p as usize) {
            return;
        }
        let Some(draw) = self.plan_draw.as_ref() else { return };
        let points = draw.preview_points(p);
        let path = if draw.kind == crate::sim::LineKind::AreaDefense {
            Some(points.clone())
        } else {
            crate::query::presentation::plan_path(&self.world, &points)
        };
        match path {
            Some(path) => {
                if let Some(draw) = self.plan_draw.as_mut() {
                    draw.points = points;
                    draw.path = path;
                }
            }
            None if points.len() == 1 => {
                if let Some(draw) = self.plan_draw.as_mut() {
                    draw.points = points;
                    draw.path = vec![p];
                }
            }
            None => self.notice = Some((self.ui.loc.text("ENGINE_PLAN_CANNOT_REACH"), Instant::now())),
        }
        self.overlay_dirty = true;
    }

    /// Enter or right click while drawing: makes the plan out of the points
    /// and puts the selected divisions on it.
    pub(super) fn finish_plan_draw(&mut self) {
        let Some(draw) = self.plan_draw.take() else { return };
        self.overlay_dirty = true;
        if draw.points.is_empty() {
            self.notice = Some((self.ui.loc.text("ENGINE_PLAN_NEED_TWO"), Instant::now()));
            return;
        }
        self.queue_player_ui_action(draw.action(&self.selection));
    }
}
