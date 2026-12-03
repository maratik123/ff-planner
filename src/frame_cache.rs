use crate::buildings::Category;
use crate::placement::Layout;
use crate::validation::{Issue, defs_of, identifiers_of, validate_layout_with};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    pub total: u32,
    pub total_cells: u32,
    pub by_category: BTreeMap<Category, u32>,
    pub total_work: u32,
    pub total_gold_relocate: u32,
    pub total_builders: u32,
    pub total_workers: u32,
    pub materials: BTreeMap<String, u32>,
    pub materials_after_construction: BTreeMap<String, u32>,
}

#[derive(Debug, Clone, Default)]
pub struct FrameCache {
    layout: Layout,
    issues: BTreeSet<Issue>,
    stats: Stats,
}

fn sum_materials(
    layout: &Layout,
    defs: &HashMap<&str, &crate::buildings::Building>,
    pick: fn(&crate::buildings::Building) -> &BTreeMap<String, u32>,
) -> BTreeMap<String, u32> {
    let mut totals: BTreeMap<String, u32> = BTreeMap::new();
    for (_, b) in layout.iter() {
        if let Some(def) = defs.get(b.building_identifier.as_str()) {
            for (item, qty) in pick(def) {
                *totals.entry(item.clone()).or_insert(0) += qty;
            }
        }
    }
    totals
}

fn compute_stats(layout: &Layout, defs: &HashMap<&str, &crate::buildings::Building>) -> Stats {
    let mut by_category: BTreeMap<Category, u32> = BTreeMap::new();
    let mut total_cells = 0u32;
    let mut total = 0u32;
    let mut total_work = 0u32;
    let mut total_gold_relocate = 0u32;
    let mut total_builders = 0u32;
    let mut total_workers = 0u32;
    for (_, b) in layout.iter() {
        if let Some(def) = defs.get(b.building_identifier.as_str()) {
            let dims = b.rotation.dimensions(def.grid);
            *by_category.entry(def.category).or_insert(0) += 1;
            total += 1;
            total_cells += dims.width.get() * dims.height.get();
            total_work += def.work_required_to_construct;
            total_gold_relocate += def.gold_required_to_relocate;
            total_builders += def.max_builders;
            total_workers += def.max_workers;
        }
    }
    Stats {
        total,
        total_cells,
        by_category,
        total_work,
        total_gold_relocate,
        total_builders,
        total_workers,
        materials: sum_materials(layout, defs, |d| &d.materials),
        materials_after_construction: sum_materials(layout, defs, |d| {
            &d.materials_after_construction
        }),
    }
}

impl FrameCache {
    pub fn ensure(&mut self, layout: &Layout) {
        if self.layout == *layout {
            return;
        }
        self.layout = layout.clone();
        let identifiers = identifiers_of(layout);
        let defs = defs_of(layout);
        self.issues = validate_layout_with(layout, &identifiers, &defs);
        self.stats = compute_stats(layout, &defs);
    }

    pub fn issues(&self) -> &BTreeSet<Issue> {
        &self.issues
    }

    pub fn stats(&self) -> &Stats {
        &self.stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::{Rotation, TilePos};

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
        let identifiers = identifiers_of(&layout);
        let defs = defs_of(&layout);
        assert_eq!(
            cache.issues(),
            &validate_layout_with(&layout, &identifiers, &defs)
        );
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
