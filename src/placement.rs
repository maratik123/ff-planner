use crate::buildings::parse::building_def;
use crate::buildings::types::Rect;
use crate::spatial::SpatialIndex;
use itertools::Itertools as _;
use serde::{Deserialize, Serialize};
use slotmap::{SlotMap, new_key_type};
use std::collections::{BTreeMap, HashSet};
use std::ops::{Add, AddAssign, Sub, SubAssign};

new_key_type! {
    /// Unique key for a placed building in a [`Layout`]. Keys are never
    /// reused within a layout (slot generation bumps on removal), so a stale
    /// key safely resolves to `None`.
    pub(crate) struct InstanceId;
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default, Ord, PartialOrd,
)]
pub(crate) struct TilePos {
    pub(crate) x: i32,
    pub(crate) y: i32,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default, Ord, PartialOrd,
)]
pub(crate) enum Rotation {
    #[default]
    Zero,
    R90,
    R180,
    R270,
}

impl Rotation {
    pub(crate) fn dimensions(self, grid: Rect) -> Rect {
        match self {
            Self::Zero | Self::R180 => grid,
            Self::R90 | Self::R270 => Rect {
                width: grid.height,
                height: grid.width,
            },
        }
    }
}

impl From<Rotation> for u32 {
    fn from(value: Rotation) -> Self {
        match value {
            Rotation::Zero => 0,
            Rotation::R90 => 1,
            Rotation::R180 => 2,
            Rotation::R270 => 3,
        }
    }
}

impl From<u32> for Rotation {
    fn from(value: u32) -> Self {
        match value % 4 {
            0 => Self::Zero,
            1 => Self::R90,
            2 => Self::R180,
            3 => Self::R270,
            // The compiler knows value % 4 is in 0..=3, so this branch is never generated.
            _ => unreachable!("value % 4 is in 0..=3"),
        }
    }
}

impl Add for Rotation {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        u32::from(self).wrapping_add(u32::from(rhs)).into()
    }
}

impl AddAssign for Rotation {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl Sub for Rotation {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        u32::from(self).wrapping_sub(rhs.into()).into()
    }
}

impl SubAssign for Rotation {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct PlacedBuilding {
    pub(crate) building_identifier: String,
    pub(crate) pos: TilePos,
    pub(crate) rotation: Rotation,
}

pub(crate) fn rotation_dims(building_identifier: &str, rotation: Rotation) -> Option<Rect> {
    let def = building_def(building_identifier)?;
    Some(rotation.dimensions(def.grid))
}

#[derive(Debug, Clone, Serialize, Default)]
pub(crate) struct Layout {
    buildings: SlotMap<InstanceId, PlacedBuilding>,
    #[serde(skip)]
    spatial: SpatialIndex,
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
        };
        layout.rebuild_spatial();
        Ok(layout)
    }
}

