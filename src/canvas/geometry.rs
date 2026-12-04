use egui::{Pos2, Vec2};
use std::collections::BTreeMap;

use crate::buildings::Rect;
use crate::drag_session::DragSession;
use crate::history::Command;
use crate::placement::{InstanceId, Layout, PlacedBuilding, Rotation, TilePos};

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
    i32::try_from(v).unwrap_or(i32::MAX)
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

/// One building captured at the start of a drag.
pub(crate) struct DragEntry {
    pub(crate) orig_pos: TilePos,
    pub(crate) orig_rotation: Rotation,
}

/// Transient state for an in-progress drag of a selection of buildings.
pub(crate) struct DragState {
    pub(crate) start_pointer: Pos2,
    pub(crate) entries: BTreeMap<InstanceId, DragEntry>,
    pub(crate) delta: TilePos,
    pub(crate) rotation: Rotation,
    pub(crate) moved: bool,
    pub(crate) session: Option<DragSession>,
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

/// Destination tile for a drag: the original position shifted by the pointer delta.
pub(crate) fn drag_target_pos(orig_pos: TilePos, delta_px: Vec2, cell: f32) -> TilePos {
    TilePos {
        x: orig_pos.x + clamp_to_i32((delta_px.x / cell).round()),
        y: orig_pos.y + clamp_to_i32((delta_px.y / cell).round()),
    }
}

pub(crate) fn drag_delta(delta_px: Vec2, cell: f32) -> TilePos {
    drag_target_pos(TilePos { x: 0, y: 0 }, delta_px, cell)
}

pub(crate) fn rotation_changed(drag: &DragState) -> bool {
    drag.rotation != Rotation::Zero
}

pub(crate) fn position_changed(drag: &DragState) -> bool {
    drag.delta != TilePos { x: 0, y: 0 }
}

/// Whether a finished drag should be committed as a single Batch command.
pub(crate) fn should_apply_drag(drag: &DragState) -> bool {
    drag.moved && (position_changed(drag) || rotation_changed(drag))
}

/// Whether every entry in a drag would be valid at its target (ignoring all
/// selected buildings, then checking they don't collide with each other).
pub(crate) fn valid_drag(layout: &Layout, drag: &mut DragState) -> bool {
    let Some(session) = drag.session.as_mut() else {
        return false;
    };
    session.batch_move_preview(layout, drag.delta, drag.rotation)
}

/// The undoable command for a finished drag, or `None` if the drop should be cancelled.
pub(crate) fn pending_move(layout: &Layout, drag: &mut DragState) -> Option<Command> {
    if !should_apply_drag(drag) {
        return None;
    }
    if !valid_drag(layout, drag) {
        return None;
    }
    // Silent-cancel semantics: a missing session (or a missing layout entry /
    // target for an entry) cancels the whole batch, returning `None`.
    let session = drag.session.as_ref()?;
    let mut cmds = Vec::new();
    for (&instance_id, e) in &drag.entries {
        layout.get(instance_id)?;
        let (to, _) = session.target_pos_for(instance_id, drag.rotation, drag.delta)?;
        let to_rot = e.orig_rotation + drag.rotation;
        if to != e.orig_pos || to_rot != e.orig_rotation {
            cmds.push(Command::Move {
                instance_id,
                from: e.orig_pos,
                to,
                from_rotation: e.orig_rotation,
                to_rotation: to_rot,
            });
        }
    }
    if cmds.is_empty() {
        None
    } else {
        Some(Command::Batch(cmds))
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
    let ids = layout.find_at_point(grid.x, grid.y);
    if ids.is_empty() {
        return None;
    }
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
    use std::assert_matches;
    use std::collections::BTreeSet;

    fn entry(x: i32, y: i32) -> DragEntry {
        DragEntry {
            orig_pos: TilePos { x, y },
            orig_rotation: Rotation::Zero,
        }
    }

    fn drag_with(layout: &Layout, entries: BTreeMap<InstanceId, DragEntry>) -> DragState {
        let ids = BTreeSet::from_iter(entries.keys().copied());
        let session = DragSession::new(layout, &ids);
        DragState {
            start_pointer: Pos2::ZERO,
            entries,
            delta: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
            moved: true,
            session,
        }
    }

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
    fn drag_target_pos_rounds_delta_to_nearest_cell() {
        let d = drag_target_pos(TilePos { x: 2, y: 2 }, Vec2::new(40.0, -30.0), 16.0);
        assert_eq!(d, TilePos { x: 5, y: 0 });
    }

    #[test]
    fn drag_target_pos_rounds_halves() {
        let d = drag_target_pos(TilePos { x: 0, y: 0 }, Vec2::new(12.0, 12.0), 16.0);
        assert_eq!(d, TilePos { x: 1, y: 1 });
    }

    #[test]
    fn drag_delta_rounds_to_nearest_cell() {
        let d = drag_delta(Vec2::new(40.0, -30.0), 16.0);
        assert_eq!(d, TilePos { x: 3, y: -2 });
    }

    #[test]
    fn should_apply_drag_false_when_not_moved() {
        let id = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        let mut d = drag_with(&Layout::default(), BTreeMap::from([(id, entry(0, 0))]));
        d.moved = false;
        d.delta = TilePos { x: 5, y: 5 };
        assert!(!should_apply_drag(&d));
    }

    #[test]
    fn should_apply_drag_false_when_unchanged() {
        let id = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        let d = drag_with(&Layout::default(), BTreeMap::from([(id, entry(0, 0))]));
        assert!(!should_apply_drag(&d));
    }

    #[test]
    fn should_apply_drag_true_on_position_change() {
        let id = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        let mut d = drag_with(&Layout::default(), BTreeMap::from([(id, entry(0, 0))]));
        d.delta = TilePos { x: 1, y: 0 };
        assert!(should_apply_drag(&d));
    }

    #[test]
    fn should_apply_drag_true_on_rotation_change_only() {
        let id = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        let mut d = drag_with(&Layout::default(), BTreeMap::from([(id, entry(0, 0))]));
        d.rotation = Rotation::R90;
        assert!(should_apply_drag(&d));
    }

    #[test]
    fn pending_move_returns_none_when_drop_invalid() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let id = layout
            .add("Academy", TilePos { x: 0, y: 5 }, Rotation::Zero)
            .expect("add valid");
        let mut d = drag_with(&layout, BTreeMap::from([(id, entry(0, 5))]));
        d.delta = TilePos { x: 2, y: -3 }; // lands inside first building
        assert_matches!(pending_move(&layout, &mut d), None);
    }

    #[test]
    fn pending_move_returns_none_without_change() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let mut d = drag_with(&layout, BTreeMap::from([(id, entry(0, 0))]));
        assert_matches!(pending_move(&layout, &mut d), None);
    }

