use std::collections::BTreeSet;

use crate::drag::session::DragSession;
use crate::history::command::{Command, move_command};
use crate::placement::layout::Layout;
use crate::placement::types::{InstanceId, Rotation, TilePos};

use super::Selection;

/// Build a single Batch command deleting every id present in the layout.
pub(crate) fn batch_delete(layout: &Layout, ids: &Selection) -> Option<Command> {
    let mut cmds = Vec::new();
    for id in ids {
        if let Some(b) = layout.get(*id) {
            cmds.push(Command::Remove {
                placed: b.clone(),
                id: *id,
            });
        }
    }
    if cmds.is_empty() {
        None
    } else {
        Some(Command::Batch(cmds))
    }
}

/// Build a single Batch command rotating every selected building by `rotation`
/// around the group pivot. Returns None if anything fails (missing building or
/// any placement would overlap another building or another selected building).
pub(crate) fn batch_rotate(
    layout: &Layout,
    ids: &Selection,
    rotation: Rotation,
) -> Option<Command> {
    batch_command(layout, ids, rotation, TilePos { x: 0, y: 0 })
}

/// Build a single Batch command moving every selected building by `delta`.
/// Returns None if anything fails (missing building or any placement would
/// overlap another building or another selected building).
pub(crate) fn batch_move(layout: &Layout, ids: &Selection, delta: TilePos) -> Option<Command> {
    batch_command(layout, ids, Rotation::Zero, delta)
}

/// Shared tail of the batch builders: validate the group placement, then turn
/// the targets into a single Batch command of Moves, skipping no-ops.
/// Returns None if anything fails or no move is needed.
fn batch_command(
    layout: &Layout,
    ids: &Selection,
    rotation: Rotation,
    delta: TilePos,
) -> Option<Command> {
    let id_set = BTreeSet::from_iter(ids.iter().copied());
    let session = DragSession::new(layout, &id_set)?;
    if !session.batch_move_preview(layout, delta, rotation) {
        return None;
    }
    let mut targets = Vec::new();
    for &id in &id_set {
        let b = layout.get(id)?;
        let (pos, _dims) = session.target_pos_for(id, rotation, delta)?;
        targets.push((id, pos, b.rotation + rotation));
    }
    build_batch_move_command(layout, targets)
}

