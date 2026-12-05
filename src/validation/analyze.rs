use std::collections::{BTreeMap, BTreeSet, HashMap};

use itertools::Itertools as _;

use crate::buildings::parse::BUILDING_DEFS;
use crate::buildings::types::Building;
use crate::placement::layout::Layout;
use crate::placement::types::InstanceId;
use crate::validation::{Issue, IssueKind};

pub(crate) fn identifiers_of(layout: &Layout) -> BTreeSet<String> {
    layout
        .iter()
        .map(|(_, b)| b.building_identifier.clone())
        .collect()
}

pub(crate) fn defs_of(layout: &Layout) -> HashMap<&str, &Building> {
    let mut defs = HashMap::new();
    let building_defs = &*BUILDING_DEFS;
    for (_, b) in layout {
        if let Some(def) = building_defs.get(&b.building_identifier) {
            defs.entry(b.building_identifier.as_str()).or_insert(def);
        }
    }
    defs
}

struct Collected<'a> {
    issues: BTreeSet<Issue>,
    total: u32,
    total_cells: u32,
    total_work: u32,
    total_gold_relocate: u32,
    total_builders: u32,
    total_workers: u32,
    by_category: BTreeMap<crate::buildings::types::Category, u32>,
    materials: BTreeMap<String, u32>,
    materials_after_construction: BTreeMap<String, u32>,
    max_counts: HashMap<&'a str, Vec<InstanceId>>,
}

fn collect_buildings<'a>(layout: &'a Layout, defs: &HashMap<&'a str, &Building>) -> Collected<'a> {
    let mut collected = Collected {
        issues: BTreeSet::new(),
        total: 0,
        total_cells: 0,
        total_work: 0,
        total_gold_relocate: 0,
        total_builders: 0,
        total_workers: 0,
        by_category: BTreeMap::new(),
        materials: BTreeMap::new(),
        materials_after_construction: BTreeMap::new(),
        max_counts: HashMap::new(),
    };

    for (id, b) in layout {
        let Some(def) = defs.get(b.building_identifier.as_str()) else {
            collected.issues.insert(Issue {
                kind: IssueKind::UnknownBuilding,
                instance_id: id,
                detail: b.building_identifier.clone(),
            });
            continue;
        };
        let dims = b.rotation.dimensions(def.grid);
        let entry = collected.by_category.entry(def.category).or_insert(0);
        *entry = entry.saturating_add(1);
        collected.total = collected.total.saturating_add(1);
        collected.total_cells = collected
            .total_cells
            .saturating_add(dims.width.get().saturating_mul(dims.height.get()));
        collected.total_work = collected
            .total_work
            .saturating_add(def.work_required_to_construct);
        collected.total_gold_relocate = collected
            .total_gold_relocate
            .saturating_add(def.gold_required_to_relocate);
        collected.total_builders = collected.total_builders.saturating_add(def.max_builders);
        collected.total_workers = collected.total_workers.saturating_add(def.max_workers);
        for (item, qty) in &def.materials {
            let entry = collected.materials.entry(item.clone()).or_insert(0);
            *entry = entry.saturating_add(*qty);
        }
        for (item, qty) in &def.materials_after_construction {
            let entry = collected
                .materials_after_construction
                .entry(item.clone())
                .or_insert(0);
            *entry = entry.saturating_add(*qty);
        }
        if def.enforce_max_allowed {
            collected
                .max_counts
                .entry(b.building_identifier.as_str())
                .or_default()
                .push(id);
        }
    }
    collected
}

