use egui::{Pos2, Vec2};
use std::collections::{BTreeMap, BTreeSet};

use crate::canvas::geometry::clamp_to_i32;
use crate::history::command::{Command, move_command};
use crate::placement::layout::Layout;
use crate::placement::types::{InstanceId, Rotation, TilePos};

use super::session::DragSession;

/// One building captured at the start of a drag.
pub(crate) struct DragEntry {
    pub(crate) orig_pos: TilePos,
    pub(crate) orig_rotation: Rotation,
}

/// Transient state for an in-progress drag of a selection of buildings.
pub(crate) struct DragState {
    pub(crate) start_pointer: Pos2,
    pub(crate) entries: BTreeMap<InstanceId, DragEntry>,
    pub(crate) delta: TilePos,
    pub(crate) rotation: Rotation,
    pub(crate) moved: bool,
    pub(crate) session: Option<DragSession>,
}

/// Destination tile for a drag: the original position shifted by the pointer delta.
/// Returns `None` when the cell size is unusable (zero/negative/non-finite).
pub(crate) fn drag_target_pos(orig_pos: TilePos, delta_px: Vec2, cell: f32) -> Option<TilePos> {
    if !cell.is_finite() || cell <= 0.0 {
        return None;
    }
    Some(TilePos {
        x: orig_pos.x + clamp_to_i32((delta_px.x / cell).round()),
        y: orig_pos.y + clamp_to_i32((delta_px.y / cell).round()),
    })
}

pub(crate) fn drag_delta(delta_px: Vec2, cell: f32) -> Option<TilePos> {
    drag_target_pos(TilePos { x: 0, y: 0 }, delta_px, cell)
}

pub(crate) fn rotation_changed(drag: &DragState) -> bool {
    drag.rotation != Rotation::Zero
}

pub(crate) fn position_changed(drag: &DragState) -> bool {
    drag.delta != TilePos { x: 0, y: 0 }
}

/// Whether a finished drag should be committed as a single Batch command.
pub(crate) fn should_apply_drag(drag: &DragState) -> bool {
    drag.moved && (position_changed(drag) || rotation_changed(drag))
}

/// Whether every entry in a drag would be valid at its target (ignoring all
/// selected buildings, then checking they don't collide with each other).
pub(crate) fn valid_drag(layout: &Layout, drag: &mut DragState) -> bool {
    let Some(session) = drag.session.as_mut() else {
        return false;
    };
    session.batch_move_preview(layout, drag.delta, drag.rotation)
}

/// Ids present in the drag whose building still exists in the layout.
fn filter_valid_entries(layout: &Layout, drag: &DragState) -> BTreeSet<InstanceId> {
    drag.entries
        .keys()
        .copied()
        .filter(|id| layout.get(*id).is_some())
        .collect()
}

/// Reuse the cached session when it already covers exactly these ids;
/// rebuild only when stale or missing. Returns false if the session cannot be built.
fn ensure_session(layout: &Layout, drag: &mut DragState, valid_ids: &BTreeSet<InstanceId>) -> bool {
    let reuse = drag.session.as_ref().is_some_and(|s| s.matches(valid_ids));
    if reuse {
        return true;
    }
    match DragSession::new(layout, valid_ids) {
        Some(session) => {
            drag.session = Some(session);
            true
        }
        None => false,
    }
}

/// Build the Move commands for the valid entries. Stale entries are skipped;
/// no-op moves are dropped.
fn build_move_cmds(drag: &DragState, valid_ids: &BTreeSet<InstanceId>) -> Option<Command> {
    let session = drag.session.as_ref()?;
    let mut cmds = Vec::new();
    for &instance_id in valid_ids {
        let Some(e) = drag.entries.get(&instance_id) else {
            continue;
        };
        let Some((to, _)) = session.target_pos_for(instance_id, drag.rotation, drag.delta) else {
            continue;
        };
        let to_rot = e.orig_rotation + drag.rotation;
        if let Some(cmd) = move_command(instance_id, e.orig_pos, e.orig_rotation, to, to_rot) {
            cmds.push(cmd);
        }
    }
    if cmds.is_empty() {
        None
    } else {
        Some(Command::Batch(cmds))
    }
}

