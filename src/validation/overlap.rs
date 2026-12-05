use std::collections::{BTreeMap, BTreeSet, HashMap};

use itertools::Itertools as _;

use crate::buildings::parse::BUILDING_DEFS;
use crate::placement::layout::Layout;
use crate::placement::types::{InstanceId, TilePos};
use crate::spatial::torus::torus_cells;
use crate::validation::{Issue, IssueKind};

fn overlap_issue(
    layout: &Layout,
    id: InstanceId,
    other: InstanceId,
    cells: &BTreeSet<TilePos>,
) -> Issue {
    let cell_list = cells
        .iter()
        .map(|c| format!("({}, {})", c.x, c.y))
        .join(", ");
    let other_desc = layout
        .get(other)
        .map(|b| format!("{} at ({}, {})", b.building_identifier, b.pos.x, b.pos.y))
        .unwrap_or_else(|| "unknown".to_owned());
    Issue {
        kind: IssueKind::Overlap,
        instance_id: id,
        detail: format!("cells {cell_list} also used by {other_desc}"),
    }
}

pub(crate) fn overlap_issues(layout: &Layout) -> BTreeSet<Issue> {
    let building_defs = &*BUILDING_DEFS;
    let mut cells_by_id: BTreeMap<InstanceId, BTreeSet<TilePos>> = BTreeMap::new();
    for (id, b) in layout {
        let Some(def) = building_defs.get(&b.building_identifier) else {
            continue;
        };
        let dims = b.rotation.dimensions(def.grid);
        cells_by_id.insert(id, torus_cells(b.pos, dims));
    }

    // One pass over occupied cells to find every (id, other) pair sharing a cell.
    let mut occupants: HashMap<TilePos, Vec<InstanceId>> = HashMap::new();
    for (id, cells) in &cells_by_id {
        for c in cells {
            occupants.entry(*c).or_default().push(*id);
        }
    }

    let mut issues = BTreeSet::new();
    for (id, cells) in &cells_by_id {
        let b = layout.get(*id).expect("building tracked by cells map");
        let def = building_defs
            .get(&b.building_identifier)
            .expect("building def present");
        let dims = b.rotation.dimensions(def.grid);
        let nominal = dims.width.get() as u64 * dims.height.get() as u64;
        if (cells.len() as u64) < nominal {
            let cell_list = cells
                .iter()
                .map(|c| format!("({}, {})", c.x, c.y))
                .join(", ");
            issues.insert(Issue {
                kind: IssueKind::Overlap,
                instance_id: *id,
                detail: format!("cells {cell_list} overlap itself"),
            });
        }

        let mut shared_per_other: BTreeMap<InstanceId, BTreeSet<TilePos>> = BTreeMap::new();
        for c in cells {
            if let Some(ids) = occupants.get(c) {
                for other in ids {
                    if *other == *id {
                        continue;
                    }
                    shared_per_other.entry(*other).or_default().insert(*c);
                }
            }
        }
        for (other_id, shared) in shared_per_other {
            issues.insert(overlap_issue(layout, *id, other_id, &shared));
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buildings::parse::building_def;
    use crate::placement::types::{PlacedBuilding, Rotation};
    use crate::spatial::torus::torus_cells;
    use std::collections::BTreeMap;

    fn overlap_issues_reference(layout: &Layout) -> BTreeSet<Issue> {
        let mut cells_by_id: BTreeMap<InstanceId, BTreeSet<TilePos>> = BTreeMap::new();
        for (id, b) in layout {
            let Some(def) = building_def(&b.building_identifier) else {
                continue;
            };
            let dims = b.rotation.dimensions(def.grid);
            cells_by_id.insert(id, torus_cells(b.pos, dims));
        }
        let mut issues = BTreeSet::new();
        for (id, cells) in &cells_by_id {
            for (other_id, other_cells) in &cells_by_id {
                if other_id == id {
                    continue;
                }
                let shared: BTreeSet<TilePos> = cells.intersection(other_cells).copied().collect();
                if !shared.is_empty() {
                    issues.insert(overlap_issue(layout, *id, *other_id, &shared));
                }
            }
        }
        issues
    }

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
    fn overlap_issues_match_reference_on_simple_overlap() {
        let mut layout = Layout::default();
        add(&mut layout, "Academy", 0, 0);
        force_add(&mut layout, "School", 1, 0);
        add(&mut layout, "Barn", 50, 50);
        let new = overlap_issues(&layout);
        let reference = overlap_issues_reference(&layout);
        assert_eq!(new, reference);
    }

    #[test]
    fn overlap_issues_reports_all_pairs_with_shared_cell() {
        let mut layout = Layout::default();
        force_add(&mut layout, "Academy", 0, 0);
        force_add(&mut layout, "School", 1, 0);
        force_add(&mut layout, "Barn", 2, 0);
        let new = overlap_issues(&layout);
        let reference = overlap_issues_reference(&layout);
        assert_eq!(new, reference);
        // Every reported pair in `new` must be a genuine pair of overlapping buildings.
        for issue in &new {
            let id = issue.instance_id;
            let b = layout.get(id).expect("building");
            let def = building_def(&b.building_identifier).expect("def");
            let dims = b.rotation.dimensions(def.grid);
            let collisions = layout.get_collisions(b.pos, dims);
            assert!(collisions.iter().any(|(other, _)| {
                let other_b = layout.get(*other).expect("other");
                issue.detail.contains(&other_b.building_identifier)
            }));
        }
    }

    #[test]
    fn overlap_attribution_reports_each_conflicting_building() {
        let mut layout = Layout::default();
        let unrelated = force_add(&mut layout, "Academy", 50, 50);
        let id2 = force_add(&mut layout, "School", 1, 0);
        layout.remove(unrelated);
        let id4 = force_add(&mut layout, "School", 1, 0);
        let issues = overlap_issues(&layout);
        let overlaps: Vec<_> = issues
            .iter()
            .filter(|i| i.kind == IssueKind::Overlap)
            .collect();
        assert_eq!(overlaps.len(), 2);
        let attributed: BTreeSet<_> = overlaps.iter().map(|i| i.instance_id).collect();
        assert!(attributed.contains(&id2));
        assert!(attributed.contains(&id4));
    }

    #[test]
    fn overlap_attribution_is_stable_across_slot_reuse() {
        let mut layout = Layout::default();
        let unrelated = force_add(&mut layout, "Academy", 50, 50);
        force_add(&mut layout, "School", 1, 0);
        force_add(&mut layout, "School", 1, 0);
        let before: Vec<_> = overlap_issues(&layout)
            .into_iter()
            .filter(|i| i.kind == IssueKind::Overlap)
            .map(|i| (i.instance_id, i.detail))
            .collect();
        layout.remove(unrelated);
        force_add(&mut layout, "Barn", 60, 60); // reuses the freed slot
        let after: Vec<_> = overlap_issues(&layout)
            .into_iter()
            .filter(|i| i.kind == IssueKind::Overlap)
            .map(|i| (i.instance_id, i.detail))
            .collect();
        assert_eq!(before, after);
    }

    #[test]
    fn single_building_reports_no_self_collision() {
        // The positive self-collision branch requires a grid larger than
        // i32::MAX (so wrapped cells collide with themselves); embedded dump
        // grids are small, so this only pins the negative case.
        let mut layout = Layout::default();
        add(&mut layout, "Academy", 0, 0);
        let issues = overlap_issues(&layout);
        assert!(
            issues.is_empty(),
            "single building must not self-overlap: {issues:?}"
        );
    }
}