/// Shared tail of the batch builders: turn `targets` into a single Batch
/// command of Moves, skipping no-ops. Returns None if the preview failed or
/// no move is needed.
fn build_batch_move_command(
    layout: &Layout,
    targets: Vec<(InstanceId, TilePos, Rotation)>,
) -> Option<Command> {
    let mut cmds = Vec::new();
    for (id, pos, rotation) in targets {
        let b = layout.get(id)?;
        if let Some(cmd) = move_command(id, b.pos, b.rotation, pos, rotation) {
            cmds.push(cmd);
        }
    }
    if cmds.is_empty() {
        None
    } else {
        Some(Command::Batch(cmds))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::layout::Layout;
    use crate::placement::types::{Rotation, TilePos};
    use std::assert_matches;

    fn add_two() -> (Layout, InstanceId, InstanceId) {
        let mut layout = Layout::default();
        let a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let b = layout
            .add("Academy", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("b");
        (layout, a, b)
    }

    #[test]
    fn batch_delete_removes_each() {
        let (layout, a, b) = add_two();
        let cmd = batch_delete(&layout, &Selection::from([a, b].as_slice())).expect("batch");
        match cmd {
            Command::Batch(cmds) => assert_eq!(cmds.len(), 2),
            _ => panic!("expected Batch"),
        }
    }

    #[test]
    fn batch_delete_empty_when_no_ids() {
        let layout = Layout::default();
        assert_matches!(batch_delete(&layout, &Selection::new()), None);
    }

    #[test]
    fn batch_rotate_valid_when_positions_free() {
        let mut layout = Layout::default();
        let a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let b = layout
            .add("Academy", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("b");
        let mut cmd = batch_rotate(&layout, &Selection::from([a, b].as_slice()), Rotation::R90)
            .expect("batch");
        let mut l = layout.clone();
        cmd.apply(&mut l);
        assert_eq!(l.get(a).expect("a").rotation, Rotation::R90);
        assert_eq!(l.get(b).expect("b").rotation, Rotation::R90);
    }

    fn manual_layout_with_overlap() -> (Layout, InstanceId) {
        let mut layout = Layout::default();
        let id_a = layout.insert_unchecked(crate::placement::types::PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        });
        layout.insert_unchecked(crate::placement::types::PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 2, y: 0 },
            rotation: Rotation::Zero,
        });
        (layout, id_a)
    }

    #[test]
    fn batch_rotate_none_when_rotated_would_overlap() {
        let (layout, id) = manual_layout_with_overlap();
        // Rotated id=0 spans x 0..3, y 0..5 — overlaps id=1 (x 2..7, y 0..4).
        assert_matches!(
            batch_rotate(&layout, &Selection::from([id].as_slice()), Rotation::R90),
            None
        );
    }

    #[test]
    fn batch_rotate_empty_selection_returns_none() {
        let (layout, _, _) = add_two();
        assert_matches!(
            batch_rotate(&layout, &Selection::new(), Rotation::R90),
            None
        );
    }

    #[test]
    fn batch_rotate_none_for_missing_id() {
        let (layout, a, _) = add_two();
        let missing = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        assert_matches!(
            batch_rotate(
                &layout,
                &Selection::from([a, missing].as_slice()),
                Rotation::R90
            ),
            None
        );
    }

    #[test]
    fn batch_delete_ignores_missing_ids() {
        let (layout, a, _) = add_two();
        let missing = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        let cmd = batch_delete(&layout, &Selection::from([a, missing].as_slice())).expect("batch");
        match cmd {
            Command::Batch(cmds) => assert_eq!(cmds.len(), 1),
            _ => panic!("expected Batch"),
        }
    }

    #[test]
    fn batch_move_empty_selection_returns_none() {
        let layout = Layout::default();
        assert_matches!(
            batch_move(&layout, &Selection::new(), TilePos { x: 1, y: 0 }),
            None
        );
    }

    #[test]
    fn batch_move_moves_all_selected() {
        let (layout, a, b) = add_two();
        let mut cmd = batch_move(
            &layout,
            &Selection::from([a, b].as_slice()),
            TilePos { x: 1, y: 0 },
        )
        .expect("batch");
        let mut l = layout.clone();
        cmd.apply(&mut l);
        assert_eq!(l.get(a).expect("a").pos, TilePos { x: 1, y: 0 });
        assert_eq!(l.get(b).expect("b").pos, TilePos { x: 11, y: 0 });
    }

    #[test]
    fn batch_move_none_when_target_overlaps() {
        let (layout, a, _b) = add_two();
        // Move a by +10 in x: would land exactly on b (x 10..15).
        assert_matches!(
            batch_move(
                &layout,
                &Selection::from([a].as_slice()),
                TilePos { x: 10, y: 0 }
            ),
            None
        );
    }

    #[test]
    fn batch_move_none_when_selection_missing() {
        let layout = Layout::default();
        let missing = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        assert_matches!(
            batch_move(
                &layout,
                &Selection::from([missing].as_slice()),
                TilePos { x: 1, y: 0 }
            ),
            None
        );
    }

    #[test]
    fn batch_move_shift_step_moves_five_cells() {
        let (layout, a, _b) = add_two();
        let mut cmd = batch_move(
            &layout,
            &Selection::from([a].as_slice()),
            TilePos { x: 5, y: 0 },
        )
        .expect("batch");
        let mut l = layout.clone();
        cmd.apply(&mut l);
        assert_eq!(l.get(a).expect("a").pos, TilePos { x: 5, y: 0 });
    }
}
