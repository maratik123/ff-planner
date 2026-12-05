use egui::{Color32, CornerRadius, Stroke, vec2};
use std::collections::{BTreeMap, HashSet};

use crate::app::TemplateApp;
use crate::buildings::parse::BUILDING_DEFS;
use crate::buildings::types::Building;
use crate::panels::category_color;
use crate::placement::types::{InstanceId, PlacedBuilding, Rotation, TilePos};
use crate::selection::Selection;
use ff_planner_dump::Category;

use super::geometry;
use super::geometry::{building_rect, cell_size, origin};

const MAX_GRID_LINES: i32 = 200;

/// Union of (category, strong) highlight flags from all selected buildings.
// Recomputed per frame: caching would need invalidation on selection/layout
// changes; without it, per-building highlight lookup is O(n·selected).
fn highlights_for(
    selected: &Selection,
    layout: &crate::placement::layout::Layout,
) -> BTreeMap<Category, bool> {
    let mut highlights = BTreeMap::new();
    let building_defs = &*BUILDING_DEFS;
    for id in selected {
        let Some(b) = layout.get(*id) else { continue };
        let Some(def) = building_defs.get(&b.building_identifier) else {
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

fn grid_lines(start: i32, end: i32) -> Vec<i32> {
    let step = grid_step(start, end);
    (start..=end).step_by(step as usize).collect()
}

impl TemplateApp {
    pub(crate) fn paint_grid(&self, painter: &egui::Painter, rect: egui::Rect) {
        let o = origin(rect, self.view.pan);
        let cell = cell_size(self.view.zoom);
        let start_gx = geometry::clamp_to_i32(((rect.min.x - o.x) / cell).floor());
        let start_gy = geometry::clamp_to_i32(((rect.min.y - o.y) / cell).floor());
        let end_gx = geometry::clamp_to_i32(((rect.max.x - o.x) / cell).ceil());
        let end_gy = geometry::clamp_to_i32(((rect.max.y - o.y) / cell).ceil());
        let grid_color = Color32::from_gray(0x33);
        for gx in grid_lines(start_gx, end_gx) {
            let x = o.x + gx as f32 * cell;
            painter.line_segment(
                [egui::pos2(x, rect.min.y), egui::pos2(x, rect.max.y)],
                Stroke::new(1.0, grid_color),
            );
        }
        for gy in grid_lines(start_gy, end_gy) {
            let y = o.y + gy as f32 * cell;
            painter.line_segment(
                [egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)],
                Stroke::new(1.0, grid_color),
            );
        }
    }

    pub(crate) fn paint_buildings(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        issue_ids: &HashSet<InstanceId>,
    ) {
        let highlights = highlights_for(&self.selected, &self.layout);
        let building_defs = &*BUILDING_DEFS;
        for (id, b) in &self.layout {
            let Some(def) = building_defs.get(&b.building_identifier) else {
                continue;
            };
            self.paint_one_building(painter, rect, id, b, def, &highlights);
            if issue_ids.contains(&id) {
                let dims = b.rotation.dimensions(def.grid);
                let br = building_rect(rect, self.view.pan, self.view.zoom, b, dims);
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
        let br = building_rect(rect, self.view.pan, self.view.zoom, b, dims);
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

    pub(crate) fn paint_ghost(&mut self, painter: &egui::Painter, rect: egui::Rect) {
        let cell = cell_size(self.view.zoom);
        let pan = self.view.pan;
        let zoom = self.view.zoom;
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        if !drag.moved {
            return;
        }
        let valid = crate::drag::state::valid_drag(&self.layout, drag);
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

    pub(crate) fn paint_palette_ghost(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        id: &str,
        place: TilePos,
        def: &Building,
    ) {
        let cell = cell_size(self.view.zoom);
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
        let p = geometry::grid_to_screen(rect, self.view.pan, self.view.zoom, place);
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
    fn grid_step_caps_line_count() {
        let step = grid_step(0, 1000);
        assert!(step > 1);
        let lines = (0..=1000).step_by(step as usize).count();
        assert!(lines <= MAX_GRID_LINES as usize);
        assert_eq!(grid_step(0, 0), 1);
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
}
