use egui::{Pos2, Vec2};

use crate::app::TemplateApp;
use crate::buildings::parse::building_def;
use crate::placement::types::{InstanceId, Rotation};

use super::geometry::{building_rect, cell_size, hit_building, origin};

thread_local! {
    static TOOLTIP_CACHE: std::cell::RefCell<Option<(InstanceId, Rotation, String)>> =
        const { std::cell::RefCell::new(None) };
}

pub(crate) fn reset_tooltip_cache() {
    TOOLTIP_CACHE.with(|cache| cache.borrow_mut().take());
}

impl TemplateApp {
    pub(crate) fn zoom_at_cursor(&mut self, rect: egui::Rect, cursor: Pos2, wheel: f32) {
        if !wheel.is_finite() || wheel == 0.0 {
            return;
        }
        let old_cell = cell_size(self.zoom);
        let new_zoom = (self.zoom * (wheel * 0.0015).exp()).clamp(0.1, 8.0);
        let new_cell = super::geometry::CELL_PX * new_zoom;
        let o = origin(rect, self.pan);
        let grid_x = (cursor.x - o.x) / old_cell;
        let grid_y = (cursor.y - o.y) / old_cell;
        self.zoom = new_zoom;
        let new_o_x = cursor.x - grid_x * new_cell;
        let new_o_y = cursor.y - grid_y * new_cell;
        self.pan = Vec2::new(new_o_x - rect.min.x, new_o_y - rect.min.y);
    }

    pub(crate) fn paint_hover_tooltip(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
    ) {
        if !response.hovered() {
            return;
        }
        let Some(pos) = response.hover_pos() else {
            return;
        };
        let Some(id) = hit_building(&self.layout, rect, self.pan, self.zoom, pos) else {
            return;
        };
        let Some(b) = self.layout.get(id) else {
            return;
        };
        let Some(dims) = crate::placement::types::rotation_dims(&b.building_identifier, b.rotation)
        else {
            return;
        };
        let building_rect = building_rect(rect, self.pan, self.zoom, b, dims);
        let hover_resp = ui.interact(
            building_rect,
            ui.scope_id().with(("building_tooltip", id)),
            egui::Sense::hover(),
        );
        TOOLTIP_CACHE.with(|cache| {
            let mut borrow = cache.borrow_mut();
            if let Some((cached_id, cached_rotation, cached_text)) = borrow.as_ref()
                && *cached_id == id
                && *cached_rotation == b.rotation
            {
                hover_resp.on_hover_text(cached_text);
                return;
            }
            let text = crate::buildings::parse::format_building_tooltip(
                &b.building_identifier,
                &format!("{}×{}", dims.width.get(), dims.height.get()),
                building_def(&b.building_identifier),
            );
            *borrow = Some((id, b.rotation, text.clone()));
            hover_resp.on_hover_text(text);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_at_cursor_ignores_non_finite_wheel() {
        let mut app = TemplateApp::default();
        let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0));
        let zoom_before = app.zoom;
        app.zoom_at_cursor(rect, egui::pos2(50.0, 50.0), f32::NAN);
        assert_eq!(app.zoom, zoom_before);
        app.zoom_at_cursor(rect, egui::pos2(50.0, 50.0), f32::INFINITY);
        assert_eq!(app.zoom, zoom_before);
        app.zoom_at_cursor(rect, egui::pos2(50.0, 50.0), f32::NEG_INFINITY);
        assert_eq!(app.zoom, zoom_before);
    }
}
