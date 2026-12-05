use crate::buildings::types::Rect;
use crate::placement::layout_version::LayoutVersion;
use crate::placement::types::{InstanceId, PlacedBuilding, Rotation, TilePos, rotation_dims};
use rstar::AABB;

use crate::spatial::index::SpatialIndex;
use serde::{Deserialize, Serialize};
use slotmap::SlotMap;
use slotmap::basic::Iter;
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[derive(Debug, Clone, Serialize, Default)]
pub(crate) struct Layout {
    buildings: SlotMap<InstanceId, PlacedBuilding>,
    #[serde(skip)]
    spatial: SpatialIndex,
    #[serde(skip)]
    version: LayoutVersion,
}

#[derive(Deserialize)]
struct LayoutRepr {
    buildings: SlotMap<InstanceId, PlacedBuilding>,
}

impl<'de> Deserialize<'de> for Layout {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let repr = LayoutRepr::deserialize(deserializer)?;
        let mut layout = Self {
            buildings: repr.buildings,
            spatial: SpatialIndex::default(),
            version: LayoutVersion::default(),
        };
        layout.rebuild_spatial();
        Ok(layout)
    }
}

#[cfg(test)]
impl PartialEq for Layout {
    fn eq(&self, other: &Self) -> bool {
        fn key(b: &PlacedBuilding) -> (&str, TilePos, Rotation) {
            (&b.building_identifier, b.pos, b.rotation)
        }
        use itertools::Itertools as _;
        let a = self.buildings.values().map(key).sorted_unstable();
        let b = other.buildings.values().map(key).sorted_unstable();
        a.eq(b)
    }
}

#[cfg(test)]
impl Eq for Layout {}

impl Layout {
    pub(crate) fn can_place_ignoring(
        &self,
        building_identifier: &str,
        pos: TilePos,
        rotation: Rotation,
        ignore: Option<InstanceId>,
    ) -> bool {
        let Some(dims) = rotation_dims(building_identifier, rotation) else {
            return false;
        };
        let mut collisions = self.get_collisions(pos, dims);
        if collisions.is_empty() {
            return true;
        }
        let Some(ignore) = ignore else {
            return false;
        };
        collisions.remove(&ignore);
        collisions.is_empty()
    }

    pub(crate) fn add(
        &mut self,
        building_identifier: &str,
        pos: TilePos,
        rotation: Rotation,
    ) -> Option<InstanceId> {
        if !self.can_place_ignoring(building_identifier, pos, rotation, None) {
            return None;
        }
        let building = PlacedBuilding {
            building_identifier: building_identifier.to_owned(),
            pos,
            rotation,
        };
        Some(self.insert_unchecked(building))
    }

    /// Insert a building without validation. Used by migration (old saves
    /// may contain buildings that no longer validate) and by tests.
    pub(crate) fn insert_unchecked(&mut self, building: PlacedBuilding) -> InstanceId {
        let id = self.buildings.insert(building);
        let stored = self.buildings.get(id).expect("just inserted");
        self.spatial.insert(id, stored);
        self.version.bump();
        id
    }

    pub(crate) fn remove(&mut self, id: InstanceId) -> bool {
        let removed = self.buildings.remove(id).is_some();
        if removed {
            self.spatial.remove(id);
            self.version.bump();
        }
        removed
    }

    pub(crate) fn get(&self, id: InstanceId) -> Option<&PlacedBuilding> {
        self.buildings.get(id)
    }

    /// The only way to change a building's position/rotation. Returns false
    /// if the id is stale, unknown, or the new placement collides with another
    /// building (or is otherwise invalid).
    pub(crate) fn update_pos(&mut self, id: InstanceId, pos: TilePos, rotation: Rotation) -> bool {
        let Some(identifier) = self
            .buildings
            .get(id)
            .map(|b| b.building_identifier.as_str())
        else {
            return false;
        };
        if !self.can_place_ignoring(identifier, pos, rotation, Some(id)) {
            return false;
        }
        let Some(b) = self.buildings.get_mut(id) else {
            return false;
        };
        b.pos = pos;
        b.rotation = rotation;
        self.spatial.update(id, b);
        self.version.bump();
        true
    }

    /// Set pos/rotation without collision validation. Used by atomic batch
    /// application, where the preview has already validated the whole group.
    pub(crate) fn set_pos_unchecked(
        &mut self,
        id: InstanceId,
        pos: TilePos,
        rotation: Rotation,
    ) -> bool {
        let Some(b) = self.buildings.get_mut(id) else {
            return false;
        };
        b.pos = pos;
        b.rotation = rotation;
        self.spatial.update(id, b);
        self.version.bump();
        true
    }

