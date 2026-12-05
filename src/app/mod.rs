use egui_async::Bind;

use crate::drag::state::DragState;
use crate::frame_cache::FrameCache;
use crate::history::layout_history::LayoutHistory;
use crate::placement::layout::Layout;
use crate::selection::Selection;

use crate::migrate::CURRENT_SCHEMA_VERSION;

pub(crate) mod state;

pub(crate) mod import_export;

/// We serialize manually so only durable plan state is persisted on shutdown.
///
/// Deserialize is custom: new saves deserialize straight into `TemplateApp`,
/// old saves go through the raw intermediate type so migration can remap old `u64` ids.
pub struct TemplateApp {
    /// 0 for saves written before versioning existed; `migrate` lifts it.
    pub(crate) schema_version: u32,
    pub(crate) layout: Layout,
    pub(crate) selected: Selection,
    pub(crate) palette: state::PaletteState,
    pub(crate) view: state::ViewState,
    pub(crate) dialogs: state::DialogState,
    pub(crate) history: LayoutHistory,
    pub(crate) drag: Option<DragState>,
    pub(crate) frame_cache: FrameCache,
    // Transient: excluded from the manual Serialize impl below (like other transient fields).
    pub(crate) tooltip_cache: Option<(
        crate::placement::types::InstanceId,
        crate::placement::types::Rotation,
        String,
    )>,
    pub(crate) import_bind: Bind<Option<String>, String>,
    pub(crate) export_bind: Bind<Option<String>, String>,
    pub(crate) status_message: Option<String>,
}

impl serde::Serialize for TemplateApp {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct as _;
        let mut st = serializer.serialize_struct("TemplateApp", 10)?;
        st.serialize_field("schema_version", &self.schema_version)?;
        st.serialize_field("layout", &self.layout)?;
        st.serialize_field("selected", &self.selected)?;
        st.serialize_field("palette_selection", &self.palette.palette_selection)?;
        st.serialize_field("palette_search", &self.palette.palette_search)?;
        st.serialize_field(
            "palette_category_filter",
            &self.palette.palette_category_filter,
        )?;
        st.serialize_field("palette_sort", &self.palette.palette_sort)?;
        st.serialize_field("palette_expanded", &self.palette.palette_expanded)?;
        st.serialize_field("pan", &self.view.pan)?;
        st.serialize_field("zoom", &self.view.zoom)?;
        st.end()
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn base_url_without_hash(href: &str) -> &str {
    href.split('#')
        .next()
        .expect("split always yields at least one element")
}

impl TemplateApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        if let Some(mut app) = Self::load_from_url_hash() {
            app.migrate();
            return app;
        }
        let mut app = Self::load_from_storage(cc.storage);
        app.migrate();
        app
    }

    #[cfg(target_arch = "wasm32")]
    fn load_from_url_hash() -> Option<Self> {
        let window = web_sys::window()?;
        let hash = window.location().hash().ok()?;
        Self::load_from_hash(&hash)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_from_url_hash() -> Option<Self> {
        None
    }

    #[cfg(any(target_arch = "wasm32", test))]
    fn load_from_hash(hash: &str) -> Option<Self> {
        if hash.is_empty() {
            return None;
        }
        match crate::transfer::decode_url_hash(hash) {
            Ok(app) => Some(app),
            Err(err) => {
                log::warn!("Failed to decode URL hash: {err}; starting fresh");
                None
            }
        }
    }

    fn share_url(&self) -> Result<String, crate::transfer::ImportError> {
        let hash = crate::transfer::encode_url_hash(self)?;
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(window) = web_sys::window()
                && let Ok(href) = window.location().href()
            {
                // Strip any existing hash and append ours.
                return Ok(format!("{}#{hash}", base_url_without_hash(&href)));
            }
        }
        Ok(format!("#{hash}"))
    }

    fn load_from_storage(storage: Option<&dyn eframe::Storage>) -> Self {
        let Some(storage) = storage else {
            return Self::default();
        };
        let Some(value) = storage.get_string(eframe::APP_KEY) else {
            return Self::default();
        };
        let app = ron::from_str::<Self>(&value).unwrap_or_else(|err| {
            log::warn!("Failed to decode saved app state: {err}; starting fresh");
            Self {
                status_message: Some("Saved state could not be loaded; starting fresh".to_owned()),
                ..Self::default()
            }
        });
        if app.schema_version > CURRENT_SCHEMA_VERSION {
            log::warn!(
                "Unsupported schema version {}; starting fresh",
                app.schema_version
            );
            return Self {
                status_message: Some("Saved state could not be loaded; starting fresh".to_owned()),
                ..Self::default()
            };
        }
        app
    }

    pub(crate) fn undo(&mut self) {
        let Some(remaps) = self.history.undo(&mut self.layout) else {
            return;
        };
        crate::selection::remap_selection(&mut self.selected, &remaps);
        crate::selection::prune_selection(&self.layout, &mut self.selected);
    }

    pub(crate) fn redo(&mut self) {
        let Some(remaps) = self.history.redo(&mut self.layout) else {
            return;
        };
        // Defense-in-depth: in the natural flow the selection is already
        // pruned after undo of an Add, so this is a no-op; kept for future
        // callers that may hold stale ids.
        crate::selection::remap_selection(&mut self.selected, &remaps);
        crate::selection::prune_selection(&self.layout, &mut self.selected);
    }

    pub(crate) fn frame_cache(&mut self) -> &FrameCache {
        self.frame_cache.ensure(&self.layout);
        &self.frame_cache
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let issue_count = self.frame_cache().issues().len();
        ui.horizontal(|ui| {
            ui.label(format!("Buildings: {}", self.layout.len()));
            if !self.selected.is_empty() {
                ui.separator();
                ui.label(format!("Selected: {}", self.selected.len()));
            }
            ui.separator();
            if issue_count == 0 {
                ui.label("No validation issues");
            } else {
                ui.colored_label(
                    egui::Color32::from_rgb(0xff, 0xa5, 0x00),
                    crate::panels::issue_count_label(issue_count, "validation issue"),
                );
            }
            if let Some(msg) = &self.status_message {
                ui.separator();
                ui.label(msg);
            }
        });
    }
}

