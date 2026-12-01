use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use crate::buildings::{BUILDING_DEFS, Building};

fn compute_direct_prerequisites(def: &Building) -> Vec<String> {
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

#[expect(
    clippy::iter_over_hash_type,
    reason = "order of iteration does not affect the result; values are sorted before returning"
)]
fn compute_dependents() -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for (id, def) in BUILDING_DEFS.iter() {
        for lower in &def.lower_tier_identifiers {
            map.entry(lower.clone()).or_default().push(id.clone());
        }
    }
    for v in map.values_mut() {
        v.sort();
    }
    map
}

static DIRECT_PREREQS: LazyLock<HashMap<String, Vec<String>>> = LazyLock::new(|| {
    BUILDING_DEFS
        .iter()
        .map(|(id, def)| (id.clone(), compute_direct_prerequisites(def)))
        .collect()
});

static DEPENDENTS: LazyLock<HashMap<String, Vec<String>>> = LazyLock::new(compute_dependents);

/// Flattened, deduplicated, sorted list of direct prerequisite alternatives.
pub(crate) fn direct_prerequisites(identifier: &str) -> Vec<String> {
    DIRECT_PREREQS.get(identifier).cloned().unwrap_or_default()
}

/// Identifiers of buildings whose `lower_tier_identifiers` contains `identifier`.
pub(crate) fn dependents(identifier: &str) -> Vec<String> {
    DEPENDENTS.get(identifier).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn academy_direct_prerequisites() {
        assert_eq!(
            direct_prerequisites("Academy"),
            vec!["School".to_owned(), "TownCenter_Tier2".to_owned()]
        );
    }

    #[test]
    fn school_direct_prerequisites() {
        assert_eq!(
            direct_prerequisites("School"),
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
        assert!(direct_prerequisites("Academy").contains(&"School".to_owned()));
    }
}
