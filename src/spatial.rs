use rstar::{AABB, RTreeObject};

use crate::placement::{InstanceId, TilePos};

#[derive(Clone, Debug, PartialEq, Eq)]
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

use rstar::RTree;

use crate::buildings::{Rect, all};
use crate::placement::PlacedBuilding;

fn slices_for(id: InstanceId, building: &PlacedBuilding) -> Vec<IndexedSlice> {
    let Some(def) = all().get(&building.building_identifier) else {
        return Vec::new();
    };
    let dims = building.rotation.dimensions(def.grid);
    to_i32_torus_aabbs(building.pos, dims)
        .into_iter()
        .map(|envelope| IndexedSlice { id, envelope })
        .collect()
}

pub(crate) fn torus_cells(pos: TilePos, dims: Rect) -> Vec<TilePos> {
    let mut cells = Vec::new();
    for dy in 0..dims.height {
        for dx in 0..dims.width {
            cells.push(TilePos {
                x: pos.x.wrapping_add(dx.cast_signed()),
                y: pos.y.wrapping_add(dy.cast_signed()),
            });
        }
    }
    cells
}

#[derive(Clone, Debug)]
pub(crate) struct SpatialIndex {
    tree: RTree<IndexedSlice>,
    len: usize,
}

impl Default for SpatialIndex {
    fn default() -> Self {
        Self::new()
    }
}

impl SpatialIndex {
    pub(crate) fn new() -> Self {
        Self {
            tree: RTree::new(),
            len: 0,
        }
    }

    pub(crate) fn from_buildings<'a>(
        buildings: impl Iterator<Item = (InstanceId, &'a PlacedBuilding)>,
    ) -> Self {
        let buildings: Vec<(InstanceId, &PlacedBuilding)> = buildings.collect();
        let len = buildings.len();
        let slices: Vec<IndexedSlice> = buildings
            .iter()
            .flat_map(|(id, b)| slices_for(*id, b))
            .collect();
        Self {
            tree: RTree::bulk_load(slices),
            len,
        }
    }

    #[cfg_attr(not(test), expect(dead_code))] // used by tests and 1.7.2c
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn insert(&mut self, id: InstanceId, building: &PlacedBuilding) {
        for slice in slices_for(id, building) {
            self.tree.insert(slice);
        }
        self.len += 1;
    }

    pub(crate) fn remove(&mut self, id: InstanceId) {
        let slices: Vec<IndexedSlice> = self.tree.iter().filter(|s| s.id == id).cloned().collect();
        if slices.is_empty() {
            return;
        }
        for slice in slices {
            self.tree.remove(&slice);
        }
        self.len -= 1;
    }

    #[cfg_attr(not(test), expect(dead_code))] // used by tests and 1.7.2c
    pub(crate) fn remove_batch(&mut self, ids: &[InstanceId]) {
        let before = self.len;
        for &id in ids {
            self.remove(id);
        }
        let removed = before.saturating_sub(self.len);
        if removed > before / 4 {
            self.rebuild_from_tree();
        }
    }

    pub(crate) fn update(&mut self, id: InstanceId, new: &PlacedBuilding) {
        self.remove(id);
        self.insert(id, new);
    }

    #[cfg_attr(not(test), expect(dead_code))] // used by tests and 1.7.2c
    pub(crate) fn move_batch(&mut self, moves: &[(InstanceId, &PlacedBuilding)]) {
        for &(id, new) in moves {
            self.update(id, new);
        }
    }

    pub(crate) fn has_collision(&self, pos: TilePos, dims: Rect) -> bool {
        !self.get_collisions(pos, dims).is_empty()
    }

    pub(crate) fn get_collisions(&self, pos: TilePos, dims: Rect) -> Vec<InstanceId> {
        let aabbs = to_i32_torus_aabbs(pos, dims);
        let mut ids: Vec<InstanceId> = Vec::new();
        for aabb in &aabbs {
            for slice in self.tree.locate_in_envelope_intersecting(*aabb) {
                if !ids.contains(&slice.id) {
                    ids.push(slice.id);
                }
            }
        }
        ids
    }

