use crate::buildings::types::Category;
use crate::placement::layout::Layout;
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

fn layout_hash(layout: &Layout) -> u128 {
    // Order-independent 128-bit FNV-1a over per-building hashes: O(n), no sort.
    // Two independent 64-bit lanes with different seeds make collisions
    // astronomically unlikely (~2^-128) without storing the layout.
    let mut h1 = 0xcbf29ce484222325u64;
    let mut h2 = 0x9e3779b97f4a7c15u64;
    for (_, b) in layout {
        let mut bh1 = 0xcbf29ce484222325u64;
        let mut bh2 = 0x9e3779b97f4a7c15u64;
        let mut mix = |byte: u8| {
            bh1 = (bh1 ^ u64::from(byte)).wrapping_mul(0x100000001b3);
            bh2 = (bh2 ^ u64::from(byte)).wrapping_mul(0x100000001b3 ^ 0x9e3779b97f4a7c15);
        };
        for byte in b.building_identifier.as_bytes() {
            mix(*byte);
        }
        for val in [b.pos.x, b.pos.y] {
            for byte in val.to_le_bytes() {
                mix(byte);
            }
        }
        for byte in (b.rotation as u8).to_le_bytes() {
            mix(byte);
        }
        h1 = h1.wrapping_add(bh1);
        h2 = h2.wrapping_add(bh2);
    }
    (u128::from(h1) << 64) | u128::from(h2) ^ u128::from(layout.len() as u64)
}

#[derive(Debug, Clone, Default)]
pub(crate) struct FrameCache {
    hash: u128,
    issues: BTreeSet<Issue>,
    stats: Stats,
}

impl FrameCache {
    pub(crate) fn ensure(&mut self, layout: &Layout) {
        let hash = layout_hash(layout);
        if self.hash == hash && self.hash != 0 {
            return;
        }
        self.hash = hash;
        let identifiers = identifiers_of(layout);
        let defs = defs_of(layout);
        let (mut issues, stats) = analyze_layout(layout, &identifiers, &defs);
        issues.extend(overlap_issues(layout));
        self.issues = issues;
        self.stats = stats;
    }

    pub(crate) fn issues(&self) -> &BTreeSet<Issue> {
        &self.issues
    }

    pub(crate) fn stats(&self) -> &Stats {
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
mod invalidation_tests {
    use super::*;
    use crate::placement::types::{Rotation, TilePos};

    #[test]
    fn cache_reused_for_same_content_different_insertion_order() {
        let mut a = Layout::default();
        a.add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        a.add("School", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add");
        let mut b = Layout::default();
        b.add("School", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add");
        b.add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let mut cache = FrameCache::default();
        cache.ensure(&a);
        let ptr1 = std::ptr::from_ref(cache.issues());
        cache.ensure(&b);
        let ptr2 = std::ptr::from_ref(cache.issues());
        assert_eq!(ptr1, ptr2);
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