    #[test]
    fn pending_move_returns_batch_when_valid() {
        let mut layout = Layout::default();
        let a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let b = layout
            .add("Academy", TilePos { x: 0, y: 5 }, Rotation::Zero)
            .expect("add valid");
        let mut d = drag_with(
            &layout,
            BTreeMap::from([(a, entry(0, 0)), (b, entry(0, 5))]),
        );
        d.delta = TilePos { x: 5, y: 0 };
        let cmd = pending_move(&layout, &mut d).expect("cmd");
        match cmd {
            Command::Batch(cmds) => {
                assert_eq!(cmds.len(), 2);
                assert!(matches!(cmds[0], Command::Move { instance_id, .. } if instance_id == a));
                assert!(matches!(cmds[1], Command::Move { instance_id, .. } if instance_id == b));
            }
            _ => panic!("expected Batch"),
        }
    }

    #[test]
    fn valid_drag_ignores_self_buildings() {
        let mut layout = Layout::default();
        let a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let b = layout
            .add("Academy", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let mut d = drag_with(
            &layout,
            BTreeMap::from([(a, entry(0, 0)), (b, entry(10, 0))]),
        );
        d.delta = TilePos { x: 0, y: 0 };
        d.rotation = Rotation::Zero;
        assert!(valid_drag(&layout, &mut d));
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

    #[test]
    fn drag_state_current_pos_applies_delta() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let mut d = drag_with(&layout, BTreeMap::from([(id, entry(0, 0))]));
        d.delta = TilePos { x: 1, y: -1 };
        let (pos, _) = d
            .session
            .as_ref()
            .expect("session")
            .target_pos_for(id, d.rotation, d.delta)
            .expect("target");
        assert_eq!(pos, TilePos { x: 1, y: -1 });
    }
}