fn count_prerequisites(
    layout: &Layout,
    identifiers: &BTreeSet<String>,
    defs: &HashMap<&str, &Building>,
    issues: &mut BTreeSet<Issue>,
) {
    let building_defs = &*BUILDING_DEFS;
    for (id, b) in layout {
        let Some(def) = defs.get(b.building_identifier.as_str()) else {
            continue;
        };
        for prereq in &def.prerequisites {
            // Skip prereqs with no known building identifiers (e.g. Tech_NNN entries).
            let has_known = prereq
                .alternatives
                .iter()
                .any(|alt| building_defs.get(alt).is_some());
            if !has_known {
                continue;
            }
            if !prereq.is_satisfied(identifiers) {
                issues.insert(Issue {
                    kind: IssueKind::WithoutPrerequisite,
                    instance_id: id,
                    detail: format!("requires {prereq}"),
                });
            }
        }
    }
}

fn build_max_counts(
    layout: &Layout,
    defs: &HashMap<&str, &Building>,
    max_counts: &HashMap<&str, Vec<InstanceId>>,
    issues: &mut BTreeSet<Issue>,
) {
    for (identifier, ids) in max_counts.iter().sorted_by_key(|(k, _)| *k) {
        let Some(def) = defs.get(identifier) else {
            continue;
        };
        let max = def.max_allowed;
        // Sort by position (not instance id) so the flagged set does not depend
        // on creation order; overflow instances are the tail.
        let ids: Vec<InstanceId> = ids
            .iter()
            .filter_map(|id| layout.get(*id).map(|b| (*id, (b.pos.y, b.pos.x))))
            .sorted_by_key(|(id, (y, x))| (*y, *x, *id))
            .map(|(id, _)| id)
            .collect();
        for instance_id in ids.into_iter().skip(max as usize) {
            issues.insert(Issue {
                kind: IssueKind::ExceedsMax,
                instance_id,
                detail: format!("{identifier} (max {max})"),
            });
        }
    }
}

pub(crate) fn analyze_layout(
    layout: &Layout,
    identifiers: &BTreeSet<String>,
    defs: &HashMap<&str, &Building>,
) -> (BTreeSet<Issue>, crate::frame_cache::Stats) {
    let mut collected = collect_buildings(layout, defs);
    count_prerequisites(layout, identifiers, defs, &mut collected.issues);
    build_max_counts(layout, defs, &collected.max_counts, &mut collected.issues);

    let stats = crate::frame_cache::Stats {
        total: collected.total,
        total_cells: collected.total_cells,
        by_category: collected.by_category,
        total_work: collected.total_work,
        total_gold_relocate: collected.total_gold_relocate,
        total_builders: collected.total_builders,
        total_workers: collected.total_workers,
        materials: collected.materials,
        materials_after_construction: collected.materials_after_construction,
    };
    (collected.issues, stats)
}

