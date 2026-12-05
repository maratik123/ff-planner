use egui::Pos2;
use std::collections::{BTreeMap, BTreeSet};

use crate::app::TemplateApp;
use crate::drag::session::DragSession;
use crate::drag::state::{DragEntry, DragState, drag_delta, pending_move, should_apply_drag};
use crate::placement::types::{InstanceId, Rotation, TilePos};
use crate::selection::Selection;

use super::geometry::{DRAG_THRESHOLD_PX, cell_size, hit_building};

impl TemplateApp {
    pub(crate) fn begin_drag(&mut self, rect: egui::Rect, pointer: Pos2) {
        let Some(id) = hit_building(&self.layout, rect, self.pan, self.zoom, pointer) else {
            return;
        };
        crate::selection::prune_selection(&self.layout, &mut self.selected);
        if self.selected.is_empty() {
            // All selection entries were stale (e.g. after undo): refuse the
            // drag instead of degrading to panning.
            self.drag = Some(DragState {
                start_pointer: pointer,
                entries: BTreeMap::new(),
                delta: TilePos { x: 0, y: 0 },
                rotation: Rotation::Zero,
                moved: false,
                session: None,
            });
            return;
        }
        if !self.selected.contains(&id) {
            self.selected = Selection::from([id]);
        }
        let entries: BTreeMap<InstanceId, DragEntry> = self
            .selected
            .iter()
            .filter_map(|&sid| {
                self.layout.get(sid).cloned().map(|b| {
                    (
                        sid,
                        DragEntry {
                            orig_pos: b.pos,
                            orig_rotation: b.rotation,
                        },
                    )
                })
            })
            .collect();
        if entries.is_empty() {
            self.drag = Some(DragState {
                start_pointer: pointer,
                entries: BTreeMap::new(),
                delta: TilePos { x: 0, y: 0 },
                rotation: Rotation::Zero,
                moved: false,
                session: None,
            });
            return;
        }
        let ids = BTreeSet::from_iter(entries.keys().copied());
        let session = DragSession::new(&self.layout, &ids);
        self.drag = Some(DragState {
            start_pointer: pointer,
            entries,
            delta: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
            moved: false,
            session,
        });
    }

    pub(crate) fn update_drag(&mut self, pointer: Pos2) {
        let cell = cell_size(self.zoom);
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        let delta_px = pointer - drag.start_pointer;
        if delta_px.length() >= DRAG_THRESHOLD_PX {
            drag.moved = true;
        }
        if drag.moved
            && let Some(d) = drag_delta(delta_px, cell)
        {
            drag.delta = d;
        }
    }

    pub(crate) fn finish_drag(&mut self) {
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        if drag.entries.is_empty() {
            return;
        }
        let Some(cmd) = pending_move(&self.layout, &mut drag) else {
            if should_apply_drag(&drag) {
                self.status_message = Some("Move not allowed".to_owned());
            }
            return;
        };
        self.history.exec(cmd, &mut self.layout);
        // Selection persists; ids may have been pruned already.
        crate::selection::prune_selection(&self.layout, &mut self.selected);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begin_drag_refuses_when_selection_is_all_stale() {
        let mut app = TemplateApp::default();
        app.layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let stale = app
            .layout
            .add("Graveyard", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add valid");
        app.layout.remove(stale);
        app.selected = Selection::from([stale]);
        let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0));
        app.begin_drag(rect, egui::pos2(8.0, 8.0));
        let drag = app.drag.as_ref().expect("drag recorded as refused");
        assert!(drag.entries.is_empty());
        assert!(app.selected.is_empty());
    }

    #[test]
    fn finish_drag_sets_message_on_invalid_drop() {
        let mut app = TemplateApp::default();
        app.layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 5 }, Rotation::Zero)
            .expect("add valid");
        let session = DragSession::new(&app.layout, &BTreeSet::from([id])).expect("session");
        app.drag = Some(DragState {
            start_pointer: egui::pos2(0.0, 0.0),
            entries: BTreeMap::from([(
                id,
                DragEntry {
                    orig_pos: TilePos { x: 0, y: 5 },
                    orig_rotation: Rotation::Zero,
                },
            )]),
            delta: TilePos { x: 2, y: -3 },
            rotation: Rotation::Zero,
            moved: true,
            session: Some(session),
        });
        app.finish_drag();
        assert_eq!(app.status_message.as_deref(), Some("Move not allowed"));
    }

    #[test]
    fn finish_drag_stays_silent_when_not_moved() {
        let mut app = TemplateApp::default();
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let session = DragSession::new(&app.layout, &BTreeSet::from([id])).expect("session");
        app.drag = Some(DragState {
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
            session: Some(session),
        });
        app.finish_drag();
        assert!(app.status_message.is_none());
    }
}
