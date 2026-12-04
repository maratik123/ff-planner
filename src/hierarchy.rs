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

fn compute_dependents() -> BTreeMap<String, BTreeSet<String>> {
    let mut map: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for (id, def) in &*BUILDING_DEFS {
        for lower in &def.lower_tier_identifiers {
            map.entry(lower.clone()).or_default().insert(id.clone());
        }
    }
    map
}

/// Flattened, deduplicated, sorted list of direct prerequisite alternatives.
pub(crate) fn direct_prerequisites(identifier: &str) -> BTreeSet<String> {
    static DIRECT_PREREQS: LazyLock<BTreeMap<String, BTreeSet<String>>> = LazyLock::new(|| {
        BUILDING_DEFS
            .iter()
            .map(|(id, def)| (id.clone(), compute_direct_prerequisites(def)))
            .collect()
    });

    DIRECT_PREREQS.get(identifier).cloned().unwrap_or_default()
}

/// Identifiers of buildings whose `lower_tier_identifiers` contains `identifier`.
pub(crate) fn dependents(identifier: &str) -> BTreeSet<String> {
    static DEPENDENTS: LazyLock<BTreeMap<String, BTreeSet<String>>> =
        LazyLock::new(compute_dependents);

    DEPENDENTS.get(identifier).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn academy_direct_prerequisites() {
        assert_eq!(
            direct_prerequisites("Academy"),
            BTreeSet::from(["School".to_owned(), "TownCenter_Tier2".to_owned()])
        );
    }

    #[test]
    fn school_direct_prerequisites() {
        assert_eq!(
            direct_prerequisites("School"),
            BTreeSet::from(["TownCenter_Tier2".to_owned()])
        );
    }

    #[test]
    fn shelter_dependents_include_all_tiers() {
        assert_eq!(
            dependents("Shelter"),
            BTreeSet::from([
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
            BTreeSet::from(["Academy_Tier2".to_owned()])
        );
    }

    #[test]
    fn school_dependents_empty() {
        assert_eq!(dependents("School"), BTreeSet::default());
    }

    #[test]
    fn academy_prerequisites_include_school() {
        assert!(direct_prerequisites("Academy").contains("School"));
    }
}
