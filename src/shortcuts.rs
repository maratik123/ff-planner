//! Keyboard shortcut handling.

use crate::app::TemplateApp;
use crate::canvas::geometry::next_rotation_steps;
use crate::placement::types::TilePos;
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
        self.handle_undo_redo(text_focused, mods, z, y);
        if mods.command && a && !text_focused && self.drag.is_none() {
            self.selected = self.layout.iter().map(|(id, _)| id).collect();
        } else if (delete || backspace)
            && self.drag.is_none()
            && !self.selected.is_empty()
            && let Some(cmd) = selection::batch::batch_delete(&self.layout, &self.selected)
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
                && let Some(cmd) = selection::batch::batch_move(&self.layout, &self.selected, delta)
            {
                self.history.exec(cmd, &mut self.layout);
            }
        }
        if !text_focused {
            self.handle_rotation(ui);
        }
    }

    /// Undo/redo; suppressed while a text field has focus.
    pub(crate) fn handle_undo_redo(
        &mut self,
        text_focused: bool,
        mods: egui::Modifiers,
        z: bool,
        y: bool,
    ) {
        if mods.command && z && mods.shift && !text_focused {
            self.redo();
        } else if mods.command && (z || y) && !text_focused {
            self.undo();
        }
    }

    /// R / Shift+R: rotate the in-progress drag, or the selection.
    pub(crate) fn handle_rotation(&mut self, ui: &egui::Ui) {
        let r = ui.input(|i| i.key_pressed(egui::Key::R));
        if !r {
            return;
        }
        let shift = ui.input(|i| i.modifiers.shift);
        self.apply_rotation(shift);
        ui.ctx().request_repaint();
    }

    /// Pure rotation step used by `handle_rotation`; testable without a Ui.
    pub(crate) fn apply_rotation(&mut self, shift: bool) {
        if let Some(drag) = self.drag.as_mut() {
            drag.rotation = next_rotation_steps(drag.rotation, shift);
        } else {
            self.rotate_selected();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drag::state::{DragEntry, DragState};
    use crate::placement::types::{InstanceId, Rotation, TilePos};
    use std::collections::BTreeMap;

    fn drag_with(id: InstanceId) -> DragState {
        DragState {
            start_pointer: egui::pos2(0.0, 0.0),
            entries: BTreeMap::from([(
                id,
                DragEntry {
                    orig_pos: TilePos { x: 0, y: 0 },
                    orig_rotation: Rotation::Zero,
                },
            )]),
            delta: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
            moved: false,
            session: None,
        }
    }

    fn app_with_history_add() -> TemplateApp {
        let mut app = TemplateApp::default();
        let cmd = crate::history::command::Command::Add {
            placed: crate::placement::types::PlacedBuilding {
                building_identifier: "Academy".to_owned(),
                pos: TilePos { x: 0, y: 0 },
                rotation: Rotation::Zero,
            },
            id: None,
        };
        app.history.exec(cmd, &mut app.layout).expect("add");
        app
    }

    #[test]
    fn undo_suppressed_when_text_focused() {
        let mut app = app_with_history_add();
        let before = app.layout.iter().count();
        app.handle_undo_redo(
            true,
            egui::Modifiers {
                command: true,
                ..Default::default()
            },
            true,
            false,
        );
        assert_eq!(app.layout.iter().count(), before);
    }

    #[test]
    fn undo_runs_when_not_text_focused() {
        let mut app = app_with_history_add();
        let before = app.layout.iter().count();
        app.handle_undo_redo(
            false,
            egui::Modifiers {
                command: true,
                ..Default::default()
            },
            true,
            false,
        );
        assert_eq!(app.layout.iter().count(), before - 1);
    }

    #[test]
    fn redo_suppressed_when_text_focused() {
        let mut app = app_with_history_add();
        app.handle_undo_redo(
            false,
            egui::Modifiers {
                command: true,
                ..Default::default()
            },
            true,
            false,
        );
        app.handle_undo_redo(
            true,
            egui::Modifiers {
                command: true,
                shift: true,
                ..Default::default()
            },
            true,
            false,
        );
        assert_eq!(app.layout.iter().count(), 0);
    }

    #[test]
    fn redo_runs_via_shift_z_when_not_text_focused() {
        let mut app = app_with_history_add();
        app.handle_undo_redo(
            false,
            egui::Modifiers {
                command: true,
                ..Default::default()
            },
            true,
            false,
        );
        assert_eq!(app.layout.iter().count(), 0);
        app.handle_undo_redo(
            false,
            egui::Modifiers {
                command: true,
                shift: true,
                ..Default::default()
            },
            true,
            false,
        );
        assert_eq!(app.layout.iter().count(), 1);
    }

    #[test]
    fn undo_runs_via_y_when_not_text_focused() {
        let mut app = app_with_history_add();
        let before = app.layout.iter().count();
        app.handle_undo_redo(
            false,
            egui::Modifiers {
                command: true,
                ..Default::default()
            },
            false,
            true,
        );
        assert_eq!(app.layout.iter().count(), before - 1);
    }

    #[test]
    fn rotation_step_rotates_drag() {
        let mut app = TemplateApp::default();
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        app.drag = Some(drag_with(id));
        app.apply_rotation(false);
        assert_eq!(app.drag.as_ref().expect("drag").rotation, Rotation::R90);
        app.apply_rotation(true);
        assert_eq!(app.drag.as_ref().expect("drag").rotation, Rotation::Zero);
    }

    #[test]
    fn rotation_step_without_drag_rotates_selection() {
        let mut app = TemplateApp::default();
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        app.selected.push(id);
        app.apply_rotation(false);
        let b = app.layout.get(id).expect("building present");
        assert_eq!(b.rotation, Rotation::R90);
    }

    fn r_key_input() -> egui::RawInput {
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::R,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn rotation_suppressed_when_text_focused() {
        let mut app = TemplateApp::default();
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        app.drag = Some(drag_with(id));
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(r_key_input(), |ui| {
            ui.ctx()
                .memory_mut(|m| m.request_focus(egui::Id::unique("text_field")));
            app.handle_shortcuts(ui);
        });
        out.textures_delta.clear();
        assert_eq!(app.drag.as_ref().expect("drag").rotation, Rotation::Zero);
    }

    #[test]
    fn rotation_runs_when_text_not_focused() {
        let mut app = TemplateApp::default();
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        app.drag = Some(drag_with(id));
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(r_key_input(), |ui| app.handle_shortcuts(ui));
        out.textures_delta.clear();
        assert_eq!(app.drag.as_ref().expect("drag").rotation, Rotation::R90);
    }
}