    /// Collect all candidate slices (id + envelope) whose envelopes intersect
    /// any of the given AABBs, pushing into `out` (caller clears it). A wrapped
    /// candidate may appear multiple times (once per slice).
    pub(crate) fn collect_candidates(
        &self,
        aabbs: &[AABB<[i32; 2]>],
        out: &mut Vec<(InstanceId, AABB<[i32; 2]>)>,
    ) {
        for aabb in aabbs {
            for slice in self.tree.locate_in_envelope_intersecting(*aabb) {
                if !out
                    .iter()
                    .any(|(id, env)| *id == slice.id && *env == slice.envelope)
                {
                    out.push((slice.id, slice.envelope));
                }
            }
        }
    }

    pub(crate) fn find_at_point(&self, x: i32, y: i32) -> Vec<InstanceId> {
        let aabb = AABB::from_corners([x, y], [x, y]);
        let mut ids: Vec<InstanceId> = Vec::new();
        for slice in self.tree.locate_in_envelope_intersecting(aabb) {
            if !ids.contains(&slice.id) {
                ids.push(slice.id);
            }
        }
        ids
    }

    fn rebuild_from_tree(&mut self) {
        let slices: Vec<IndexedSlice> = self.tree.iter().cloned().collect();
        self.tree = RTree::bulk_load(slices);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::{Layout, Rotation};

    fn aabb_x_range(a: &AABB<[i32; 2]>) -> (i32, i32) {
        (a.lower()[0], a.upper()[0])
    }

    fn aabb_y_range(a: &AABB<[i32; 2]>) -> (i32, i32) {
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
        spatial.collect_candidates(&aabbs, &mut out);
        assert_eq!(out.len(), 2);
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

#[cfg(test)]
mod index_tests {
    use super::*;
    use crate::placement::{PlacedBuilding, Rotation};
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
        let mut idx = SpatialIndex::new();
        idx.insert(id, &academy(TilePos { x: 0, y: 0 }, Rotation::Zero));
        assert!(idx.find_at_point(0, 0).contains(&id));
        assert!(idx.find_at_point(4, 3).contains(&id));
        assert!(!idx.find_at_point(5, 0).contains(&id));
        assert!(!idx.find_at_point(0, 4).contains(&id));
    }

    #[test]
    fn has_collision_detects_overlap_and_abutment() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::new();
        idx.insert(id, &academy(TilePos { x: 0, y: 0 }, Rotation::Zero));
        // Overlapping candidate
        assert!(idx.has_collision(
            TilePos { x: 4, y: 0 },
            Rect {
                width: 2,
                height: 2
            }
        ));
        // Abutting candidate (touching edge, no cell overlap)
        assert!(!idx.has_collision(
            TilePos { x: 5, y: 0 },
            Rect {
                width: 2,
                height: 2
            }
        ));
        assert!(!idx.has_collision(
            TilePos { x: 0, y: 4 },
            Rect {
                width: 2,
                height: 2
            }
        ));
    }

    #[test]
    fn collision_across_i32_max_boundary() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::new();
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
        assert!(idx.has_collision(
            TilePos { x: i32::MIN, y: 0 },
            Rect {
                width: 2,
                height: 2
            }
        ));
        // Candidate abutting the tail from the other side (building occupies MIN..MIN+2)
        assert!(!idx.has_collision(
            TilePos {
                x: i32::MIN + 3,
                y: 0
            },
            Rect {
                width: 2,
                height: 2
            }
        ));
    }

