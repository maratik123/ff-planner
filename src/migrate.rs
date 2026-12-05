//! Schema migration and deserialization for persisted app state.

use std::collections::{HashMap, HashSet};

use egui::Vec2;
use egui_async::Bind;

use crate::app::TemplateApp;
use crate::buildings::types::Category;
use crate::frame_cache::FrameCache;
use crate::history::layout_history::LayoutHistory;
use crate::panels::palette::filter::PaletteSort;
use crate::placement::layout::Layout;
use crate::placement::types::{InstanceId, PlacedBuilding, Rotation, TilePos};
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

// Both shapes are `{"buildings": [...]}`, so untagged matching tries `New(Layout)`
// first; the order must not be changed or old saves would be misread as new.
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
    New(Selection),
    Single(u64),
    List(Vec<u64>),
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

/// Durable plan state (everything except transient UI/session fields).
struct DurableState {
    schema_version: u32,
    layout: Layout,
    selected: Selection,
    palette_selection: Option<String>,
    palette_search: String,
    palette_category_filter: Option<Category>,
    palette_sort: PaletteSort,
    palette_expanded: HashSet<Category>,
    pan: Vec2,
    zoom: f32,
}

/// Build a `TemplateApp` from its durable fields, filling transient fields with defaults.
fn build_app(state: DurableState) -> TemplateApp {
    TemplateApp {
        schema_version: state.schema_version,
        layout: state.layout,
        selected: state.selected,
        palette: crate::app::state::PaletteState {
            palette_selection: state.palette_selection,
            palette_search: state.palette_search,
            palette_category_filter: state.palette_category_filter,
            palette_sort: state.palette_sort,
            palette_expanded: state.palette_expanded,
            palette_cache: None,
        },
        view: crate::app::state::ViewState {
            pan: state.pan,
            zoom: state.zoom,
        },
        history: LayoutHistory::default(),
        drag: None,
        frame_cache: FrameCache::default(),
        tooltip_cache: None,
        import_bind: Bind::new(false),
        export_bind: Bind::new(false),
        status_message: None,
        dialogs: crate::app::state::DialogState::default(),
    }
}

impl RawApp {
    fn empty(schema_version: u32, layout: RawLayout, selected: RawSelection) -> Self {
        Self {
            schema_version,
            layout,
            selected,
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

/// Default is an empty plan with `schema_version` 0 (pre-versioning). A save
/// missing `layout` therefore silently yields an empty plan instead of an
/// error — accepted behavior, since old saves are expected to load.
impl Default for RawApp {
    fn default() -> Self {
        Self::empty(0, RawLayout::New(Layout::default()), RawSelection::Null)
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
                    let id = layout.insert_unchecked(PlacedBuilding {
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
        build_app(DurableState {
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
        })
    }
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
        build_app(DurableState {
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
        })
    }
}

/// One migration step per schema version boundary. Step `i` upgrades a save
/// from schema version `i` to `i + 1`; adding v4 means appending one entry.
const MIGRATIONS: &[fn(&mut TemplateApp)] = &[
    // v0 -> v1: no-op (layout/selected conversion happens in the deserializer).
    |_| {},
    // v1 -> v2: no-op.
    |_| {},
    // v2 -> v3: layout/selected were already converted by the custom
    // deserializer; just drop stale ids.
    |app| crate::selection::prune_selection(&app.layout, &mut app.selected),
];

const _: () = assert!(
    MIGRATIONS.len() == CURRENT_SCHEMA_VERSION as usize,
    "MIGRATIONS must cover every schema boundary"
);

impl TemplateApp {
    /// Lift a loaded save up to the current schema version. Returns true if any migration ran.
    pub(crate) fn migrate(&mut self) -> bool {
        if self.schema_version > CURRENT_SCHEMA_VERSION {
            log::warn!(
                "Unsupported schema version {}; refusing to migrate",
                self.schema_version
            );
            return false;
        }
        if self.schema_version == CURRENT_SCHEMA_VERSION {
            return false;
        }
        while self.schema_version < CURRENT_SCHEMA_VERSION {
            MIGRATIONS[self.schema_version as usize](self);
            self.schema_version += 1;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with_selection() -> (TemplateApp, InstanceId) {
        let mut app = TemplateApp::default();
        let id = app.layout.insert_unchecked(PlacedBuilding {
            building_identifier: "test".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::default(),
        });
        app.selected = Selection::from([id].as_slice());
        (app, id)
    }

    #[test]
    fn new_format_selection_roundtrips_through_migrate() {
        let (app, id) = app_with_selection();
        let json = ron::to_string(&app).expect("serialize");
        let loaded: TemplateApp = ron::from_str(&json).expect("deserialize");
        assert_eq!(loaded.selected, Selection::from([id].as_slice()));
    }

    #[test]
    fn future_schema_version_is_not_silently_clamped() {
        let mut app = TemplateApp {
            schema_version: CURRENT_SCHEMA_VERSION + 1,
            ..TemplateApp::default()
        };
        assert!(!app.migrate());
        assert_eq!(app.schema_version, CURRENT_SCHEMA_VERSION + 1);
    }
}
