use std::collections::HashMap;

use egui::Vec2;
use egui_async::Bind;

use crate::canvas::DragState;
use crate::frame_cache::FrameCache;
use crate::history::LayoutHistory;
use crate::placement::{InstanceId, Layout, PlacedBuilding, Rotation, TilePos};
use crate::selection;
use crate::selection::Selection;

/// Current schema version of the persisted app state.
pub(crate) const CURRENT_SCHEMA_VERSION: u32 = 3;

/// Old (v2) layout: `Vec<PlacedBuilding>` with a plain `u64` counter per building.
#[derive(serde::Deserialize)]
struct RawOldLayout {
    buildings: Vec<RawOldPlacedBuilding>,
}

#[derive(serde::Deserialize)]
struct RawOldPlacedBuilding {
    instance_id: u64,
    building_identifier: String,
    pos: TilePos,
    rotation: Rotation,
}

/// New format deserializes straight into `Layout`; the old format goes through
/// a raw intermediate type so migration can remap `u64` ids to `InstanceId`.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum RawLayout {
    New(Layout),
    Old(RawOldLayout),
}

/// Old saves stored `selected` as `null`, a single `u64`, or a list of `u64`.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum RawSelection {
    Null,
    Single(u64),
    List(Vec<u64>),
    New(Selection),
}

#[derive(serde::Deserialize)]
#[serde(default)]
struct RawApp {
    schema_version: u32,
    layout: RawLayout,
    selected: RawSelection,
    palette_selection: Option<String>,
    pan: Vec2,
    zoom: f32,
}

impl Default for RawApp {
    fn default() -> Self {
        Self {
            schema_version: 0,
            layout: RawLayout::New(Layout::default()),
            selected: RawSelection::Null,
            palette_selection: None,
            pan: Vec2::ZERO,
            zoom: 1.0,
        }
    }
}

impl RawApp {
    fn into_app(self) -> TemplateApp {
        let mut remap: HashMap<u64, InstanceId> = HashMap::new();
        let layout = match self.layout {
            RawLayout::New(layout) => layout,
            RawLayout::Old(old) => {
                let mut layout = Layout::default();
                for b in old.buildings {
                    let id = layout.insert_unchecked(&PlacedBuilding {
                        building_identifier: b.building_identifier,
                        pos: b.pos,
                        rotation: b.rotation,
                    });
                    remap.insert(b.instance_id, id);
                }
                layout
            }
        };
        let selected = match self.selected {
            RawSelection::Null => Selection::new(),
            RawSelection::Single(raw) => remap
                .get(&raw)
                .map(|&id| Selection::from([id]))
                .unwrap_or_default(),
            RawSelection::List(raws) => raws
                .into_iter()
                .filter_map(|raw| remap.get(&raw).copied())
                .collect(),
            RawSelection::New(ids) => ids,
        };
        TemplateApp {
            schema_version: self.schema_version,
            layout,
            selected,
            palette_selection: self.palette_selection,
            pan: self.pan,
            zoom: self.zoom,
            history: LayoutHistory::default(),
            drag: None,
            frame_cache: FrameCache::default(),
            import_bind: Bind::new(false),
            export_bind: Bind::new(false),
            status_message: None,
        }
    }
}

/// We derive Serialize so we can persist app state on shutdown.
///
/// Deserialize is custom: new saves deserialize straight into `TemplateApp`,
/// old saves go through the raw intermediate type so migration can remap old `u64` ids.
#[derive(serde::Serialize)]
pub struct TemplateApp {
    /// 0 for saves written before versioning existed; `migrate` lifts it.
    pub(crate) schema_version: u32,
    pub(crate) layout: Layout,
    pub(crate) selected: Selection,
    pub(crate) palette_selection: Option<String>,
    pub(crate) pan: Vec2,
    pub(crate) zoom: f32,
    #[serde(skip)]
    pub(crate) history: LayoutHistory,
    #[serde(skip)]
    pub(crate) drag: Option<DragState>,
    #[serde(skip)]
    pub(crate) frame_cache: FrameCache,
    #[serde(skip)]
    import_bind: Bind<Option<String>, String>,
    #[serde(skip)]
    export_bind: Bind<Option<String>, String>,
    #[serde(skip)]
    status_message: Option<String>,
}

