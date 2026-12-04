pub(crate) mod geometry;

use egui::{Color32, CornerRadius, Pos2, Stroke, Vec2, vec2};
use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::app::TemplateApp;
use crate::buildings::parse::building_def;
use crate::buildings::types::{Building, Category};
use crate::history::command::Command;
use crate::panels::category_color;
use crate::placement::types::{InstanceId, PlacedBuilding, Rotation, TilePos};
use crate::selection::Selection;

pub(crate) use geometry::next_rotation_steps;

use crate::drag::session::DragSession;
use crate::drag::state::{
    DragEntry, DragState, drag_delta, pending_move, should_apply_drag, valid_drag,
};
use geometry::{
    DRAG_THRESHOLD_PX, building_rect, cell_size, hit_building, origin, palette_drop_pos,
};

const MAX_GRID_LINES: i32 = 200;

/// Union of (category, strong) highlight flags from all selected buildings.
fn highlights_for(
    selected: &Selection,
    layout: &crate::placement::layout::Layout,
) -> BTreeMap<Category, bool> {
    let mut highlights = BTreeMap::new();
    for id in selected {
        let Some(b) = layout.get(*id) else { continue };
        let Some(def) = building_def(&b.building_identifier) else {
            continue;
        };
        highlights
            .entry(def.category)
            .and_modify(|existing| {
                *existing |= def.highlight_similar_buildings_on_select;
            })
            .or_insert(def.highlight_similar_buildings_on_select);
    }
    highlights
}

fn issue_stroke_color(selected: bool) -> Color32 {
    if selected {
        Color32::from_rgb(0xff, 0xa5, 0x00)
    } else {
        Color32::from_rgb(0x8a, 0x62, 0x00)
    }
}

fn grid_step(start: i32, end: i32) -> i32 {
    let count = (end - start + 1).max(1);
    if count <= MAX_GRID_LINES {
        1
    } else {
        (count + MAX_GRID_LINES - 1) / MAX_GRID_LINES
    }
}

