use std::collections::{BTreeMap, BTreeSet};

use std::sync::LazyLock;

use crate::buildings::parse::BUILDING_DEFS;
use crate::buildings::types::Building;

fn compute_direct_prerequisites(def: &Building) -> BTreeSet<String> {
    def.prerequisites
        .iter()
        .flat_map(|prereq| prereq.alternatives.iter())
        .cloned()
        .collect()
}

fn dependents_from(defs: &BTreeMap<String, Building>) -> BTreeMap<String, BTreeSet<String>> {
    let mut map: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for (id, def) in defs {
        for lower in &def.lower_tier_identifiers {
            map.entry(lower.clone()).or_default().insert(id.clone());
        }
    }
    map
}

fn compute_dependents() -> BTreeMap<String, BTreeSet<String>> {
    dependents_from(&BUILDING_DEFS)
}

static EMPTY: BTreeSet<String> = BTreeSet::new();

/// Flattened, deduplicated, sorted list of direct prerequisite alternatives.
pub(crate) fn direct_prerequisites(identifier: &str) -> &BTreeSet<String> {
    static DIRECT_PREREQS: LazyLock<BTreeMap<String, BTreeSet<String>>> = LazyLock::new(|| {
        BUILDING_DEFS
            .iter()
            .map(|(id, def)| (id.clone(), compute_direct_prerequisites(def)))
            .collect()
    });

    DIRECT_PREREQS.get(identifier).unwrap_or(&EMPTY)
}

/// Identifiers of buildings whose `lower_tier_identifiers` contains `identifier`.
pub(crate) fn dependents(identifier: &str) -> &BTreeSet<String> {
    static DEPENDENTS: LazyLock<BTreeMap<String, BTreeSet<String>>> =
        LazyLock::new(compute_dependents);

    DEPENDENTS.get(identifier).unwrap_or(&EMPTY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buildings::types::Rect;
    use ff_planner_dump::{BuildGroup, BuildsiteClearingMode, Category, PlaceableGridType};

    fn fake_building(lower_tier_identifiers: BTreeSet<String>) -> Building {
        Building {
            enforce_max_allowed: false,
            max_allowed: 0,
            weight_to_catch_fire: 0,
            placeable_grid_type: PlaceableGridType::None,
            default_builders: 0,
            max_builders: 0,
            work_required_to_construct: 0,
            gold_required_to_relocate: 0,
            work_required_to_deconstruct: 0,
            clear_details_border_width: 0.0,
            buildsite_clearing_mode: BuildsiteClearingMode::NoClear,
            build_group: BuildGroup::Building,
            subject_to_reserves: false,
            item_lifetime_modifier: 0.0,
            default_workers: 0,
            max_workers: 0,
            category: Category::None,
            highlight_similar_buildings_on_select: false,
            materials_list_dirty: false,
            grid: Rect {
                width: std::num::NonZeroU32::new(1).expect("nonzero"),
                height: std::num::NonZeroU32::new(1).expect("nonzero"),
            },
            prerequisites: BTreeSet::new(),
            materials: BTreeMap::new(),
            materials_after_construction: BTreeMap::new(),
            lower_tier_identifiers,
        }
    }

    #[test]
    fn self_dependency_lists_building_as_own_dependent() {
        let mut defs = BTreeMap::new();
        defs.insert(
            "Self".to_owned(),
            fake_building(BTreeSet::from(["Self".to_owned()])),
        );
        let dependents = dependents_from(&defs);
        assert_eq!(
            dependents.get("Self"),
            Some(&BTreeSet::from(["Self".to_owned()]))
        );
    }

    #[test]
    fn duplicate_lower_tier_entries_are_deduplicated() {
        let mut defs = BTreeMap::new();
        defs.insert(
            "A".to_owned(),
            fake_building(BTreeSet::from(["Lower".to_owned()])),
        );
        defs.insert(
            "B".to_owned(),
            fake_building(BTreeSet::from(["Lower".to_owned()])),
        );
        let dependents = dependents_from(&defs);
        assert_eq!(
            dependents.get("Lower"),
            Some(&BTreeSet::from(["A".to_owned(), "B".to_owned()]))
        );
    }

    #[test]
    fn dependents_from_ignores_unknown_lower_tiers() {
        let mut defs = BTreeMap::new();
        defs.insert(
            "A".to_owned(),
            fake_building(BTreeSet::from(["Missing".to_owned()])),
        );
        let dependents = dependents_from(&defs);
        assert_eq!(
            dependents.get("Missing"),
            Some(&BTreeSet::from(["A".to_owned()]))
        );
    }

    #[test]
    fn academy_direct_prerequisites() {
        assert_eq!(
            direct_prerequisites("Academy"),
            &BTreeSet::from(["School".to_owned(), "TownCenter_Tier2".to_owned()])
        );
    }

    #[test]
    fn school_direct_prerequisites() {
        assert_eq!(
            direct_prerequisites("School"),
            &BTreeSet::from(["TownCenter_Tier2".to_owned()])
        );
    }

    #[test]
    fn shelter_dependents_include_all_tiers() {
        assert_eq!(
            dependents("Shelter"),
            &BTreeSet::from([
                "Shelter_Tier2".to_owned(),
                "Shelter_Tier3".to_owned(),
                "Shelter_Tier4".to_owned(),
                "Shelter_Tier5".to_owned(),
            ])
        );
    }

    #[test]
    fn academy_dependents_include_academy_tier2() {
        assert_eq!(
            dependents("Academy"),
            &BTreeSet::from(["Academy_Tier2".to_owned()])
        );
    }

    #[test]
    fn school_dependents_empty() {
        assert_eq!(dependents("School"), &BTreeSet::default());
    }

    #[test]
    fn academy_prerequisites_include_school() {
        assert!(direct_prerequisites("Academy").contains("School"));
    }
}
