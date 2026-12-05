//! Dialogs: keyboard shortcuts and share-URL import.

use crate::app::TemplateApp;

impl TemplateApp {
    pub(crate) fn shortcuts_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.dialogs.shortcuts_dialog_open;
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
        self.dialogs.shortcuts_dialog_open = open;
    }

    pub(crate) fn share_url_dialog(&mut self, ctx: &egui::Context) {
        let mut open = self.dialogs.share_url_dialog_open;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("Import share URL")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Paste a share URL or hash:");
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.dialogs.share_url_input)
                        .hint_text("https://…#… or #…")
                        .desired_width(400.0),
                );
                if self.dialogs.share_url_focus_pending {
                    ui.memory_mut(|m| m.request_focus(response.id));
                    self.dialogs.share_url_focus_pending = false;
                }
                ui.horizontal(|ui| {
                    if ui.button("Import").clicked() {
                        confirm = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
                // Enter confirms the import even while the URL field is focused:
                // that is the intended behavior (Enter = Import), not a stray shortcut.
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    confirm = true;
                }
            });
        if confirm {
            let input = self.dialogs.share_url_input.clone();
            self.import_share_url(&input);
            open = false;
        }
        if cancel {
            open = false;
        }
        self.dialogs.share_url_dialog_open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::types::{Rotation, TilePos};

    fn enter_input() -> egui::RawInput {
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn share_url_dialog_enter_imports_and_closes() {
        let mut app = TemplateApp::default();
        app.layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let hash = crate::transfer::encode_url_hash(&app).expect("encode");

        let mut fresh = TemplateApp {
            dialogs: crate::app::state::DialogState {
                share_url_input: format!("https://example.com/app/#{hash}"),
                share_url_dialog_open: true,
                ..Default::default()
            },
            ..TemplateApp::default()
        };

        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(enter_input(), |ui| fresh.share_url_dialog(ui.ctx()));
        out.textures_delta.clear();

        assert_eq!(fresh.layout.len(), 1);
        assert!(!fresh.dialogs.share_url_dialog_open);
        assert_eq!(fresh.status_message.as_deref(), Some("Plan imported"));
    }

    #[test]
    fn share_url_dialog_enter_confirms_with_text_focused() {
        let mut app = TemplateApp::default();
        app.layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let hash = crate::transfer::encode_url_hash(&app).expect("encode");

        let mut fresh = TemplateApp {
            dialogs: crate::app::state::DialogState {
                share_url_input: hash,
                share_url_dialog_open: true,
                share_url_focus_pending: true,
                ..Default::default()
            },
            ..TemplateApp::default()
        };

        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(enter_input(), |ui| fresh.share_url_dialog(ui.ctx()));
        out.textures_delta.clear();

        assert_eq!(fresh.layout.len(), 1);
        assert!(!fresh.dialogs.share_url_dialog_open);
    }

    #[test]
    fn shortcuts_dialog_stays_open_without_interaction() {
        let mut app = TemplateApp {
            dialogs: crate::app::state::DialogState {
                shortcuts_dialog_open: true,
                ..Default::default()
            },
            ..TemplateApp::default()
        };

        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.shortcuts_dialog(ui.ctx());
        });
        out.textures_delta.clear();

        assert!(app.dialogs.shortcuts_dialog_open);
    }
}
