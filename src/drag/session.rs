use std::collections::{BTreeMap, BTreeSet};

use crate::placement::layout::Layout;
use crate::placement::types::InstanceId;

use super::{SessionEntry, compute_anchor, compute_pivot, shift_to_pivot};

/// A rigid-body drag/rotation session for a group of buildings.
///
/// The group rotates around the center of its bounding AABB (the pivot).
/// The session is cached in `DragState` so the preview loop does not allocate.
pub(crate) struct DragSession {
    pub(crate) entries: BTreeMap<InstanceId, SessionEntry>,
    pub(crate) anchor: (i32, i32),
    pub(crate) pivot: (i64, i64),
}

impl DragSession {
    pub(crate) fn new(layout: &Layout, ids: &BTreeSet<InstanceId>) -> Option<Self> {
        if ids.is_empty() {
            return None;
        }
        let mut entries = BTreeMap::new();
        for &id in ids {
            let b = layout.get(id)?;
            let orig_dims =
                crate::placement::types::rotation_dims(&b.building_identifier, b.rotation)?;
            entries.insert(
                id,
                SessionEntry {
                    orig_pos: b.pos,
                    orig_dims,
                    rx2: 0,
                    ry2: 0,
                },
            );
        }
        let anchor = compute_anchor(entries.values())?;
        let pivot = compute_pivot(entries.values_mut(), anchor);
        let pivot_local2 = (
            pivot.0 - 2 * i64::from(anchor.0),
            pivot.1 - 2 * i64::from(anchor.1),
        );
        shift_to_pivot(entries.values_mut(), pivot_local2);

        Some(Self {
            entries,
            anchor,
            pivot,
        })
    }

