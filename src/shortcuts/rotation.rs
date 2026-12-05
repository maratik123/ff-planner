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
    use crate::app::TemplateApp;
    use crate::placement::types::InstanceId;
    use crate::selection::Selection;

    #[test]
    fn rotation_works_on_saved_plan() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/data/test/plan.ffplan"
        ))
        .expect("read saved plan");
        let mut app = crate::transfer::import_json(&text).expect("import");
        app.selected = app.layout.iter().map(|(id, _)| id).collect::<Selection>();
        let before: Vec<(
            InstanceId,
            crate::placement::types::TilePos,
            crate::placement::types::Rotation,
        )> = app
            .layout
            .iter()
            .map(|(id, b)| (id, b.pos, b.rotation))
            .collect();
        let aabb_center = |app: &TemplateApp| {
            let mut min = (i32::MAX, i32::MAX);
            let mut max = (i32::MIN, i32::MIN);
            for b in app.layout.iter().map(|(_, b)| b) {
                let dims =
                    crate::placement::types::rotation_dims(&b.building_identifier, b.rotation)
                        .expect("dims");
                min.0 = min.0.min(b.pos.x);
                min.1 = min.1.min(b.pos.y);
                max.0 = max.0.max(b.pos.x + dims.width.get().cast_signed());
                max.1 = max.1.max(b.pos.y + dims.height.get().cast_signed());
            }
            ((min.0 + max.0) as f64 / 2.0, (min.1 + max.1) as f64 / 2.0)
        };
        let center_before = aabb_center(&app);
        app.apply_rotation(false);
        let after: Vec<(
            InstanceId,
            crate::placement::types::TilePos,
            crate::placement::types::Rotation,
        )> = app
            .layout
            .iter()
            .map(|(id, b)| (id, b.pos, b.rotation))
            .collect();
        let changed = after
            .iter()
            .zip(before.iter())
            .filter(|((_, p1, r1), (_, p0, r0))| p1 != p0 || r1 != r0)
            .count();
        assert_eq!(
            changed,
            before.len(),
            "every selected building should rotate"
        );
        let center_after = aabb_center(&app);
        assert!(
            (center_before.0 - center_after.0).abs() < 1.0
                && (center_before.1 - center_after.1).abs() < 1.0,
            "group AABB center should be preserved (rigid rotation)"
        );
    }

    #[test]
    fn drag_rotation_preview_works_on_saved_plan() {
        use crate::drag::session::DragSession;
        use crate::drag::state::{DragEntry, DragState, valid_drag};
        use crate::placement::types::TilePos;
        use std::collections::{BTreeMap, BTreeSet};

        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/data/test/plan.ffplan"
        ))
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
