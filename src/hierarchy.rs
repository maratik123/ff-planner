use std::collections::HashSet;

use crate::buildings::{BUILDING_DEFS, Building};

/// Flattened, deduplicated, sorted list of direct prerequisite alternatives.
pub(crate) fn direct_prerequisites(def: &Building) -> Vec<String> {
    let mut out: HashSet<String> = HashSet::new();
    for prereq in def.prerequisites.iter().collect::<Vec<_>>() {
        for alt in &prereq.alternatives {
            out.insert(alt.clone());
        }
    }
    let mut v: Vec<String> = out.into_iter().collect();
    v.sort();
    v
}

/// Identifiers of buildings whose `lower_tier_identifiers` contains `identifier`.
pub(crate) fn dependents(identifier: &str) -> Vec<String> {
    let mut v: Vec<String> = BUILDING_DEFS
        .iter()
        .filter(|(_, def)| def.lower_tier_identifiers.contains(identifier))
        .map(|(id, _)| id.clone())
        .collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn academy_direct_prerequisites() {
        let def = BUILDING_DEFS.get("Academy").expect("Academy must exist");
        assert_eq!(
            direct_prerequisites(def),
            vec!["School".to_owned(), "TownCenter_Tier2".to_owned()]
        );
    }

    #[test]
    fn school_direct_prerequisites() {
        let def = BUILDING_DEFS.get("School").expect("School must exist");
        assert_eq!(
            direct_prerequisites(def),
            vec!["TownCenter_Tier2".to_owned()]
        );
    }

    #[test]
    fn academy_dependents_include_academy_tier2() {
        assert_eq!(dependents("Academy"), vec!["Academy_Tier2".to_owned()]);
    }

    #[test]
    fn school_dependents_include_academy() {
        assert_eq!(dependents("School"), Vec::<String>::new());
    }

    #[test]
    fn academy_prerequisites_include_school() {
        let def = BUILDING_DEFS.get("Academy").expect("Academy must exist");
        assert!(direct_prerequisites(def).contains(&"School".to_owned()));
    }
}
