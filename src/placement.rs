use serde::{Deserialize, Serialize};
use slotmap::{SlotMap, new_key_type};

use crate::buildings::{Rect, all};

new_key_type! {
    /// Unique key for a placed building in a [`Layout`]. Keys are never
    /// reused within a layout (slot generation bumps on removal), so a stale
    /// key safely resolves to `None`.
    pub struct InstanceId;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct TilePos {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Rotation {
    #[default]
    Zero,
    R90,
    R180,
    R270,
}

impl Rotation {
    pub fn next(self) -> Self {
        match self {
            Self::Zero => Self::R90,
            Self::R90 => Self::R180,
            Self::R180 => Self::R270,
            Self::R270 => Self::Zero,
        }
    }

    pub fn dimensions(self, grid: Rect) -> Rect {
        match self {
            Self::Zero | Self::R180 => grid,
            Self::R90 | Self::R270 => Rect {
                width: grid.height,
                height: grid.width,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlacedBuilding {
    pub building_identifier: String,
    pub pos: TilePos,
    pub rotation: Rotation,
}

fn candidate_cells(
    building_identifier: &str,
    pos: TilePos,
    rotation: Rotation,
) -> Option<Vec<TilePos>> {
    let def = all().get(building_identifier)?;
    let dims = rotation.dimensions(def.grid);
    if dims.width == 0 || dims.height == 0 {
        return None;
    }
    let mut cells = Vec::new();
    for dy in 0..dims.height {
        for dx in 0..dims.width {
            cells.push(TilePos {
                x: pos.x + dx.cast_signed(),
                y: pos.y + dy.cast_signed(),
            });
        }
    }
    Some(cells)
}

/// Per-call memoized view of a layout's occupied cells; reused across many
/// candidate checks without re-allocating per building.
pub(crate) struct OccupiedCells<'a> {
    layout: &'a Layout,
    cache: std::cell::RefCell<std::collections::HashMap<InstanceId, std::rc::Rc<Vec<TilePos>>>>,
}

impl<'a> OccupiedCells<'a> {
    pub(crate) fn new(layout: &'a Layout) -> Self {
        Self {
            layout,
            cache: std::cell::RefCell::new(std::collections::HashMap::new()),
        }
    }

    pub(crate) fn occupied_cells(&self, id: InstanceId) -> Option<std::rc::Rc<Vec<TilePos>>> {
        if let Some(cells) = self.cache.borrow().get(&id) {
            return Some(std::rc::Rc::clone(cells));
        }
        let building = self.layout.get(id)?;
        let cells = std::rc::Rc::new(self.layout.occupied_cells(building));
        self.cache
            .borrow_mut()
            .insert(id, std::rc::Rc::clone(&cells));
        Some(cells)
    }

    pub(crate) fn can_place_ignoring(
        &self,
        building_identifier: &str,
        pos: TilePos,
        rotation: Rotation,
        ignore: &std::collections::HashSet<InstanceId>,
    ) -> bool {
        let Some(candidate_cells) = candidate_cells(building_identifier, pos, rotation) else {
            return false;
        };
        let mut occupied: std::collections::HashSet<TilePos> = std::collections::HashSet::new();
        for (id, _) in self.layout.iter().filter(|(id, _)| !ignore.contains(id)) {
            if let Some(cells) = self.occupied_cells(id) {
                occupied.extend(cells.iter().copied());
            }
        }
        candidate_cells.iter().all(|c| !occupied.contains(c))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Layout {
    buildings: SlotMap<InstanceId, PlacedBuilding>,
}

impl PartialEq for Layout {
    fn eq(&self, other: &Self) -> bool {
        fn key(b: &PlacedBuilding) -> (String, i32, i32, u8) {
            let rot = match b.rotation {
                Rotation::Zero => 0,
                Rotation::R90 => 1,
                Rotation::R180 => 2,
                Rotation::R270 => 3,
            };
            (b.building_identifier.clone(), b.pos.x, b.pos.y, rot)
        }
        let mut a: Vec<_> = self.buildings.values().map(key).collect();
        let mut b: Vec<_> = other.buildings.values().map(key).collect();
        a.sort();
        b.sort();
        a == b
    }
}

impl Eq for Layout {}

impl Layout {
    pub fn occupied_cells(&self, building: &PlacedBuilding) -> Vec<TilePos> {
        candidate_cells(
            &building.building_identifier,
            building.pos,
            building.rotation,
        )
        .unwrap_or_default()
    }

    pub fn can_place(
        &self,
        building_identifier: &str,
        pos: TilePos,
        rotation: Rotation,
        ignore_instance_id: Option<InstanceId>,
    ) -> bool {
        let ignore: std::collections::HashSet<InstanceId> =
            ignore_instance_id.into_iter().collect();
        self.can_place_ignoring(building_identifier, pos, rotation, &ignore)
    }

    pub fn can_place_ignoring(
        &self,
        building_identifier: &str,
        pos: TilePos,
        rotation: Rotation,
        ignore: &std::collections::HashSet<InstanceId>,
    ) -> bool {
        let Some(candidate_cells) = candidate_cells(building_identifier, pos, rotation) else {
            return false;
        };
        let occupied: std::collections::HashSet<TilePos> = self
            .iter()
            .filter(|(id, _)| !ignore.contains(id))
            .flat_map(|(_, b)| self.occupied_cells(b))
            .collect();
        candidate_cells.iter().all(|c| !occupied.contains(c))
    }

    pub fn add(
        &mut self,
        building_identifier: &str,
        pos: TilePos,
        rotation: Rotation,
    ) -> Option<InstanceId> {
        if !self.can_place(building_identifier, pos, rotation, None) {
            return None;
        }
        let id = self.buildings.insert(PlacedBuilding {
            building_identifier: building_identifier.to_owned(),
            pos,
            rotation,
        });
        Some(id)
    }

    /// Insert a building under a previously allocated id. Used by history replay.
    pub(crate) fn insert_unchecked(&mut self, id: InstanceId, building: PlacedBuilding) {
        self.buildings.reattach(id, building);
    }

    /// Insert a building without validation. Test-only escape hatch for
    /// constructing overlapping layouts; not available in production.
    #[cfg(test)]
    pub(crate) fn insert_unchecked_for_test(&mut self, building: PlacedBuilding) -> InstanceId {
        self.buildings.insert(building)
    }

    pub fn remove(&mut self, id: InstanceId) -> bool {
        self.buildings.remove(id).is_some()
    }

    /// Detach a building without adding it to the freelist. Used by history
    /// replay so the key can be reattached on redo.
    pub(crate) fn detach(&mut self, id: InstanceId) -> Option<PlacedBuilding> {
        self.buildings.detach(id)
    }

    pub fn get(&self, id: InstanceId) -> Option<&PlacedBuilding> {
        self.buildings.get(id)
    }

    /// The only way to change a building's position/rotation. Returns false
    /// if the id is stale or unknown.
    pub fn update_pos(&mut self, id: InstanceId, pos: TilePos, rotation: Rotation) -> bool {
        let Some(b) = self.buildings.get_mut(id) else {
            return false;
        };
        b.pos = pos;
        b.rotation = rotation;
        true
    }

    pub fn iter(&self) -> impl Iterator<Item = (InstanceId, &PlacedBuilding)> {
        self.buildings.iter()
    }

    pub fn len(&self) -> usize {
        self.buildings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buildings.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_dimensions() {
        let grid = Rect {
            width: 5,
            height: 4,
        };
        assert_eq!(Rotation::Zero.dimensions(grid), grid);
        assert_eq!(Rotation::R180.dimensions(grid), grid);
        assert_eq!(
            Rotation::R90.dimensions(grid),
            Rect {
                width: 4,
                height: 5
            }
        );
        assert_eq!(
            Rotation::R270.dimensions(grid),
            Rect {
                width: 4,
                height: 5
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
    fn occupied_cells_respects_rotation() {
        let layout = Layout::default();
        let b = PlacedBuilding {
            building_identifier: "Academy".to_owned(), // 5x4
            pos: TilePos { x: 1, y: 2 },
            rotation: Rotation::R90, // becomes 4x5
        };
        let cells = layout.occupied_cells(&b);
        assert_eq!(cells.len(), 20);
        assert!(cells.contains(&TilePos { x: 4, y: 6 }));
        assert!(cells.contains(&TilePos { x: 1, y: 6 }));
    }

    #[test]
    fn can_place_detects_overlap() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("first add");
        assert!(!layout.can_place("Academy", TilePos { x: 4, y: 0 }, Rotation::Zero, None));
        assert!(layout.can_place("Academy", TilePos { x: 5, y: 0 }, Rotation::Zero, None));
    }

    #[test]
    fn can_place_ignores_self() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert!(layout.can_place("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero, Some(id)));
    }

    #[test]
    fn add_fails_when_occupied() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert!(
            layout
                .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
                .is_none()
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
        assert!(layout.get(id).is_none());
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
        assert!(layout.get(id).is_none(), "stale key must not resolve");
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
    fn candidate_cells_unknown_identifier_returns_none() {
        assert!(
            candidate_cells("NoSuchBuilding", TilePos { x: 0, y: 0 }, Rotation::Zero).is_none()
        );
    }

    #[test]
    fn occupied_cells_cache_reuses_cells() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let cache = OccupiedCells::new(&layout);
        let first = cache.occupied_cells(id).expect("cells");
        let second = cache.occupied_cells(id).expect("cells");
        assert!(std::rc::Rc::ptr_eq(&first, &second));
    }

    #[test]
    fn occupied_cells_cache_matches_layout_can_place_ignoring() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let cache = OccupiedCells::new(&layout);
        let ignore = std::collections::HashSet::new();
        assert_eq!(
            cache.can_place_ignoring("Academy", TilePos { x: 5, y: 0 }, Rotation::Zero, &ignore),
            layout.can_place_ignoring("Academy", TilePos { x: 5, y: 0 }, Rotation::Zero, &ignore)
        );
        assert_eq!(
            cache.can_place_ignoring("Academy", TilePos { x: 4, y: 0 }, Rotation::Zero, &ignore),
            layout.can_place_ignoring("Academy", TilePos { x: 4, y: 0 }, Rotation::Zero, &ignore)
        );
    }

    #[test]
    fn occupied_cells_cache_distinguishes_instances() {
        let mut layout = Layout::default();
        let a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let b = layout
            .add("Academy", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("b");
        let cache = OccupiedCells::new(&layout);
        let cells_a = cache.occupied_cells(a).expect("a cells");
        let cells_b = cache.occupied_cells(b).expect("b cells");
        assert_ne!(cells_a, cells_b);
        assert!(!std::rc::Rc::ptr_eq(&cells_a, &cells_b));
    }

    #[test]
    fn occupied_cells_cache_can_place_ignoring_with_ignore_set() {
        let mut layout = Layout::default();
        let a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let _b = layout
            .add("Academy", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("b");
        let cache = OccupiedCells::new(&layout);
        let ignore: std::collections::HashSet<InstanceId> = std::iter::once(a).collect();
        // Ignoring a, placing at a's old position is fine.
        assert!(cache.can_place_ignoring(
            "Academy",
            TilePos { x: 0, y: 0 },
            Rotation::Zero,
            &ignore
        ));
        // Without ignoring a, it is occupied.
        assert!(!cache.can_place_ignoring(
            "Academy",
            TilePos { x: 0, y: 0 },
            Rotation::Zero,
            &std::collections::HashSet::new()
        ));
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
