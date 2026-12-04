use itertools::Itertools as _;
use rstar::{AABB, RTree, RTreeObject};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroU32;
use tinyvec::{TinyVec, tiny_vec};

use crate::buildings::parse::building_def;
use crate::buildings::types::Rect;
use crate::placement::types::{InstanceId, PlacedBuilding, TilePos};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IndexedSlice {
    pub(crate) id: InstanceId,
    pub(crate) envelope: AABB<[i32; 2]>,
}

impl RTreeObject for IndexedSlice {
    type Envelope = AABB<[i32; 2]>;

    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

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

/// Clamp a u32 length to the i32 range so torus math never wraps.
fn clamp_signed(v: u32) -> i32 {
    v.min(i32::MAX as u32).cast_signed()
}

/// Compute the torus segments for one axis (max 2 segments).
fn torus_range(start: i32, len: NonZeroU32) -> TinyVec<[(i32, i32); 1]> {
    let len = len.get().min(i32::MAX as u32);
    let end = start.wrapping_add(clamp_signed(len - 1));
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

fn slices_for(id: InstanceId, building: &PlacedBuilding) -> Vec<IndexedSlice> {
    let Some(def) = building_def(&building.building_identifier) else {
        return Vec::new();
    };
    let dims = building.rotation.dimensions(def.grid);
    to_i32_torus_aabbs(building.pos, dims)
        .into_iter()
        .map(|AABBWrapper(envelope)| IndexedSlice { id, envelope })
        .collect()
}

pub(crate) fn torus_cells(pos: TilePos, dims: Rect) -> HashSet<TilePos> {
    let mut cells = HashSet::new();
    for dy in 0..dims.height.get() {
        for dx in 0..dims.width.get() {
            cells.insert(TilePos {
                x: pos.x.wrapping_add(clamp_signed(dx)),
                y: pos.y.wrapping_add(clamp_signed(dy)),
            });
        }
    }
    cells
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SpatialIndex {
    tree: RTree<IndexedSlice>,
    buildings: HashMap<InstanceId, PlacedBuilding>,
}

impl SpatialIndex {
    pub(crate) fn from_buildings<'a>(
        buildings: impl Iterator<Item = (InstanceId, &'a PlacedBuilding)>,
    ) -> Self {
        let buildings: Vec<(InstanceId, &PlacedBuilding)> = buildings.collect();
        let slices: Vec<IndexedSlice> = buildings
            .iter()
            .flat_map(|(id, b)| slices_for(*id, b))
            .collect();
        let meta = buildings
            .iter()
            .map(|(id, b)| (*id, (*b).clone()))
            .collect();
        Self {
            tree: RTree::bulk_load(slices),
            buildings: meta,
        }
    }

    pub(crate) fn insert(&mut self, id: InstanceId, building: &PlacedBuilding) {
        for slice in slices_for(id, building) {
            self.tree.insert(slice);
        }
        self.buildings.insert(id, building.clone());
    }

    // Known limitation: O(n) scan of the tree per removal; fine for the
    // current building counts, revisit if the tree grows large.
    pub(crate) fn remove(&mut self, id: InstanceId) {
        let slices: Vec<(InstanceId, AABB<[i32; 2]>)> = self
            .tree
            .iter()
            .filter(|s| s.id == id)
            .map(|s| (s.id, s.envelope))
            .collect();
        for (id, envelope) in slices {
            self.tree.remove(&IndexedSlice { id, envelope });
        }
        self.buildings.remove(&id);
    }

    pub(crate) fn update(&mut self, id: InstanceId, new: &PlacedBuilding) {
        self.remove(id);
        self.insert(id, new);
    }

    pub(crate) fn get_collisions(
        &self,
        pos: TilePos,
        dims: Rect,
    ) -> BTreeMap<InstanceId, HashSet<TilePos>> {
        let candidate_cells = torus_cells(pos, dims);
        let ids: HashSet<InstanceId> = to_i32_torus_aabbs(pos, dims)
            .into_iter()
            .flat_map(|AABBWrapper(aabb)| self.tree.locate_in_envelope_intersecting(aabb))
            .map(|slice| slice.id)
            .collect();
        ids.into_iter()
            .filter_map(|id| {
                let building = self.buildings.get(&id)?;
                let def = building_def(&building.building_identifier)?;
                let occupied = torus_cells(building.pos, building.rotation.dimensions(def.grid));
                let overlap: HashSet<TilePos> =
                    candidate_cells.intersection(&occupied).copied().collect();
                if overlap.is_empty() {
                    None
                } else {
                    Some((id, overlap))
                }
            })
            .collect()
    }

    /// Collect all candidate slices (id + envelope) whose envelopes intersect
    /// any of the given AABBs, pushing into `out` (caller clears it). A wrapped
    /// candidate may appear multiple times (once per slice).
    ///
    /// Dedup key is `(id, envelope)`: slices of one building are disjoint
    /// (axis segments never overlap), so two slices of the same building can
    /// never share an envelope; distinct ids with the same envelope are both
    /// kept. No collision is lost by the dedup.
    pub(crate) fn collect_candidates(
        &self,
        aabbs: impl Iterator<Item = AABB<[i32; 2]>>,
        out: &mut Vec<(InstanceId, AABB<[i32; 2]>)>,
    ) {
        let mut seen: HashSet<(InstanceId, AABB<[i32; 2]>)> = HashSet::new();
        for aabb in aabbs {
            for slice in self.tree.locate_in_envelope_intersecting(aabb) {
                let key = (slice.id, slice.envelope);
                if seen.insert(key) {
                    out.push(key);
                }
            }
        }
    }

    pub(crate) fn find_at_point(&self, x: i32, y: i32) -> HashSet<InstanceId> {
        let aabb = AABB::from_corners([x, y], [x, y]);
        self.tree
            .locate_in_envelope_intersecting(aabb)
            .map(|slice| slice.id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::layout::Layout;
    use crate::placement::types::Rotation;

    fn aabb_x_range(AABBWrapper(a): &AABBWrapper) -> (i32, i32) {
        (a.lower()[0], a.upper()[0])
    }

    fn aabb_y_range(AABBWrapper(a): &AABBWrapper) -> (i32, i32) {
        (a.lower()[1], a.upper()[1])
    }

    #[test]
    fn collect_candidates_returns_all_slices_for_wrapped_candidate() {
        let mut layout = Layout::default();
        let _id = layout
            .add(
                "Academy",
                TilePos {
                    x: i32::MAX - 1,
                    y: 0,
                },
                Rotation::Zero,
            )
            .expect("a");
        let spatial = layout.spatial();
        let aabbs = [
            AABB::from_corners([i32::MAX - 1, 0], [i32::MAX, 3]),
            AABB::from_corners([i32::MIN, 0], [i32::MIN + 3, 3]),
        ];
        let mut out = Vec::new();
        spatial.collect_candidates(aabbs.into_iter(), &mut out);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn collect_candidates_keeps_distinct_ids_with_same_envelope() {
        // Two buildings whose slices share the same envelope must both be
        // returned: the dedup key is (id, envelope), so distinct ids survive.
        let mut layout = Layout::default();
        let id1 = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let id2 = layout
            .add("Academy", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("b");
        let mut spatial = SpatialIndex::default();
        let envelope = AABB::from_corners([0, 0], [1, 1]);
        spatial.tree.insert(IndexedSlice { id: id1, envelope });
        spatial.tree.insert(IndexedSlice { id: id2, envelope });
        let aabbs = [AABB::from_corners([0, 0], [1, 1])];
        let mut out = Vec::new();
        spatial.collect_candidates(aabbs.into_iter(), &mut out);
        assert_eq!(out.len(), 2);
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
    fn indexed_slice_envelope_matches_stored_aabb() {
        let mut map = slotmap::SlotMap::<InstanceId, ()>::with_key();
        let id = map.insert(());
        let envelope = AABB::from_corners([0, 0], [1, 1]);
        let slice = IndexedSlice { id, envelope };
        assert_eq!(slice.envelope(), envelope);
    }
}

#[cfg(test)]
mod index_tests {
    use super::*;
    use crate::placement::types::{PlacedBuilding, Rotation};
    use slotmap::SlotMap;

    fn make_id() -> (SlotMap<InstanceId, ()>, InstanceId) {
        let mut map = SlotMap::<InstanceId, ()>::with_key();
        let id = map.insert(());
        (map, id)
    }

    fn academy(pos: TilePos, rotation: Rotation) -> PlacedBuilding {
        PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos,
            rotation,
        }
    }

    #[test]
    fn insert_and_find_at_point() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::default();
        idx.insert(id, &academy(TilePos { x: 0, y: 0 }, Rotation::Zero));
        assert!(idx.find_at_point(0, 0).contains(&id));
        assert!(idx.find_at_point(4, 3).contains(&id));
        assert!(!idx.find_at_point(5, 0).contains(&id));
        assert!(!idx.find_at_point(0, 4).contains(&id));
    }

    #[test]
    fn has_collision_detects_overlap_and_abutment() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::default();
        idx.insert(id, &academy(TilePos { x: 0, y: 0 }, Rotation::Zero));
        // Overlapping candidate
        assert_ne!(
            idx.get_collisions(
                TilePos { x: 4, y: 0 },
                Rect {
                    width: NonZeroU32::new(2).expect("nonzero"),
                    height: NonZeroU32::new(2).expect("nonzero"),
                }
            ),
            BTreeMap::new()
        );
        // Abutting candidate (touching edge, no cell overlap)
        assert_eq!(
            idx.get_collisions(
                TilePos { x: 5, y: 0 },
                Rect {
                    width: NonZeroU32::new(2).expect("nonzero"),
                    height: NonZeroU32::new(2).expect("nonzero"),
                }
            ),
            BTreeMap::new()
        );
        assert_eq!(
            idx.get_collisions(
                TilePos { x: 0, y: 4 },
                Rect {
                    width: NonZeroU32::new(2).expect("nonzero"),
                    height: NonZeroU32::new(2).expect("nonzero"),
                }
            ),
            BTreeMap::new()
        );
    }

    #[test]
    fn collision_across_i32_max_boundary() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::default();
        // Building wrapping around the torus edge: x from MAX-1 to MIN+1
        idx.insert(
            id,
            &academy(
                TilePos {
                    x: i32::MAX - 1,
                    y: 0,
                },
                Rotation::Zero,
            ),
        );
        // Candidate at i32::MIN overlapping the wrapped tail
        assert_ne!(
            idx.get_collisions(
                TilePos { x: i32::MIN, y: 0 },
                Rect {
                    width: NonZeroU32::new(2).expect("nonzero"),
                    height: NonZeroU32::new(2).expect("nonzero"),
                }
            ),
            BTreeMap::new()
        );
        // Candidate abutting the tail from the other side (building occupies MIN..MIN+2)
        assert_eq!(
            idx.get_collisions(
                TilePos {
                    x: i32::MIN + 3,
                    y: 0
                },
                Rect {
                    width: NonZeroU32::new(2).expect("nonzero"),
                    height: NonZeroU32::new(2).expect("nonzero"),
                }
            ),
            BTreeMap::new()
        );
    }

    #[test]
    fn get_collisions_returns_ids_and_cells() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::default();
        idx.insert(id, &academy(TilePos { x: 0, y: 0 }, Rotation::Zero));
        let collisions = idx.get_collisions(
            TilePos { x: 4, y: 0 },
            Rect {
                width: NonZeroU32::new(2).expect("nonzero"),
                height: NonZeroU32::new(2).expect("nonzero"),
            },
        );
        assert_eq!(collisions.len(), 1);
        assert!(collisions.get(&id).is_some_and(|cells| !cells.is_empty()));
    }

    #[test]
    fn get_collisions_filters_empty_overlaps() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::default();
        idx.insert(id, &academy(TilePos { x: 10, y: 10 }, Rotation::Zero));
        // Synthetic slice whose envelope intersects the candidate but whose
        // building's cells do not overlap it.
        idx.tree.insert(IndexedSlice {
            id,
            envelope: AABB::from_corners([0, 0], [1, 1]),
        });
        let collisions = idx.get_collisions(
            TilePos { x: 0, y: 0 },
            Rect {
                width: NonZeroU32::new(2).expect("nonzero"),
                height: NonZeroU32::new(2).expect("nonzero"),
            },
        );
        assert_eq!(collisions, BTreeMap::new());
    }

    #[test]
    fn remove_clears_all_slices() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::default();
        idx.insert(
            id,
            &academy(
                TilePos {
                    x: i32::MAX - 1,
                    y: i32::MAX - 1,
                },
                Rotation::Zero,
            ),
        );
        assert!(idx.find_at_point(i32::MAX, i32::MAX).contains(&id));
        idx.remove(id);
        assert_eq!(idx.find_at_point(i32::MAX, i32::MAX), HashSet::new());
        assert_eq!(idx.find_at_point(i32::MIN, i32::MIN), HashSet::new());
        assert_eq!(
            idx.get_collisions(
                TilePos {
                    x: i32::MAX - 1,
                    y: i32::MAX - 1
                },
                Rect {
                    width: NonZeroU32::new(3).expect("nonzero"),
                    height: NonZeroU32::new(3).expect("nonzero"),
                }
            ),
            BTreeMap::new()
        );
    }

    #[test]
    fn update_moves_building() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::default();
        let old = academy(TilePos { x: 0, y: 0 }, Rotation::Zero);
        idx.insert(id, &old);
        let new = academy(TilePos { x: 100, y: 100 }, Rotation::Zero);
        idx.update(id, &new);
        assert!(!idx.find_at_point(0, 0).contains(&id));
        assert!(idx.find_at_point(100, 100).contains(&id));
        assert_eq!(
            idx.get_collisions(
                TilePos { x: 0, y: 0 },
                Rect {
                    width: NonZeroU32::new(2).expect("nonzero"),
                    height: NonZeroU32::new(2).expect("nonzero"),
                }
            ),
            BTreeMap::new()
        );
        assert_ne!(
            idx.get_collisions(
                TilePos { x: 100, y: 100 },
                Rect {
                    width: NonZeroU32::new(2).expect("nonzero"),
                    height: NonZeroU32::new(2).expect("nonzero"),
                }
            ),
            BTreeMap::new()
        );
    }
}
