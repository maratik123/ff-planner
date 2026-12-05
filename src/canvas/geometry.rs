use egui::{Pos2, Vec2};

use std::collections::HashSet;

use crate::buildings::types::Rect;
use crate::clamp::clamp_u32_to_i32;
use crate::placement::layout::Layout;
use crate::placement::types::{InstanceId, PlacedBuilding, Rotation, TilePos};

pub(crate) const CELL_PX: f32 = 16.0;
pub(crate) const DRAG_THRESHOLD_PX: f32 = 5.0;

/// Normalize drag rotation steps into [0, 4).
pub(crate) fn next_rotation_steps(steps: Rotation, shift: bool) -> Rotation {
    if shift {
        steps - Rotation::R90
    } else {
        steps + Rotation::R90
    }
}

/// Clamp a u32 grid dimension to a sane i32 for centering math.
pub(crate) fn grid_dim(v: u32) -> i32 {
    clamp_u32_to_i32(v)
}

/// Truncate a grid coordinate to i32, clamping to the i32 range and mapping NaN to 0.
#[expect(clippy::cast_possible_truncation, reason = "clamped to i32 range")]
pub(crate) fn clamp_to_i32(v: f32) -> i32 {
    if v.is_nan() {
        0
    } else {
        v.clamp(i32::MIN as f32, i32::MAX as f32) as i32
    }
}

pub(crate) fn cell_size(zoom: f32) -> f32 {
    CELL_PX * zoom
}

pub(crate) fn origin(rect: egui::Rect, pan: Vec2) -> Pos2 {
    rect.min + pan
}

#[expect(clippy::cast_precision_loss, reason = "bounded grid coordinates")]
pub(crate) fn grid_to_screen(rect: egui::Rect, pan: Vec2, zoom: f32, pos: TilePos) -> Pos2 {
    origin(rect, pan) + Vec2::new(pos.x as f32, pos.y as f32) * cell_size(zoom)
}

pub(crate) fn screen_to_grid(rect: egui::Rect, pan: Vec2, zoom: f32, screen: Pos2) -> TilePos {
    let cell = cell_size(zoom);
    let o = origin(rect, pan);
    TilePos {
        x: clamp_to_i32(((screen.x - o.x) / cell).floor()),
        y: clamp_to_i32(((screen.y - o.y) / cell).floor()),
    }
}

#[expect(clippy::cast_precision_loss, reason = "bounded grid coordinates")]
pub(crate) fn building_rect(
    rect: egui::Rect,
    pan: Vec2,
    zoom: f32,
    b: &PlacedBuilding,
    dims: Rect,
) -> egui::Rect {
    let p = grid_to_screen(rect, pan, zoom, b.pos);
    egui::Rect::from_min_size(
        p,
        Vec2::new(
            dims.width.get() as f32 * cell_size(zoom),
            dims.height.get() as f32 * cell_size(zoom),
        ),
    )
}

/// Top-left grid pos for a building of `dims` centered under `pointer`.
/// Uses integer division: odd widths/heights center exactly on the pointer cell,
/// even widths/heights place the building one cell up-left of the pointer
/// (pointer sits right of center). This is intentional and kept as-is.
pub(crate) fn palette_drop_pos(
    rect: egui::Rect,
    pan: Vec2,
    zoom: f32,
    pointer: Pos2,
    dims: Rect,
) -> TilePos {
    let grid = screen_to_grid(rect, pan, zoom, pointer);
    TilePos {
        x: grid.x - grid_dim(dims.width.get()) / 2,
        y: grid.y - grid_dim(dims.height.get()) / 2,
    }
}

pub(crate) fn hit_building(
    layout: &Layout,
    rect: egui::Rect,
    pan: Vec2,
    zoom: f32,
    pos: Pos2,
) -> Option<InstanceId> {
    let grid = screen_to_grid(rect, pan, zoom, pos);
    let mut ids = HashSet::new();
    layout.find_at_point(grid.x, grid.y, &mut ids);
    if ids.is_empty() {
        return None;
    }
    // O(n) scan for the topmost match: a spatial structure would change the
    // layout structure for a rare hit test.
    // Topmost (last-in-layout-order) match.
    layout
        .iter()
        .filter(|(id, _)| ids.contains(id))
        .last()
        .map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_drop_pos_centers_building_under_pointer() {
        let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(200.0, 200.0));
        let dims = Rect {
            width: std::num::NonZeroU32::new(3).expect("nonzero"),
            height: std::num::NonZeroU32::new(2).expect("nonzero"),
        };
        let pos = palette_drop_pos(rect, Vec2::ZERO, 1.0, egui::pos2(40.0, 40.0), dims);
        // grid cell at (40,40) is (2,2); centered: (2 - 1, 2 - 1) = (1,1)
        assert_eq!(pos, TilePos { x: 1, y: 1 });
    }

    #[test]
    fn palette_drop_pos_even_width_places_pointer_right_of_center() {
        let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(200.0, 200.0));
        let dims = Rect {
            width: std::num::NonZeroU32::new(4).expect("nonzero"),
            height: std::num::NonZeroU32::new(4).expect("nonzero"),
        };
        let pos = palette_drop_pos(rect, Vec2::ZERO, 1.0, egui::pos2(40.0, 40.0), dims);
        // grid cell at (40,40) is (2,2); even width: (2 - 2, 2 - 2) = (0,0), pointer right of center
        assert_eq!(pos, TilePos { x: 0, y: 0 });
    }

    #[test]
    fn hit_building_returns_none_when_no_building_contains_point() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let rect = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 200.0));
        assert_eq!(
            hit_building(&layout, rect, Vec2::ZERO, 1.0, Pos2::new(150.0, 150.0)),
            None
        );
    }

    #[test]
    fn next_rotation_steps_wraps_around() {
        assert_eq!(next_rotation_steps(Rotation::Zero, false), Rotation::R90);
        assert_eq!(next_rotation_steps(Rotation::R270, false), Rotation::Zero);
        assert_eq!(next_rotation_steps(Rotation::Zero, true), Rotation::R270);
        assert_eq!(next_rotation_steps(Rotation::R270, true), Rotation::R180);
    }

    #[test]
    fn clamp_to_i32_handles_nan() {
        assert_eq!(clamp_to_i32(f32::NAN), 0);
    }

    #[test]
    fn clamp_to_i32_preserves_negative_values() {
        assert_eq!(clamp_to_i32(-3.7), -3);
        assert_eq!(clamp_to_i32(-1.0), -1);
    }

    #[test]
    fn clamp_to_i32_clamps_huge_values() {
        assert_eq!(clamp_to_i32(1e30), i32::MAX);
        assert_eq!(clamp_to_i32(-1e30), i32::MIN);
    }

    #[test]
    fn clamp_to_i32_preserves_valid_values() {
        assert_eq!(clamp_to_i32(42.9), 42);
        assert_eq!(clamp_to_i32(0.0), 0);
    }

    #[test]
    fn grid_dim_clamps_huge_values() {
        assert_eq!(grid_dim(u32::MAX), i32::MAX);
        assert_eq!(grid_dim(5), 5);
    }

    #[test]
    fn hit_building_returns_topmost_building() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let rect = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 200.0));
        let pan = Vec2::ZERO;
        let zoom = 1.0;
        // Academy is 5x4 cells, cell 16px: covers (0,0)-(80,64).
        assert_eq!(
            hit_building(&layout, rect, pan, zoom, Pos2::new(10.0, 10.0)),
            Some(id)
        );
        assert_eq!(
            hit_building(&layout, rect, pan, zoom, Pos2::new(150.0, 150.0)),
            None
        );
    }
}
