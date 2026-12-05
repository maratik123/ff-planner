use super::{category_color, issue_count_label, render_section_header};
use crate::app::TemplateApp;
use crate::buildings::parse::{BUILDING_DEFS, building_def};
use crate::history::command::Command;
use crate::placement::types::Rotation;
use crate::validation::IssueKind;

/// One rendered issue row: formatted text plus the color to draw it with.
struct IssueRow {
    text: String,
    color: egui::Color32,
}

impl TemplateApp {
    pub(crate) fn inspector_panel(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(ui.available_width());
        let issue_rows = self.issue_rows();
        let issues_count = issue_rows.len();
        render_section_header(ui, "Inspector", |ui| self.selected_panel(ui));
        ui.separator();
        render_section_header(ui, &format!("Issues ({issues_count})"), |ui| {
            Self::issues_panel(ui, &issue_rows);
        });
        ui.separator();
        render_section_header(ui, "Stats", |ui| self.stats_panel(ui));
    }

    fn single_selected_building(
        &self,
    ) -> Option<(
        crate::placement::types::InstanceId,
        &crate::placement::types::PlacedBuilding,
    )> {
        let building_defs = &*BUILDING_DEFS;
        for &id in self.selected.iter().rev() {
            if let Some(b) = self.layout.get(id)
                && building_defs.get(&b.building_identifier).is_some()
            {
                return Some((id, b));
            }
        }
        None
    }

    fn selected_panel(&mut self, ui: &mut egui::Ui) {
        if self.selected.len() > 1 {
            let present = self
                .selected
                .iter()
                .filter(|id| self.layout.get(**id).is_some())
                .count();
            ui.strong(format!("{present} buildings selected"));
            ui.separator();
            let rotate_resp = ui
                .button("Rotate")
                .on_hover_text("Rotate selected buildings 90°");
            if rotate_resp.clicked()
                && let Some(cmd) = crate::selection::batch::batch_rotate(
                    &self.layout,
                    &self.selected,
                    Rotation::R90,
                )
            {
                self.history.exec(cmd, &mut self.layout);
                crate::selection::prune_selection(&self.layout, &mut self.selected);
            }
            let delete_resp = ui
                .button("Delete")
                .on_hover_text("Delete selected buildings");
            if delete_resp.clicked()
                && let Some(cmd) =
                    crate::selection::batch::batch_delete(&self.layout, &self.selected)
            {
                self.history.exec(cmd, &mut self.layout);
                self.selected.clear();
            }
        } else if let Some((id, b)) = self.single_selected_building() {
            if let Some(def) = building_def(&b.building_identifier) {
                let dims = b.rotation.dimensions(def.grid);
                ui.horizontal(|ui| {
                    ui.colored_label(category_color(def.category), "■");
                    ui.strong(&b.building_identifier);
                });
                ui.label(format!("Category: {:?}", def.category));
                ui.label(format!("Size: {}×{} cells", dims.width, dims.height));
                ui.label(format!("Pos: ({}, {})", b.pos.x, b.pos.y));
                ui.label(format!("Rotation: {:?}", b.rotation));
                ui.label(format!(
                    "Builders: {}/{}",
                    def.default_builders, def.max_builders
                ));
                ui.label(format!(
                    "Work to construct: {}",
                    def.work_required_to_construct
                ));
                ui.separator();
                ui.strong("Требуется");
                let reqs = crate::hierarchy::direct_prerequisites(&b.building_identifier);
                if reqs.is_empty() {
                    ui.label("—");
                } else {
                    for r in reqs {
                        ui.label(format!("• {r}"));
                    }
                }
                ui.strong("Позволяет строить");
                let deps = crate::hierarchy::dependents(&b.building_identifier);
                if deps.is_empty() {
                    ui.label("—");
                } else {
                    for d in deps {
                        ui.label(format!("• {d}"));
                    }
                }
                ui.separator();
                let remove_resp = ui.button("Delete").on_hover_text("Delete this building");
                if remove_resp.clicked() {
                    self.history.exec(
                        Command::Remove {
                            placed: b.clone(),
                            id,
                        },
                        &mut self.layout,
                    );
                    self.selected.clear();
                }
            } else {
                ui.label("No building selected.");
            }
        } else {
            ui.label("No building selected.");
        }
    }

    fn issue_rows(&mut self) -> Vec<IssueRow> {
        self.frame_cache.ensure(&self.layout);
        let issues = self.frame_cache.issues();
        let selected = &self.selected;
        issues
            .iter()
            .filter(|issue| selected.is_empty() || selected.contains(&issue.instance_id))
            .map(|issue| {
                let desc = self
                    .layout
                    .get(issue.instance_id)
                    .map(|b| format!("{} at ({}, {})", b.building_identifier, b.pos.x, b.pos.y))
                    .unwrap_or_else(|| "unknown".to_owned());
                let color = match issue.kind {
                    IssueKind::Overlap => egui::Color32::from_rgb(0xff, 0, 0),
                    _ => egui::Color32::from_rgb(0xff, 0xa5, 0x00),
                };
                IssueRow {
                    text: format!(
                        "{}: {} (instance {})",
                        issue.kind.label(),
                        issue.detail,
                        desc
                    ),
                    color,
                }
            })
            .collect()
    }