impl<'de> serde::Deserialize<'de> for TemplateApp {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawApp::deserialize(deserializer)?;
        Ok(raw.into_app())
    }
}

impl Default for TemplateApp {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            layout: Layout::default(),
            selected: Selection::new(),
            palette_selection: None,
            pan: Vec2::ZERO,
            zoom: 1.0,
            history: LayoutHistory::default(),
            drag: None,
            frame_cache: FrameCache::default(),
            import_bind: Bind::new(false),
            export_bind: Bind::new(false),
            status_message: None,
        }
    }
}

async fn export_file(json: String) -> Result<Option<String>, String> {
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

async fn import_file() -> Result<Option<String>, String> {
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
        if hash.is_empty() {
            return None;
        }
        match crate::transfer::decode_url_hash(&hash) {
            Ok(app) => Some(app),
            Err(err) => {
                log::warn!("Failed to decode URL hash: {err}; starting fresh");
                None
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_from_url_hash() -> Option<Self> {
        None
    }

    fn share_url(&self) -> String {
        let hash = crate::transfer::encode_url_hash(self);
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(window) = web_sys::window() {
                if let Ok(href) = window.location().href() {
                    // Strip any existing hash and append ours.
                    let base = href.split('#').next().unwrap_or(&href).to_owned();
                    return format!("{base}#{hash}");
                }
            }
        }
        format!("#{hash}")
    }

    fn apply_import(&mut self, text: &str) -> Result<(), crate::transfer::ImportError> {
        let imported = crate::transfer::import_json(text)?;
        self.schema_version = imported.schema_version;
        self.layout = imported.layout;
        self.selected = imported.selected;
        self.palette_selection = imported.palette_selection;
        self.pan = imported.pan;
        self.zoom = imported.zoom;
        self.history = LayoutHistory::default();
        self.drag = None;
        self.frame_cache = FrameCache::default();
        self.status_message = Some("Plan imported".to_owned());
        Ok(())
    }

    fn handle_binds(&mut self) {
        if let Some(result) = self.import_bind.take() {
            match result {
                Ok(Some(text)) => match self.apply_import(&text) {
                    Ok(()) => {}
                    Err(err) => self.status_message = Some(format!("Import failed: {err}")),
                },
                Ok(None) => {}
                Err(err) => self.status_message = Some(format!("Import failed: {err}")),
            }
        }
        if let Some(result) = self.export_bind.take() {
            match result {
                Ok(Some(name)) => self.status_message = Some(format!("Exported to {name}")),
                Ok(None) => {}
                Err(err) => self.status_message = Some(format!("Export failed: {err}")),
            }
        }
    }

    fn load_from_storage(storage: Option<&dyn eframe::Storage>) -> Self {
        let Some(storage) = storage else {
            return Self::default();
        };
        let Some(value) = storage.get_string(eframe::APP_KEY) else {
            return Self::default();
        };
        ron::from_str::<Self>(&value).unwrap_or_else(|err| {
            log::warn!("Failed to decode saved app state: {err}; starting fresh");
            Self::default()
        })
    }

    fn undo(&mut self) {
        let Some(remaps) = self.history.undo(&mut self.layout) else {
            return;
        };
        selection::remap_selection(&mut self.selected, &remaps);
        selection::prune_selection(&self.layout, &mut self.selected);
    }

    fn redo(&mut self) {
        let Some(remaps) = self.history.redo(&mut self.layout) else {
            return;
        };
        // Defense-in-depth: in the natural flow the selection is already
        // pruned after undo of an Add, so this is a no-op; kept for future
        // callers that may hold stale ids.
        selection::remap_selection(&mut self.selected, &remaps);
        selection::prune_selection(&self.layout, &mut self.selected);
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
                    format!(
                        "{} validation issue{}",
                        issue_count,
                        if issue_count == 1 { "" } else { "s" }
                    ),
                );
            }
            if let Some(msg) = &self.status_message {
                ui.separator();
                ui.label(msg);
            }
        });
    }

    fn handle_shortcuts(&mut self, ui: &egui::Ui) {
        let mods = ui.input(|i| i.modifiers);
        let z = ui.input(|i| i.key_pressed(egui::Key::Z));
        let y = ui.input(|i| i.key_pressed(egui::Key::Y));
        let delete = ui.input(|i| i.key_pressed(egui::Key::Delete));
        let backspace = ui.input(|i| i.key_pressed(egui::Key::Backspace));
        if mods.command && z && mods.shift {
            self.redo();
        } else if mods.command && (z || y) {
            self.undo();
        } else if (delete || backspace)
            && self.drag.is_none()
            && !self.selected.is_empty()
            && let Some(cmd) = selection::batch_delete(&self.layout, &self.selected)
        {
            self.history.exec(cmd, &mut self.layout);
            self.selected.clear();
        }
    }

    /// Lift a loaded save up to the current schema version. Returns true if any migration ran.
    pub(crate) fn migrate(&mut self) -> bool {
        if self.schema_version >= CURRENT_SCHEMA_VERSION {
            return false;
        }
        // v2 -> v3: layout/selected were already converted by the custom
        // deserializer; just drop stale ids and bump the version.
        selection::prune_selection(&self.layout, &mut self.selected);
        self.schema_version = CURRENT_SCHEMA_VERSION;
        true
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
                    if ui.button("Export…").clicked() {
                        let json = crate::transfer::export_json(self);
                        self.export_bind.request(export_file(json));
                        ui.close();
                    }
                    if ui.button("Import…").clicked() {
                        self.import_bind.request(import_file());
                        ui.close();
                    }
                    if ui.button("Copy share URL").clicked() {
                        let url = self.share_url();
                        ui.ctx().copy_text(url);
                        self.status_message = Some("Share URL copied to clipboard".to_owned());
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
                self.inspector_panel(ui);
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
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_save_without_schema_version_migrates() {
        let json = r#"{"zoom":2.5}"#;
        let mut app: TemplateApp = serde_json::from_str(json).expect("parse old save");
        assert_eq!(app.schema_version, 0);
        assert!(app.migrate());
        assert_eq!(app.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(app.zoom, 2.5);
    }

    #[test]
    fn current_version_is_not_migrated() {
        let json = r#"{"schema_version":3,"zoom":1.5}"#;
        let mut app: TemplateApp = serde_json::from_str(json).expect("parse save");
        assert!(!app.migrate());
        assert_eq!(app.schema_version, CURRENT_SCHEMA_VERSION);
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
    }

    #[test]
    fn corrupted_save_logs_warning() {
        let messages = crate::test_logging::capture();
        messages.lock().expect("messages lock").clear();

        let storage = MockStorage(Some("not valid ron {{{".to_owned()));
        let _app = TemplateApp::load_from_storage(Some(&storage));

        let logged = messages.lock().expect("messages lock").clone();
        assert!(
            logged
                .iter()
                .any(|m| m.contains("Failed to decode saved app state")),
            "expected a warning about the corrupt save, got: {logged:?}"
        );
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
                crate::history::Command::Add { placed, id: None },
                &mut app.layout,
            )
            .expect("add");
        app.selected = Selection::from([id].as_slice());
        let placed = app.layout.get(id).cloned().expect("placed");
        app.history.exec(
            crate::history::Command::Remove { placed, id },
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
                crate::history::Command::Add { placed, id: None },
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
