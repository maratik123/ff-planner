use std::collections::{BTreeMap, BTreeSet};

use itertools::Itertools as _;
use std::fmt::Write as _;
use std::sync::LazyLock;

use serde::Deserialize;

use super::types::{
    BuildGroup, Building, BuildsiteClearingMode, Category, PlaceableGridType, Prerequisite, Rect,
};

const RAW: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/building_dump.bin"));

#[derive(Debug, Deserialize)]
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

impl Building {
    fn from_raw(raw: RawBuilding) -> Option<Self> {
        Some(Self {
            enforce_max_allowed: raw.enforce_max_allowed,
            max_allowed: raw.max_allowed,
            weight_to_catch_fire: raw.weight_to_catch_fire,
            placeable_grid_type: raw.placeable_grid_type,
            default_builders: raw.default_builders,
            max_builders: raw.max_builders,
            work_required_to_construct: raw.work_required_to_construct,
            gold_required_to_relocate: raw.gold_required_to_relocate,
            work_required_to_deconstruct: raw.work_required_to_deconstruct,
            clear_details_border_width: raw.clear_details_border_width,
            buildsite_clearing_mode: raw.buildsite_clearing_mode,
            build_group: raw.build_group,
            subject_to_reserves: raw.subject_to_reserves,
            item_lifetime_modifier: raw.item_lifetime_modifier,
            default_workers: raw.default_workers,
            max_workers: raw.max_workers,
            category: raw.category,
            highlight_similar_buildings_on_select: raw.highlight_similar_buildings_on_select,
            materials_list_dirty: raw.materials_list_dirty,
            grid: Rect::from_floats(raw.grid_w, raw.grid_h)?,
            prerequisites: raw
                .prerequisites
                .into_iter()
                .map(|s| Prerequisite::from_alternated(&s))
                .collect(),
            materials: raw.materials,
            materials_after_construction: raw.materials_after_construction,
            lower_tier_identifiers: raw.lower_tier_identifiers,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BuildingDump {
    buildings: Vec<RawBuilding>,
}

fn parse_dump(raw: &[u8]) -> Option<BTreeMap<String, Building>> {
    let dump: BuildingDump = postcard::from_bytes(raw).ok()?;
    Some(
        dump.buildings
            .into_iter()
            .filter_map(|mut raw| {
                let identifier = std::mem::take(&mut raw.identifier);
                if let Some(b) = Building::from_raw(raw) {
                    Some((identifier, b))
                } else {
                    log::warn!("dropping building '{identifier}': invalid grid dimensions");
                    None
                }
            })
            .collect(),
    )
}

/// Lazily initialized (`LazyLock`) so the embedded dump is parsed on first
/// use, not at startup. On parse failure the error is logged and an empty
/// map is returned; all call sites must handle missing keys (validation
/// reports `UnknownBuilding`, UI skips the building). Deref before looping.
pub(crate) static BUILDING_DEFS: LazyLock<BTreeMap<String, Building>> = LazyLock::new(|| {
    parse_dump(RAW).unwrap_or_else(|| {
        log::error!("embedded building dump failed to parse; returning empty map");
        BTreeMap::new()
    })
});

/// Look up a building definition by identifier. Do not use inside loops
pub(crate) fn building_def(id: &str) -> Option<&'static Building> {
    BUILDING_DEFS.get(id)
}

/// Build the hover tooltip text for a building: identifier, size, work to
/// construct and (up to 5) materials. `materials` is a `BTreeMap`, so iteration
/// is already sorted. With `None` only the baseline is produced.
pub(crate) fn format_building_tooltip(id: &str, size: &str, def: Option<&Building>) -> String {
    let mut text = format!("{id} — {size}");
    if let Some(def) = def {
        write!(text, "\nWork: {}", def.work_required_to_construct)
            .expect("write to String is infallible");
        if !def.materials.is_empty() {
            let list = def
                .materials
                .iter()
                .take(5)
                .map(|(k, v)| format!("{k}×{v}"))
                .join(", ");
            write!(text, "\nMaterials: {list}").expect("write to String is infallible");
        }
    }
    text
}

#[cfg(test)]
const JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/data/building_dump.json"
));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buildings::types::{BuildGroup, BuildsiteClearingMode, Category, Rect};
    use std::num::NonZeroU32;

    fn raw_dump() -> BuildingDump {
        postcard::from_bytes(RAW).expect("embedded building dump must parse")
    }

    #[test]
    fn parses_without_failure() {
        let building_defs = &*BUILDING_DEFS;
        assert_ne!(building_defs, &BTreeMap::new());
    }

