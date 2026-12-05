//! Parsing of the building dump: serde schema, JSON→postcard encoding and
//! postcard decoding, shared by the build script (encode) and the app
//! (decode).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Category {
    AmenitiesAndServices,
    Decorations,
    Defenses,
    FoodProduction,
    None,
    ResourceProduction,
    Shelter,
    Storage,
    WallsAndRoads,
}

impl Category {
    /// Declaration order; used for group rendering order.
    pub const ALL: [Self; 9] = [
        Self::AmenitiesAndServices,
        Self::Decorations,
        Self::Defenses,
        Self::FoodProduction,
        Self::None,
        Self::ResourceProduction,
        Self::Shelter,
        Self::Storage,
        Self::WallsAndRoads,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BuildGroup {
    Building,
    Wall,
    Gate,
    Bridge,
    Road,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BuildsiteClearingMode {
    ClearBeforeBuild,
    NoClear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlaceableGridType {
    #[serde(rename = "StrategicPlanning")]
    StrategicPlanning,
    #[serde(rename = "Honey")]
    Honey,
    #[serde(rename = "None")]
    None,
    #[serde(rename = "Fodder")]
    Fodder,
    #[serde(rename = "Minerals")]
    Minerals,
    #[serde(rename = "Fertility")]
    Fertility,
    #[serde(rename = "InfiniteMinerals")]
    InfiniteMinerals,
    #[serde(rename = "Fish")]
    Fish,
    #[serde(rename = "Foraging")]
    Foraging,
    #[serde(rename = "GoatFodder")]
    GoatFodder,
    #[serde(rename = "Hunting")]
    Hunting,
    #[serde(rename = "Water")]
    Water,
    #[serde(rename = "WorkCamp")]
    WorkCamp,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawBuilding {
    pub identifier: String,
    pub enforce_max_allowed: bool,
    pub max_allowed: u32,
    pub weight_to_catch_fire: u32,
    pub placeable_grid_type: PlaceableGridType,
    pub default_builders: u32,
    pub max_builders: u32,
    pub work_required_to_construct: u32,
    pub gold_required_to_relocate: u32,
    pub work_required_to_deconstruct: u32,
    pub clear_details_border_width: f32,
    pub buildsite_clearing_mode: BuildsiteClearingMode,
    pub build_group: BuildGroup,
    pub subject_to_reserves: bool,
    pub item_lifetime_modifier: f32,
    pub default_workers: u32,
    pub max_workers: u32,
    pub category: Category,
    pub highlight_similar_buildings_on_select: bool,
    pub materials_list_dirty: bool,
    pub grid_w: f32,
    pub grid_h: f32,
    #[serde(default)]
    pub prerequisites: BTreeSet<String>,
    pub materials: BTreeMap<String, u32>,
    #[serde(default)]
    pub materials_after_construction: BTreeMap<String, u32>,
    #[serde(default)]
    pub lower_tier_identifiers: BTreeSet<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BuildingDump {
    pub buildings: Vec<RawBuilding>,
}

/// Parse the JSON dump and repack it as postcard bytes. Used by the build
/// script; panics on malformed input (build-time failure, not runtime).
pub fn encode(json: &str) -> Vec<u8> {
    let dump: BuildingDump = serde_json::from_str(json).expect("building dump json must parse");
    postcard::to_allocvec(&dump).expect("postcard serialization must succeed")
}

/// Decode postcard bytes into a dump. Returns `None` on malformed input.
pub fn decode(bytes: &[u8]) -> Option<BuildingDump> {
    postcard::from_bytes(bytes).ok()
}
