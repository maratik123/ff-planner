use rstar::{AABB, RTree, RTreeObject};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::thread_local;

use tinyvec::TinyVec;

use slotmap::SlotMap;

use super::torus::{AABBWrapper, to_i32_torus_aabbs, torus_cells, torus_cells_into};
use crate::buildings::parse::{BUILDING_DEFS, building_def};
use crate::buildings::types::Rect;
use crate::placement::types::{InstanceId, PlacedBuilding, TilePos};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IndexedSlice {
    pub(crate) id: InstanceId,
    pub(crate) envelope: AABB<[i32; 2]>,
}

// Thread-local scratch buffer reused across spatial queries to avoid per-call
// allocation. Hidden global state: correct in the single-threaded egui app,
// but if spatial queries ever run on worker threads the scratch is per-thread
// (still correct, but not obvious). Not shared across threads.
thread_local! {
    static CANDIDATE_SCRATCH: RefCell<HashSet<(InstanceId, AABB<[i32; 2]>)>> =
        RefCell::new(HashSet::new());
}

impl Default for IndexedSlice {
    fn default() -> Self {
        Self {
            id: InstanceId::default(),
            envelope: AABB::from_corners([0, 0], [0, 0]),
        }
    }
}

impl RTreeObject for IndexedSlice {
    type Envelope = AABB<[i32; 2]>;

    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

fn slices_for(id: InstanceId, building: &PlacedBuilding) -> TinyVec<[IndexedSlice; 1]> {
    let Some(def) = building_def(&building.building_identifier) else {
        return TinyVec::new();
    };
    let dims = building.rotation.dimensions(def.grid);
    to_i32_torus_aabbs(building.pos, dims)
        .into_iter()
        .map(|AABBWrapper(envelope)| IndexedSlice { id, envelope })
        .collect()
}

fn slices_and_envelopes(
    id: InstanceId,
    building: &PlacedBuilding,
) -> (TinyVec<[IndexedSlice; 1]>, Vec<AABB<[i32; 2]>>) {
    let slices = slices_for(id, building);
    let envelopes = slices.iter().map(|s| s.envelope).collect();
    (slices, envelopes)
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SpatialIndex {
    tree: RTree<IndexedSlice>,
    side: HashMap<InstanceId, Vec<AABB<[i32; 2]>>>,
}

impl SpatialIndex {
    pub(crate) fn from_buildings<'a>(
        buildings: impl Iterator<Item = (InstanceId, &'a PlacedBuilding)>,
    ) -> Self {
        let mut slices: TinyVec<[IndexedSlice; 1]> = TinyVec::new();
        let mut side: HashMap<InstanceId, Vec<AABB<[i32; 2]>>> = HashMap::new();
        for (id, b) in buildings {
            let (slices_for_id, envelopes) = slices_and_envelopes(id, b);
            side.entry(id).or_default().extend(envelopes);
            slices.extend(slices_for_id);
        }
        Self {
            tree: RTree::bulk_load(slices.into_iter().collect()),
            side,
        }
    }

    pub(crate) fn insert(&mut self, id: InstanceId, building: &PlacedBuilding) {
        let (slices, envelopes) = slices_and_envelopes(id, building);
        self.side.entry(id).or_default().extend(envelopes);
        for slice in slices {
            self.tree.insert(slice);
        }
    }

    pub(crate) fn remove(&mut self, id: InstanceId) {
        if let Some(envs) = self.side.remove(&id) {
            for envelope in envs {
                self.tree.remove(&IndexedSlice { id, envelope });
            }
            return;
        }
        // Slices inserted directly into the tree (tests) are not tracked by
        // the side index; fall back to a scan.
        let slices: Vec<(InstanceId, AABB<[i32; 2]>)> = self
            .tree
            .iter()
            .filter(|s| s.id == id)
            .map(|s| (s.id, s.envelope))
            .collect();
        for (id, envelope) in slices {
            self.tree.remove(&IndexedSlice { id, envelope });
        }
    }

    pub(crate) fn update(&mut self, id: InstanceId, new: &PlacedBuilding) {
        self.remove(id);
        self.insert(id, new);
    }

    pub(crate) fn get_collisions(
        &self,
        buildings: &SlotMap<InstanceId, PlacedBuilding>,
        pos: TilePos,
        dims: Rect,
    ) -> BTreeMap<InstanceId, BTreeSet<TilePos>> {
        let candidate_cells = torus_cells(pos, dims);
        let ids: BTreeSet<InstanceId> = to_i32_torus_aabbs(pos, dims)
            .into_iter()
            .flat_map(|AABBWrapper(aabb)| self.tree.locate_in_envelope_intersecting(aabb))
            .map(|slice| slice.id)
            .collect();
        let building_defs = &*BUILDING_DEFS;
        let mut occupied = BTreeSet::new();
        ids.into_iter()
            .filter_map(|id| {
                let building = buildings.get(id)?;
                let def = building_defs.get(&building.building_identifier)?;
                occupied.clear();
                torus_cells_into(
                    building.pos,
                    building.rotation.dimensions(def.grid),
                    &mut occupied,
                );
                let overlap: BTreeSet<TilePos> =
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
        CANDIDATE_SCRATCH.with(|cell| {
            let mut seen = cell.borrow_mut();
            seen.clear();
            for aabb in aabbs {
                for slice in self.tree.locate_in_envelope_intersecting(aabb) {
                    let key = (slice.id, slice.envelope);
                    if seen.insert(key) {
                        out.push(key);
                    }
                }
            }
        });
    }

    pub(crate) fn find_at_point(&self, x: i32, y: i32, out: &mut HashSet<InstanceId>) {
        let aabb = AABB::from_corners([x, y], [x, y]);
        out.clear();
        for slice in self.tree.locate_in_envelope_intersecting(aabb) {
            out.insert(slice.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::layout::Layout;
    use crate::placement::types::Rotation;
    use slotmap::SlotMap;
    use std::num::NonZeroU32;

    fn make_id() -> (SlotMap<InstanceId, PlacedBuilding>, InstanceId) {
        let mut map = SlotMap::<InstanceId, PlacedBuilding>::with_key();
        let id = map.insert(academy(TilePos { x: 0, y: 0 }, Rotation::Zero));
        (map, id)
    }

    fn academy(pos: TilePos, rotation: Rotation) -> PlacedBuilding {
        PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos,
            rotation,
        }
    }

    fn rect(w: u32, h: u32) -> Rect {
        Rect {
            width: NonZeroU32::new(w).expect("nonzero"),
            height: NonZeroU32::new(h).expect("nonzero"),
        }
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
        let aabbs = [
            AABB::from_corners([i32::MAX - 1, 0], [i32::MAX, 3]),
            AABB::from_corners([i32::MIN, 0], [i32::MIN + 3, 3]),
        ];
        let mut out = Vec::new();
        layout.collect_candidates(aabbs.into_iter(), &mut out);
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
    fn indexed_slice_envelope_matches_stored_aabb() {
        let mut map = SlotMap::<InstanceId, PlacedBuilding>::with_key();
        let id = map.insert(academy(TilePos { x: 0, y: 0 }, Rotation::Zero));
        let envelope = AABB::from_corners([0, 0], [1, 1]);
        let slice = IndexedSlice { id, envelope };
        assert_eq!(slice.envelope(), envelope);
    }

    #[test]
    fn insert_and_find_at_point() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::default();
        let building = academy(TilePos { x: 0, y: 0 }, Rotation::Zero);
        idx.insert(id, &building);
        let mut ids = HashSet::new();
        idx.find_at_point(0, 0, &mut ids);
        assert!(ids.contains(&id));
        idx.find_at_point(4, 3, &mut ids);
        assert!(ids.contains(&id));
        idx.find_at_point(5, 0, &mut ids);
        assert!(!ids.contains(&id));
        idx.find_at_point(0, 4, &mut ids);
        assert!(!ids.contains(&id));
    }

    #[test]
    fn has_collision_detects_overlap_and_abutment() {
        let (mut map, id) = make_id();
        let mut idx = SpatialIndex::default();
        let building = academy(TilePos { x: 0, y: 0 }, Rotation::Zero);
        idx.insert(id, &building);
        map.get_mut(id).expect("id").clone_from(&building);
        // Overlapping candidate
        assert_ne!(
            idx.get_collisions(&map, TilePos { x: 4, y: 0 }, rect(2, 2)),
            BTreeMap::new()
        );
        // Abutting candidate (touching edge, no cell overlap)
        assert_eq!(
            idx.get_collisions(&map, TilePos { x: 5, y: 0 }, rect(2, 2)),
            BTreeMap::new()
        );
        assert_eq!(
            idx.get_collisions(&map, TilePos { x: 0, y: 4 }, rect(2, 2)),
            BTreeMap::new()
        );
    }

    #[test]
    fn collision_across_i32_max_boundary() {
        let (mut map, id) = make_id();
        let mut idx = SpatialIndex::default();
        // Building wrapping around the torus edge: x from MAX-1 to MIN+1
        let building = academy(
            TilePos {
                x: i32::MAX - 1,
                y: 0,
            },
            Rotation::Zero,
        );
        idx.insert(id, &building);
        map.get_mut(id).expect("id").clone_from(&building);
        // Candidate at i32::MIN overlapping the wrapped tail
        assert_ne!(
            idx.get_collisions(&map, TilePos { x: i32::MIN, y: 0 }, rect(2, 2)),
            BTreeMap::new()
        );
        // Candidate abutting the tail from the other side (building occupies MIN..MIN+2)
        assert_eq!(
            idx.get_collisions(
                &map,
                TilePos {
                    x: i32::MIN + 3,
                    y: 0
                },
                rect(2, 2)
            ),
            BTreeMap::new()
        );
    }

    #[test]
    fn get_collisions_returns_ids_and_cells() {
        let (mut map, id) = make_id();
        let mut idx = SpatialIndex::default();
        let building = academy(TilePos { x: 0, y: 0 }, Rotation::Zero);
        idx.insert(id, &building);
        map.get_mut(id).expect("id").clone_from(&building);
        let collisions = idx.get_collisions(&map, TilePos { x: 4, y: 0 }, rect(2, 2));
        assert_eq!(collisions.len(), 1);
        assert!(collisions.get(&id).is_some_and(|cells| !cells.is_empty()));
    }

    #[test]
    fn get_collisions_filters_empty_overlaps() {
        let (mut map, id) = make_id();
        let mut idx = SpatialIndex::default();
        let building = academy(TilePos { x: 10, y: 10 }, Rotation::Zero);
        idx.insert(id, &building);
        map.get_mut(id).expect("id").clone_from(&building);
        // Synthetic slice whose envelope intersects the candidate but whose
        // building's cells do not overlap it.
        idx.tree.insert(IndexedSlice {
            id,
            envelope: AABB::from_corners([0, 0], [1, 1]),
        });
        let collisions = idx.get_collisions(&map, TilePos { x: 0, y: 0 }, rect(2, 2));
        assert_eq!(collisions, BTreeMap::new());
    }

    #[test]
    fn remove_clears_all_slices() {
        let (mut map, id) = make_id();
        let mut idx = SpatialIndex::default();
        let building = academy(
            TilePos {
                x: i32::MAX - 1,
                y: i32::MAX - 1,
            },
            Rotation::Zero,
        );
        idx.insert(id, &building);
        map.get_mut(id).expect("id").clone_from(&building);
        let mut ids = HashSet::new();
        idx.find_at_point(i32::MAX, i32::MAX, &mut ids);
        assert!(ids.contains(&id));
        idx.remove(id);
        idx.find_at_point(i32::MAX, i32::MAX, &mut ids);
        assert!(ids.is_empty());
        idx.find_at_point(i32::MIN, i32::MIN, &mut ids);
        assert!(ids.is_empty());
        assert_eq!(
            idx.get_collisions(
                &map,
                TilePos {
                    x: i32::MAX - 1,
                    y: i32::MAX - 1
                },
                rect(3, 3)
            ),
            BTreeMap::new()
        );
    }

    #[test]
    fn remove_uses_side_index_and_clears_tree() {
        let (map, id) = make_id();
        let mut idx = SpatialIndex::default();
        let building = academy(
            TilePos {
                x: i32::MAX - 1,
                y: i32::MAX - 1,
            },
            Rotation::Zero,
        );
        idx.insert(id, &building);
        let mut ids = HashSet::new();
        idx.find_at_point(i32::MAX, i32::MAX, &mut ids);
        assert!(ids.contains(&id));
        idx.remove(id);
        idx.find_at_point(i32::MAX, i32::MAX, &mut ids);
        assert!(ids.is_empty());
        idx.find_at_point(i32::MIN, i32::MIN, &mut ids);
        assert!(ids.is_empty());
        assert!(!idx.side.contains_key(&id));
        let collisions = idx.get_collisions(
            &map,
            TilePos {
                x: i32::MAX - 1,
                y: i32::MAX - 1,
            },
            rect(3, 3),
        );
        assert_eq!(collisions, BTreeMap::new());
    }

    #[test]
    fn remove_falls_back_for_direct_tree_inserts() {
        let (_map, id) = make_id();
        let mut idx = SpatialIndex::default();
        let envelope = AABB::from_corners([0, 0], [1, 1]);
        idx.tree.insert(IndexedSlice { id, envelope });
        idx.remove(id);
        let mut ids = HashSet::new();
        idx.find_at_point(0, 0, &mut ids);
        assert!(ids.is_empty());
    }

    #[test]
    fn update_moves_building() {
        let (mut map, id) = make_id();
        let mut idx = SpatialIndex::default();
        let old = academy(TilePos { x: 0, y: 0 }, Rotation::Zero);
        idx.insert(id, &old);
        let new = academy(TilePos { x: 100, y: 100 }, Rotation::Zero);
        idx.update(id, &new);
        map.get_mut(id).expect("id").clone_from(&new);
        let mut ids = HashSet::new();
        idx.find_at_point(0, 0, &mut ids);
        assert!(!ids.contains(&id));
        idx.find_at_point(100, 100, &mut ids);
        assert!(ids.contains(&id));
        assert_eq!(
            idx.get_collisions(&map, TilePos { x: 0, y: 0 }, rect(2, 2)),
            BTreeMap::new()
        );
        assert_ne!(
            idx.get_collisions(&map, TilePos { x: 100, y: 100 }, rect(2, 2)),
            BTreeMap::new()
        );
    }
}
