use itertools::Itertools as _;
use rstar::Envelope as _;

use crate::buildings::types::Rect;
use crate::placement::layout::Layout;
use crate::placement::types::{InstanceId, Rotation, TilePos};
use crate::spatial::torus::{AABBWrapper, to_i32_torus_aabbs};

use super::session::DragSession;

impl DragSession {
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
    pub(crate) fn can_place_group_from_targets(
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
}