    #[test]
    fn get_collisions_returns_ids_and_cells() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::new();
        idx.insert(id, &academy(TilePos { x: 0, y: 0 }, Rotation::Zero));
        let collisions = idx.get_collisions(
            TilePos { x: 4, y: 0 },
            Rect {
                width: 2,
                height: 2,
            },
        );
        assert_eq!(collisions, vec![id]);
    }

    #[test]
    fn remove_clears_all_slices() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::new();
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
        assert_eq!(idx.find_at_point(i32::MAX, i32::MAX), [] as [InstanceId; 0]);
        assert_eq!(idx.find_at_point(i32::MIN, i32::MIN), [] as [InstanceId; 0]);
        assert!(!idx.has_collision(
            TilePos {
                x: i32::MAX - 1,
                y: i32::MAX - 1
            },
            Rect {
                width: 3,
                height: 3
            }
        ));
    }

    #[test]
    fn update_moves_building() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::new();
        let old = academy(TilePos { x: 0, y: 0 }, Rotation::Zero);
        idx.insert(id, &old);
        let new = academy(TilePos { x: 100, y: 100 }, Rotation::Zero);
        idx.update(id, &new);
        assert!(!idx.find_at_point(0, 0).contains(&id));
        assert!(idx.find_at_point(100, 100).contains(&id));
        assert!(!idx.has_collision(
            TilePos { x: 0, y: 0 },
            Rect {
                width: 2,
                height: 2
            }
        ));
        assert!(idx.has_collision(
            TilePos { x: 100, y: 100 },
            Rect {
                width: 2,
                height: 2
            }
        ));
    }

    #[test]
    fn bulk_load_init_and_rebuild_after_removal() {
        let mut map = SlotMap::<InstanceId, ()>::with_key();
        let ids: Vec<InstanceId> = (0..10).map(|_| map.insert(())).collect();
        let buildings: Vec<(InstanceId, PlacedBuilding)> = ids
            .iter()
            .enumerate()
            .map(|(i, &id)| {
                (
                    id,
                    academy(
                        TilePos {
                            x: i32::try_from(i).expect("i fits") * 10,
                            y: 0,
                        },
                        Rotation::Zero,
                    ),
                )
            })
            .collect();
        let mut idx = SpatialIndex::from_buildings(buildings.iter().map(|(id, b)| (*id, b)));
        assert_eq!(idx.len(), 10);
        // Remove 6 of 10 (>25%) — forces rebuild
        for id in &ids[0..6] {
            idx.remove(*id);
        }
        assert_eq!(idx.len(), 4);
        for (i, &id) in ids[6..].iter().enumerate() {
            assert!(
                idx.find_at_point(i32::try_from(i + 6).expect("i fits") * 10, 0)
                    .contains(&id)
            );
        }
        assert_eq!(idx.find_at_point(0, 0), [] as [InstanceId; 0]);
    }

    #[test]
    fn remove_batch_syncs() {
        let mut map = SlotMap::<InstanceId, ()>::with_key();
        let ids: Vec<InstanceId> = (0..5).map(|_| map.insert(())).collect();
        let mut idx = SpatialIndex::new();
        for (i, &id) in ids.iter().enumerate() {
            idx.insert(
                id,
                &academy(
                    TilePos {
                        x: i32::try_from(i).expect("i fits") * 10,
                        y: 0,
                    },
                    Rotation::Zero,
                ),
            );
        }
        idx.remove_batch(&ids[0..3]);
        assert_eq!(idx.len(), 2);
        assert_eq!(idx.find_at_point(0, 0), [] as [InstanceId; 0]);
        assert_eq!(idx.find_at_point(10, 0), [] as [InstanceId; 0]);
        assert_eq!(idx.find_at_point(20, 0), [] as [InstanceId; 0]);
        assert!(idx.find_at_point(30, 0).contains(&ids[3]));
        assert!(idx.find_at_point(40, 0).contains(&ids[4]));
    }

    #[test]
    fn move_batch_syncs() {
        let mut map = SlotMap::<InstanceId, ()>::with_key();
        let ids: Vec<InstanceId> = (0..3).map(|_| map.insert(())).collect();
        let mut idx = SpatialIndex::new();
        for (i, &id) in ids.iter().enumerate() {
            idx.insert(
                id,
                &academy(
                    TilePos {
                        x: i32::try_from(i).expect("i fits") * 10,
                        y: 0,
                    },
                    Rotation::Zero,
                ),
            );
        }
        let new_buildings: Vec<PlacedBuilding> = ids
            .iter()
            .enumerate()
            .map(|(i, &_id)| {
                academy(
                    TilePos {
                        x: 100 + i32::try_from(i).expect("i fits") * 10,
                        y: 0,
                    },
                    Rotation::Zero,
                )
            })
            .collect();
        let moves: Vec<(InstanceId, &PlacedBuilding)> = ids
            .iter()
            .zip(new_buildings.iter())
            .map(|(&id, b)| (id, b))
            .collect();
        idx.move_batch(&moves);
        assert_eq!(idx.find_at_point(0, 0), [] as [InstanceId; 0]);
        assert_eq!(idx.find_at_point(10, 0), [] as [InstanceId; 0]);
        assert_eq!(idx.find_at_point(20, 0), [] as [InstanceId; 0]);
        assert!(idx.find_at_point(100, 0).contains(&ids[0]));
        assert!(idx.find_at_point(110, 0).contains(&ids[1]));
        assert!(idx.find_at_point(120, 0).contains(&ids[2]));
    }
}