#[cfg(test)]
pub(crate) fn validate_layout(layout: &Layout) -> BTreeSet<Issue> {
    // Test-only helper, not a hot path: recomputing identifiers_of/defs_of
    // per call is cheaper than threading cached sets through the test API.
    let identifiers = identifiers_of(layout);
    let defs = defs_of(layout);
    let (mut issues, _) = analyze_layout(layout, &identifiers, &defs);
    issues.extend(crate::validation::overlap::overlap_issues(layout));
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buildings::parse::building_def;
    use crate::placement::types::{PlacedBuilding, Rotation, TilePos};
    use std::assert_matches;

    fn add(layout: &mut Layout, identifier: &str, x: i32, y: i32) -> InstanceId {
        layout
            .add(identifier, TilePos { x, y }, Rotation::Zero)
            .expect("add should succeed")
    }

    fn force_add(layout: &mut Layout, identifier: &str, x: i32, y: i32) -> InstanceId {
        layout.insert_unchecked(PlacedBuilding {
            building_identifier: identifier.to_owned(),
            pos: TilePos { x, y },
            rotation: Rotation::Zero,
        })
    }

    #[test]
    fn empty_layout_has_no_issues() {
        let layout = Layout::default();
        assert_eq!(validate_layout(&layout), BTreeSet::new());
    }

    #[test]
    fn overlap_detected() {
        let mut layout = Layout::default();
        add(&mut layout, "Academy", 0, 0);
        let id = force_add(&mut layout, "School", 1, 0);
        let issues = validate_layout(&layout);
        let overlaps: Vec<_> = issues
            .iter()
            .filter(|i| i.kind == IssueKind::Overlap && i.instance_id == id)
            .collect();
        assert_eq!(overlaps.len(), 1);
    }

    #[test]
    fn missing_prerequisite_detected() {
        let mut layout = Layout::default();
        // School requires TownCenter_Tier2 (not placed).
        let id = add(&mut layout, "School", 0, 0);
        let issues = validate_layout(&layout);
        let missing: Vec<_> = issues
            .iter()
            .filter(|i| i.kind == IssueKind::WithoutPrerequisite && i.instance_id == id)
            .collect();
        assert_eq!(missing.len(), 1);
        assert!(missing[0].detail.contains("TownCenter_Tier2"));
    }

    #[test]
    fn satisfied_prerequisites_produce_no_issue() {
        let mut layout = Layout::default();
        add(&mut layout, "TownCenter_Tier2", 0, 0);
        let id = add(&mut layout, "School", 20, 0);
        let issues = validate_layout(&layout);
        assert!(!issues.iter().any(|i| i.instance_id == id));
    }

    #[test]
    fn or_prerequisite_satisfied_by_either() {
        let mut layout = Layout::default();
        // Cheesemaker requires (Barn|GoatBarn) AND Tech_085. Barn exists in the dump;
        // GoatBarn and Tech_085 do not, so only the Barn alternative is checkable
        // and Tech_085 is skipped entirely.
        add(&mut layout, "Barn", 0, 0);
        let id = add(&mut layout, "Cheesemaker", 60, 0);
        let issues = validate_layout(&layout);
        assert!(!issues.iter().any(|i| i.instance_id == id));
    }

    #[test]
    fn unknown_prerequisite_alternatives_are_skipped() {
        let mut layout = Layout::default();
        // BookBinder's only prerequisite, Tech_090, is absent from the dump: no issue.
        let id = add(&mut layout, "BookBinder", 0, 0);
        let issues = validate_layout(&layout);
        assert!(!issues.iter().any(|i| i.instance_id == id));
    }

    #[test]
    fn or_prerequisite_unsatisfied_when_barn_and_goat_barn_absent() {
        // GoatBarn is also absent from the dump; Barn alone is the only known alternative.
        let mut layout = Layout::default();
        let id = add(&mut layout, "Cheesemaker", 60, 0);
        let issues = validate_layout(&layout);
        let missing: Vec<_> = issues
            .iter()
            .filter(|i| i.kind == IssueKind::WithoutPrerequisite && i.instance_id == id)
            .collect();
        assert_eq!(missing.len(), 1);
        assert!(missing[0].detail.contains("Barn"));
    }

    #[test]
    fn enforced_max_exceeded_detected() {
        let mut layout = Layout::default();
        add(&mut layout, "TownCenter", 0, 0);
        // Force a second TownCenter bypassing can_place (occupied cells differ? just force).
        force_add(&mut layout, "TownCenter", 100, 0);
        let issues = validate_layout(&layout);
        let over: Vec<_> = issues
            .iter()
            .filter(|i| i.kind == IssueKind::ExceedsMax)
            .collect();
        assert_eq!(over.len(), 1);
    }

    #[test]
    fn unknown_building_detected() {
        let mut layout = Layout::default();
        force_add(&mut layout, "NoSuchBuilding", 0, 0);
        let issues = validate_layout(&layout);
        assert!(issues.iter().any(|i| i.kind == IssueKind::UnknownBuilding));
    }

    #[test]
    fn overlap_issue_lists_all_colliding_cells() {
        let mut layout = Layout::default();
        add(&mut layout, "Academy", 0, 0);
        let id = force_add(&mut layout, "School", 4, 0);
        let issues = validate_layout(&layout);
        let overlaps: Vec<_> = issues
            .iter()
            .filter(|i| i.kind == IssueKind::Overlap && i.instance_id == id)
            .collect();
        assert_eq!(overlaps.len(), 1);
        assert!(overlaps[0].detail.contains("(4, 0)"));
        assert!(overlaps[0].detail.contains("(4, 1)"));
        assert!(overlaps[0].detail.contains("(4, 2)"));
    }

    #[test]
    fn exceeds_max_flagged_positions_independent_of_creation_order() {
        let mut layout_a = Layout::default();
        add(&mut layout_a, "TownCenter", 0, 0);
        force_add(&mut layout_a, "TownCenter", 100, 0);

        let mut layout_b = Layout::default();
        force_add(&mut layout_b, "TownCenter", 100, 0);
        force_add(&mut layout_b, "TownCenter", 0, 0);

        let flagged = |l: &Layout| {
            let mut v: Vec<TilePos> = validate_layout(l)
                .into_iter()
                .filter(|i| i.kind == IssueKind::ExceedsMax)
                .map(|i| l.get(i.instance_id).expect("flagged building").pos)
                .collect();
            v.sort_by_key(|p| (p.y, p.x));
            v
        };
        assert_eq!(flagged(&layout_a), flagged(&layout_b));
        assert_eq!(flagged(&layout_a), vec![TilePos { x: 100, y: 0 }]);
    }

    #[test]
    fn wrapper_matches_analyze_layout() {
        let mut layout = Layout::default();
        add(&mut layout, "Academy", 0, 0);
        add(&mut layout, "School", 20, 0);
        let identifiers = identifiers_of(&layout);
        let defs = defs_of(&layout);
        let (mut issues, _) = analyze_layout(&layout, &identifiers, &defs);
        issues.extend(crate::validation::overlap::overlap_issues(&layout));
        assert_eq!(validate_layout(&layout), issues);
    }

    #[test]
    fn defs_used_in_tests_exist() {
        assert_matches!(building_def("Academy"), Some(_));
        assert_matches!(building_def("School"), Some(_));
        assert_matches!(building_def("TownCenter_Tier2"), Some(_));
        assert_matches!(building_def("Barn"), Some(_));
        assert_matches!(building_def("Cheesemaker"), Some(_));
        assert_matches!(building_def("TownCenter"), Some(_));
    }

    fn fake_building(grid: crate::buildings::types::Rect, work: u32) -> Building {
        use crate::buildings::types::{
            BuildGroup, BuildsiteClearingMode, Category, PlaceableGridType,
        };
        Building {
            enforce_max_allowed: false,
            max_allowed: 0,
            weight_to_catch_fire: 0,
            placeable_grid_type: PlaceableGridType::None,
            default_builders: 0,
            max_builders: 0,
            work_required_to_construct: work,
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
            grid,
            prerequisites: BTreeSet::new(),
            materials: BTreeMap::new(),
            materials_after_construction: BTreeMap::new(),
            lower_tier_identifiers: BTreeSet::new(),
        }
    }

    #[test]
    fn analyze_layout_saturates_on_overflow() {
        let grid = crate::buildings::types::Rect {
            width: std::num::NonZeroU32::new(u32::MAX).expect("nonzero"),
            height: std::num::NonZeroU32::new(u32::MAX).expect("nonzero"),
        };
        let def = fake_building(grid, u32::MAX);
        let mut layout = Layout::default();
        force_add(&mut layout, "Fake", 0, 0);
        force_add(&mut layout, "Fake", 1, 0);
        let identifiers = identifiers_of(&layout);
        let mut defs = HashMap::new();
        defs.insert("Fake", &def);
        let (_, stats) = analyze_layout(&layout, &identifiers, &defs);
        assert_eq!(stats.total_cells, u32::MAX);
        assert_eq!(stats.total_work, u32::MAX);
    }
}
