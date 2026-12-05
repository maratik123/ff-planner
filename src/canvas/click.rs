use egui::Pos2;

use crate::app::TemplateApp;
use crate::buildings::parse::building_def;
use crate::history::command::Command;
use crate::placement::types::{InstanceId, PlacedBuilding, Rotation, TilePos};
use crate::selection::Selection;

use super::geometry::{hit_building, palette_drop_pos};

impl TemplateApp {
    pub(crate) fn rotate_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        let Some(cmd) =
            crate::selection::batch::batch_rotate(&self.layout, &self.selected, Rotation::R90)
        else {
            return;
        };
        self.history.exec(cmd, &mut self.layout);
    }

    pub(crate) fn place_building(&mut self, sel: &str, place: TilePos) -> bool {
        if !self
            .layout
            .can_place_ignoring(sel, place, Rotation::Zero, None)
        {
            self.selected.clear();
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
        let Some(sel) = self.palette.palette_selection.clone() else {
            return;
        };
        let Some(def) = building_def(&sel) else {
            return;
        };
        let place = palette_drop_pos(rect, self.view.pan, self.view.zoom, click, def.grid);
        self.place_building(&sel, place);
    }

    fn handle_hit_click(&mut self, modifiers: egui::Modifiers, id: InstanceId) {
        if modifiers.command {
            crate::selection::toggle_selection(&mut self.selected, id);
        } else if modifiers.shift {
            crate::selection::extend_selection_range(&self.layout, &mut self.selected, id);
        } else {
            self.selected = Selection::from([id]);
        }
        self.palette.palette_selection = None;
    }

    fn handle_place_click(&mut self, rect: egui::Rect, click: Pos2) {
        self.place_at_click(rect, click);
    }

    fn handle_clear_click(&mut self) {
        self.selected.clear();
    }

    pub(crate) fn handle_click(&mut self, ui: &egui::Ui, rect: egui::Rect, click: Pos2) {
        let hit = hit_building(&self.layout, rect, self.view.pan, self.view.zoom, click);
        let modifiers = ui.input(|i| i.modifiers);
        if let Some(id) = hit {
            self.handle_hit_click(modifiers, id);
        } else if self.palette.palette_selection.is_some() {
            self.handle_place_click(rect, click);
        } else {
            self.handle_clear_click();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::types::TilePos;

    #[test]
    fn place_building_clears_selection_on_failure() {
        let mut app = TemplateApp::default();
        app.layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let id = app
            .layout
            .add("Graveyard", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add valid");
        app.selected = Selection::from([id]);
        let ok = app.place_building("Academy", TilePos { x: 0, y: 0 });
        assert!(!ok);
        assert!(app.selected.is_empty());
    }

    #[test]
    fn place_building_selects_new_building_on_success() {
        let mut app = TemplateApp::default();
        let ok = app.place_building("Academy", TilePos { x: 0, y: 0 });
        assert!(ok);
        assert_eq!(app.selected.len(), 1);
    }
}
