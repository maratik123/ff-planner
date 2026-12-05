use std::collections::HashSet;

use egui::Vec2;

use crate::buildings::types::Category;
use crate::panels::palette::filter::{PaletteFilter, PaletteGroups, PaletteSort};

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct PaletteState {
    pub(crate) palette_selection: Option<String>,
    pub(crate) palette_search: String,
    pub(crate) palette_category_filter: Option<Category>,
    pub(crate) palette_sort: PaletteSort,
    pub(crate) palette_expanded: HashSet<Category>,
    #[serde(skip)]
    pub(crate) palette_cache: Option<(PaletteFilter, PaletteGroups)>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct ViewState {
    pub(crate) pan: Vec2,
    pub(crate) zoom: f32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct DialogState {
    #[serde(skip)]
    pub(crate) shortcuts_dialog_open: bool,
    #[serde(skip)]
    pub(crate) share_url_dialog_open: bool,
    #[serde(skip)]
    pub(crate) share_url_input: String,
    #[serde(skip)]
    pub(crate) share_url_focus_pending: bool,
}
