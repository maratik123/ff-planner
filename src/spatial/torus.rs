use itertools::Itertools as _;
use rstar::AABB;
use std::collections::BTreeSet;
use std::num::NonZeroU32;
use tinyvec::{TinyVec, tiny_vec};

use crate::buildings::types::Rect;
use crate::clamp::clamp_non_zero_u32_to_i32;
use crate::placement::types::TilePos;

// Exists only because TinyVec<[T; N]> requires T: Default, and rstar's AABB
// has no Default impl. Transparent newtype; no behavior or semantics.
#[derive(Clone, Debug, Copy, PartialEq, Eq, Ord, PartialOrd, Hash)]
pub(crate) struct AABBWrapper(pub(crate) AABB<[i32; 2]>);

impl Default for AABBWrapper {
    fn default() -> Self {
        AABB::from_corners([0, 0], [0, 0]).into()
    }
}

impl From<AABB<[i32; 2]>> for AABBWrapper {
    fn from(value: AABB<[i32; 2]>) -> Self {
        Self(value)
    }
}

impl From<AABBWrapper> for AABB<[i32; 2]> {
    fn from(AABBWrapper(value): AABBWrapper) -> Self {
        value
    }
}

/// Compute the torus segments for one axis (max 2 segments).
fn torus_range(start: i32, len: NonZeroU32) -> TinyVec<[(i32, i32); 1]> {
    let len = clamp_non_zero_u32_to_i32(len);
    let end = start.wrapping_add(len - 1);
    if start <= end {
        tiny_vec!([(i32, i32); 1] => (start, end))
    } else {
        tiny_vec!([(i32, i32); 1] => (start, i32::MAX), (i32::MIN, end))
    }
}

/// Compute the torus AABBs for a rect (max 4)
pub(crate) fn to_i32_torus_aabbs(pos: TilePos, dims: Rect) -> TinyVec<[AABBWrapper; 1]> {
    let xs = torus_range(pos.x, dims.width);
    let ys = torus_range(pos.y, dims.height);
    xs.iter()
        .cartesian_product(ys.iter())
        .map(|(&(x0, x1), &(y0, y1))| AABB::from_corners([x0, y0], [x1, y1]).into())
        .collect()
}

// get_collisions calls this per candidate; the intersection needs each
// candidate's occupied cells, so caching them would cost extra memory for
// little gain.
pub(crate) fn torus_cells(pos: TilePos, dims: Rect) -> BTreeSet<TilePos> {
    let mut cells = BTreeSet::new();
    torus_cells_into(pos, dims, &mut cells);
    cells
}