    /// Whether the session covers exactly the given ids (same set).
    pub(crate) fn matches(&self, ids: &BTreeSet<InstanceId>) -> bool {
        self.entries.len() == ids.len() && self.entries.keys().all(|id| ids.contains(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buildings::types::Rect;
    use crate::placement::layout::Layout;
    use std::num::NonZeroU32;

    use crate::placement::types::{Rotation, TilePos};

    use super::super::{SessionEntry, compute_anchor, compute_pivot, shift_to_pivot};

    fn make_layout() -> (Layout, InstanceId, InstanceId) {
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
    fn compute_anchor_returns_first_entry_in_iteration_order() {
        let (layout, a, b) = make_layout();
        let mut entries = BTreeMap::new();
        for &id in &[a, b] {
            let building = layout.get(id).expect("building");
            let orig_dims = crate::placement::types::rotation_dims(
                &building.building_identifier,
                building.rotation,
            )
            .expect("dims");
            entries.insert(
                id,
                SessionEntry {
                    orig_pos: building.pos,
                    orig_dims,
                    rx2: 0,
                    ry2: 0,
                },
            );
        }
        let anchor = compute_anchor(entries.values()).expect("entries nonempty");
        // Lowest instance id (a) is first in BTreeMap iteration order.
        assert_eq!(anchor, (0, 0));
    }

    #[test]
    fn matches_checks_exact_id_set() {
        let (layout, a, b) = make_layout();
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        assert!(session.matches(&BTreeSet::from([a, b])));
        assert!(!session.matches(&BTreeSet::from([a])));
        assert!(!session.matches(&BTreeSet::from([b])));
    }

    #[test]
    fn group_aabb_nonempty_group_returns_correct_dims() {
        let (layout, a, b) = make_layout();
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        let aabbs = session.group_aabb(Rotation::Zero, TilePos { x: 0, y: 0 });
        assert_eq!(aabbs.len(), 1);
        let aabb = aabbs[0].0;
        // Group AABB spans x 0..=14, y 0..=3 (two 5x4 academies at x=0 and x=10).
        assert_eq!((aabb.lower()[0], aabb.upper()[0]), (0, 14));
        assert_eq!((aabb.lower()[1], aabb.upper()[1]), (0, 3));
    }

    #[test]
    fn group_aabb_empty_entries_returns_empty() {
        let session = DragSession {
            anchor: (0, 0),
            pivot: (0, 0),
            entries: BTreeMap::new(),
        };
        assert!(
            session
                .group_aabb(Rotation::Zero, TilePos { x: 0, y: 0 })
                .is_empty()
        );
    }

    #[test]
    fn compute_pivot_and_shift_to_pivot_center_group() {
        let (layout, a, b) = make_layout();
        let mut entries = Vec::new();
        for &id in &[a, b] {
            let building = layout.get(id).expect("building");
            let orig_dims = crate::placement::types::rotation_dims(
                &building.building_identifier,
                building.rotation,
            )
            .expect("dims");
            entries.push(SessionEntry {
                orig_pos: building.pos,
                orig_dims,
                rx2: 0,
                ry2: 0,
            });
        }
        let anchor = compute_anchor(entries.iter()).expect("entries nonempty");
        assert_eq!(anchor, (0, 0));
        let pivot = compute_pivot(entries.iter_mut(), anchor);
        assert_eq!(pivot, (14, 3));
        let pivot_local2 = (
            pivot.0 - 2 * i64::from(anchor.0),
            pivot.1 - 2 * i64::from(anchor.1),
        );
        shift_to_pivot(entries.iter_mut(), pivot_local2);
        // Entry a (top-left 0,0, 5x4): rx2 = 0 - 14 = -14, ry2 = 0 - 3 = -3.
        assert_eq!((entries[0].rx2, entries[0].ry2), (-14, -3));
        // Entry b (top-left 10,0, 5x4): rx2 = 20 - 14 = 6, ry2 = -3.
        assert_eq!((entries[1].rx2, entries[1].ry2), (6, -3));
    }

    #[test]
    fn new_builds_sorted_moving_ids_and_offsets() {
        let (layout, a, b) = make_layout();
        let session = DragSession::new(&layout, &BTreeSet::from([b, a])).expect("session");
        assert_eq!(session.entries.keys().collect::<Vec<_>>(), vec![&a, &b]);
        // Pivot is center of group AABB (doubled coords). Academy is 5x4:
        // group AABB spans x 0..=14, y 0..=3, so pivot = (0+14, 0+3) = (14, 3).
        let (px, py) = session.pivot;
        assert_eq!(px, 14);
        assert_eq!(py, 3);
    }

    #[test]
    fn batch_move_preview_true_when_no_collision() {
        let (layout, a, b) = make_layout();
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        assert!(session.batch_move_preview(&layout, TilePos { x: 5, y: 0 }, Rotation::Zero));
    }

    #[test]
    fn batch_move_preview_false_on_external_collision() {
        let (layout, a, b) = make_layout();
        // Add a building in the way.
        let mut layout = layout;
        layout
            .add("Academy", TilePos { x: 5, y: 0 }, Rotation::Zero)
            .expect("c");
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        // Move group by (5, 0): a lands at (5,0) which is occupied by c.
        assert!(!session.batch_move_preview(&layout, TilePos { x: 5, y: 0 }, Rotation::Zero));
    }

    #[test]
    fn batch_move_preview_false_on_internal_collision() {
        // Rotation/move of a valid group preserves relative positions, so
        // internal overlap cannot arise from a real layout. Force one by
        // mutating the session entries directly, then assert the internal
        // collision check rejects it.
        let (layout, a, b) = make_layout();
        let mut session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        let (pos_a, _) = session.target_pos(
            session.entries.get(&a).expect("a"),
            Rotation::Zero,
            TilePos { x: 0, y: 0 },
        );
        let (ax, ay) = (pos_a.x, pos_a.y);
        if let Some(entry) = session.entries.get_mut(&b) {
            // Make b land on a: target = pivot + rx2 + shift (steps=Zero, shift=1).
            entry.rx2 = 2 * i64::from(ax) - session.pivot.0 - 1;
            entry.ry2 = 2 * i64::from(ay) - session.pivot.1 - 1;
        }
        assert!(!session.batch_move_preview(&layout, TilePos { x: 0, y: 0 }, Rotation::Zero));
    }

    #[test]
    fn batch_move_preview_true_at_i32_max_boundary() {
        let mut layout = Layout::default();
        let a = layout
            .add(
                "Academy",
                TilePos {
                    x: i32::MAX - 1,
                    y: 0,
                },
                Rotation::Zero,
            )
            .expect("a");
        let b = layout
            .add(
                "Academy",
                TilePos {
                    x: i32::MAX - 1,
                    y: 5,
                },
                Rotation::Zero,
            )
            .expect("b");
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        // Move by (2, 0): a lands at i32::MAX+1 (wraps to i32::MIN), b at i32::MAX+1.
        // Both should still be valid (no collision).
        assert!(session.batch_move_preview(&layout, TilePos { x: 2, y: 0 }, Rotation::Zero));
    }

    #[test]
    fn can_place_group_true_when_no_candidates() {
        let (layout, a, b) = make_layout();
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        assert!(session.can_place_group(&layout, TilePos { x: 0, y: 0 }, Rotation::Zero));
    }

    fn rotate_once(layout: &mut Layout, ids: &BTreeSet<InstanceId>) {
        let session = DragSession::new(layout, ids).expect("session");
        for &id in ids {
            let b = layout.get(id).expect("building");
            let (pos, _dims) = session
                .target_pos_for(id, Rotation::R90, TilePos { x: 0, y: 0 })
                .expect("target");
            layout.update_pos(id, pos, b.rotation + Rotation::R90);
        }
    }

    #[test]
    fn four_rotations_single_half_integer_axis() {
        // Storehouse is 4x3 (one half-integer axis).
        let mut layout = Layout::default();
        let id = layout
            .add("Storehouse", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let orig_pos = TilePos { x: 0, y: 0 };
        for _ in 0..4 {
            rotate_once(&mut layout, &BTreeSet::from([id]));
        }
        let b = layout.get(id).expect("b");
        assert_eq!(b.pos, orig_pos);
        assert_eq!(b.rotation, Rotation::Zero);
    }

    #[test]
    fn four_rotations_both_half_integer_axes() {
        // Brewery is 4x4 (both axes half-integer).
        let mut layout = Layout::default();
        let id = layout
            .add("Brewery", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let orig_pos = TilePos { x: 0, y: 0 };
        for _ in 0..4 {
            rotate_once(&mut layout, &BTreeSet::from([id]));
        }
        let b = layout.get(id).expect("b");
        assert_eq!(b.pos, orig_pos);
        assert_eq!(b.rotation, Rotation::Zero);
    }

    #[test]
    fn four_rotations_group_drift() {
        // Two Storehouses side by side; group AABB has half-integer center.
        let mut layout = Layout::default();
        let a = layout
            .add("Storehouse", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let b = layout
            .add("Academy", TilePos { x: 5, y: 0 }, Rotation::Zero)
            .expect("b");
        let orig_a = TilePos { x: 0, y: 0 };
        let orig_b = TilePos { x: 5, y: 0 };
        for _ in 0..4 {
            rotate_once(&mut layout, &BTreeSet::from([a, b]));
        }
        let ba = layout.get(a).expect("a");
        let bb = layout.get(b).expect("b");
        assert_eq!(ba.pos, orig_a);
        assert_eq!(bb.pos, orig_b);
        assert_eq!(ba.rotation, Rotation::Zero);
        assert_eq!(bb.rotation, Rotation::Zero);
    }

    #[test]
    fn four_rotations_nonzero_orig_rotation() {
        let mut layout = Layout::default();
        let id = layout
            .add("Storehouse", TilePos { x: 0, y: 0 }, Rotation::R90)
            .expect("a");
        let orig_pos = TilePos { x: 0, y: 0 };
        let orig_rotation = Rotation::R90;
        for _ in 0..4 {
            rotate_once(&mut layout, &BTreeSet::from([id]));
        }
        let b = layout.get(id).expect("b");
        assert_eq!(b.pos, orig_pos);
        assert_eq!(b.rotation, orig_rotation);
    }

    #[test]
    fn can_place_group_detects_collision_on_wrapped_tail() {
        let mut layout = Layout::default();
        let _candidate = layout
            .add(
                "Academy",
                TilePos {
                    x: i32::MAX - 1,
                    y: 0,
                },
                Rotation::Zero,
            )
            .expect("candidate");
        let group = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("group");
        let session = DragSession::new(&layout, &BTreeSet::from([group])).expect("session");
        // Move the group to i32::MIN: its AABB overlaps the candidate's
        // wrapped tail slice (i32::MIN..=i32::MIN+3).
        assert!(!session.can_place_group(&layout, TilePos { x: i32::MIN, y: 0 }, Rotation::Zero));
    }

    #[test]
    fn four_rotations_across_torus_seam() {
        // Storehouse 4x3 at x = i32::MAX - 1: crosses the i32::MAX -> i32::MIN seam.
        let mut layout = Layout::default();
        let id = layout
            .add(
                "Storehouse",
                TilePos {
                    x: i32::MAX - 1,
                    y: 0,
                },
                Rotation::Zero,
            )
            .expect("a");
        let orig_pos = TilePos {
            x: i32::MAX - 1,
            y: 0,
        };
        for _ in 0..4 {
            rotate_once(&mut layout, &BTreeSet::from([id]));
        }
        let b = layout.get(id).expect("b");
        assert_eq!(b.pos, orig_pos);
        assert_eq!(b.rotation, Rotation::Zero);
    }

    fn fabricated_session(
        id: InstanceId,
        w: NonZeroU32,
        h: NonZeroU32,
        pos: TilePos,
    ) -> DragSession {
        let pivot = (
            2 * i64::from(pos.x) + i64::from(w.get()) - 1,
            2 * i64::from(pos.y) + i64::from(h.get()) - 1,
        );
        let entry = SessionEntry {
            orig_pos: pos,
            orig_dims: Rect {
                width: w,
                height: h,
            },
            rx2: -(i64::from(w.get()) - 1),
            ry2: -(i64::from(h.get()) - 1),
        };
        DragSession {
            anchor: (pos.x, pos.y),
            pivot,
            entries: BTreeMap::from_iter([(id, entry)]),
        }
    }

    #[test]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "test geometry is small; wrapping cast is fine"
    )]
    fn four_rotations_property_all_dims_and_orig_rotations() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let dims_pairs = [
            (
                NonZeroU32::new(1).expect("nonzero"),
                NonZeroU32::new(1).expect("nonzero"),
            ),
            (
                NonZeroU32::new(2).expect("nonzero"),
                NonZeroU32::new(3).expect("nonzero"),
            ),
            (
                NonZeroU32::new(3).expect("nonzero"),
                NonZeroU32::new(3).expect("nonzero"),
            ),
            (
                NonZeroU32::new(4).expect("nonzero"),
                NonZeroU32::new(3).expect("nonzero"),
            ),
            (
                NonZeroU32::new(4).expect("nonzero"),
                NonZeroU32::new(4).expect("nonzero"),
            ),
            (
                NonZeroU32::new(5).expect("nonzero"),
                NonZeroU32::new(2).expect("nonzero"),
            ),
            (
                NonZeroU32::new(1).expect("nonzero"),
                NonZeroU32::new(4).expect("nonzero"),
            ),
            (
                NonZeroU32::new(3).expect("nonzero"),
                NonZeroU32::new(5).expect("nonzero"),
            ),
            (
                NonZeroU32::new(5).expect("nonzero"),
                NonZeroU32::new(5).expect("nonzero"),
            ),
        ];
        let orig_rots = [Rotation::Zero, Rotation::R90];
        for &(w, h) in &dims_pairs {
            for &orig_rot in &orig_rots {
                let mut cur_w = w;
                let mut cur_h = h;
                let mut cur_rot = orig_rot;
                let mut cur_pos = TilePos { x: 0, y: 0 };
                for _ in 0..4 {
                    let session = fabricated_session(id, cur_w, cur_h, cur_pos);
                    let entry = &session.entries[&id];
                    let (nx, ny, new_dims) =
                        session.target_i64(entry, Rotation::R90, TilePos { x: 0, y: 0 });
                    cur_pos = TilePos {
                        x: nx as i32,
                        y: ny as i32,
                    };
                    cur_w = new_dims.width;
                    cur_h = new_dims.height;
                    cur_rot += Rotation::R90;
                }
                assert_eq!(
                    cur_pos,
                    TilePos { x: 0, y: 0 },
                    "dims {w}x{h} rot {orig_rot:?}"
                );
                assert_eq!(cur_rot, orig_rot, "dims {w}x{h} rot {orig_rot:?}");
            }
        }
    }

    #[test]
    fn four_rotations_group_property() {
        // Two real buildings with different dims and a half-integer group center.
        let offsets = [(0i32, 0i32, 5i32, 0i32), (0i32, 0i32, 5i32, 4i32)];
        for &(ax, ay, bx, by) in &offsets {
            let mut layout = Layout::default();
            let a = layout
                .add("Storehouse", TilePos { x: ax, y: ay }, Rotation::Zero)
                .expect("a");
            let b = layout
                .add("Academy", TilePos { x: bx, y: by }, Rotation::Zero)
                .expect("b");
            let orig_a = TilePos { x: ax, y: ay };
            let orig_b = TilePos { x: bx, y: by };
            for _ in 0..4 {
                rotate_once(&mut layout, &BTreeSet::from([a, b]));
            }
            let ba = layout.get(a).expect("a");
            let bb = layout.get(b).expect("b");
            assert_eq!(ba.pos, orig_a, "offsets {ax},{ay} {bx},{by}");
            assert_eq!(bb.pos, orig_b, "offsets {ax},{ay} {bx},{by}");
            assert_eq!(ba.rotation, Rotation::Zero);
            assert_eq!(bb.rotation, Rotation::Zero);
        }
    }

    #[test]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "test geometry is small; wrapping cast is the intended torus semantics"
    )]
    fn target_i64_negative_coords_and_torus_wrap() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: -3, y: -2 }, Rotation::Zero)
            .expect("a");
        let w = NonZeroU32::new(5).expect("nonzero");
        let h = NonZeroU32::new(4).expect("nonzero");
        let session = fabricated_session(id, w, h, TilePos { x: -3, y: -2 });
        let entry = &session.entries[&id];
        let (nx, ny, _) = session.target_i64(entry, Rotation::Zero, TilePos { x: 1, y: -1 });
        assert_eq!((nx, ny), (-2, -3));
        // Delta pushing across the torus seam: target_i64 stays unwrapped.
        let (nx, ny, _) = session.target_i64(entry, Rotation::Zero, TilePos { x: i32::MAX, y: 0 });
        assert_eq!(nx, -3i64 + i64::from(i32::MAX));
        assert_eq!(ny, -2);
        // target_pos wraps the unwrapped value into i32.
        let (pos, _) = session.target_pos(entry, Rotation::Zero, TilePos { x: i32::MAX, y: 0 });
        assert_eq!(pos.x, (-3i64 + i64::from(i32::MAX)) as i32);
        assert_eq!(pos.y, -2);
    }

    #[test]
    fn group_aabb_saturates_oversized_span() {
        let (layout, a, b) = make_layout();
        let mut session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        // Force an oversized span: move b far away in local doubled coords.
        let entry_b = session.entries.get_mut(&b).expect("b");
        entry_b.rx2 = 2 * (i64::from(u32::MAX) + 1);
        let aabbs = session.group_aabb(Rotation::Zero, TilePos { x: 0, y: 0 });
        assert_eq!(aabbs.len(), 1);
        let aabb = aabbs[0].0;
        // Width saturates to u32::MAX, clamped to i32::MAX by torus_range.
        assert_eq!(aabb.upper()[0] - aabb.lower()[0] + 1, i32::MAX);
    }
}

#[cfg(test)]
mod panic_tests {
    use crate::buildings::types::Rect;
    use crate::placement::types::Rotation;
    use std::num::NonZeroU32;

    use super::super::rotate_offset;

    #[test]
    fn rotate_offset_does_not_panic_for_steps_beyond_four() {
        let w = NonZeroU32::new(4).expect("nonzero");
        let h = NonZeroU32::new(3).expect("nonzero");
        let _: (i64, i64, Rect) = rotate_offset(0, 0, w, h, 5.into());
        let _: (i64, i64, Rect) = rotate_offset(0, 0, w, h, 255.into());
    }

    #[test]
    fn rotate_offset_steps_beyond_four_match_modulo_four() {
        let w = NonZeroU32::new(4).expect("nonzero");
        let h = NonZeroU32::new(3).expect("nonzero");
        assert_eq!(
            rotate_offset(0, 0, w, h, Rotation::R270),
            rotate_offset(0, 0, w, h, 7.into())
        );
        assert_eq!(
            rotate_offset(0, 0, w, h, Rotation::R90),
            rotate_offset(0, 0, w, h, 5.into())
        );
    }
}