impl PartialEq for Layout {
    fn eq(&self, other: &Self) -> bool {
        fn key(b: &PlacedBuilding) -> (&str, TilePos, Rotation) {
            (&b.building_identifier, b.pos, b.rotation)
        }
        let a = self.buildings.values().map(key).sorted_unstable();
        let b = other.buildings.values().map(key).sorted_unstable();
        a.eq(b)
    }
}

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
        let id = self.buildings.insert(building.clone());
        self.spatial.insert(id, &building);
        Some(id)
    }

    /// Insert a building without validation. Used by migration (old saves
    /// may contain buildings that no longer validate) and by tests.
    pub(crate) fn insert_unchecked(&mut self, building: &PlacedBuilding) -> InstanceId {
        let id = self.buildings.insert(building.clone());
        self.spatial.insert(id, building);
        id
    }

    pub(crate) fn remove(&mut self, id: InstanceId) -> bool {
        let removed = self.buildings.remove(id).is_some();
        if removed {
            self.spatial.remove(id);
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
        let Some(b) = self.buildings.get(id) else {
            return false;
        };
        let identifier = b.building_identifier.clone();
        if !self.can_place_ignoring(&identifier, pos, rotation, Some(id)) {
            return false;
        }
        let Some(b) = self.buildings.get_mut(id) else {
            return false;
        };
        b.pos = pos;
        b.rotation = rotation;
        let new = b.clone();
        self.spatial.update(id, &new);
        true
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (InstanceId, &PlacedBuilding)> {
        self.buildings.iter()
    }

    pub(crate) fn len(&self) -> usize {
        self.buildings.len()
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
    ) -> BTreeMap<InstanceId, HashSet<TilePos>> {
        self.spatial.get_collisions(pos, dims)
    }

    pub(crate) fn find_at_point(&self, x: i32, y: i32) -> HashSet<InstanceId> {
        self.spatial.find_at_point(x, y)
    }

    pub(crate) fn spatial(&self) -> &SpatialIndex {
        &self.spatial
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use super::*;
    use crate::spatial::torus_cells;
    use std::assert_matches;

    fn candidate_cells(
        building_identifier: &str,
        pos: TilePos,
        rotation: Rotation,
    ) -> Option<HashSet<TilePos>> {
        let dims = rotation_dims(building_identifier, rotation)?;
        Some(torus_cells(pos, dims))
    }

    #[test]
    fn rotation_dimensions() {
        let grid = Rect {
            width: NonZeroU32::new(5).expect("nonzero"),
            height: NonZeroU32::new(4).expect("nonzero"),
        };
        assert_eq!(Rotation::Zero.dimensions(grid), grid);
        assert_eq!(Rotation::R180.dimensions(grid), grid);
        assert_eq!(
            Rotation::R90.dimensions(grid),
            Rect {
                width: NonZeroU32::new(4).expect("nonzero"),
                height: NonZeroU32::new(5).expect("nonzero")
            }
        );
        assert_eq!(
            Rotation::R270.dimensions(grid),
            Rect {
                width: NonZeroU32::new(4).expect("nonzero"),
                height: NonZeroU32::new(5).expect("nonzero")
            }
        );
    }

    #[test]
    fn rotation_serializes_as_enum_variant() {
        let json = serde_json::to_string(&Rotation::R90).expect("serialize");
        assert_eq!(json, "\"R90\"");
        let back: Rotation = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, Rotation::R90);
    }

    #[test]
    fn rotation_add_wraps_modulo_4() {
        assert_eq!(Rotation::Zero + Rotation::R90, Rotation::R90);
        assert_eq!(Rotation::R270 + Rotation::R90, Rotation::Zero);
        assert_eq!(Rotation::R180 + Rotation::R180, Rotation::Zero);
        let mut r = Rotation::R270;
        r += Rotation::R90;
        assert_eq!(r, Rotation::Zero);
    }

    #[test]
    fn rotation_from_u32_wraps_modulo_4() {
        assert_eq!(Rotation::from(0), Rotation::Zero);
        assert_eq!(Rotation::from(1), Rotation::R90);
        assert_eq!(Rotation::from(2), Rotation::R180);
        assert_eq!(Rotation::from(3), Rotation::R270);
        assert_eq!(Rotation::from(4), Rotation::Zero);
        assert_eq!(Rotation::from(5), Rotation::R90);
        assert_eq!(Rotation::from(u32::MAX), Rotation::from(u32::MAX % 4));
    }

    fn occupied_cells(building: &PlacedBuilding) -> Option<HashSet<TilePos>> {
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
}

#[cfg(test)]
mod spatial_integration_tests {
    use std::num::NonZeroU32;

    use super::*;

    #[test]
    fn add_syncs_spatial_index() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert!(layout.find_at_point(0, 0).contains(&id));
        assert!(layout.find_at_point(4, 3).contains(&id));
        assert!(!layout.find_at_point(5, 0).contains(&id));
    }

    #[test]
    fn remove_syncs_spatial_index() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert!(layout.remove(id));
        assert_eq!(layout.find_at_point(0, 0), HashSet::new());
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
        assert!(!layout.find_at_point(0, 0).contains(&id));
        assert!(layout.find_at_point(50, 50).contains(&id));
    }

    #[test]
    fn insert_unchecked_syncs_spatial_index() {
        let mut layout = Layout::default();
        let id = layout.insert_unchecked(&PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        });
        assert!(layout.find_at_point(0, 0).contains(&id));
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
        assert_eq!(back.find_at_point(0, 0).len(), 1);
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
