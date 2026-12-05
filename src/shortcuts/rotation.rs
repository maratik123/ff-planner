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

#[cfg(test)]
mod saved_plan_tests {
    use crate::placement::types::InstanceId;
    use crate::selection::Selection;

    #[test]
    fn rotation_works_on_saved_plan() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/data/test/plan.ffplan"))
            .expect("read saved plan");
        let mut app = crate::transfer::import_json(&text).expect("import");
        app.selected = app.layout.iter().map(|(id, _)| id).collect::<Selection>();
        let before: Vec<(InstanceId, crate::placement::types::Rotation)> =
            app.layout.iter().map(|(id, b)| (id, b.rotation)).collect();
        app.apply_rotation(false);
        let after: Vec<(InstanceId, crate::placement::types::Rotation)> =
            app.layout.iter().map(|(id, b)| (id, b.rotation)).collect();
        assert_ne!(before, after, "rotation should change the layout");
    }

    #[test]
    fn drag_rotation_preview_works_on_saved_plan() {
        use crate::drag::session::DragSession;
        use crate::drag::state::{DragEntry, DragState, valid_drag};
        use crate::placement::types::TilePos;
        use std::collections::{BTreeMap, BTreeSet};

        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/data/test/plan.ffplan"))
            .expect("read saved plan");
        let app = crate::transfer::import_json(&text).expect("import");
        let ids: BTreeSet<_> = app.layout.iter().map(|(id, _)| id).collect();

        // Mirror begin_drag: entries + session built from the selected ids.
        let entries: BTreeMap<_, DragEntry> = app
            .layout
            .iter()
            .map(|(id, b)| {
                (
                    id,
                    DragEntry {
                        orig_pos: b.pos,
                        orig_rotation: b.rotation,
                    },
                )
            })
            .collect();
        let session = DragSession::new(&app.layout, &ids).expect("session");
        let mut drag = DragState {
            start_pointer: egui::pos2(0.0, 0.0),
            entries,
            delta: TilePos { x: 0, y: 0 },
            rotation: crate::placement::types::Rotation::R90,
            moved: true,
            session: Some(session),
        };

        assert!(
            valid_drag(&app.layout, &mut drag),
            "drag rotation preview should be valid"
        );
    }
}