/// The undoable command for a finished drag, or `None` if the drop should be cancelled.
pub(crate) fn pending_move(layout: &Layout, drag: &mut DragState) -> Option<Command> {
    if !should_apply_drag(drag) {
        return None;
    }
    // Stale entries are dropped up front; the session is rebuilt from the
    // entries still present so the valid remainder still applies.
    let valid_ids = filter_valid_entries(layout, drag);
    if valid_ids.is_empty() {
        return None;
    }
    if !ensure_session(layout, drag, &valid_ids) {
        return None;
    }
    if !valid_drag(layout, drag) {
        return None;
    }
    build_move_cmds(drag, &valid_ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::assert_matches;
    use std::collections::BTreeSet;

    fn entry(x: i32, y: i32) -> DragEntry {
        DragEntry {
            orig_pos: TilePos { x, y },
            orig_rotation: Rotation::Zero,
        }
    }

    fn drag_with(layout: &Layout, entries: BTreeMap<InstanceId, DragEntry>) -> DragState {
        let ids = BTreeSet::from_iter(entries.keys().copied());
        let session = DragSession::new(layout, &ids);
        DragState {
            start_pointer: Pos2::ZERO,
            entries,
            delta: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
            moved: true,
            session,
        }
    }

    #[test]
    fn drag_target_pos_rounds_delta_to_nearest_cell() {
        let d = drag_target_pos(TilePos { x: 2, y: 2 }, Vec2::new(40.0, -30.0), 16.0);
        assert_eq!(d, Some(TilePos { x: 5, y: 0 }));
    }

    #[test]
    fn drag_target_pos_returns_none_for_unusable_cell() {
        assert_eq!(
            drag_target_pos(TilePos { x: 0, y: 0 }, Vec2::new(40.0, 0.0), 0.0),
            None
        );
        assert_eq!(
            drag_target_pos(TilePos { x: 0, y: 0 }, Vec2::new(40.0, 0.0), -1.0),
            None
        );
        assert_eq!(
            drag_target_pos(TilePos { x: 0, y: 0 }, Vec2::new(40.0, 0.0), f32::NAN),
            None
        );
    }

    #[test]
    fn drag_target_pos_rounds_halves() {
        let d = drag_target_pos(TilePos { x: 0, y: 0 }, Vec2::new(12.0, 12.0), 16.0);
        assert_eq!(d, Some(TilePos { x: 1, y: 1 }));
    }

    #[test]
    fn drag_delta_rounds_to_nearest_cell() {
        let d = drag_delta(Vec2::new(40.0, -30.0), 16.0);
        assert_eq!(d, Some(TilePos { x: 3, y: -2 }));
    }

    #[test]
    fn should_apply_drag_false_when_not_moved() {
        let id = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        let mut d = drag_with(&Layout::default(), BTreeMap::from([(id, entry(0, 0))]));
        d.moved = false;
        d.delta = TilePos { x: 5, y: 5 };
        assert!(!should_apply_drag(&d));
    }

    #[test]
    fn should_apply_drag_false_when_unchanged() {
        let id = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        let d = drag_with(&Layout::default(), BTreeMap::from([(id, entry(0, 0))]));
        assert!(!should_apply_drag(&d));
    }

    #[test]
    fn should_apply_drag_true_on_position_change() {
        let id = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        let mut d = drag_with(&Layout::default(), BTreeMap::from([(id, entry(0, 0))]));
        d.delta = TilePos { x: 1, y: 0 };
        assert!(should_apply_drag(&d));
    }

    #[test]
    fn should_apply_drag_true_on_rotation_change_only() {
        let id = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        let mut d = drag_with(&Layout::default(), BTreeMap::from([(id, entry(0, 0))]));
        d.rotation = Rotation::R90;
        assert!(should_apply_drag(&d));
    }

    #[test]
    fn pending_move_returns_none_when_drop_invalid() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let id = layout
            .add("Academy", TilePos { x: 0, y: 5 }, Rotation::Zero)
            .expect("add valid");
        let mut d = drag_with(&layout, BTreeMap::from([(id, entry(0, 5))]));
        d.delta = TilePos { x: 2, y: -3 }; // lands inside first building
        assert_matches!(pending_move(&layout, &mut d), None);
    }

    #[test]
    fn pending_move_returns_none_without_change() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let mut d = drag_with(&layout, BTreeMap::from([(id, entry(0, 0))]));
        assert_matches!(pending_move(&layout, &mut d), None);
    }

    #[test]
    fn pending_move_returns_batch_when_valid() {
        let mut layout = Layout::default();
        let a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let b = layout
            .add("Academy", TilePos { x: 0, y: 5 }, Rotation::Zero)
            .expect("add valid");
        let mut d = drag_with(
            &layout,
            BTreeMap::from([(a, entry(0, 0)), (b, entry(0, 5))]),
        );
        d.delta = TilePos { x: 5, y: 0 };
        let cmd = pending_move(&layout, &mut d).expect("cmd");
        match cmd {
            Command::Batch(cmds) => {
                assert_eq!(cmds.len(), 2);
                assert!(matches!(cmds[0], Command::Move { instance_id, .. } if instance_id == a));
                assert!(matches!(cmds[1], Command::Move { instance_id, .. } if instance_id == b));
            }
            _ => panic!("expected Batch"),
        }
    }

    #[test]
    fn pending_move_returns_partial_batch_when_entry_missing() {
        let mut layout = Layout::default();
        let a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let b = layout
            .add("Academy", TilePos { x: 0, y: 5 }, Rotation::Zero)
            .expect("add valid");
        assert!(layout.remove(b));
        let mut d = drag_with(
            &layout,
            BTreeMap::from([(a, entry(0, 0)), (b, entry(0, 5))]),
        );
        d.delta = TilePos { x: 5, y: 0 };
        let cmd = pending_move(&layout, &mut d).expect("cmd");
        match cmd {
            Command::Batch(cmds) => {
                assert_eq!(cmds.len(), 1);
                assert!(matches!(cmds[0], Command::Move { instance_id, .. } if instance_id == a));
            }
            _ => panic!("expected Batch"),
        }
    }

    #[test]
    fn valid_drag_ignores_self_buildings() {
        let mut layout = Layout::default();
        let a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let b = layout
            .add("Academy", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let mut d = drag_with(
            &layout,
            BTreeMap::from([(a, entry(0, 0)), (b, entry(10, 0))]),
        );
        d.delta = TilePos { x: 0, y: 0 };
        d.rotation = Rotation::Zero;
        assert!(valid_drag(&layout, &mut d));
    }
}
