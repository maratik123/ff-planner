use crate::app::TemplateApp;
use crate::canvas::geometry::next_rotation_steps;

impl TemplateApp {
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
}
