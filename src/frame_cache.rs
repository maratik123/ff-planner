use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};

use crate::buildings::{BUILDING_DEFS, Category};
use crate::placement::Layout;
use crate::validation::{Issue, validate_layout};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    pub total: u32,
    pub total_cells: u32,
    pub by_category: Vec<(Category, u32)>,
}

#[derive(Debug, Clone, Default)]
pub struct FrameCache {
    hash: Option<u64>,
    issues: Vec<Issue>,
    stats: Stats,
}

/// Cache key for a layout. This is not a correctness check: a u64 hash can
/// collide, in which case the cache would serve stale results. That is
/// acceptable here because the cache is only a performance hint — any change
/// to the layout that matters (added/removed/moved buildings) changes the
/// hash with overwhelming probability, and a collision would only make the
/// cache stale, never incorrect-by-design. A salt and the full content
/// (order, ids, positions, rotations) are hashed to make accidental
/// collisions unlikely.
fn hash_layout(layout: &Layout) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    let mut hasher = DefaultHasher::new();
    0x9e37_79b9_7f4a_7c15u64.hash(&mut hasher); // salt
    layout.len().hash(&mut hasher);
    for (id, b) in layout.iter() {
        id.hash(&mut hasher);
        b.building_identifier.hash(&mut hasher);
        b.pos.hash(&mut hasher);
        b.rotation.hash(&mut hasher);
    }
    hasher.finish()
}

fn compute_stats(layout: &Layout) -> Stats {
    let mut by_category: std::collections::HashMap<Category, u32> =
        std::collections::HashMap::new();
    let mut total_cells = 0u32;
    let mut total = 0u32;
    let building_defs: &HashMap<_, _> = &BUILDING_DEFS;
    for (_, b) in layout.iter() {
        if let Some(def) = building_defs.get(&b.building_identifier) {
            let dims = b.rotation.dimensions(def.grid);
            *by_category.entry(def.category).or_insert(0) += 1;
            total += 1;
            total_cells += dims.width.get() * dims.height.get();
        }
    }
    let mut cat_list: Vec<(Category, u32)> = by_category.into_iter().collect();
    cat_list.sort_by_key(|(c, _)| *c);
    Stats {
        total,
        total_cells,
        by_category: cat_list,
    }
}

impl FrameCache {
    pub fn ensure(&mut self, layout: &Layout) {
        let hash = hash_layout(layout);
        if self.hash == Some(hash) {
            return;
        }
        self.hash = Some(hash);
        self.issues = validate_layout(layout);
        self.stats = compute_stats(layout);
    }

    pub fn issues(&self) -> &[Issue] {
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
        assert_eq!(stats.by_category, vec![(Category::AmenitiesAndServices, 1)]);
    }

    #[test]
    fn issues_match_validate() {
        let layout = layout_with_academy();
        let mut cache = FrameCache::default();
        cache.ensure(&layout);
        assert_eq!(cache.issues(), validate_layout(&layout).as_slice());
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
    fn hash_distinguishes_different_layouts() {
        let mut a = layout_with_academy();
        let mut b = layout_with_academy();
        assert_eq!(hash_layout(&a), hash_layout(&b));
        a.add("School", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add valid");
        assert_ne!(hash_layout(&a), hash_layout(&b));
        b.add("School", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add valid");
        assert_eq!(hash_layout(&a), hash_layout(&b));
        // Same content, different insertion order: conservative (different hash).
        let mut c = Layout::default();
        c.add("School", TilePos { x: 10, y: 10 }, Rotation::Zero)
            .expect("add valid");
        c.add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add valid");
        assert_ne!(hash_layout(&a), hash_layout(&c));
    }

    #[test]
    fn cache_is_reused_when_layout_unchanged() {
        let layout = layout_with_academy();
        let mut cache = FrameCache::default();
        cache.ensure(&layout);
        let issues_ptr = cache.issues().as_ptr();
        cache.ensure(&layout);
        assert_eq!(cache.issues().as_ptr(), issues_ptr);
    }
}
