pub(crate) mod click;
pub(crate) mod drag;
pub(crate) mod geometry;
pub(crate) mod paint;
pub(crate) mod palette;
pub(crate) mod zoom;

use egui::{Color32, CornerRadius};
use std::collections::HashSet;

use crate::app::TemplateApp;
use crate::placement::types::InstanceId;

impl TemplateApp {
    pub(crate) fn canvas_panel(&mut self, ui: &mut egui::Ui) {
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_gray(0x1e));
        self.paint_grid(&painter, rect);
        // Per-frame HashSet: without it, the contains() check below is O(n) per building.
        let issue_ids: HashSet<InstanceId> = self
            .frame_cache()
            .issues()
            .iter()
            .map(|i| i.instance_id)
            .collect();
        self.paint_buildings(&painter, rect, &issue_ids);
        self.paint_ghost(&painter, rect);
        self.handle_palette_drag(ui, &painter, rect);

        let wheel = response.ctx.input(|i| i.smooth_scroll_delta.y);
        if wheel != 0.0
            && response.hovered()
            && let Some(cursor) = response.hover_pos()
        {
            self.zoom_at_cursor(rect, cursor, wheel);
            ui.ctx().request_repaint();
        }

        if response.drag_started() {
            let pointer = response
                .interact_pointer_pos()
                .unwrap_or_else(|| rect.center());
            self.begin_drag(rect, pointer);
        }

        if response.dragged() {
            if self.drag.is_some() {
                let pointer = response
                    .interact_pointer_pos()
                    .unwrap_or_else(|| rect.center());
                self.update_drag(pointer);
            } else {
                self.pan += response.drag_delta();
            }
            ui.ctx().request_repaint();
        }

        if response.drag_stopped() {
            let pointer = response
                .interact_pointer_pos()
                .unwrap_or_else(|| rect.center());
            self.update_drag(pointer);
            self.finish_drag();
        }

        if response.clicked() {
            let click = response
                .interact_pointer_pos()
                .unwrap_or_else(|| rect.center());
            self.handle_click(ui, rect, click);
        }

        self.paint_hover_tooltip(ui, &response, rect);
    }
}