impl TemplateApp {
    fn paint_grid(&self, painter: &egui::Painter, rect: egui::Rect) {
        let o = origin(rect, self.pan);
        let cell = cell_size(self.zoom);
        let start_gx = geometry::clamp_to_i32(((rect.min.x - o.x) / cell).floor());
        let start_gy = geometry::clamp_to_i32(((rect.min.y - o.y) / cell).floor());
        let end_gx = geometry::clamp_to_i32(((rect.max.x - o.x) / cell).ceil());
        let end_gy = geometry::clamp_to_i32(((rect.max.y - o.y) / cell).ceil());
        let grid_color = Color32::from_gray(0x33);
        let step_x = grid_step(start_gx, end_gx);
        for gx in (start_gx..=end_gx).step_by(step_x as usize) {
            let x = o.x + gx as f32 * cell;
            painter.line_segment(
                [egui::pos2(x, rect.min.y), egui::pos2(x, rect.max.y)],
                Stroke::new(1.0, grid_color),
            );
        }
        let step_y = grid_step(start_gy, end_gy);
        for gy in (start_gy..=end_gy).step_by(step_y as usize) {
            let y = o.y + gy as f32 * cell;
            painter.line_segment(
                [egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)],
                Stroke::new(1.0, grid_color),
            );
        }
    }

    fn paint_buildings(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        issue_ids: &HashSet<InstanceId>,
    ) {
        let highlights = highlights_for(&self.selected, &self.layout);
        for (id, b) in self.layout.iter() {
            let Some(def) = building_def(&b.building_identifier) else {
                continue;
            };
            self.paint_one_building(painter, rect, id, b, def, &highlights);
            if issue_ids.contains(&id) {
                let dims = b.rotation.dimensions(def.grid);
                let br = building_rect(rect, self.pan, self.zoom, b, dims);
                let selected = self.selected.contains(&id);
                painter.rect_stroke(
                    br,
                    CornerRadius::ZERO,
                    Stroke::new(2.0, issue_stroke_color(selected)),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }

    fn paint_one_building(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        id: InstanceId,
        b: &PlacedBuilding,
        def: &Building,
        highlights: &BTreeMap<Category, bool>,
    ) {
        let dims = b.rotation.dimensions(def.grid);
        let br = building_rect(rect, self.pan, self.zoom, b, dims);
        let mut color = category_color(def.category);
        let is_dragged = self
            .drag
            .as_ref()
            .is_some_and(|d| d.moved && d.entries.contains_key(&id));
        if is_dragged {
            color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0x55);
        }
        let selected = self.selected.contains(&id);
        if let Some(strong) = highlights.get(&def.category)
            && !selected
        {
            let stroke = if *strong {
                Color32::from_rgb(0xff, 0xd0, 0x40)
            } else {
                Color32::from_rgb(0x8a, 0x78, 0x30)
            };
            painter.rect_stroke(
                br,
                CornerRadius::ZERO,
                Stroke::new(2.0, stroke),
                egui::StrokeKind::Inside,
            );
        }
        painter.rect_filled(br, CornerRadius::ZERO, color);
        painter.rect_stroke(
            br,
            CornerRadius::ZERO,
            Stroke::new(1.0, Color32::BLACK),
            egui::StrokeKind::Inside,
        );
        if selected {
            painter.rect_stroke(
                br,
                CornerRadius::ZERO,
                Stroke::new(2.0, Color32::WHITE),
                egui::StrokeKind::Inside,
            );
        }
        painter.text(
            br.center(),
            egui::Align2::CENTER_CENTER,
            &b.building_identifier,
            egui::FontId::proportional(10.0),
            Color32::WHITE,
        );
    }

    fn paint_ghost(&mut self, painter: &egui::Painter, rect: egui::Rect) {
        let cell = cell_size(self.zoom);
        let pan = self.pan;
        let zoom = self.zoom;
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        if !drag.moved {
            return;
        }
        let valid = valid_drag(&self.layout, drag);
        let color = if valid {
            Color32::from_rgba_unmultiplied(0x40, 0xd0, 0x40, 0x66)
        } else {
            Color32::from_rgba_unmultiplied(0xe0, 0x40, 0x40, 0x66)
        };
        let stroke = if valid {
            Color32::from_rgb(0x40, 0xd0, 0x40)
        } else {
            Color32::from_rgb(0xe0, 0x40, 0x40)
        };
        for &instance_id in drag.entries.keys() {
            let Some((pos, dims)) = drag
                .session
                .as_ref()
                .and_then(|s| s.target_pos_for(instance_id, drag.rotation, drag.delta))
            else {
                continue;
            };
            let p = geometry::grid_to_screen(rect, pan, zoom, pos);
            let br = egui::Rect::from_min_size(
                p,
                vec2(
                    dims.width.get() as f32 * cell,
                    dims.height.get() as f32 * cell,
                ),
            );
            painter.rect_filled(br, CornerRadius::ZERO, color);
            painter.rect_stroke(
                br,
                CornerRadius::ZERO,
                Stroke::new(2.0, stroke),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn paint_palette_ghost(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        id: &str,
        place: TilePos,
        def: &Building,
    ) {
        let cell = cell_size(self.zoom);
        let valid = self
            .layout
            .can_place_ignoring(id, place, Rotation::Zero, None);
        let color = if valid {
            Color32::from_rgba_unmultiplied(0x40, 0xd0, 0x40, 0x66)
        } else {
            Color32::from_rgba_unmultiplied(0xe0, 0x40, 0x40, 0x66)
        };
        let stroke = if valid {
            Color32::from_rgb(0x40, 0xd0, 0x40)
        } else {
            Color32::from_rgb(0xe0, 0x40, 0x40)
        };
        let p = geometry::grid_to_screen(rect, self.pan, self.zoom, place);
        let br = egui::Rect::from_min_size(
            p,
            vec2(
                def.grid.width.get() as f32 * cell,
                def.grid.height.get() as f32 * cell,
            ),
        );
        painter.rect_filled(br, CornerRadius::ZERO, color);
        painter.rect_stroke(
            br,
            CornerRadius::ZERO,
            Stroke::new(2.0, stroke),
            egui::StrokeKind::Inside,
        );
    }

    fn handle_palette_drag(&mut self, ui: &egui::Ui, painter: &egui::Painter, rect: egui::Rect) {
        let Some(payload) = egui::DragAndDrop::payload::<String>(ui.ctx()) else {
            return;
        };
        let id = payload.as_str().to_owned();
        let Some(def) = building_def(&id) else {
            return;
        };
        let Some(pointer) = ui.ctx().pointer_hover_pos() else {
            return;
        };
        if ui.ctx().input(|i| i.pointer.any_released()) {
            let _payload = egui::DragAndDrop::take_payload::<String>(ui.ctx());
            self.palette_release(rect, pointer, &id, def);
            return;
        }
        if !rect.contains(pointer) {
            return;
        }
        let place = palette_drop_pos(rect, self.pan, self.zoom, pointer, def.grid);
        self.paint_palette_ghost(painter, rect, &id, place, def);
        ui.ctx().request_repaint();
    }

    fn palette_release(&mut self, rect: egui::Rect, pointer: Pos2, id: &str, def: &Building) {
        if !rect.contains(pointer) {
            return;
        }
        let place = palette_drop_pos(rect, self.pan, self.zoom, pointer, def.grid);
        let ok = self.place_building(id, place);
        self.palette_drop_feedback(ok);
    }

    fn palette_drop_feedback(&mut self, ok: bool) {
        if !ok {
            self.status_message = Some("Cannot place here".to_owned());
        }
    }

    fn zoom_at_cursor(&mut self, rect: egui::Rect, cursor: Pos2, wheel: f32) {
        if !wheel.is_finite() || wheel == 0.0 {
            return;
        }
        let old_cell = cell_size(self.zoom);
        let new_zoom = (self.zoom * (wheel * 0.0015).exp()).clamp(0.1, 8.0);
        let new_cell = geometry::CELL_PX * new_zoom;
        let o = origin(rect, self.pan);
        let grid_x = (cursor.x - o.x) / old_cell;
        let grid_y = (cursor.y - o.y) / old_cell;
        self.zoom = new_zoom;
        let new_o_x = cursor.x - grid_x * new_cell;
        let new_o_y = cursor.y - grid_y * new_cell;
        self.pan = Vec2::new(new_o_x - rect.min.x, new_o_y - rect.min.y);
    }

    pub(crate) fn rotate_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        let Some(cmd) = crate::selection::batch::batch_rotate(&self.layout, &self.selected) else {
            return;
        };
        self.history.exec(cmd, &mut self.layout);
    }

    fn place_building(&mut self, sel: &str, place: TilePos) -> bool {
        if !self
            .layout
            .can_place_ignoring(sel, place, Rotation::Zero, None)
        {
            return false;
        }
        let placed = PlacedBuilding {
            building_identifier: sel.to_owned(),
            pos: place,
            rotation: Rotation::Zero,
        };
        let id = self
            .history
            .exec(Command::Add { placed, id: None }, &mut self.layout);
        if let Some(id) = id {
            self.selected = Selection::from([id]);
        }
        true
    }

    fn place_at_click(&mut self, rect: egui::Rect, click: Pos2) {
        let Some(sel) = self.palette_selection.clone() else {
            return;
        };
        let Some(def) = building_def(&sel) else {
            return;
        };
        let place = palette_drop_pos(rect, self.pan, self.zoom, click, def.grid);
        if !self.place_building(&sel, place) {
            self.selected.clear();
        }
    }

    fn handle_hit_click(&mut self, modifiers: egui::Modifiers, id: InstanceId) {
        if modifiers.command {
            crate::selection::toggle_selection(&mut self.selected, id);
        } else if modifiers.shift {
            crate::selection::extend_selection_range(&self.layout, &mut self.selected, id);
        } else {
            self.selected = Selection::from([id]);
        }
        self.palette_selection = None;
    }

    fn handle_place_click(&mut self, rect: egui::Rect, click: Pos2) {
        self.place_at_click(rect, click);
    }

    fn handle_clear_click(&mut self) {
        self.selected.clear();
    }

    fn handle_click(&mut self, ui: &egui::Ui, rect: egui::Rect, click: Pos2) {
        let hit = hit_building(&self.layout, rect, self.pan, self.zoom, click);
        let modifiers = ui.input(|i| i.modifiers);
        if let Some(id) = hit {
            self.handle_hit_click(modifiers, id);
        } else if self.palette_selection.is_some() {
            self.handle_place_click(rect, click);
        } else {
            self.handle_clear_click();
        }
    }

    fn begin_drag(&mut self, rect: egui::Rect, pointer: Pos2) {
        let Some(id) = hit_building(&self.layout, rect, self.pan, self.zoom, pointer) else {
            return;
        };
        crate::selection::prune_selection(&self.layout, &mut self.selected);
        if self.selected.is_empty() {
            // All selection entries were stale (e.g. after undo): refuse the
            // drag instead of degrading to panning.
            self.drag = Some(DragState {
                start_pointer: pointer,
                entries: BTreeMap::new(),
                delta: TilePos { x: 0, y: 0 },
                rotation: Rotation::Zero,
                moved: false,
                session: None,
            });
            return;
        }
        if !self.selected.contains(&id) {
            self.selected = Selection::from([id]);
        }
        let entries: BTreeMap<InstanceId, DragEntry> = self
            .selected
            .iter()
            .filter_map(|&sid| {
                self.layout.get(sid).cloned().map(|b| {
                    (
                        sid,
                        DragEntry {
                            orig_pos: b.pos,
                            orig_rotation: b.rotation,
                        },
                    )
                })
            })
            .collect();
        if entries.is_empty() {
            self.drag = Some(DragState {
                start_pointer: pointer,
                entries: BTreeMap::new(),
                delta: TilePos { x: 0, y: 0 },
                rotation: Rotation::Zero,
                moved: false,
                session: None,
            });
            return;
        }
        let ids = BTreeSet::from_iter(entries.keys().copied());
        let session = DragSession::new(&self.layout, &ids);
        self.drag = Some(DragState {
            start_pointer: pointer,
            entries,
            delta: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
            moved: false,
            session,
        });
    }

    fn update_drag(&mut self, pointer: Pos2) {
        let cell = cell_size(self.zoom);
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        let delta_px = pointer - drag.start_pointer;
        if delta_px.length() >= DRAG_THRESHOLD_PX {
            drag.moved = true;
        }
        if drag.moved {
            drag.delta = drag_delta(delta_px, cell);
        }
    }

    fn finish_drag(&mut self) {
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        if drag.entries.is_empty() {
            return;
        }
        let Some(cmd) = pending_move(&self.layout, &mut drag) else {
            if should_apply_drag(&drag) {
                self.status_message = Some("Move not allowed".to_owned());
            }
            return;
        };
        self.history.exec(cmd, &mut self.layout);
        // Selection persists; ids may have been pruned already.
        crate::selection::prune_selection(&self.layout, &mut self.selected);
    }

    fn paint_hover_tooltip(&self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) {
        if !response.hovered() {
            return;
        }
        let Some(pos) = response.hover_pos() else {
            return;
        };
        let Some(id) = hit_building(&self.layout, rect, self.pan, self.zoom, pos) else {
            return;
        };
        let Some(b) = self.layout.get(id) else {
            return;
        };
        let Some(dims) = crate::placement::types::rotation_dims(&b.building_identifier, b.rotation)
        else {
            return;
        };
        let building_rect = building_rect(rect, self.pan, self.zoom, b, dims);
        let text = crate::buildings::parse::format_building_tooltip(
            &b.building_identifier,
            &format!("{}×{}", dims.width.get(), dims.height.get()),
            building_def(&b.building_identifier),
        );
        let hover_resp = ui.interact(
            building_rect,
            ui.scope_id().with(("building_tooltip", id)),
            egui::Sense::hover(),
        );
        hover_resp.on_hover_text(text);
    }

    pub(crate) fn canvas_panel(&mut self, ui: &mut egui::Ui) {
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_gray(0x1e));
        self.paint_grid(&painter, rect);
        let issue_ids: HashSet<InstanceId> = self
            .frame_cache()
            .issues()
            .iter()
            .map(|i| i.instance_id)
            .collect();
        self.paint_buildings(&painter, rect, &issue_ids);
        self.paint_ghost(&painter, rect);
        self.handle_palette_drag(ui, &painter, rect);

        let wheel = response.ctx.input(|i| i.smooth_scroll_delta.y);
        if wheel != 0.0
            && response.hovered()
            && let Some(cursor) = response.hover_pos()
        {
            self.zoom_at_cursor(rect, cursor, wheel);
            ui.ctx().request_repaint();
        }

        if response.drag_started() {
            let pointer = response
                .interact_pointer_pos()
                .unwrap_or_else(|| rect.center());
            self.begin_drag(rect, pointer);
        }

        if response.dragged() {
            if self.drag.is_some() {
                let pointer = response
                    .interact_pointer_pos()
                    .unwrap_or_else(|| rect.center());
                self.update_drag(pointer);
            } else {
                self.pan += response.drag_delta();
            }
            ui.ctx().request_repaint();
        }

        if response.drag_stopped() {
            let pointer = response
                .interact_pointer_pos()
                .unwrap_or_else(|| rect.center());
            self.update_drag(pointer);
            self.finish_drag();
        }

        if response.clicked() {
            let click = response
                .interact_pointer_pos()
                .unwrap_or_else(|| rect.center());
            self.handle_click(ui, rect, click);
        }

        self.paint_hover_tooltip(ui, &response, rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_stroke_color_bright_when_selected() {
        assert_eq!(
            issue_stroke_color(true),
            Color32::from_rgb(0xff, 0xa5, 0x00)
        );
        assert_eq!(
            issue_stroke_color(false),
            Color32::from_rgb(0x8a, 0x62, 0x00)
        );
    }

    #[test]
    fn zoom_at_cursor_ignores_non_finite_wheel() {
        let mut app = TemplateApp::default();
        let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0));
        let zoom_before = app.zoom;
        app.zoom_at_cursor(rect, egui::pos2(50.0, 50.0), f32::NAN);
        assert_eq!(app.zoom, zoom_before);
        app.zoom_at_cursor(rect, egui::pos2(50.0, 50.0), f32::INFINITY);
        assert_eq!(app.zoom, zoom_before);
        app.zoom_at_cursor(rect, egui::pos2(50.0, 50.0), f32::NEG_INFINITY);
        assert_eq!(app.zoom, zoom_before);
    }

    #[test]
    fn palette_drop_feedback_sets_message_on_failure() {
        let mut app = TemplateApp::default();
        app.palette_drop_feedback(false);
        assert_eq!(app.status_message.as_deref(), Some("Cannot place here"));
        app.status_message = None;
        app.palette_drop_feedback(true);
        assert!(app.status_message.is_none());
    }

    #[test]
    fn grid_step_is_one_for_small_range() {
        assert_eq!(grid_step(0, 10), 1);
        assert_eq!(grid_step(-5, 5), 1);
    }

    #[test]
    fn grid_step_handles_negative_range() {
        assert_eq!(grid_step(-5, 5), 1);
        let step = grid_step(-100, 100);
        assert!(step > 1);
        let lines = (-100..=100).step_by(step as usize).count();
        assert!(lines <= MAX_GRID_LINES as usize);
    }

    #[test]
    fn highlights_for_unions_categories_across_selection() {
        let mut layout = crate::placement::layout::Layout::default();
        let academy = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let graveyard = layout
            .add("Graveyard", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let mut sel = Selection::new();
        sel.push(academy);
        sel.push(graveyard);
        let highlights = highlights_for(&sel, &layout);
        assert_eq!(
            highlights,
            BTreeMap::from([(Category::AmenitiesAndServices, true)])
        );
    }

    #[test]
    fn highlights_for_weak_when_all_selected_weak() {
        let mut layout = crate::placement::layout::Layout::default();
        let graveyard = layout
            .add("Graveyard", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let guildhall = layout
            .add("GuildHall", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let mut sel = Selection::new();
        sel.push(graveyard);
        sel.push(guildhall);
        let highlights = highlights_for(&sel, &layout);
        assert_eq!(
            highlights,
            BTreeMap::from([(Category::AmenitiesAndServices, false)])
        );
    }

    #[test]
    fn grid_step_caps_line_count() {
        let step = grid_step(0, 1000);
        assert!(step > 1);
        let lines = (0..=1000).step_by(step as usize).count();
        assert!(lines <= MAX_GRID_LINES as usize);
        assert_eq!(grid_step(0, 0), 1);
    }

    #[test]
    fn begin_drag_refuses_when_selection_is_all_stale() {
        let mut app = TemplateApp::default();
        app.layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let stale = app
            .layout
            .add("Graveyard", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add valid");
        app.layout.remove(stale);
        app.selected = Selection::from([stale]);
        let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0));
        app.begin_drag(rect, egui::pos2(8.0, 8.0));
        let drag = app.drag.as_ref().expect("drag recorded as refused");
        assert!(drag.entries.is_empty());
        assert!(app.selected.is_empty());
    }

    #[test]
    fn palette_release_outside_canvas_places_nothing() {
        let mut app = TemplateApp::default();
        let def = building_def("Academy").expect("def");
        let rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0));
        app.palette_release(rect, egui::pos2(500.0, 500.0), "Academy", def);
        assert!(app.layout.iter().next().is_none());
        assert!(app.status_message.is_none());
    }

    #[test]
    fn finish_drag_sets_message_on_invalid_drop() {
        let mut app = TemplateApp::default();
        app.layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 5 }, Rotation::Zero)
            .expect("add valid");
        let session = DragSession::new(&app.layout, &BTreeSet::from([id])).expect("session");
        app.drag = Some(DragState {
            start_pointer: egui::pos2(0.0, 0.0),
            entries: BTreeMap::from([(
                id,
                DragEntry {
                    orig_pos: TilePos { x: 0, y: 5 },
                    orig_rotation: Rotation::Zero,
                },
            )]),
            delta: TilePos { x: 2, y: -3 },
            rotation: Rotation::Zero,
            moved: true,
            session: Some(session),
        });
        app.finish_drag();
        assert_eq!(app.status_message.as_deref(), Some("Move not allowed"));
    }

    #[test]
    fn finish_drag_stays_silent_when_not_moved() {
        let mut app = TemplateApp::default();
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let session = DragSession::new(&app.layout, &BTreeSet::from([id])).expect("session");
        app.drag = Some(DragState {
            start_pointer: egui::pos2(0.0, 0.0),
            entries: BTreeMap::from([(
                id,
                DragEntry {
                    orig_pos: TilePos { x: 0, y: 0 },
                    orig_rotation: Rotation::Zero,
                },
            )]),
            delta: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
            moved: false,
            session: Some(session),
        });
        app.finish_drag();
        assert!(app.status_message.is_none());
    }
}
