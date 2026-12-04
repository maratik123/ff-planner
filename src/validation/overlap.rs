use std::collections::{BTreeMap, BTreeSet, HashSet};

use itertools::Itertools as _;

use crate::placement::layout::Layout;
use crate::placement::types::{InstanceId, TilePos};
use crate::validation::{Issue, IssueKind};

fn overlap_issues_from_pairs(
    layout: &Layout,
    overlap_pairs: BTreeMap<(InstanceId, InstanceId), HashSet<TilePos>>,
) -> BTreeSet<Issue> {
    overlap_pairs
        .into_iter()
        .map(move |((id, other), cells)| overlap_issue(layout, id, other, &cells))
        .collect()
}

fn overlap_issue(
    layout: &Layout,
    id: InstanceId,
    other: InstanceId,
    cells: &HashSet<TilePos>,
) -> Issue {
    let cell_list = cells
        .iter()
        .sorted_unstable_by_key(|c| (c.y, c.x))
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
    let mut overlap_pairs: BTreeMap<(InstanceId, InstanceId), HashSet<TilePos>> = BTreeMap::new();
    for (id, b) in layout.iter() {
        let Some(dims) = crate::placement::types::rotation_dims(&b.building_identifier, b.rotation)
        else {
            continue;
        };
        for (other_id, cells) in layout.get_collisions(b.pos, dims) {
            // Report each pair once, from the higher-id side, so attribution
            // does not depend on SlotMap iteration order.
            if id <= other_id {
                continue;
            }
            overlap_pairs.insert((id, other_id), cells);
        }
    }
    overlap_issues_from_pairs(layout, overlap_pairs)
}

#[cfg(test)]
mod tests {
    fn overlap_issues_reference(layout: &Layout) -> BTreeSet<Issue> {
        let mut seen_cells: HashMap<TilePos, InstanceId> = HashMap::new();
        let mut overlap_cells: BTreeMap<(InstanceId, InstanceId), HashSet<TilePos>> =
            BTreeMap::new();
        for (id, b) in layout.iter() {
            if crate::buildings::parse::building_def(&b.building_identifier).is_none() {
                continue;
            }
            let Some(dims) =
                crate::placement::types::rotation_dims(&b.building_identifier, b.rotation)
            else {
                continue;
            };
            let cells = crate::spatial::torus::torus_cells(b.pos, dims);
            for cell in cells.iter().copied() {
                if let Some(other_id) = seen_cells.get(&cell) {
                    if *other_id != id {
                        overlap_cells
                            .entry((id, *other_id))
                            .or_default()
                            .insert(cell);
                    }
                } else {
                    seen_cells.insert(cell, id);
                }
            }
        }
        overlap_issues_from_pairs(layout, overlap_cells)
    }

    use super::*;
    use crate::buildings::parse::building_def;
    use crate::placement::types::{PlacedBuilding, Rotation};
    use std::collections::HashMap;

    fn add(layout: &mut Layout, identifier: &str, x: i32, y: i32) -> InstanceId {
        layout
            .add(identifier, TilePos { x, y }, Rotation::Zero)
            .expect("add should succeed")
    }

    fn force_add(layout: &mut Layout, identifier: &str, x: i32, y: i32) -> InstanceId {
        layout.insert_unchecked(&PlacedBuilding {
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
        // Three buildings overlapping the same cell: the reference (first-claimant)
        // algorithm misses the (third, second) pair; the index-based one reports it.
        let mut layout = Layout::default();
        force_add(&mut layout, "Academy", 0, 0);
        force_add(&mut layout, "School", 1, 0);
        force_add(&mut layout, "Barn", 2, 0);
        let new = overlap_issues(&layout);
        let reference = overlap_issues_reference(&layout);
        assert!(new.len() > reference.len());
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
    fn overlap_attribution_reports_higher_instance_id() {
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
        assert_eq!(overlaps.len(), 1);
        let expected = if id2 > id4 { id2 } else { id4 };
        assert_eq!(overlaps[0].instance_id, expected);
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
            .map(|i| (i.instance_id, i.detail.clone()))
            .collect();
        layout.remove(unrelated);
        force_add(&mut layout, "Barn", 60, 60); // reuses the freed slot
        let after: Vec<_> = overlap_issues(&layout)
            .into_iter()
            .filter(|i| i.kind == IssueKind::Overlap)
            .map(|i| (i.instance_id, i.detail.clone()))
            .collect();
        assert_eq!(before, after);
    }
}