    fn issues_panel(ui: &mut egui::Ui, rows: &[IssueRow]) {
        if rows.is_empty() {
            ui.label("No issues.");
        } else {
            ui.label(issue_count_label(rows.len(), "issue"));
            ui.vertical(|ui| {
                for row in rows {
                    ui.colored_label(row.color, &row.text);
                }
            });
        }
    }

    fn stats_panel(&mut self, ui: &mut egui::Ui) {
        let stats = self.frame_cache().stats();
        ui.label(format!("Buildings: {}", stats.total));
        ui.label(format!("Total cells: {}", stats.total_cells));
        for (cat, count) in &stats.by_category {
            ui.horizontal(|ui| {
                ui.colored_label(category_color(*cat), "■");
                ui.label(format!("{cat:?}: {count}"));
            });
        }
        egui::CollapsingHeader::new("Сводка")
            .default_open(true)
            .show(ui, |ui| {
                ui.label(format!("Труд: {}", stats.total_work));
                ui.label(format!("Золото (relocate): {}", stats.total_gold_relocate));
                ui.label(format!("Builders (max): {}", stats.total_builders));
                ui.label(format!("Workers (max): {}", stats.total_workers));
                ui.separator();
                ui.strong("Материалы");
                if stats.materials.is_empty() {
                    ui.label("—");
                } else {
                    for (item, qty) in &stats.materials {
                        ui.label(format!("{item}: {qty}"));
                    }
                }
                ui.separator();
                ui.strong("Материалы после строительства");
                if stats.materials_after_construction.is_empty() {
                    ui.label("—");
                } else {
                    for (item, qty) in &stats.materials_after_construction {
                        ui.label(format!("{item}: {qty}"));
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::types::{Rotation, TilePos};
    use crate::selection::Selection;
    use std::assert_matches;

    #[test]
    fn single_selected_building_none_when_missing() {
        let mut app = TemplateApp::default();
        let missing = slotmap::KeyData::from_ffi(0xFFFF_FFFE).into();
        app.selected = Selection::from([missing].as_slice());
        assert_matches!(app.single_selected_building(), None);
    }

    #[test]
    fn single_selected_building_some_when_present() {
        let mut app = TemplateApp::default();
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        app.selected = Selection::from([id].as_slice()); // selection set after layout mutation
        assert_matches!(app.single_selected_building(), Some(_));
    }

    #[test]
    fn single_selected_building_returns_last_selected() {
        let mut app = TemplateApp::default();
        let first = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let last = app
            .layout
            .add("Academy", TilePos { x: 5, y: 5 }, Rotation::Zero)
            .expect("add valid");
        app.selected = Selection::from([first, last].as_slice());
        let (id, b) = app.single_selected_building().expect("some");
        assert_eq!(id, last);
        assert_eq!(b.building_identifier, "Academy");
    }

    #[test]
    fn single_selected_building_skips_stale_last_id() {
        let mut app = TemplateApp::default();
        let first = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let stale = app
            .layout
            .add("Academy", TilePos { x: 5, y: 5 }, Rotation::Zero)
            .expect("add valid");
        app.layout.remove(stale);
        app.selected = Selection::from([first, stale].as_slice());
        let (id, b) = app.single_selected_building().expect("some");
        assert_eq!(id, first);
        assert_eq!(b.building_identifier, "Academy");
    }

    #[test]
    fn single_selected_building_none_when_empty() {
        let app = TemplateApp::default();
        assert_matches!(app.single_selected_building(), None);
    }

    #[test]
    fn issue_rows_empty_when_no_issues() {
        let mut app = TemplateApp::default();
        assert_eq!(app.issue_rows().len(), 0);
    }

    #[test]
    fn issue_rows_filtered_to_selected() {
        let mut app = TemplateApp::default();
        let school = app
            .layout
            .add("School", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let well = app
            .layout
            .add("Well", TilePos { x: 5, y: 5 }, Rotation::Zero)
            .expect("add valid");
        app.selected = Selection::from([well].as_slice());
        assert_eq!(app.issue_rows().len(), 0);
        app.selected = Selection::from([school].as_slice());
        assert_eq!(app.issue_rows().len(), 1);
        app.selected = Selection::from([school, well].as_slice());
        assert_eq!(app.issue_rows().len(), 1);
        app.selected = Selection::from([].as_slice());
        assert_eq!(app.issue_rows().len(), 1);
    }

    #[test]
    fn issue_rows_contains_issue_text_and_color() {
        let mut app = TemplateApp::default();
        // School requires TownCenter_Tier2 (not placed): one WithoutPrerequisite issue.
        app.layout
            .add("School", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let rows = app.issue_rows();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert!(row.text.contains("School"));
        assert!(row.text.contains("TownCenter_Tier2"));
        assert_eq!(row.color, egui::Color32::from_rgb(0xff, 0xa5, 0x00));
    }
}