    #[test]
    fn total_matches_number_of_buildings() {
        let value: serde_json::Value = serde_json::from_str(JSON).expect("valid dump json");
        let total = value["total"].as_u64().expect("total must be a number");
        let len = value["buildings"]
            .as_array()
            .expect("buildings must be an array")
            .len();
        assert_eq!(usize::try_from(total).expect("total must fit usize"), len);
        assert_eq!(BUILDING_DEFS.len(), len);
    }

    #[test]
    fn identifiers_are_unique() {
        let dump = raw_dump();
        let mut seen = BTreeSet::new();
        for raw in &dump.buildings {
            assert!(
                seen.insert(&raw.identifier),
                "duplicate identifier: {}",
                raw.identifier
            );
        }
    }

    #[test]
    fn grid_values_are_nonzero() {
        let dump = raw_dump();
        for raw in &dump.buildings {
            assert!(
                raw.grid_w >= 1.0,
                "gridW of {} is zero or negative: {}",
                raw.identifier,
                raw.grid_w
            );
            assert!(
                raw.grid_h >= 1.0,
                "gridH of {} is zero or negative: {}",
                raw.identifier,
                raw.grid_h
            );
        }
    }

    #[test]
    fn grid_values_are_integer_valued() {
        let dump = raw_dump();
        for raw in &dump.buildings {
            assert_eq!(
                raw.grid_w.fract(),
                0.0,
                "gridW of {} is fractional: {}",
                raw.identifier,
                raw.grid_w
            );
            assert_eq!(
                raw.grid_h.fract(),
                0.0,
                "gridH of {} is fractional: {}",
                raw.identifier,
                raw.grid_h
            );
        }
    }

    #[test]
    fn known_building_decodes_correctly() {
        let building = building_def("Academy").expect("Academy must exist");
        assert_eq!(building.category, Category::AmenitiesAndServices);
        assert_eq!(building.build_group, BuildGroup::Building);
        assert_eq!(
            building.buildsite_clearing_mode,
            BuildsiteClearingMode::ClearBeforeBuild
        );
        assert_eq!(
            building.grid,
            Rect {
                width: NonZeroU32::new(5).expect("nonzero"),
                height: NonZeroU32::new(4).expect("nonzero")
            }
        );
        assert_eq!(building.materials.get("ItemPlanks"), Some(&50));
        assert!(
            building
                .prerequisites
                .iter()
                .any(|p| p.to_string() == "School")
        );
    }

    #[test]
    fn tooltip_without_def_has_only_base_line() {
        let text = format_building_tooltip("Academy", "2×2", None);
        assert_eq!(text, "Academy — 2×2");
    }

    #[test]
    fn tooltip_includes_work_and_sorted_materials() {
        let def = building_def("Academy").expect("Academy must exist");
        let text = format_building_tooltip("Academy", "2×2", Some(def));
        assert!(text.starts_with("Academy — 2×2\nWork: "));
        let materials_line = text.lines().find(|l| l.starts_with("Materials: "));
        if def.materials.is_empty() {
            assert!(materials_line.is_none());
        } else {
            let line = materials_line.expect("materials line must exist");
            let items: Vec<&str> = line.trim_start_matches("Materials: ").split(", ").collect();
            let mut keys: Vec<&str> = items
                .iter()
                .map(|i| i.split('×').next().expect("key"))
                .collect();
            let sorted = keys.clone();
            keys.sort_unstable();
            assert_eq!(keys, sorted);
            assert!(items.len() <= 5);
        }
    }

    #[test]
    fn tooltip_limits_materials_to_five() {
        let mut def = building_def("Academy").expect("Academy must exist").clone();
        def.materials = (0..8)
            .map(|i| (format!("Item{i:02}"), u32::try_from(i).expect("small") + 1))
            .collect();
        let text = format_building_tooltip("Academy", "2×2", Some(&def));
        let line = text
            .lines()
            .find(|l| l.starts_with("Materials: "))
            .expect("materials line");
        let items: Vec<&str> = line.trim_start_matches("Materials: ").split(", ").collect();
        assert_eq!(items.len(), 5);
        assert!(items[0].starts_with("Item00×"));
        assert!(items[4].starts_with("Item04×"));
    }
}

#[cfg(test)]
mod panic_tests {
    use super::*;
    use std::assert_matches;

    #[test]
    fn parse_dump_returns_none_on_bad_json() {
        assert_matches!(parse_dump(b"not json"), None);
    }

    #[test]
    fn parse_dump_returns_some_on_valid_json() {
        assert_matches!(parse_dump(RAW), Some(_));
    }
}