pub(crate) fn torus_cells_into(pos: TilePos, dims: Rect, out: &mut BTreeSet<TilePos>) {
    let height = clamp_non_zero_u32_to_i32(dims.height);
    let width = clamp_non_zero_u32_to_i32(dims.width);
    for dy in 0..height {
        for dx in 0..width {
            out.insert(TilePos {
                x: pos.x.wrapping_add(dx),
                y: pos.y.wrapping_add(dy),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aabb_x_range(AABBWrapper(a): &AABBWrapper) -> (i32, i32) {
        (a.lower()[0], a.upper()[0])
    }

    fn aabb_y_range(AABBWrapper(a): &AABBWrapper) -> (i32, i32) {
        (a.lower()[1], a.upper()[1])
    }

    #[test]
    fn adjacent_rectangles_do_not_overlap_on_x() {
        let a = to_i32_torus_aabbs(
            TilePos { x: 0, y: 0 },
            Rect {
                width: NonZeroU32::new(2).expect("nonzero"),
                height: NonZeroU32::new(2).expect("nonzero"),
            },
        );
        let b = to_i32_torus_aabbs(
            TilePos { x: 2, y: 0 },
            Rect {
                width: NonZeroU32::new(2).expect("nonzero"),
                height: NonZeroU32::new(2).expect("nonzero"),
            },
        );
        assert_eq!(a.len(), 1);
        assert_eq!(b.len(), 1);
        let (ax0, ax1) = aabb_x_range(&a[0]);
        let (bx0, bx1) = aabb_x_range(&b[0]);
        assert!(
            ax1 < bx0,
            "adjacent rects must not overlap: {ax0}..{ax1} vs {bx0}..{bx1}"
        );
    }

    #[test]
    fn adjacent_rectangles_do_not_overlap_on_y() {
        let a = to_i32_torus_aabbs(
            TilePos { x: 0, y: 0 },
            Rect {
                width: NonZeroU32::new(2).expect("nonzero"),
                height: NonZeroU32::new(2).expect("nonzero"),
            },
        );
        let b = to_i32_torus_aabbs(
            TilePos { x: 0, y: 2 },
            Rect {
                width: NonZeroU32::new(2).expect("nonzero"),
                height: NonZeroU32::new(2).expect("nonzero"),
            },
        );
        assert_eq!(a.len(), 1);
        assert_eq!(b.len(), 1);
        let (ay0, ay1) = aabb_y_range(&a[0]);
        let (by0, by1) = aabb_y_range(&b[0]);
        assert!(
            ay1 < by0,
            "adjacent rects must not overlap: {ay0}..{ay1} vs {by0}..{by1}"
        );
    }

    #[test]
    fn crossing_zero_is_single_segment() {
        let aabbs = to_i32_torus_aabbs(
            TilePos { x: -2, y: 0 },
            Rect {
                width: NonZeroU32::new(4).expect("nonzero"),
                height: NonZeroU32::new(1).expect("nonzero"),
            },
        );
        assert_eq!(aabbs.len(), 1);
        let (x0, x1) = aabb_x_range(&aabbs[0]);
        assert_eq!((x0, x1), (-2, 1));
    }

    #[test]
    fn wrap_through_one_edge_produces_two_pieces() {
        let aabbs = to_i32_torus_aabbs(
            TilePos {
                x: i32::MAX - 1,
                y: 0,
            },
            Rect {
                width: NonZeroU32::new(3).expect("nonzero"),
                height: NonZeroU32::new(1).expect("nonzero"),
            },
        );
        assert_eq!(aabbs.len(), 2);
        let mut ranges: Vec<(i32, i32)> = aabbs.iter().map(aabb_x_range).collect();
        ranges.sort_unstable();
        assert_eq!(
            ranges,
            vec![(i32::MIN, -i32::MAX - 1), (i32::MAX - 1, i32::MAX)]
        );
    }

    #[test]
    fn corner_wrap_produces_four_pieces() {
        let aabbs = to_i32_torus_aabbs(
            TilePos {
                x: i32::MAX - 1,
                y: i32::MAX - 1,
            },
            Rect {
                width: NonZeroU32::new(3).expect("nonzero"),
                height: NonZeroU32::new(3).expect("nonzero"),
            },
        );
        assert_eq!(aabbs.len(), 4);
        for a in &aabbs {
            let (x0, x1) = aabb_x_range(a);
            let (y0, y1) = aabb_y_range(a);
            assert!(x0 <= x1 && y0 <= y1);
        }
    }

    #[test]
    fn no_panic_at_max_edge() {
        let aabbs = to_i32_torus_aabbs(
            TilePos {
                x: i32::MAX,
                y: i32::MAX,
            },
            Rect {
                width: NonZeroU32::new(2).expect("nonzero"),
                height: NonZeroU32::new(2).expect("nonzero"),
            },
        );
        assert_eq!(aabbs.len(), 4);
        for a in &aabbs {
            let (x0, x1) = aabb_x_range(a);
            let (y0, y1) = aabb_y_range(a);
            assert!(x0 <= x1 && y0 <= y1);
        }
    }

    #[test]
    fn length_over_i32_max_does_not_panic_and_stays_valid() {
        let aabbs = to_i32_torus_aabbs(
            TilePos { x: 0, y: 0 },
            Rect {
                width: NonZeroU32::new(u32::MAX).expect("nonzero"),
                height: NonZeroU32::new(2).expect("nonzero"),
            },
        );
        assert_eq!(aabbs.len(), 1);
        let (x0, x1) = aabb_x_range(&aabbs[0]);
        assert_eq!((x0, x1), (0, i32::MAX - 1));
    }

    #[test]
    fn clamp_non_zero_u32_to_i32_clamps_to_i32_max() {
        assert_eq!(
            clamp_non_zero_u32_to_i32(NonZeroU32::new(u32::MAX).expect("nonzero")),
            i32::MAX
        );
        assert_eq!(
            clamp_non_zero_u32_to_i32(NonZeroU32::new(i32::MAX as u32).expect("nonzero")),
            i32::MAX
        );
    }
}
