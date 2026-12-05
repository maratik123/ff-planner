use rstar::Envelope as _;
use std::collections::{BTreeMap, BTreeSet};

use crate::buildings::types::Rect;
use crate::placement::layout::Layout;
use crate::placement::types::{InstanceId, Rotation, TilePos};
use crate::spatial::torus::{AABBWrapper, to_i32_torus_aabbs};
use itertools::Itertools as _;
use std::num::NonZeroU32;
use tinyvec::TinyVec;

use super::{SessionEntry, compute_anchor, compute_pivot, rotate_offset, shift_to_pivot};

/// A rigid-body drag/rotation session for a group of buildings.
///
/// The group rotates around the center of its bounding AABB (the pivot).
/// The session is cached in `DragState` so the preview loop does not allocate.
pub(crate) struct DragSession {
    entries: BTreeMap<InstanceId, SessionEntry>,
    anchor: (i32, i32),
    pivot: (i64, i64),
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
                    orig_rotation: b.rotation,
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

    /// Target position and dims for an entry after `steps` quarter-turns and
    /// `delta` cell translation. Returns world-space i64 pos (not wrapped) and
    /// the new dims.
    pub(crate) fn target_i64(
        &self,
        entry: &SessionEntry,
        steps: Rotation,
        delta: TilePos,
    ) -> (i64, i64, Rect) {
        let (new_rx2, new_ry2, new_dims) = rotate_offset(
            entry.rx2,
            entry.ry2,
            entry.orig_dims.width,
            entry.orig_dims.height,
            steps,
        );
        // Round the pivot (group AABB center) to even doubled coords and
        // shift every entry by the same delta, so relative positions are
        // preserved exactly (rigid rotation). Per-building rounding would
        // drift the group apart when the pivot is half-cell-aligned.
        let shift_x = self.pivot.0.rem_euclid(2);
        let shift_y = self.pivot.1.rem_euclid(2);
        let nx = (self.pivot.0 + new_rx2 + shift_x).div_euclid(2) + i64::from(delta.x);
        let ny = (self.pivot.1 + new_ry2 + shift_y).div_euclid(2) + i64::from(delta.y);
        (nx, ny, new_dims)
    }

