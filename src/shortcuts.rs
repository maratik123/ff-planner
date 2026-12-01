//! Keyboard shortcut handling.

use crate::app::TemplateApp;
use crate::placement::TilePos;
use crate::selection;

impl TemplateApp {
    pub(crate) fn handle_shortcuts(&mut self, ui: &egui::Ui) {
        let mods = ui.input(|i| i.modifiers);
        let z = ui.input(|i| i.key_pressed(egui::Key::Z));
        let y = ui.input(|i| i.key_pressed(egui::Key::Y));
        let delete = ui.input(|i| i.key_pressed(egui::Key::Delete));
        let backspace = ui.input(|i| i.key_pressed(egui::Key::Backspace));
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let a = ui.input(|i| i.key_pressed(egui::Key::A));
        let text_focused = ui.memory(|m| m.focused().is_some());
        if escape {
            if self.shortcuts_dialog_open {
                self.shortcuts_dialog_open = false;
                return;
            }
            self.drag = None;
            self.selected.clear();
            return;
        }
        if mods.command && z && mods.shift {
            self.redo();
        } else if mods.command && (z || y) {
            self.undo();
        } else if mods.command && a && !text_focused && self.drag.is_none() {
            self.selected = self.layout.iter().map(|(id, _)| id).collect();
        } else if (delete || backspace)
            && self.drag.is_none()
            && !self.selected.is_empty()
            && let Some(cmd) = selection::batch_delete(&self.layout, &self.selected)
        {
            self.history.exec(cmd, &mut self.layout);
            self.selected.clear();
        } else if !text_focused && self.drag.is_none() && !mods.command {
            let step = if mods.shift { 5 } else { 1 };
            let mut delta = None;
            if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                delta = Some(TilePos { x: 0, y: -step });
            } else if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                delta = Some(TilePos { x: 0, y: step });
            } else if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                delta = Some(TilePos { x: -step, y: 0 });
            } else if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                delta = Some(TilePos { x: step, y: 0 });
            }
            if let Some(delta) = delta
                && !self.selected.is_empty()
                && let Some(cmd) = selection::batch_move(&self.layout, &self.selected, delta)
            {
                self.history.exec(cmd, &mut self.layout);
            }
        }
    }
}
