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
        self.paint_background(&painter, rect);
        let issue_ids = self.issue_ids();
        self.paint_buildings(&painter, rect, &issue_ids);
        self.paint_ghost(&painter, rect);
        self.handle_palette_drag(ui, &painter, rect);
        self.handle_zoom(ui, &response, rect);
        self.handle_drag(ui, &response, rect);
        self.handle_click_event(ui, &response, rect);
        self.paint_hover_tooltip(ui, &response, rect);
    }

    fn paint_background(&self, painter: &egui::Painter, rect: egui::Rect) {
        painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_gray(0x1e));
        self.paint_grid(painter, rect);
    }

    fn issue_ids(&mut self) -> HashSet<InstanceId> {
        // Per-frame HashSet: without it, the contains() check in paint is O(n) per building.
        self.frame_cache()
            .issues()
            .iter()
            .map(|i| i.instance_id)
            .collect()
    }

    fn handle_zoom(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) {
        let wheel = response.ctx.input(|i| i.smooth_scroll_delta.y);
        if wheel != 0.0
            && response.hovered()
            && let Some(cursor) = response.hover_pos()
        {
            self.zoom_at_cursor(rect, cursor, wheel);
            ui.ctx().request_repaint();
        }
    }

    fn handle_drag(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) {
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
                self.view.pan += response.drag_delta();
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
    }

    fn handle_click_event(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) {
        if response.clicked() {
            let click = response
                .interact_pointer_pos()
                .unwrap_or_else(|| rect.center());
            self.handle_click(ui, rect, click);
        }
    }
}