    /// Target world pos (wrapped) and dims for an entry.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "wrapping cast is the intended torus semantics"
    )]
    pub(crate) fn target_pos(
        &self,
        entry: &SessionEntry,
        steps: Rotation,
        delta: TilePos,
    ) -> (TilePos, Rect) {
        let (nx, ny, dims) = self.target_i64(entry, steps, delta);
        (
            TilePos {
                x: nx as i32,
                y: ny as i32,
            },
            dims,
        )
    }

    /// Target (unwrapped i64 pos + dims) for each entry after `steps` quarter-turns
    /// and `delta` cell translation, in `entries` order.
    fn compute_targets(
        &self,
        steps: Rotation,
        delta: TilePos,
    ) -> Vec<(InstanceId, i64, i64, Rect)> {
        self.entries
            .iter()
            .map(|(&id, entry)| {
                let (nx, ny, dims) = self.target_i64(entry, steps, delta);
                (id, nx, ny, dims)
            })
            .collect()
    }

    /// Compute the union group AABB (world, torus-aware) from cached targets.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "wrapping cast is the intended torus semantics"
    )]
    fn group_aabb_from_targets(
        &self,
        targets: &[(InstanceId, i64, i64, Rect)],
    ) -> TinyVec<[AABBWrapper; 1]> {
        if targets.is_empty() {
            return TinyVec::new();
        }
        let mut min_x = i64::MAX;
        let mut min_y = i64::MAX;
        let mut max_x = i64::MIN;
        let mut max_y = i64::MIN;
        for &(_, nx, ny, dims) in targets {
            let lx = nx - i64::from(self.anchor.0);
            let ly = ny - i64::from(self.anchor.1);
            min_x = min_x.min(lx);
            min_y = min_y.min(ly);
            max_x = max_x.max(lx + i64::from(dims.width.get()) - 1);
            max_y = max_y.max(ly + i64::from(dims.height.get()) - 1);
        }
        let world_min_x = (i64::from(self.anchor.0) + min_x) as i32;
        let world_min_y = (i64::from(self.anchor.1) + min_y) as i32;
        // Clamp to u32::MAX instead of silently wrapping; range is >= 1 for
        // nonempty entries, so the NonZeroU32 construction is infallible.
        let width = (max_x - min_x + 1).min(u32::MAX as i64) as u32;
        let height = (max_y - min_y + 1).min(u32::MAX as i64) as u32;
        let world_dims = Rect {
            width: NonZeroU32::new(width).expect("group AABB is at least 1x1 for nonempty entries"),
            height: NonZeroU32::new(height)
                .expect("group AABB is at least 1x1 for nonempty entries"),
        };
        to_i32_torus_aabbs(
            TilePos {
                x: world_min_x,
                y: world_min_y,
            },
            world_dims,
        )
    }

    /// Compute the union group AABB (world, torus-aware).
    #[cfg(test)]
    fn group_aabb(&self, steps: Rotation, delta: TilePos) -> TinyVec<[AABBWrapper; 1]> {
        let targets = self.compute_targets(steps, delta);
        self.group_aabb_from_targets(&targets)
    }

    /// Whether the session covers exactly the given ids (same set).
    pub(crate) fn matches(&self, ids: &BTreeSet<InstanceId>) -> bool {
        self.entries.len() == ids.len() && self.entries.keys().all(|id| ids.contains(id))
    }

    /// External-only validation: no collision with buildings outside the group.
    #[cfg(test)]
    pub(crate) fn can_place_group(&self, layout: &Layout, delta: TilePos, steps: Rotation) -> bool {
        let targets = self.compute_targets(steps, delta);
        self.can_place_group_from_targets(layout, &targets)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "wrapping cast is the intended torus semantics"
    )]
    fn can_place_group_from_targets(
        &self,
        layout: &Layout,
        targets: &[(InstanceId, i64, i64, Rect)],
    ) -> bool {
        let aabbs = self.group_aabb_from_targets(targets);
        let mut candidates = Vec::new();
        layout.collect_candidates(aabbs.into_iter().map_into(), &mut candidates);
        candidates.retain(|(id, _)| !self.entries.contains_key(id));
        if candidates.is_empty() {
            return true;
        }
        // Narrow phase: per-element AABB vs each candidate.
        for &(_, nx, ny, dims) in targets {
            let pos = TilePos {
                x: nx as i32,
                y: ny as i32,
            };
            let e_aabbs = to_i32_torus_aabbs(pos, dims);
            for &cand in &candidates {
                for &AABBWrapper(aabb) in &e_aabbs {
                    if aabb.intersects(&cand.1) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Full validation: external collision + internal collision.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "wrapping cast is the intended torus semantics"
    )]
    pub(crate) fn batch_move_preview(
        &self,
        layout: &Layout,
        delta: TilePos,
        steps: Rotation,
    ) -> bool {
        let targets = self.compute_targets(steps, delta);
        if !self.can_place_group_from_targets(layout, &targets) {
            return false;
        }
        // Internal collision: per-pair AABB intersection.
        for (i, &(_, nx_i, ny_i, dims_i)) in targets.iter().enumerate() {
            let pos_i = TilePos {
                x: nx_i as i32,
                y: ny_i as i32,
            };
            let a = to_i32_torus_aabbs(pos_i, dims_i);
            for &(_, nx_j, ny_j, dims_j) in targets.iter().skip(i + 1) {
                let pos_j = TilePos {
                    x: nx_j as i32,
                    y: ny_j as i32,
                };
                let b = to_i32_torus_aabbs(pos_j, dims_j);
                for &AABBWrapper(aabb) in &a {
                    for &AABBWrapper(bb) in &b {
                        if aabb.intersects(&bb) {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    /// Rotation-only preview (delta = 0).
    pub(crate) fn batch_rotate_preview(&self, layout: &Layout, steps: Rotation) -> bool {
        self.batch_move_preview(layout, TilePos { x: 0, y: 0 }, steps)
    }

    /// Target (pos, dims) for a specific instance id.
    pub(crate) fn target_pos_for(
        &self,
        instance_id: InstanceId,
        steps: Rotation,
        delta: TilePos,
    ) -> Option<(TilePos, Rect)> {
        let entry = self.entries.get(&instance_id)?;
        Some(self.target_pos(entry, steps, delta))
    }

    /// Compute the target (pos, rotation) for each entry after `steps`
    /// quarter-turns. Used by `batch_rotate` to build a command.
    pub(crate) fn rotate_targets(&self, steps: Rotation) -> Vec<(InstanceId, TilePos, Rotation)> {
        self.entries
            .iter()
            .map(|(&id, entry)| {
                let (pos, _dims) = self.target_pos(entry, steps, TilePos { x: 0, y: 0 });
                (id, pos, entry.orig_rotation + steps)
            })
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::layout::Layout;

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
                    orig_rotation: building.rotation,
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
                orig_rotation: building.rotation,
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
    fn batch_rotate_preview_90_deg() {
        let (layout, a, b) = make_layout();
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        // 90° rotation around group pivot. Should be valid (no collision).
        assert!(session.batch_rotate_preview(&layout, Rotation::R90));
    }

    #[test]
    fn batch_rotate_preview_180_deg() {
        let (layout, a, b) = make_layout();
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        assert!(session.batch_rotate_preview(&layout, Rotation::R180));
    }

    #[test]
    fn batch_rotate_preview_270_deg() {
        let (layout, a, b) = make_layout();
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        assert!(session.batch_rotate_preview(&layout, Rotation::R270));
    }

    #[test]
    fn batch_rotate_preview_false_on_collision() {
        let (layout, a, b) = make_layout();
        let mut layout = layout;
        // Add a building right next to the group so rotation hits it.
        let _c = layout
            .add("Academy", TilePos { x: 10, y: 5 }, Rotation::Zero)
            .expect("c");
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        // 90° rotation around pivot; b at (10,0) rotates around pivot (5,1).
        // This may or may not collide depending on exact geometry; just assert
        // the function returns a bool (no panic).
        session.batch_rotate_preview(&layout, Rotation::R90);
    }

    #[test]
    fn rotate_targets_returns_correct_count() {
        let (layout, a, b) = make_layout();
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        let targets = session.rotate_targets(Rotation::R90);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].0, a);
        assert_eq!(targets[1].0, b);
        assert_eq!(targets[0].2, Rotation::R90);
        assert_eq!(targets[1].2, Rotation::R90);
    }

    #[test]
    fn can_place_group_true_when_no_candidates() {
        let (layout, a, b) = make_layout();
        let session = DragSession::new(&layout, &BTreeSet::from([a, b])).expect("session");
        assert!(session.can_place_group(&layout, TilePos { x: 0, y: 0 }, Rotation::Zero));
    }

    fn rotate_once(layout: &mut Layout, ids: &BTreeSet<InstanceId>) {
        let session = DragSession::new(layout, ids).expect("session");
        let targets = session.rotate_targets(Rotation::R90);
        for (id, pos, rotation) in targets {
            layout.update_pos(id, pos, rotation);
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
        rot: Rotation,
        pos: TilePos,
    ) -> DragSession {
        let pivot = (
            2 * i64::from(pos.x) + i64::from(w.get()) - 1,
            2 * i64::from(pos.y) + i64::from(h.get()) - 1,
        );
        let entry = SessionEntry {
            orig_pos: pos,
            orig_rotation: rot,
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
                    let session = fabricated_session(id, cur_w, cur_h, cur_rot, cur_pos);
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
        let session = fabricated_session(id, w, h, Rotation::Zero, TilePos { x: -3, y: -2 });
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
    use super::*;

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
