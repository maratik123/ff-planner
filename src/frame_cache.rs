use crate::buildings::types::Category;
use crate::placement::layout::Layout;
use crate::placement::layout_version::LayoutVersion;
use crate::validation::Issue;
use crate::validation::analyze::{analyze_layout, defs_of, identifiers_of};
use crate::validation::overlap::overlap_issues;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Stats {
    pub(crate) total: u32,
    pub(crate) total_cells: u32,
    pub(crate) by_category: BTreeMap<Category, u32>,
    pub(crate) total_work: u32,
    pub(crate) total_gold_relocate: u32,
    pub(crate) total_builders: u32,
    pub(crate) total_workers: u32,
    pub(crate) materials: BTreeMap<String, u32>,
    pub(crate) materials_after_construction: BTreeMap<String, u32>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct FrameCache {
    version: Option<LayoutVersion>,
    issues: BTreeSet<Issue>,
    stats: Stats,
}

impl FrameCache {
    pub(crate) fn ensure(&mut self, layout: &Layout) {
        let version = layout.version();
        if self.version == Some(version) {
            return;
        }
        self.version = Some(version);
        let identifiers = identifiers_of(layout);
        let defs = defs_of(layout);
        let (mut issues, stats) = analyze_layout(layout, &identifiers, &defs);
        issues.extend(overlap_issues(layout));
        self.issues = issues;
        self.stats = stats;
    }

    pub(crate) fn issues(&self) -> &BTreeSet<Issue> {
        debug_assert!(
            self.version.is_some(),
            "FrameCache::issues called before ensure"
        );
        &self.issues
    }

    pub(crate) fn stats(&self) -> &Stats {
        debug_assert!(
            self.version.is_some(),
            "FrameCache::stats called before ensure"
        );
        &self.stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::types::{Rotation, TilePos};
    use crate::validation::analyze::validate_layout;

    fn layout_with_academy() -> Layout {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        layout
    }

    #[test]
    fn stats_matches_layout_content() {
        let layout = layout_with_academy();
        let mut cache = FrameCache::default();
        cache.ensure(&layout);
        let stats = cache.stats();
        assert_eq!(stats.total, 1);
        assert_eq!(stats.total_cells, 20);
        assert_eq!(
            stats.by_category,
            BTreeMap::from([(Category::AmenitiesAndServices, 1)])
        );
    }

    #[test]
    fn issues_match_validate() {
        let layout = layout_with_academy();
        let mut cache = FrameCache::default();
        cache.ensure(&layout);
        assert_eq!(cache.issues(), &validate_layout(&layout));
    }

    #[test]
    fn cache_invalidates_on_layout_change() {
        let mut layout = layout_with_academy();
        let mut cache = FrameCache::default();
        cache.ensure(&layout);
        let before = cache.stats().clone();
        layout
            .add("Academy", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add valid");
        cache.ensure(&layout);
        assert_eq!(cache.stats().total, 2);
        assert_ne!(cache.stats(), &before);
    }

    #[test]
    fn layout_equality_distinguishes_different_layouts() {
        let mut a = layout_with_academy();
        let mut b = layout_with_academy();
        assert_eq!(a, b);
        a.add("School", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add valid");
        assert_ne!(a, b);
        b.add("School", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add valid");
        assert_eq!(a, b);
        // Same content, different insertion order.
        let mut c = Layout::default();
        c.add("School", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add valid");
        c.add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        assert_eq!(a, c);
    }

    #[test]
    fn stats_aggregates_work_gold_builders_workers_and_materials() {
        let layout = layout_with_academy();
        let mut cache = FrameCache::default();
        cache.ensure(&layout);
        let stats = cache.stats();
        assert_eq!(stats.total_work, 100);
        assert_eq!(stats.total_gold_relocate, 0);
        assert_eq!(stats.total_builders, 6);
        assert_eq!(stats.total_workers, 6);
        assert_eq!(
            stats.materials,
            BTreeMap::from([
                ("ItemGoldIngot".to_owned(), 500),
                ("ItemPlanks".to_owned(), 50),
                ("ItemStone".to_owned(), 120),
            ])
        );
        assert_eq!(stats.materials_after_construction, BTreeMap::new());
    }

    #[test]
    #[should_panic(expected = "FrameCache::issues called before ensure")]
    fn issues_panics_when_not_ensured() {
        let cache = FrameCache::default();
        cache.issues();
    }

    #[test]
    fn cache_is_reused_when_layout_unchanged() {
        let layout = layout_with_academy();
        let mut cache = FrameCache::default();
        cache.ensure(&layout);
        let issues_ptr1 = std::ptr::from_ref(cache.issues());
        cache.ensure(&layout);
        let issues_ptr2 = std::ptr::from_ref(cache.issues());
        assert_eq!(issues_ptr1, issues_ptr2);
    }
}

#[cfg(test)]
mod staleness_tests {
    use super::*;
    use crate::placement::types::{Rotation, TilePos};

    #[test]
    fn stats_are_stale_until_ensure_is_called() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let mut cache = FrameCache::default();
        cache.ensure(&layout);
        assert_eq!(cache.stats().total, 1);
        layout
            .add("Academy", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add valid");
        // Stale until ensure: still reports the pre-mutation snapshot.
        assert_eq!(cache.stats().total, 1);
        cache.ensure(&layout);
        assert_eq!(cache.stats().total, 2);
    }

    #[test]
    fn issues_refresh_after_mutation_and_ensure() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let mut cache = FrameCache::default();
        cache.ensure(&layout);
        let before = cache.issues().clone();
        layout.insert_unchecked(crate::placement::types::PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        });
        cache.ensure(&layout);
        assert!(cache.issues().len() > before.len());
        assert!(!cache.issues().is_empty());
    }

    #[test]
    #[should_panic(expected = "FrameCache::stats called before ensure")]
    fn stats_panics_when_not_ensured() {
        let cache = FrameCache::default();
        cache.stats();
    }

    #[test]
    fn reset_via_default_clears_cached_state() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        let mut cache = FrameCache::default();
        cache.ensure(&layout);
        let cache = FrameCache::default();
        assert!(cache.version.is_none());
        assert!(cache.issues.is_empty());
        assert_eq!(cache.stats.total, 0);
    }
}

#[cfg(test)]
mod invalidation_tests {
    use super::*;
    use crate::placement::types::{Rotation, TilePos};
    use crate::validation::analyze::validate_layout;

    #[test]
    fn cache_reused_for_clone_of_same_instance() {
        let mut a = Layout::default();
        a.add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        a.add("School", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add");
        let b = a.clone();
        let mut cache = FrameCache::default();
        cache.ensure(&a);
        let ptr1 = std::ptr::from_ref(cache.issues());
        cache.ensure(&b);
        let ptr2 = std::ptr::from_ref(cache.issues());
        assert_eq!(ptr1, ptr2);
    }

    #[test]
    fn cache_recomputes_for_different_instances() {
        let mut a = Layout::default();
        a.add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let mut b = Layout::default();
        b.add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let mut cache = FrameCache::default();
        cache.ensure(&a);
        cache.ensure(&b);
        assert_eq!(cache.stats().total, 1);
        assert_eq!(cache.issues(), &validate_layout(&b));
    }

    #[test]
    fn cache_invalidates_when_content_changes() {
        let mut layout = Layout::default();
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let mut cache = FrameCache::default();
        cache.ensure(&layout);
        let before = cache.stats().clone();
        layout
            .add("School", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add");
        cache.ensure(&layout);
        assert_eq!(cache.stats().total, 2);
        assert_ne!(cache.stats(), &before);
    }
}
