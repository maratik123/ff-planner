use std::num::NonZeroU32;

use crate::buildings::types::Rect;
use crate::placement::types::{Rotation, TilePos};

/// One element of a drag/rotation session, with its local offset from the
/// group pivot. `rx2`/`ry2` are doubled-cell i64 offsets (half-cell units),
/// contiguous (no torus wrapping).
#[derive(Debug, Clone)]
pub(crate) struct SessionEntry {
    pub(crate) orig_pos: TilePos,
    pub(crate) orig_dims: Rect,
    pub(crate) rx2: i64,
    pub(crate) ry2: i64,
}

/// Rotate a local offset by `steps` quarter-turns (CW, screen coords y-down).
/// `rx2`/`ry2` are doubled-cell i64 offsets of the top-left corner from the
/// group pivot. `w`/`h` are the current dims before rotation. Returns the new
/// doubled-cell top-left offset and the new dims.
pub(crate) fn rotate_offset(
    rx2: i64,
    ry2: i64,
    w: NonZeroU32,
    h: NonZeroU32,
    steps: Rotation,
) -> (i64, i64, Rect) {
    let cx = rx2 + i64::from(w.get()) - 1;
    let cy = ry2 + i64::from(h.get()) - 1;
    let (rcx, rcy, new_w, new_h) = match steps {
        Rotation::Zero => (cx, cy, w, h),
        Rotation::R90 => (-cy, cx, h, w),
        Rotation::R180 => (-cx, -cy, w, h),
        Rotation::R270 => (cy, -cx, h, w),
    };
    let new_rx2 = rcx - i64::from(new_w.get()) + 1;
    let new_ry2 = rcy - i64::from(new_h.get()) + 1;
    (
        new_rx2,
        new_ry2,
        Rect {
            width: new_w,
            height: new_h,
        },
    )
}

/// Anchor is the `orig_pos` of the first entry in iteration order (lowest instance id, since entries are a `BTreeMap`).
pub(crate) fn compute_anchor<'a>(
    mut entries: impl Iterator<Item = &'a SessionEntry>,
) -> Option<(i32, i32)> {
    let first = entries.next()?;
    Some((first.orig_pos.x, first.orig_pos.y))
}

/// Set each entry's local doubled-cell offset relative to `anchor` and return
/// the world-space pivot (doubled coords): the center of the group AABB.
pub(crate) fn compute_pivot<'a>(
    entries: impl Iterator<Item = &'a mut SessionEntry>,
    anchor: (i32, i32),
) -> (i64, i64) {
    let mut min_x = i64::MAX;
    let mut min_y = i64::MAX;
    let mut max_x = i64::MIN;
    let mut max_y = i64::MIN;
    for e in entries {
        let lx = e.orig_pos.x.wrapping_sub(anchor.0) as i64;
        let ly = e.orig_pos.y.wrapping_sub(anchor.1) as i64;
        min_x = min_x.min(lx);
        min_y = min_y.min(ly);
        max_x = max_x.max(lx + i64::from(e.orig_dims.width.get()) - 1);
        max_y = max_y.max(ly + i64::from(e.orig_dims.height.get()) - 1);
        e.rx2 = 2 * lx;
        e.ry2 = 2 * ly;
    }
    let pivot_local2 = (min_x + max_x, min_y + max_y);
    (
        2 * i64::from(anchor.0) + pivot_local2.0,
        2 * i64::from(anchor.1) + pivot_local2.1,
    )
}

/// Shift local doubled-cell offsets so the pivot sits at (0, 0).
pub(crate) fn shift_to_pivot<'a>(
    entries: impl Iterator<Item = &'a mut SessionEntry>,
    pivot_local2: (i64, i64),
) {
    for e in entries {
        e.rx2 -= pivot_local2.0;
        e.ry2 -= pivot_local2.1;
    }
}

pub(crate) mod command;
pub(crate) mod geometry;
pub(crate) mod session;
pub(crate) mod state;
pub(crate) mod validation;
