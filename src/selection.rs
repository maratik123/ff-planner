use std::collections::HashSet;

use crate::history::Command;
use crate::placement::{InstanceId, Layout};

/// Toggle `id` in `selected`. Returns true if the id is now selected.
pub(crate) fn toggle_selection(selected: &mut Vec<InstanceId>, id: InstanceId) -> bool {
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
pub(crate) fn extend_selection_range(
    layout: &Layout,
    selected: &mut Vec<InstanceId>,
    id: InstanceId,
) {
    let Some(anchor) = selected.first().copied() else {
        if !selected.contains(&id) {
            selected.push(id);
        }
        return;
    };
    let mut a = None;
    let mut b = None;
    for (i, (iid, _)) in layout.iter().enumerate() {
        if iid == anchor {
            a = Some(i);
        }
        if iid == id {
            b = Some(i);
        }
    }
    let (Some(a), Some(b)) = (a, b) else {
        if !selected.contains(&id) {
            selected.push(id);
        }
        return;
    };
    let (lo, hi) = (a.min(b), a.max(b));
    for (_, (iid, _)) in layout.iter().enumerate().take(hi + 1).skip(lo) {
        if !selected.contains(&iid) {
            selected.push(iid);
        }
    }
}

/// Drop ids that no longer exist in the layout and remove duplicates.
pub(crate) fn prune_selection(layout: &Layout, selected: &mut Vec<InstanceId>) {
    let mut seen = HashSet::new();
    selected.retain(|id| layout.get(*id).is_some() && seen.insert(*id));
}

/// Build a single Batch command deleting every id present in the layout.
pub(crate) fn batch_delete(layout: &Layout, ids: &[InstanceId]) -> Option<Command> {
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

/// Build a single Batch command rotating every selected building 90°.
/// Returns None if anything fails (missing building or any placement would
/// overlap another building or another selected building).
pub(crate) fn batch_rotate(layout: &Layout, ids: &[InstanceId]) -> Option<Command> {
    let ignore: HashSet<InstanceId> = ids.iter().copied().collect();
    let cache = crate::placement::OccupiedCells::new(layout);
    let mut cmds = Vec::new();
    for id in ids {
        let b = layout.get(*id)?;
        let new = b.rotation.next();
        if !cache.can_place_ignoring(&b.building_identifier, b.pos, new, &ignore) {
            return None;
        }
        cmds.push(Command::Rotate {
            instance_id: *id,
            from: b.rotation,
            to: new,
        });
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
    use crate::placement::{Layout, Rotation, TilePos};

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
        let mut sel = Vec::new();
        assert!(toggle_selection(&mut sel, id));
        assert!(sel.contains(&id));
        assert!(!toggle_selection(&mut sel, id));
        assert!(sel.is_empty(), "selection should be empty");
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
        let mut sel = vec![a];
        assert!(toggle_selection(&mut sel, b));
        assert_eq!(sel, vec![a, b]);
    }

    #[test]
    fn extend_range_selects_between_anchor_and_id() {
        let (layout, a, b) = add_two();
        let mut sel = vec![a];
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
        let mut sel = vec![a];
        extend_selection_range(&layout, &mut sel, c);
        assert!(sel.contains(&a));
        assert!(sel.contains(&b));
        assert!(sel.contains(&c));
    }
    #[test]
    fn extend_range_empty_selection_pushes_id() {
        let (layout, a, _) = add_two();
        let mut sel = Vec::new();
        extend_selection_range(&layout, &mut sel, a);
        assert_eq!(sel, vec![a]);
    }

    #[test]
    fn extend_range_missing_anchor_pushes_id() {
        let (mut layout, _, b) = add_two();
        let mut sel = vec![slotmap::KeyData::from_ffi(0xFFFF_FFFE).into()];
        extend_selection_range(&layout, &mut sel, b);
        assert!(sel.contains(&b));
    }

    #[test]
    fn extend_range_missing_id_pushes_id() {
        let (mut layout, a, _) = add_two();
        let mut sel = vec![a];
        let missing = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        extend_selection_range(&layout, &mut sel, missing);
        assert!(sel.contains(&missing));
    }

    #[test]
    fn prune_removes_stale_and_duplicates() {
        let (mut layout, a, _) = add_two();
        let mut sel = vec![a, a, slotmap::KeyData::from_ffi(0xFFFF_FFFE).into()];
        prune_selection(&layout, &mut sel);
        assert_eq!(sel, vec![a]);
    }

    #[test]
    fn batch_delete_removes_each() {
        let (layout, a, b) = add_two();
        let cmd = batch_delete(&layout, &[a, b]).expect("batch");
        match cmd {
            Command::Batch(cmds) => assert_eq!(cmds.len(), 2),
            _ => panic!("expected Batch"),
        }
    }

    #[test]
    fn batch_delete_empty_when_no_ids() {
        let layout = Layout::default();
        assert!(batch_delete(&layout, &[]).is_none());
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
        let cmd = batch_rotate(&layout, &[a, b]).expect("batch");
        let mut l = layout.clone();
        cmd.apply(&mut l);
        assert_eq!(l.get(a).expect("a").rotation, Rotation::R90);
        assert_eq!(l.get(b).expect("b").rotation, Rotation::R90);
    }

    fn manual_layout_with_overlap() -> (Layout, InstanceId) {
        let mut layout = Layout::default();
        let id_a = layout.insert_unchecked_for_test(crate::placement::PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        });
        let id_b = layout.insert_unchecked_for_test(crate::placement::PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 2, y: 0 },
            rotation: Rotation::Zero,
        });
        let _ = id_b;
        (layout, id_a)
    }

    #[test]
    fn batch_rotate_none_when_rotated_would_overlap() {
        let (layout, id) = manual_layout_with_overlap();
        // Rotated id=0 spans x 0..3, y 0..5 — overlaps id=1 (x 2..7, y 0..4).
        assert!(batch_rotate(&layout, &[id]).is_none());
    }

    #[test]
    fn batch_rotate_none_for_missing_id() {
        let (mut layout, a, _) = add_two();
        let missing = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        assert!(batch_rotate(&layout, &[a, missing]).is_none());
    }

    #[test]
    fn batch_delete_ignores_missing_ids() {
        let (mut layout, a, _) = add_two();
        let missing = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        let cmd = batch_delete(&layout, &[a, missing]).expect("batch");
        match cmd {
            Command::Batch(cmds) => assert_eq!(cmds.len(), 1),
            _ => panic!("expected Batch"),
        }
    }
}
