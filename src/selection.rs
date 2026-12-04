use std::collections::{BTreeSet, HashSet};

use tinyvec::TinyVec;

use crate::drag::session::DragSession;
use crate::history::command::Command;
use crate::placement::layout::Layout;
use crate::placement::types::{InstanceId, Rotation, TilePos};

pub(crate) type Selection = TinyVec<[InstanceId; 1]>;

/// Toggle `id` in `selected`. Returns true if the id is now selected.
pub(crate) fn toggle_selection(selected: &mut Selection, id: InstanceId) -> bool {
    if let Some(pos) = selected.iter().position(|&s| s == id) {
        selected.remove(pos);
        false
    } else {
        selected.push(id);
        true
    }
}

/// Extend `selected` with the layout-order range between the first selected id
/// (the anchor) and `id`, inclusive. Used by Shift+click.
pub(crate) fn extend_selection_range(layout: &Layout, selected: &mut Selection, id: InstanceId) {
    let live: Vec<InstanceId> = selected
        .iter()
        .copied()
        .filter(|i| layout.get(*i).is_some())
        .collect();
    *selected = Selection::from(live.as_slice());
    let Some(anchor) = selected.first().copied() else {
        if !selected.contains(&id) {
            selected.push(id);
        }
        return;
    };
    let ids: Vec<InstanceId> = layout.iter().map(|(iid, _)| iid).collect();
    let a = ids.iter().position(|&x| x == anchor);
    let b = ids.iter().position(|&x| x == id);
    let (Some(a), Some(b)) = (a, b) else {
        if !selected.contains(&id) {
            selected.push(id);
        }
        return;
    };
    let (lo, hi) = (a.min(b), a.max(b));
    for &iid in &ids[lo..=hi] {
        if !selected.contains(&iid) {
            selected.push(iid);
        }
    }
}

/// Apply `(old, new)` remaps to `selected`, removing duplicates. Stale ids
/// are left in place; call `prune_selection` afterwards to drop them.
pub(crate) fn remap_selection(selected: &mut Selection, remaps: &[(InstanceId, InstanceId)]) {
    for id in selected.iter_mut() {
        for (old, new) in remaps {
            if *id == *old {
                *id = *new;
                break;
            }
        }
    }
    let mut seen = HashSet::new();
    selected.retain(|id| seen.insert(*id));
}

/// Drop ids that no longer exist in the layout and remove duplicates.
pub(crate) fn prune_selection(layout: &Layout, selected: &mut Selection) {
    let mut seen = HashSet::new();
    selected.retain(|id| layout.get(*id).is_some() && seen.insert(*id));
}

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

/// Build a single Batch command rotating every selected building 90° around
/// the group pivot. Returns None if anything fails (missing building or any
/// placement would overlap another building or another selected building).
pub(crate) fn batch_rotate(layout: &Layout, ids: &Selection) -> Option<Command> {
    let id_set = BTreeSet::from_iter(ids.iter().copied());
    let mut session = DragSession::new(layout, &id_set)?;
    if !session.batch_rotate_preview(layout, Rotation::R90) {
        return None;
    }
    let targets = session.rotate_targets(Rotation::R90);
    build_batch_move_command(layout, targets)
}

