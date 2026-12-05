pub(crate) mod batch;

use std::collections::{HashMap, HashSet};

use tinyvec::TinyVec;

use crate::placement::layout::Layout;
use crate::placement::types::InstanceId;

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
///
/// Note: the live-filter at the top re-creates `selected` and drops stale ids
/// (prune-selection behavior), not a pure "append" — this is intentional.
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
    let mut selected_set: HashSet<InstanceId> = selected.iter().copied().collect();
    for &iid in &ids[lo..=hi] {
        if selected_set.insert(iid) {
            selected.push(iid);
        }
    }
}

/// Apply `(old, new)` remaps to `selected`, removing duplicates. Stale ids
/// are left in place; call `prune_selection` afterwards to drop them.
pub(crate) fn remap_selection(selected: &mut Selection, remaps: &[(InstanceId, InstanceId)]) {
    let mut map: HashMap<InstanceId, InstanceId> = HashMap::new();
    for &(old, new) in remaps {
        map.entry(old).or_insert(new);
    }
    for id in selected.iter_mut() {
        if let Some(&new) = map.get(id) {
            *id = new;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::layout::Layout;
    use crate::placement::types::{Rotation, TilePos};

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
}
