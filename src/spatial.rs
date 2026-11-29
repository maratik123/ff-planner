use rstar::{AABB, RTreeObject};

use crate::buildings::Rect;
use crate::placement::{InstanceId, TilePos};

pub struct IndexedSlice {
    pub id: InstanceId,
    pub envelope: AABB<[i32; 2]>,
}

impl RTreeObject for IndexedSlice {
    type Envelope = AABB<[i32; 2]>;

    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

fn axis_segments(start: i32, len: u32) -> Vec<(i32, i32)> {
    if len == 0 {
        return Vec::new();
    }
    #[expect(
        clippy::cast_possible_wrap,
        reason = "wrapping_add is the intended torus semantics"
    )]
    let end = (start as u32).wrapping_add(len - 1) as i32;
    if start <= end {
        vec![(start, end)]
    } else {
        vec![(start, i32::MAX), (i32::MIN, end)]
    }
}

pub fn to_i32_torus_aabbs(pos: TilePos, dims: Rect) -> Vec<AABB<[i32; 2]>> {
    let xs = axis_segments(pos.x, dims.width);
    let ys = axis_segments(pos.y, dims.height);
    if xs.is_empty() || ys.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(xs.len() * ys.len());
    for &(x0, x1) in &xs {
        for &(y0, y1) in &ys {
            out.push(AABB::from_corners([x0, y0], [x1, y1]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aabb_x_range(a: &AABB<[i32; 2]>) -> (i32, i32) {
        (a.lower()[0], a.upper()[0])
    }

    fn aabb_y_range(a: &AABB<[i32; 2]>) -> (i32, i32) {
        (a.lower()[1], a.upper()[1])
    }

    #[test]
    fn adjacent_rectangles_do_not_overlap_on_x() {
        let a = to_i32_torus_aabbs(
            TilePos { x: 0, y: 0 },
            Rect {
                width: 2,
                height: 2,
            },
        );
        let b = to_i32_torus_aabbs(
            TilePos { x: 2, y: 0 },
            Rect {
                width: 2,
                height: 2,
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
                width: 2,
                height: 2,
            },
        );
        let b = to_i32_torus_aabbs(
            TilePos { x: 0, y: 2 },
            Rect {
                width: 2,
                height: 2,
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
                width: 4,
                height: 1,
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
                width: 3,
                height: 1,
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
                width: 3,
                height: 3,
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
                width: 2,
                height: 2,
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
    fn zero_dimension_returns_empty() {
        let aabbs = to_i32_torus_aabbs(
            TilePos { x: 0, y: 0 },
            Rect {
                width: 0,
                height: 2,
            },
        );
        assert!(aabbs.is_empty(), "expected no AABBs");
    }

    #[test]
    fn indexed_slice_envelope_matches_stored_aabb() {
        let mut map = slotmap::SlotMap::<InstanceId, ()>::with_key();
        let id = map.insert(());
        let envelope = AABB::from_corners([0, 0], [1, 1]);
        let slice = IndexedSlice { id, envelope };
        assert_eq!(slice.envelope(), envelope);
    }
}