/// Build a single Batch command moving every selected building by `delta`.
/// Returns None if anything fails (missing building or any placement would
/// overlap another building or another selected building).
pub(crate) fn batch_move(layout: &Layout, ids: &Selection, delta: TilePos) -> Option<Command> {
    let id_set = BTreeSet::from_iter(ids.iter().copied());
    let mut session = DragSession::new(layout, &id_set)?;
    if !session.batch_move_preview(layout, delta, Rotation::Zero) {
        return None;
    }
    let mut targets = Vec::new();
    for &id in &id_set {
        let b = layout.get(id)?;
        let (pos, _dims) = session.target_pos_for(id, Rotation::Zero, delta)?;
        targets.push((id, pos, b.rotation));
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
        if pos != b.pos || rotation != b.rotation {
            cmds.push(Command::Move {
                instance_id: id,
                from: b.pos,
                to: pos,
                from_rotation: b.rotation,
                to_rotation: rotation,
            });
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
    fn toggle_adds_and_removes() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let mut sel = Selection::new();
        assert!(toggle_selection(&mut sel, id));
        assert!(sel.contains(&id));
        assert!(!toggle_selection(&mut sel, id));
        assert_eq!(sel, Selection::new(), "selection should be empty");
    }

    #[test]
    fn toggle_ignores_nothing_but_toggles() {
        let mut layout = Layout::default();
        let a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let b = layout
            .add("Academy", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("b");
        let mut sel = Selection::from([a].as_slice());
        assert!(toggle_selection(&mut sel, b));
        assert_eq!(sel, Selection::from([a, b].as_slice()));
    }

    #[test]
    fn extend_range_selects_between_anchor_and_id() {
        let (layout, a, b) = add_two();
        let mut sel = Selection::from([a].as_slice());
        extend_selection_range(&layout, &mut sel, b);
        assert!(sel.contains(&a));
        assert!(sel.contains(&b));
    }

    #[test]
    fn extend_range_selects_non_adjacent_range() {
        let mut layout = Layout::default();
        let a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let b = layout
            .add("Academy", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("b");
        let c = layout
            .add("Academy", TilePos { x: 20, y: 0 }, Rotation::Zero)
            .expect("c");
        let mut sel = Selection::from([a].as_slice());
        extend_selection_range(&layout, &mut sel, c);
        assert!(sel.contains(&a));
        assert!(sel.contains(&b));
        assert!(sel.contains(&c));
    }
    #[test]
    fn extend_range_empty_selection_pushes_id() {
        let (layout, a, _) = add_two();
        let mut sel = Selection::new();
        extend_selection_range(&layout, &mut sel, a);
        assert_eq!(sel, Selection::from([a].as_slice()));
    }

    #[test]
    fn extend_range_missing_anchor_pushes_id() {
        let (layout, _, b) = add_two();
        let mut sel = Selection::from([slotmap::KeyData::from_ffi(0xFFFF_FFFE).into()].as_slice());
        extend_selection_range(&layout, &mut sel, b);
        assert!(sel.contains(&b));
    }

    #[test]
    fn extend_range_prunes_stale_anchor() {
        let (layout, a, b) = add_two();
        let stale = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        let mut sel = Selection::from([stale, a].as_slice());
        extend_selection_range(&layout, &mut sel, b);
        assert!(!sel.contains(&stale));
        assert!(sel.contains(&a));
        assert!(sel.contains(&b));
    }

    #[test]
    fn extend_range_missing_id_pushes_id() {
        let (layout, a, _) = add_two();
        let mut sel = Selection::from([a].as_slice());
        let missing = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        extend_selection_range(&layout, &mut sel, missing);
        assert!(sel.contains(&missing));
    }

    #[test]
    fn prune_removes_stale_and_duplicates() {
        let (layout, a, _) = add_two();
        let mut sel =
            Selection::from([a, a, slotmap::KeyData::from_ffi(0xFFFF_FFFE).into()].as_slice());
        prune_selection(&layout, &mut sel);
        assert_eq!(sel, Selection::from([a].as_slice()));
    }

    #[test]
    fn remap_selection_replaces_old_ids_and_drops_stale_and_duplicates() {
        let (mut layout, a, b) = add_two();
        let fresh = layout
            .add("Academy", TilePos { x: 20, y: 0 }, Rotation::Zero)
            .expect("fresh");
        let mut sel = Selection::from([a, b, a].as_slice());
        remap_selection(&mut sel, &[(a, fresh)]);
        assert_eq!(sel, Selection::from([fresh, b].as_slice()));
    }

    #[test]
    fn remap_selection_dedupes_after_remap() {
        let (mut layout, a, b) = add_two();
        let fresh = layout
            .add("Academy", TilePos { x: 20, y: 0 }, Rotation::Zero)
            .expect("fresh");
        let mut sel = Selection::from([a, b].as_slice());
        remap_selection(&mut sel, &[(a, fresh), (b, fresh)]);
        assert_eq!(sel, Selection::from([fresh].as_slice()));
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
        let mut cmd = batch_rotate(&layout, &Selection::from([a, b].as_slice())).expect("batch");
        let mut l = layout.clone();
        cmd.apply(&mut l);
        assert_eq!(l.get(a).expect("a").rotation, Rotation::R90);
        assert_eq!(l.get(b).expect("b").rotation, Rotation::R90);
    }

    fn manual_layout_with_overlap() -> (Layout, InstanceId) {
        let mut layout = Layout::default();
        let id_a = layout.insert_unchecked(&crate::placement::types::PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        });
        layout.insert_unchecked(&crate::placement::types::PlacedBuilding {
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
            batch_rotate(&layout, &Selection::from([id].as_slice())),
            None
        );
    }

    #[test]
    fn batch_rotate_empty_selection_returns_none() {
        let (layout, _, _) = add_two();
        assert_matches!(batch_rotate(&layout, &Selection::new()), None);
    }

    #[test]
    fn batch_rotate_none_for_missing_id() {
        let (layout, a, _) = add_two();
        let missing = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        assert_matches!(
            batch_rotate(&layout, &Selection::from([a, missing].as_slice())),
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
