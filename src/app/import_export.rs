use egui_async::Bind;

use super::TemplateApp;
use crate::canvas::zoom::reset_tooltip_cache;
use crate::frame_cache::FrameCache;
use crate::history::layout_history::LayoutHistory;

pub(super) async fn export_file(json: String) -> Result<Option<String>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .add_filter("ffplan", &["ffplan"])
        .set_file_name("plan.ffplan")
        .save_file()
        .await
    else {
        return Ok(None);
    };
    file.write(json.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    Ok(Some(file.file_name()))
}

pub(super) async fn import_file() -> Result<Option<String>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .add_filter("ffplan", &["ffplan", "json"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let bytes = file.read().await;
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    Ok(Some(text))
}

impl TemplateApp {
    fn reset_shared_state(&mut self) {
        reset_tooltip_cache();
        self.history = LayoutHistory::default();
        self.drag = None;
        self.frame_cache = FrameCache::default();
        self.palette_cache = None;
        self.import_bind = Bind::new(false);
        self.export_bind = Bind::new(false);
        self.status_message = None;
        self.share_url_dialog_open = false;
        self.share_url_input.clear();
        self.share_url_focus_pending = false;
        self.shortcuts_dialog_open = false;
    }

    pub(super) fn new_document(&mut self) {
        let fresh = Self::default();
        self.schema_version = fresh.schema_version;
        self.layout = fresh.layout;
        self.selected = fresh.selected;
        self.palette_selection = fresh.palette_selection;
        self.palette_search = fresh.palette_search;
        self.palette_category_filter = fresh.palette_category_filter;
        self.palette_sort = fresh.palette_sort;
        self.palette_expanded = fresh.palette_expanded;
        self.pan = fresh.pan;
        self.zoom = fresh.zoom;
        self.reset_shared_state();
        self.status_message = Some("New plan".to_owned());
    }

    fn apply_imported(&mut self, imported: Self) {
        self.schema_version = imported.schema_version;
        self.layout = imported.layout;
        self.selected = imported.selected;
        self.palette_selection = imported.palette_selection;
        self.palette_search = imported.palette_search;
        self.palette_category_filter = imported.palette_category_filter;
        self.palette_sort = imported.palette_sort;
        self.palette_expanded = imported.palette_expanded;
        self.pan = imported.pan;
        self.zoom = imported.zoom;
        self.reset_shared_state();
        self.status_message = Some("Plan imported".to_owned());
    }

    fn apply_import(&mut self, text: &str) -> Result<(), crate::transfer::ImportError> {
        let imported = crate::transfer::import_json(text)?;
        self.apply_imported(imported);
        Ok(())
    }

    pub(crate) fn import_share_url(&mut self, input: &str) {
        let hash = input
            .split_once('#')
            .map(|(_, h)| h.trim())
            .unwrap_or_else(|| input.trim());
        match crate::transfer::decode_url_hash(hash) {
            Ok(imported) => self.apply_imported(imported),
            Err(err) => self.status_message = Some(format!("Import failed: {err}")),
        }
    }

    fn handle_bind_result(
        &mut self,
        result: Result<Option<String>, String>,
        err_prefix: &str,
        on_ok: impl FnOnce(&mut Self, &str),
    ) {
        match result {
            Ok(Some(value)) => on_ok(self, &value),
            Ok(None) => {}
            Err(err) => self.status_message = Some(format!("{err_prefix}: {err}")),
        }
    }

    pub(super) fn handle_binds(&mut self) {
        if let Some(result) = self.import_bind.take() {
            self.handle_bind_result(result, "Import failed", |app, text| {
                if let Err(err) = app.apply_import(text) {
                    app.status_message = Some(format!("Import failed: {err}"));
                }
            });
        }
        if let Some(result) = self.export_bind.take() {
            self.handle_bind_result(result, "Export failed", |app, name| {
                app.status_message = Some(format!("Exported to {name}"));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::palette::filter::PaletteGroups;
    use crate::placement::types::{Rotation, TilePos};
    use crate::selection::Selection;
    use egui::Vec2;

    #[test]
    fn import_share_url_applies_decoded_plan() {
        let mut app = TemplateApp::default();
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        app.selected = Selection::from([id].as_slice());
        let hash = crate::transfer::encode_url_hash(&app).expect("encode");
        let url = format!("https://example.com/app/#{hash}");

        let mut fresh = TemplateApp::default();
        fresh.import_share_url(&url);
        assert_eq!(fresh.layout.len(), 1);
        assert_eq!(fresh.selected.len(), 1);
        assert_eq!(fresh.status_message.as_deref(), Some("Plan imported"));
    }

    #[test]
    fn import_share_url_accepts_bare_hash() {
        let mut app = TemplateApp::default();
        app.layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let hash = crate::transfer::encode_url_hash(&app).expect("encode");

        let mut fresh = TemplateApp::default();
        fresh.import_share_url(&hash);
        assert_eq!(fresh.layout.len(), 1);
    }

    #[test]
    fn new_document_resets_state() {
        let mut app = TemplateApp::default();
        app.layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let id = app.layout.iter().next().expect("building").0;
        app.selected = Selection::from([id].as_slice());
        app.pan = Vec2::new(10.0, 20.0);
        app.zoom = 2.5;
        app.status_message = Some("stale".to_owned());
        app.palette_cache = Some((
            crate::panels::palette::filter::PaletteFilter::default(),
            PaletteGroups::default(),
        ));
        app.import_bind
            .request(async { Ok::<Option<String>, String>(Some("x".to_owned())) });
        app.export_bind
            .request(async { Ok::<Option<String>, String>(Some("y".to_owned())) });

        app.new_document();

        assert_eq!(app.layout.len(), 0);
        assert!(app.selected.is_empty());
        assert_eq!(app.pan, Vec2::ZERO);
        assert_eq!(app.zoom, 1.0);
        assert_eq!(app.status_message.as_deref(), Some("New plan"));
        assert!(app.palette_cache.is_none());
        assert!(app.import_bind.take().is_none());
        assert!(app.export_bind.take().is_none());
    }

    #[test]
    fn apply_imported_resets_binds_and_cache() {
        let mut app = TemplateApp::default();
        app.layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        app.palette_cache = Some((
            crate::panels::palette::filter::PaletteFilter::default(),
            PaletteGroups::default(),
        ));
        app.import_bind
            .request(async { Ok::<Option<String>, String>(Some("x".to_owned())) });
        let hash = crate::transfer::encode_url_hash(&app).expect("encode");

        let mut imported = TemplateApp::default();
        imported.import_share_url(&hash);

        let mut target = TemplateApp {
            palette_cache: Some((
                crate::panels::palette::filter::PaletteFilter::default(),
                PaletteGroups::default(),
            )),
            ..TemplateApp::default()
        };
        target
            .import_bind
            .request(async { Ok::<Option<String>, String>(Some("x".to_owned())) });
        target.apply_imported(imported);

        assert!(target.palette_cache.is_none());
        assert!(target.import_bind.take().is_none());
        assert_eq!(target.status_message.as_deref(), Some("Plan imported"));
    }

    #[test]
    fn import_share_url_reports_error_on_garbage() {
        let mut fresh = TemplateApp::default();
        fresh.import_share_url("not a hash");
        assert!(fresh.status_message.is_some());
        assert_eq!(fresh.layout.len(), 0);
    }
}
