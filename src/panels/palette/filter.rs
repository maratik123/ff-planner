use crate::buildings::parse::BUILDING_DEFS;
use crate::buildings::types::Building;
use ff_planner_dump::Category;
use std::collections::BTreeMap;

pub(crate) type PaletteGroups = BTreeMap<Category, Vec<(&'static str, &'static Building)>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum PaletteSort {
    Size,
    #[default]
    #[serde(other)]
    Id,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PaletteFilter {
    pub(crate) query: String,
    pub(crate) category: Option<Category>,
    pub(crate) sort: PaletteSort,
}

impl PaletteFilter {
    fn matches_with_query(&self, id: &str, building: &Building, query: &str) -> bool {
        if let Some(cat) = self.category
            && building.category != cat
        {
            return false;
        }
        if query.is_empty() {
            return true;
        }
        id.to_lowercase().contains(query)
    }

    /// Buildings grouped by `Category` in declaration order (`BTreeMap` iterates
    /// in `Category`'s `Ord` order, which matches `Category::ALL`); empty groups
    /// are skipped. Sorting applies within each group.
    pub(crate) fn group_entries(&self) -> PaletteGroups {
        let mut groups = BTreeMap::new();
        let building_defs = &*BUILDING_DEFS;
        let query = self.query.to_lowercase();
        for cat in Category::ALL {
            if self.category.is_some_and(|c| c != cat) {
                continue;
            }
            let mut entries: Vec<(&'static str, &'static Building)> = building_defs
                .iter()
                .filter(|(_, b)| b.category == cat)
                .filter(|(id, b)| self.matches_with_query(id, b, &query))
                .map(|(id, b)| (id.as_str(), b))
                .collect();
            if entries.is_empty() {
                continue;
            }
            if self.sort == PaletteSort::Size {
                entries.sort_by(|a, b| size_key(a.1).cmp(&size_key(b.1)).then(a.0.cmp(b.0)));
            }
            groups.insert(cat, entries);
        }
        groups
    }
}

fn size_key(b: &Building) -> (u64, u32) {
    (
        b.grid.width.get() as u64 * b.grid.height.get() as u64,
        b.grid.width.get(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_is_case_insensitive_substring() {
        let filter = PaletteFilter {
            query: "HOUSE".into(),
            ..Default::default()
        };
        let b = BUILDING_DEFS.values().next().expect("defs");
        assert!(filter.matches_with_query("House", b, &filter.query.to_lowercase()));
        assert!(!filter.matches_with_query("Wall", b, &filter.query.to_lowercase()));
    }

    #[test]
    fn empty_query_matches_everything() {
        let filter = PaletteFilter::default();
        let b = BUILDING_DEFS.values().next().expect("defs");
        assert!(filter.matches_with_query("anything", b, &filter.query.to_lowercase()));
    }

    #[test]
    fn category_filter_restricts_matches() {
        let filter = PaletteFilter {
            category: Some(Category::Defenses),
            ..Default::default()
        };
        let b = BUILDING_DEFS.values().next().expect("defs");
        let expected = b.category == Category::Defenses;
        assert_eq!(
            filter.matches_with_query("x", b, &filter.query.to_lowercase()),
            expected
        );
    }

    #[test]
    fn groups_follow_declaration_order_and_skip_empty() {
        let filter = PaletteFilter::default();
        let groups = filter.group_entries();
        let cats: Vec<Category> = groups.keys().copied().collect();
        let mut expected: Vec<Category> = Category::ALL.to_vec();
        expected.retain(|c| BUILDING_DEFS.values().any(|b| b.category == *c));
        assert_eq!(cats, expected);
        for entries in groups.values() {
            assert_ne!(entries.as_slice(), []);
        }
    }

    #[test]
    fn legacy_category_sort_deserializes_as_id() {
        assert_eq!(
            serde_json::from_str::<PaletteSort>("\"CATEGORY\"").expect("legacy CATEGORY variant"),
            PaletteSort::Id
        );
    }

    #[test]
    fn sort_by_id_within_groups() {
        let filter = PaletteFilter {
            sort: PaletteSort::Id,
            ..Default::default()
        };
        for (_, entries) in filter.group_entries() {
            let ids: Vec<&str> = entries.iter().map(|(id, _)| *id).collect();
            let mut sorted = ids.clone();
            sorted.sort_unstable();
            assert_eq!(ids, sorted);
        }
    }

    #[test]
    fn size_key_handles_huge_dimensions() {
        use crate::buildings::types::Rect;
        use std::num::NonZeroU32;
        let mut b = BUILDING_DEFS.values().next().expect("defs").clone();
        b.grid = Rect {
            width: NonZeroU32::MAX,
            height: NonZeroU32::MAX,
        };
        let key = size_key(&b);
        assert_eq!(key.0, u64::from(u32::MAX) * u64::from(u32::MAX));
        assert_eq!(key.1, u32::MAX);
    }

    #[test]
    fn sort_by_size_within_groups() {
        let filter = PaletteFilter {
            sort: PaletteSort::Size,
            ..Default::default()
        };
        for (_, entries) in filter.group_entries() {
            let keys: Vec<(u64, u32)> = entries.iter().map(|(_, b)| size_key(b)).collect();
            let mut sorted = keys.clone();
            sorted.sort_unstable();
            assert_eq!(keys, sorted);
        }
    }

    #[test]
    fn query_filters_groups_and_keeps_non_empty() {
        let filter = PaletteFilter {
            query: "house".into(),
            ..Default::default()
        };
        let groups = filter.group_entries();
        for entries in groups.values() {
            for (id, _) in entries {
                assert!(id.to_lowercase().contains("house"));
            }
        }
    }

    #[test]
    fn category_filter_shows_only_that_group() {
        let filter = PaletteFilter {
            category: Some(Category::Defenses),
            ..Default::default()
        };
        let groups = filter.group_entries();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups.keys().next(), Some(&Category::Defenses));
    }
}