    pub(crate) fn iter(&self) -> Iter<'_, InstanceId, PlacedBuilding> {
        self.buildings.iter()
    }

    pub(crate) fn len(&self) -> usize {
        self.buildings.len()
    }

    pub(crate) fn version(&self) -> LayoutVersion {
        self.version
    }

    /// Rebuild the auxiliary spatial index from the buildings. Called after
    /// deserialization (the index is not serialized).
    fn rebuild_spatial(&mut self) {
        self.spatial = SpatialIndex::from_buildings(self.iter());
    }

    pub(crate) fn get_collisions(
        &self,
        pos: TilePos,
        dims: Rect,
    ) -> BTreeMap<InstanceId, BTreeSet<TilePos>> {
        self.spatial.get_collisions(&self.buildings, pos, dims)
    }

    pub(crate) fn find_at_point(&self, x: i32, y: i32, out: &mut HashSet<InstanceId>) {
        self.spatial.find_at_point(x, y, out);
    }

    pub(crate) fn collect_candidates(
        &self,
        aabbs: impl Iterator<Item = AABB<[i32; 2]>>,
        out: &mut Vec<(InstanceId, AABB<[i32; 2]>)>,
    ) {
        self.spatial.collect_candidates(aabbs, out);
    }
}

impl<'a> IntoIterator for &'a Layout {
    type Item = (InstanceId, &'a PlacedBuilding);
    type IntoIter = Iter<'a, InstanceId, PlacedBuilding>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use super::*;
    use crate::spatial::torus::torus_cells;
    use std::assert_matches;

    fn candidate_cells(
        building_identifier: &str,
        pos: TilePos,
        rotation: Rotation,
    ) -> Option<BTreeSet<TilePos>> {
        let dims = rotation_dims(building_identifier, rotation)?;
        Some(torus_cells(pos, dims))
    }

    fn occupied_cells(building: &PlacedBuilding) -> Option<BTreeSet<TilePos>> {
        candidate_cells(
            &building.building_identifier,
            building.pos,
            building.rotation,
        )
    }

    #[test]
    fn occupied_cells_respects_rotation() {
        let b = PlacedBuilding {
            building_identifier: "Academy".to_owned(), // 5x4
            pos: TilePos { x: 1, y: 2 },
            rotation: Rotation::R90, // becomes 4x5
        };
        let cells = occupied_cells(&b).expect("cells");
        assert_eq!(cells.len(), 20);
        assert!(cells.contains(&TilePos { x: 4, y: 6 }));
        assert!(cells.contains(&TilePos { x: 1, y: 6 }));
    }

    #[test]
    fn occupied_cells_unknown_identifier_returns_none() {
        let b = PlacedBuilding {
            building_identifier: "NoSuchBuilding".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        assert_matches!(occupied_cells(&b), None);
    }

    #[test]
    fn can_place_detects_overlap() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("first add");
        assert!(!layout.can_place_ignoring(
            "Academy",
            TilePos { x: 4, y: 0 },
            Rotation::Zero,
            None
        ));
        assert!(layout.can_place_ignoring("Academy", TilePos { x: 5, y: 0 }, Rotation::Zero, None));
    }

    #[test]
    fn can_place_ignores_self() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert!(layout.can_place_ignoring(
            "Academy",
            TilePos { x: 0, y: 0 },
            Rotation::Zero,
            Some(id)
        ));
    }

