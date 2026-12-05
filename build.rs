use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

// Mirror of the serde schema in src/buildings/parse.rs (RawBuilding /
// BuildingDump). Must stay in sync with that struct; parse.rs tests verify
// the embedded binary parses identically to the JSON dump.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBuilding {
    identifier: String,
    enforce_max_allowed: bool,
    max_allowed: u32,
    weight_to_catch_fire: u32,
    placeable_grid_type: PlaceableGridType,
    default_builders: u32,
    max_builders: u32,
    work_required_to_construct: u32,
    gold_required_to_relocate: u32,
    work_required_to_deconstruct: u32,
    clear_details_border_width: f32,
    buildsite_clearing_mode: BuildsiteClearingMode,
    build_group: BuildGroup,
    subject_to_reserves: bool,
    item_lifetime_modifier: f32,
    default_workers: u32,
    max_workers: u32,
    category: Category,
    highlight_similar_buildings_on_select: bool,
    materials_list_dirty: bool,
    grid_w: f32,
    grid_h: f32,
    #[serde(default)]
    prerequisites: BTreeSet<String>,
    materials: BTreeMap<String, u32>,
    #[serde(default)]
    materials_after_construction: BTreeMap<String, u32>,
    #[serde(default)]
    lower_tier_identifiers: BTreeSet<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct BuildingDump {
    buildings: Vec<RawBuilding>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Category {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum BuildGroup {
    Building,
    Wall,
    Gate,
    Bridge,
    Road,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum BuildsiteClearingMode {
    ClearBeforeBuild,
    NoClear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum PlaceableGridType {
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

fn main() {
    let json =
        std::fs::read_to_string("data/building_dump.json").expect("building dump json must exist");
    let dump: BuildingDump = serde_json::from_str(&json).expect("building dump json must parse");
    let bytes = postcard::to_allocvec(&dump).expect("postcard serialization must succeed");
    let out = std::path::Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR must be set"))
        .join("building_dump.bin");
    std::fs::write(&out, &bytes).expect("write postcard dump");
    println!("cargo:rerun-if-changed=data/building_dump.json");
}
