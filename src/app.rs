use std::collections::{HashMap, HashSet};

use egui::Vec2;
use egui_async::Bind;

use crate::buildings::Category;
use crate::canvas::DragState;
use crate::frame_cache::FrameCache;
use crate::history::LayoutHistory;
use crate::panels::palette::filter::PaletteSort;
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
    palette_search: String,
    palette_category_filter: Option<Category>,
    palette_sort: PaletteSort,
    palette_expanded: HashSet<Category>,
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
            palette_search: String::new(),
            palette_category_filter: None,
            palette_sort: PaletteSort::default(),
            palette_expanded: HashSet::new(),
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
            palette_search: self.palette_search,
            palette_category_filter: self.palette_category_filter,
            palette_sort: self.palette_sort,
            palette_expanded: self.palette_expanded,
            pan: self.pan,
            zoom: self.zoom,
            history: LayoutHistory::default(),
            drag: None,
            frame_cache: FrameCache::default(),
            import_bind: Bind::new(false),
            export_bind: Bind::new(false),
            status_message: None,
            share_url_dialog_open: false,
            share_url_input: String::new(),
            share_url_focus_pending: false,
            shortcuts_dialog_open: false,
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
    pub(crate) palette_search: String,
    pub(crate) palette_category_filter: Option<Category>,
    pub(crate) palette_sort: PaletteSort,
    pub(crate) palette_expanded: HashSet<Category>,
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
    #[serde(skip)]
    share_url_dialog_open: bool,
    #[serde(skip)]
    share_url_input: String,
    #[serde(skip)]
    share_url_focus_pending: bool,
    #[serde(skip)]
    shortcuts_dialog_open: bool,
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
            palette_search: String::new(),
            palette_category_filter: None,
            palette_sort: PaletteSort::default(),
            palette_expanded: HashSet::new(),
            pan: Vec2::ZERO,
            zoom: 1.0,
            history: LayoutHistory::default(),
            drag: None,
            frame_cache: FrameCache::default(),
            import_bind: Bind::new(false),
            export_bind: Bind::new(false),
            status_message: None,
            share_url_dialog_open: false,
            share_url_input: String::new(),
            share_url_focus_pending: false,
            shortcuts_dialog_open: false,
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

    fn new_document(&mut self) {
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
        self.history = fresh.history;
        self.drag = fresh.drag;
        self.frame_cache = fresh.frame_cache;
        self.status_message = Some("New plan".to_owned());
        self.share_url_dialog_open = false;
        self.share_url_input.clear();
        self.share_url_focus_pending = false;
        self.shortcuts_dialog_open = false;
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
        self.history = LayoutHistory::default();
        self.drag = None;
        self.frame_cache = FrameCache::default();
        self.status_message = Some("Plan imported".to_owned());
    }

    fn apply_import(&mut self, text: &str) -> Result<(), crate::transfer::ImportError> {
        let imported = crate::transfer::import_json(text)?;
        self.apply_imported(imported);
        Ok(())
    }

    fn import_share_url(&mut self, input: &str) {
        let hash = input
            .split_once('#')
            .map(|(_, h)| h.trim())
            .unwrap_or_else(|| input.trim());
        match crate::transfer::decode_url_hash(hash) {
            Ok(imported) => self.apply_imported(imported),
            Err(err) => self.status_message = Some(format!("Import failed: {err}")),
        }
    }

    fn shortcuts_dialog(&mut self, ctx: &egui::Context) {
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

    fn share_url_dialog(&mut self, ctx: &egui::Context) {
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
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let a = ui.input(|i| i.key_pressed(egui::Key::A));
        let text_focused = ui.memory(|m| m.focused().is_some());
        if escape {
            if self.shortcuts_dialog_open {
                self.shortcuts_dialog_open = false;
                return;
            }
            self.drag = None;
            self.selected.clear();
            return;
        }
        if mods.command && z && mods.shift {
            self.redo();
        } else if mods.command && (z || y) {
            self.undo();
        } else if mods.command && a && !text_focused && self.drag.is_none() {
            self.selected = self.layout.iter().map(|(id, _)| id).collect();
        } else if (delete || backspace)
            && self.drag.is_none()
            && !self.selected.is_empty()
            && let Some(cmd) = selection::batch_delete(&self.layout, &self.selected)
        {
            self.history.exec(cmd, &mut self.layout);
            self.selected.clear();
        } else if !text_focused && self.drag.is_none() && !mods.command {
            let step = if mods.shift { 5 } else { 1 };
            let mut delta = None;
            if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                delta = Some(TilePos { x: 0, y: -step });
            } else if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                delta = Some(TilePos { x: 0, y: step });
            } else if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                delta = Some(TilePos { x: -step, y: 0 });
            } else if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                delta = Some(TilePos { x: step, y: 0 });
            }
            if let Some(delta) = delta
                && !self.selected.is_empty()
                && let Some(cmd) = selection::batch_move(&self.layout, &self.selected, delta)
            {
                self.history.exec(cmd, &mut self.layout);
            }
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
                    if ui.button("New").clicked() {
                        self.new_document();
                        ui.close();
                    }
                    if ui.button("Export…").clicked() {
                        let json = crate::transfer::export_json(self);
                        self.export_bind.request(export_file(json));
                        ui.close();
                    }
                    if ui.button("Import…").clicked() {
                        self.import_bind.request(import_file());
                        ui.close();
                    }
                    if ui.button("Import share URL…").clicked() {
                        self.share_url_input.clear();
                        self.share_url_dialog_open = true;
                        self.share_url_focus_pending = true;
                        ui.close();
                    }
                    if ui.button("Copy share URL").clicked() {
                        let url = self.share_url();
                        ui.ctx().copy_text(url);
                        self.status_message = Some("Share URL copied to clipboard".to_owned());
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
                        self.shortcuts_dialog_open = true;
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
        if self.share_url_dialog_open {
            self.share_url_dialog(ui.ctx());
        }
        if self.shortcuts_dialog_open {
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

    #[test]
    fn import_share_url_applies_decoded_plan() {
        let mut app = TemplateApp::default();
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        app.selected = Selection::from([id].as_slice());
        let hash = crate::transfer::encode_url_hash(&app);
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
        let hash = crate::transfer::encode_url_hash(&app);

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
        app.pan = egui::Vec2::new(10.0, 20.0);
        app.zoom = 2.5;
        app.status_message = Some("stale".to_owned());

        app.new_document();

        assert_eq!(app.layout.len(), 0);
        assert!(app.selected.is_empty());
        assert_eq!(app.pan, egui::Vec2::ZERO);
        assert_eq!(app.zoom, 1.0);
        assert_eq!(app.status_message.as_deref(), Some("New plan"));
    }

    #[test]
    fn import_share_url_reports_error_on_garbage() {
        let mut fresh = TemplateApp::default();
        fresh.import_share_url("not a hash");
        assert!(fresh.status_message.is_some());
        assert_eq!(fresh.layout.len(), 0);
    }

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
