use crate::buildings::parse::BUILDING_DEFS;
use crate::buildings::types::{Building, Category};

pub(crate) type PaletteGroups = Vec<(Category, Vec<(String, Building)>)>;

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
    pub(crate) fn matches(&self, id: &str, building: &Building) -> bool {
        if let Some(cat) = self.category
            && building.category != cat
        {
            return false;
        }
        if self.query.is_empty() {
            return true;
        }
        id.to_lowercase().contains(&self.query.to_lowercase())
    }

    /// Buildings grouped by `Category` in declaration order; empty groups are
    /// skipped. Sorting applies within each group.
    pub(crate) fn group_entries(&self) -> PaletteGroups {
        let mut groups = Vec::new();
        for cat in Category::ALL {
            if self.category.is_some_and(|c| c != cat) {
                continue;
            }
            let mut entries: Vec<(String, Building)> = BUILDING_DEFS
                .iter()
                .filter(|(_, b)| b.category == cat)
                .filter(|(id, b)| self.matches(id, b))
                .map(|(id, b)| (id.clone(), b.clone()))
                .collect();
            if entries.is_empty() {
                continue;
            }
            sort_entries(&mut entries, self.sort);
            groups.push((cat, entries));
        }
        groups
    }
}

fn sort_entries(entries: &mut [(String, Building)], sort: PaletteSort) {
    match sort {
        PaletteSort::Id => entries.sort_by(|a, b| a.0.cmp(&b.0)),
        PaletteSort::Size => {
            entries.sort_by(|a, b| size_key(&a.1).cmp(&size_key(&b.1)).then(a.0.cmp(&b.0)));
        }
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
        assert!(filter.matches("House", b));
        assert!(!filter.matches("Wall", b));
    }

    #[test]
    fn empty_query_matches_everything() {
        let filter = PaletteFilter::default();
        let b = BUILDING_DEFS.values().next().expect("defs");
        assert!(filter.matches("anything", b));
    }

    #[test]
    fn category_filter_restricts_matches() {
        let filter = PaletteFilter {
            category: Some(Category::Defenses),
            ..Default::default()
        };
        let b = BUILDING_DEFS.values().next().expect("defs");
        let expected = b.category == Category::Defenses;
        assert_eq!(filter.matches("x", b), expected);
    }

    #[test]
    fn groups_follow_declaration_order_and_skip_empty() {
        let filter = PaletteFilter::default();
        let groups = filter.group_entries();
        let cats: Vec<Category> = groups.iter().map(|(c, _)| *c).collect();
        let mut expected: Vec<Category> = Category::ALL.to_vec();
        expected.retain(|c| BUILDING_DEFS.values().any(|b| b.category == *c));
        assert_eq!(cats, expected);
        for (_, entries) in &groups {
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
            let ids: Vec<&str> = entries.iter().map(|(id, _)| id.as_str()).collect();
            let mut sorted = ids.clone();
            sorted.sort_unstable();
            assert_eq!(ids, sorted);
        }
    }

    #[test]
    fn sort_by_id_sorts_out_of_order_entries() {
        let b = BUILDING_DEFS.values().next().expect("defs").clone();
        let mut entries = vec![
            ("zebra".to_owned(), b.clone()),
            ("apple".to_owned(), b.clone()),
            ("mango".to_owned(), b.clone()),
        ];
        sort_entries(&mut entries, PaletteSort::Id);
        let ids: Vec<&str> = entries.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["apple", "mango", "zebra"]);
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
        for (_, entries) in &groups {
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
        assert_eq!(groups[0].0, Category::Defenses);
    }
}
