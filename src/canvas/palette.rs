use egui::Pos2;

use crate::app::TemplateApp;
use crate::buildings::parse::building_def;
use crate::buildings::types::Building;

use super::geometry::palette_drop_pos;

impl TemplateApp {
    pub(crate) fn handle_palette_drag(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        rect: egui::Rect,
    ) {
        let Some(payload) = egui::DragAndDrop::payload::<String>(ui.ctx()) else {
            return;
        };
        let id = payload.as_str();
        let Some(def) = building_def(id) else {
            return;
        };
        let Some(pointer) = ui.ctx().pointer_hover_pos() else {
            return;
        };
        if ui.ctx().input(|i| i.pointer.any_released()) {
            let _payload = egui::DragAndDrop::take_payload::<String>(ui.ctx());
            self.palette_release(rect, pointer, id, def);
            return;
        }
        if !rect.contains(pointer) {
            return;
        }
        let place = palette_drop_pos(rect, self.view.pan, self.view.zoom, pointer, def.grid);
        self.paint_palette_ghost(painter, rect, id, place, def);
        ui.ctx().request_repaint();
    }

    fn palette_release(&mut self, rect: egui::Rect, pointer: Pos2, id: &str, def: &Building) {
        if !rect.contains(pointer) {
            return;
        }
        let place = palette_drop_pos(rect, self.view.pan, self.view.zoom, pointer, def.grid);
        let ok = self.place_building(id, place);
        self.palette_drop_feedback(ok);
    }

    fn palette_drop_feedback(&mut self, ok: bool) {
        if !ok {
            self.status_message = Some("Cannot place here".to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_drop_feedback_sets_message_on_failure() {
        let mut app = TemplateApp::default();
        app.palette_drop_feedback(false);
        assert_eq!(app.status_message.as_deref(), Some("Cannot place here"));
        app.status_message = None;
        app.palette_drop_feedback(true);
        assert!(app.status_message.is_none());
    }

    #[test]
    fn palette_release_outside_canvas_places_nothing() {
        let mut app = TemplateApp::default();
        let def = building_def("Academy").expect("def");
        let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0));
        app.palette_release(rect, egui::pos2(500.0, 500.0), "Academy", def);
        assert!(app.layout.iter().next().is_none());
        assert!(app.status_message.is_none());
    }
}