    #[test]
    fn add_fails_when_occupied() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert_matches!(
            layout.add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero),
            None
        );
        assert_eq!(layout.len(), 1);
    }

    #[test]
    fn remove_works() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert!(layout.remove(id));
        assert_matches!(layout.get(id), None);
        assert!(!layout.remove(id));
    }

    #[test]
    fn stale_key_returns_none_even_after_slot_reuse() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert!(layout.remove(id));
        // Reuse the slot with a new building.
        let _new = layout
            .add("Academy", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("add");
        assert_matches!(layout.get(id), None, "stale key must not resolve");
    }

    #[test]
    fn update_pos_changes_coordinates() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert!(layout.update_pos(id, TilePos { x: 5, y: 5 }, Rotation::R90));
        let b = layout.get(id).expect("building");
        assert_eq!(b.pos, TilePos { x: 5, y: 5 });
        assert_eq!(b.rotation, Rotation::R90);
        assert!(layout.update_pos(id, TilePos { x: 0, y: 0 }, Rotation::Zero));
        // Re-add after removal: stale key must not be updated.
        let id2 = layout
            .add("Academy", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("add");
        layout.remove(id2);
        assert!(!layout.update_pos(id2, TilePos { x: 0, y: 0 }, Rotation::Zero));
    }

    #[test]
    fn candidate_cells_respects_rotation() {
        let cells =
            candidate_cells("Academy", TilePos { x: 1, y: 2 }, Rotation::R90).expect("cells");
        assert_eq!(cells.len(), 20);
        assert!(cells.contains(&TilePos { x: 4, y: 6 }));
    }

    #[test]
    fn candidate_cells_wraps_near_i32_max() {
        let cells = candidate_cells(
            "Academy",
            TilePos {
                x: i32::MAX - 2,
                y: 0,
            },
            Rotation::Zero,
        )
        .expect("cells");
        assert_eq!(cells.len(), 20);
        assert!(cells.contains(&TilePos {
            x: i32::MAX - 2,
            y: 0
        }));
        assert!(cells.contains(&TilePos {
            x: i32::MIN + 1,
            y: 0
        }));
    }

    #[test]
    fn candidate_cells_unknown_identifier_returns_none() {
        assert_matches!(
            candidate_cells("NoSuchBuilding", TilePos { x: 0, y: 0 }, Rotation::Zero),
            None
        );
    }

    #[test]
    fn layout_eq_ignores_internal_key_versions() {
        let mut a = Layout::default();
        let id = a
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        a.remove(id);
        a.add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("re-add");

        let mut b = Layout::default();
        b.add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");

        assert_eq!(a, b);
    }

    #[test]
    fn layout_serde_roundtrip() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 3, y: 4 }, Rotation::R270)
            .expect("add");
        let json = serde_json::to_string(&layout).expect("serialize");
        let back: Layout = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(layout, back);
    }

    #[test]
    fn add_syncs_spatial_index() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let mut ids = HashSet::new();
        layout.find_at_point(0, 0, &mut ids);
        assert!(ids.contains(&id));
        layout.find_at_point(4, 3, &mut ids);
        assert!(ids.contains(&id));
        layout.find_at_point(5, 0, &mut ids);
        assert!(!ids.contains(&id));
    }

    #[test]
    fn remove_syncs_spatial_index() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert!(layout.remove(id));
        let mut ids = HashSet::new();
        layout.find_at_point(0, 0, &mut ids);
        assert!(ids.is_empty());
    }

    #[test]
    fn update_pos_rejects_collision() {
        let mut layout = Layout::default();
        let id_a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add a");
        let id_b = layout
            .add("School", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("add b");
        // Move b onto a's footprint: must be rejected and state unchanged.
        assert!(!layout.update_pos(id_b, TilePos { x: 0, y: 0 }, Rotation::Zero));
        let b = layout.get(id_b).expect("b still present");
        assert_eq!(b.pos, TilePos { x: 10, y: 0 });
        // Moving a onto b's footprint must also be rejected.
        assert!(!layout.update_pos(id_a, TilePos { x: 10, y: 0 }, Rotation::Zero));
        // Moving a onto its own footprint (ignoring itself) is fine.
        assert!(layout.update_pos(id_a, TilePos { x: 0, y: 0 }, Rotation::Zero));
    }

    #[test]
    fn update_pos_syncs_spatial_index() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert!(layout.update_pos(id, TilePos { x: 50, y: 50 }, Rotation::Zero));
        let mut ids = HashSet::new();
        layout.find_at_point(0, 0, &mut ids);
        assert!(!ids.contains(&id));
        layout.find_at_point(50, 50, &mut ids);
        assert!(ids.contains(&id));
    }

    #[test]
    fn insert_unchecked_syncs_spatial_index() {
        let mut layout = Layout::default();
        let id = layout.insert_unchecked(PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        });
        let mut ids = HashSet::new();
        layout.find_at_point(0, 0, &mut ids);
        assert!(ids.contains(&id));
    }

    #[test]
    fn has_collision_via_layout() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert_ne!(
            layout.get_collisions(
                TilePos { x: 4, y: 0 },
                Rect {
                    width: NonZeroU32::new(2).expect("nonzero"),
                    height: NonZeroU32::new(2).expect("nonzero")
                }
            ),
            BTreeMap::new()
        );
        assert_eq!(
            layout.get_collisions(
                TilePos { x: 5, y: 0 },
                Rect {
                    width: NonZeroU32::new(2).expect("nonzero"),
                    height: NonZeroU32::new(2).expect("nonzero")
                }
            ),
            BTreeMap::new()
        );
    }

    #[test]
    fn persistence_roundtrip_rebuilds_index() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let json = serde_json::to_string(&layout).expect("serialize");
        let back: Layout = serde_json::from_str(&json).expect("deserialize");
        let mut ids = HashSet::new();
        back.find_at_point(0, 0, &mut ids);
        assert_eq!(ids.len(), 1);
        assert_ne!(
            back.get_collisions(
                TilePos { x: 4, y: 0 },
                Rect {
                    width: NonZeroU32::new(2).expect("nonzero"),
                    height: NonZeroU32::new(2).expect("nonzero")
                }
            ),
            BTreeMap::new()
        );
    }
}
