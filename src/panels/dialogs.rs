//! Dialogs: keyboard shortcuts and share-URL import.

use crate::app::TemplateApp;

impl TemplateApp {
    pub(crate) fn shortcuts_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.shortcuts_dialog_open;
        egui::Window::new("Keyboard shortcuts")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                egui::Grid::new("shortcuts_grid")
                    .num_columns(2)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Ctrl/Cmd+Z");
                        ui.label("Undo");
                        ui.end_row();
                        ui.label("Ctrl/Cmd+Shift+Z");
                        ui.label("Redo");
                        ui.end_row();
                        ui.label("Delete / Backspace");
                        ui.label("Remove selection");
                        ui.end_row();
                        ui.label("R");
                        ui.label("Rotate selection 90°");
                        ui.end_row();
                        ui.label("Shift+R");
                        ui.label("Rotate selection 90° (drag mode)");
                        ui.end_row();
                        ui.label("Arrows");
                        ui.label("Move selection 1 cell");
                        ui.end_row();
                        ui.label("Shift+Arrows");
                        ui.label("Move selection 5 cells");
                        ui.end_row();
                        ui.label("Ctrl/Cmd+A");
                        ui.label("Select all");
                        ui.end_row();
                        ui.label("Escape");
                        ui.label("Cancel drag / clear selection");
                        ui.end_row();
                    });
                ui.separator();
                if ui.button("Close").clicked() {
                    open = false;
                }
            });
        self.shortcuts_dialog_open = open;
    }

    pub(crate) fn share_url_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.share_url_dialog_open;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("Import share URL")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Paste a share URL or hash:");
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.share_url_input)
                        .hint_text("https://…#… or #…")
                        .desired_width(400.0),
                );
                if self.share_url_focus_pending {
                    ui.memory_mut(|m| m.request_focus(response.id));
                    self.share_url_focus_pending = false;
                }
                ui.horizontal(|ui| {
                    if ui.button("Import").clicked() {
                        confirm = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    confirm = true;
                }
            });
        if confirm {
            let input = self.share_url_input.clone();
            self.import_share_url(&input);
            open = false;
        }
        if cancel {
            open = false;
        }
        self.share_url_dialog_open = open;
    }
}