impl eframe::App for TemplateApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.ctx().plugin_or_default::<egui_async::EguiAsyncPlugin>();
        self.handle_binds();
        self.handle_shortcuts(ui);
        egui::Panel::top("file_menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New").clicked() {
                        self.new_document();
                        ui.close();
                    }
                    if ui.button("Export…").clicked() {
                        match crate::transfer::export_json(self) {
                            Ok(json) => self.export_bind.request(import_export::export_file(json)),
                            Err(err) => self.status_message = Some(format!("Export failed: {err}")),
                        }
                        ui.close();
                    }
                    if ui.button("Import…").clicked() {
                        self.import_bind.request(import_export::import_file());
                        ui.close();
                    }
                    if ui.button("Import share URL…").clicked() {
                        self.dialogs.share_url_input.clear();
                        self.dialogs.share_url_dialog_open = true;
                        self.dialogs.share_url_focus_pending = true;
                        ui.close();
                    }
                    if ui.button("Copy share URL").clicked() {
                        match self.share_url() {
                            Ok(url) => {
                                ui.ctx().copy_text(url);
                                self.status_message =
                                    Some("Share URL copied to clipboard".to_owned());
                            }
                            Err(err) => {
                                self.status_message = Some(format!("Export failed: {err}"));
                            }
                        }
                        ui.close();
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        ui.separator();
                        if ui.button("Exit").clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                            ui.close();
                        }
                    }
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("Keyboard shortcuts…").clicked() {
                        self.dialogs.shortcuts_dialog_open = true;
                        ui.close();
                    }
                });
            });
        });
        egui::Panel::left("palette_panel")
            .default_size(220.0)
            .show(ui, |ui| {
                self.palette_panel(ui);
            });
        egui::Panel::right("inspector_panel")
            .default_size(260.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.inspector_panel(ui);
                    });
            });
        egui::Panel::bottom("status_bar")
            .resizable(false)
            .default_size(24.0)
            .show(ui, |ui| {
                self.status_bar(ui);
            });
        egui::CentralPanel::default().show(ui, |ui| {
            self.canvas_panel(ui);
        });
        if self.dialogs.share_url_dialog_open {
            self.share_url_dialog(ui.ctx());
        }
        if self.dialogs.shortcuts_dialog_open {
            self.shortcuts_dialog(ui.ctx());
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::types::{PlacedBuilding, Rotation, TilePos};

    #[test]
    fn base_url_without_hash_strips_hash() {
        assert_eq!(
            base_url_without_hash("https://example.com/app#abc"),
            "https://example.com/app"
        );
        assert_eq!(
            base_url_without_hash("https://example.com/app"),
            "https://example.com/app"
        );
        assert_eq!(base_url_without_hash(""), "");
    }

    #[test]
    fn load_from_hash_empty_returns_none() {
        assert!(TemplateApp::load_from_hash("").is_none());
    }

    #[test]
    fn load_from_hash_invalid_returns_none() {
        assert!(TemplateApp::load_from_hash("not-a-valid-hash").is_none());
    }

    #[test]
    fn load_from_hash_valid_decodes() {
        let app = TemplateApp::default();
        let hash = crate::transfer::encode_url_hash(&app).expect("encode");
        let loaded = TemplateApp::load_from_hash(&hash).expect("decode");
        assert_eq!(loaded.schema_version, app.schema_version);
    }

    #[test]
    fn old_save_without_schema_version_migrates() {
        let json = r#"{"zoom":2.5}"#;
        let mut app: TemplateApp = serde_json::from_str(json).expect("parse old save");
        assert_eq!(app.schema_version, 0);
        assert!(app.migrate());
        assert_eq!(app.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(app.view.zoom, 2.5);
    }

    #[test]
    fn current_version_is_not_migrated() {
        let json = r#"{"schema_version":3,"zoom":1.5}"#;
        let mut app: TemplateApp = serde_json::from_str(json).expect("parse save");
        assert!(!app.migrate());
        assert_eq!(app.schema_version, CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn v2_migrates_to_current_version_via_chain() {
        let json = r#"{"schema_version":2,"zoom":1.5}"#;
        let mut app: TemplateApp = serde_json::from_str(json).expect("parse save");
        assert!(app.migrate());
        assert_eq!(app.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(app.view.zoom, 1.5);
    }

    #[test]
    fn v0_migrates_through_all_steps() {
        let json = r#"{"zoom":2.5}"#;
        let mut app: TemplateApp = serde_json::from_str(json).expect("parse old save");
        assert_eq!(app.schema_version, 0);
        assert!(app.migrate());
        assert_eq!(app.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(app.view.zoom, 2.5);
    }

    #[test]
    fn share_url_returns_hash_for_valid_app() {
        let app = TemplateApp::default();
        let url = app.share_url().expect("share_url should succeed");
        assert!(url.starts_with('#'));
    }

    struct MockStorage(Option<String>);

    impl eframe::Storage for MockStorage {
        fn get_string(&self, _key: &str) -> Option<String> {
            self.0.clone()
        }
        fn set_string(&mut self, _key: &str, _value: String) {}
        fn remove_string(&mut self, _key: &str) {}
        fn flush(&mut self) {}
    }

    #[test]
    fn corrupted_save_yields_default_app() {
        let storage = MockStorage(Some("not valid ron {{{".to_owned()));
        let app = TemplateApp::load_from_storage(Some(&storage));
        assert_eq!(app.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(app.layout.len(), 0);
        assert_eq!(
            app.status_message.as_deref(),
            Some("Saved state could not be loaded; starting fresh")
        );
    }

    #[test]
    fn corrupted_save_logs_warning() {
        let guard = crate::test_logging::capture();
        crate::test_logging::reset(&guard);

        let storage = MockStorage(Some("not valid ron {{{".to_owned()));
        let _app = TemplateApp::load_from_storage(Some(&storage));

        let logged = crate::test_logging::messages(&guard);
        assert!(
            logged
                .iter()
                .any(|m| m.contains("Failed to decode saved app state")),
            "expected a warning about the corrupt save, got: {logged:?}"
        );
    }

    #[test]
    fn future_schema_version_falls_back_to_default() {
        let guard = crate::test_logging::capture();
        crate::test_logging::reset(&guard);

        let app = TemplateApp {
            schema_version: CURRENT_SCHEMA_VERSION + 1,
            ..Default::default()
        };
        let value = ron::to_string(&app).expect("serialize");
        let storage = MockStorage(Some(value));
        let loaded = TemplateApp::load_from_storage(Some(&storage));

        assert_eq!(loaded.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(loaded.layout.len(), 0);
        assert_eq!(
            loaded.status_message.as_deref(),
            Some("Saved state could not be loaded; starting fresh")
        );
        let logged = crate::test_logging::messages(&guard);
        assert!(
            logged
                .iter()
                .any(|m| m.contains("Unsupported schema version")),
            "expected a warning about the unsupported schema version, got: {logged:?}"
        );
    }

    #[test]
    fn migrate_does_not_panic_on_future_schema_version() {
        let json = r#"{"schema_version":99,"zoom":1.5}"#;
        let mut app: TemplateApp = serde_json::from_str(json).expect("parse save");
        assert!(!app.migrate());
        assert_eq!(app.schema_version, 99);
    }

    #[test]
    fn old_v2_save_migrates_buildings_and_single_selected() {
        let json = r#"{"schema_version":2,"layout":{"buildings":[
            {"instance_id":0,"building_identifier":"Academy","pos":{"x":0,"y":0},"rotation":"Zero"},
            {"instance_id":1,"building_identifier":"Academy","pos":{"x":10,"y":0},"rotation":"R90"}
        ],"next_instance_id":2},"selected":1}"#;
        let mut app: TemplateApp = serde_json::from_str(json).expect("parse old save");
        assert_eq!(app.layout.len(), 2);
        assert_eq!(app.selected.len(), 1);
        let selected_id = app.selected[0];
        let selected_building = app.layout.get(selected_id).expect("selected building");
        assert_eq!(selected_building.pos, TilePos { x: 10, y: 0 });
        assert_eq!(selected_building.rotation, Rotation::R90);
        assert!(app.migrate());
        assert_eq!(app.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(app.selected.len(), 1);
    }

    #[test]
    fn old_v2_save_migrates_list_selected() {
        let json = r#"{"schema_version":2,"layout":{"buildings":[
            {"instance_id":0,"building_identifier":"Academy","pos":{"x":0,"y":0},"rotation":"Zero"},
            {"instance_id":1,"building_identifier":"Academy","pos":{"x":10,"y":0},"rotation":"Zero"}
        ],"next_instance_id":2},"selected":[0,1]}"#;
        let mut app: TemplateApp = serde_json::from_str(json).expect("parse old save");
        assert_eq!(app.selected.len(), 2);
        app.migrate();
        assert_eq!(app.selected.len(), 2);
    }

    #[test]
    fn old_v2_save_with_null_selected_migrates_to_empty() {
        let json = r#"{"schema_version":2,"layout":{"buildings":[
            {"instance_id":0,"building_identifier":"Academy","pos":{"x":0,"y":0},"rotation":"Zero"}
        ],"next_instance_id":1},"selected":null}"#;
        let mut app: TemplateApp = serde_json::from_str(json).expect("parse old save");
        assert_eq!(app.selected.len(), 0);
        app.migrate();
        assert_eq!(app.selected.len(), 0);
    }

    #[test]
    fn old_v2_save_drops_unknown_selected_ids() {
        let json = r#"{"schema_version":2,"layout":{"buildings":[
            {"instance_id":0,"building_identifier":"Academy","pos":{"x":0,"y":0},"rotation":"Zero"}
        ],"next_instance_id":1},"selected":5}"#;
        let mut app: TemplateApp = serde_json::from_str(json).expect("parse old save");
        assert_eq!(app.selected.len(), 0);
        app.migrate();
        assert_eq!(app.selected.len(), 0);
    }

    #[test]
    fn new_format_roundtrip() {
        let mut app = TemplateApp::default();
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        app.selected = Selection::from([id]);
        let json = serde_json::to_string(&app).expect("serialize");
        let back: TemplateApp = serde_json::from_str(&json).expect("parse");
        assert_eq!(back.layout, app.layout);
        assert_eq!(back.selected, app.selected);
        assert_eq!(back.schema_version, CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn default_app_has_current_schema_version() {
        let app = TemplateApp::default();
        assert_eq!(app.schema_version, CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn undo_remove_remaps_selected_id_to_new_id() {
        let mut app = TemplateApp::default();
        let placed = PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        let id = app
            .history
            .exec(
                crate::history::command::Command::Add { placed, id: None },
                &mut app.layout,
            )
            .expect("add");
        app.selected = Selection::from([id].as_slice());
        let placed = app.layout.get(id).cloned().expect("placed");
        app.history.exec(
            crate::history::command::Command::Remove { placed, id },
            &mut app.layout,
        );
        app.undo();
        let new_id = app.layout.iter().next().expect("one building").0;
        assert_eq!(app.selected, Selection::from([new_id].as_slice()));
    }

    #[test]
    fn redo_add_remaps_selected_id_to_new_id() {
        let mut app = TemplateApp::default();
        let placed = PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        let old_id = app
            .history
            .exec(
                crate::history::command::Command::Add { placed, id: None },
                &mut app.layout,
            )
            .expect("add");
        app.undo();
        app.selected = Selection::from([old_id].as_slice());
        app.redo();
        let new_id = app.layout.iter().next().expect("one building").0;
        assert_eq!(app.selected, Selection::from([new_id].as_slice()));
    }
}
