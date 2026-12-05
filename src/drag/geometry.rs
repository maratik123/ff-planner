use std::num::NonZeroU32;

use crate::buildings::types::Rect;
use crate::placement::types::{InstanceId, Rotation, TilePos};
use crate::spatial::torus::{AABBWrapper, to_i32_torus_aabbs};
use tinyvec::TinyVec;

use super::session::DragSession;
use super::{SessionEntry, rotate_offset};

impl DragSession {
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
    pub(crate) fn compute_targets(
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
    pub(crate) fn group_aabb_from_targets(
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
    pub(crate) fn group_aabb(&self, steps: Rotation, delta: TilePos) -> TinyVec<[AABBWrapper; 1]> {
        let targets = self.compute_targets(steps, delta);
        self.group_aabb_from_targets(&targets)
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
}
