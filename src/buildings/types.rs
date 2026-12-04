use std::collections::{BTreeMap, BTreeSet};

use itertools::Itertools as _;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub(crate) width: NonZeroU32,
    pub(crate) height: NonZeroU32,
}

impl Rect {
    // Floored, clamped and NaN-safe; returns `None` when a dimension is not
    // a finite value >= 1, so the cast can only truncate unreachable huge values.
    pub(crate) fn from_floats(width: f32, height: f32) -> Option<Self> {
        Some(Self {
            width: clamp_dim(width)?,
            height: clamp_dim(height)?,
        })
    }
}

#[expect(clippy::cast_possible_truncation, reason = "clamped to u32 range")]
fn clamp_dim(v: f32) -> Option<NonZeroU32> {
    if !v.is_finite() {
        return None;
    }
    let floored = v.floor();
    if floored < 1.0 {
        return None;
    }
    // `u32::MAX as f32` rounds up to 2^32, so this clamp also covers values
    // between u32::MAX and 2^32; the cast then truncates only unreachable huge values.
    let clamped = floored.min(u32::MAX as f32) as u32;
    NonZeroU32::new(clamped)
}

impl<'de> Deserialize<'de> for Rect {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Helper {
            width: f32,
            height: f32,
        }
        let helper = Helper::deserialize(deserializer)?;
        Self::from_floats(helper.width, helper.height)
            .ok_or_else(|| serde::de::Error::custom("rect dimensions must be finite values >= 1"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum Category {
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
    pub(crate) const ALL: [Self; 9] = [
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum BuildGroup {
    Building,
    Wall,
    Gate,
    Bridge,
    Road,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum BuildsiteClearingMode {
    ClearBeforeBuild,
    NoClear,
}

/// One prerequisite entry: one or more alternative identifiers (OR).
/// A single-element set is the Single case.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub(crate) struct Prerequisite {
    pub(crate) alternatives: BTreeSet<String>,
}

impl Prerequisite {
    /// Parse an OR-separated prerequisite string. Empty alternatives are
    /// dropped; a string that yields no alternatives produces an empty
    /// `Prerequisite`, which is never satisfied.
    pub(crate) fn from_alternated(s: &str) -> Self {
        let alternatives = s
            .split('|')
            .filter(|alt| !alt.is_empty())
            .map(str::to_owned)
            .collect();
        Self { alternatives }
    }

    /// True if any alternative is present in the provided identifier set.
    pub(crate) fn is_satisfied(&self, identifiers: &BTreeSet<String>) -> bool {
        self.alternatives.intersection(identifiers).next().is_some()
    }
}

impl std::fmt::Display for Prerequisite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.alternatives.iter().join(" or "))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub(crate) enum PlaceableGridType {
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

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Building {
    pub(crate) enforce_max_allowed: bool,
    pub(crate) max_allowed: u32,
    pub(crate) weight_to_catch_fire: u32,
    pub(crate) placeable_grid_type: PlaceableGridType,
    pub(crate) default_builders: u32,
    pub(crate) max_builders: u32,
    pub(crate) work_required_to_construct: u32,
    pub(crate) gold_required_to_relocate: u32,
    pub(crate) work_required_to_deconstruct: u32,
    pub(crate) clear_details_border_width: f32,
    pub(crate) buildsite_clearing_mode: BuildsiteClearingMode,
    pub(crate) build_group: BuildGroup,
    pub(crate) subject_to_reserves: bool,
    pub(crate) item_lifetime_modifier: f32,
    pub(crate) default_workers: u32,
    pub(crate) max_workers: u32,
    pub(crate) category: Category,
    pub(crate) highlight_similar_buildings_on_select: bool,
    pub(crate) materials_list_dirty: bool,
    pub(crate) grid: Rect,
    pub(crate) prerequisites: BTreeSet<Prerequisite>,
    pub(crate) materials: BTreeMap<String, u32>,
    pub(crate) materials_after_construction: BTreeMap<String, u32>,
    pub(crate) lower_tier_identifiers: BTreeSet<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_alternated_filters_empty_alternatives() {
        let p = Prerequisite::from_alternated("");
        assert_eq!(p.alternatives, BTreeSet::new());
        let p = Prerequisite::from_alternated("a||b");
        assert_eq!(
            p.alternatives,
            BTreeSet::from(["a".to_owned(), "b".to_owned()])
        );
        let p = Prerequisite::from_alternated("||");
        assert_eq!(p.alternatives, BTreeSet::new());
    }

    #[test]
    fn category_variants_are_in_debug_lexicographic_order() {
        let mut variants = [
            Category::AmenitiesAndServices,
            Category::Decorations,
            Category::Defenses,
            Category::FoodProduction,
            Category::None,
            Category::ResourceProduction,
            Category::Shelter,
            Category::Storage,
            Category::WallsAndRoads,
        ];
        let mut by_debug = variants;
        by_debug.sort_by_key(|c| format!("{c:?}"));
        assert_eq!(variants, by_debug);
        variants.sort();
        assert_eq!(variants, by_debug);
    }

    #[test]
    fn rect_floors_float_values() {
        let rect: Rect =
            serde_json::from_str(r#"{"width": 5.7, "height": 3.2}"#).expect("valid rect json");
        assert_eq!(
            rect,
            Rect {
                width: NonZeroU32::new(5).expect("nonzero"),
                height: NonZeroU32::new(3).expect("nonzero")
            }
        );
    }

    #[test]
    fn rect_from_floats_handles_nan_and_infinity() {
        assert_eq!(Rect::from_floats(f32::NAN, f32::INFINITY), None);
        assert_eq!(Rect::from_floats(f32::NEG_INFINITY, 2.5), None);
    }

    #[test]
    fn rect_from_floats_truncates_negatives_and_floors() {
        assert_eq!(Rect::from_floats(2.9, -1.0), None);
        assert_eq!(
            Rect::from_floats(2.9, 1.5),
            Some(Rect {
                width: NonZeroU32::new(2).expect("nonzero"),
                height: NonZeroU32::new(1).expect("nonzero")
            })
        );
    }
}
