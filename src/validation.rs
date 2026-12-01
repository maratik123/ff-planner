use std::collections::{HashMap, HashSet};

use crate::buildings::{BUILDING_DEFS, Prerequisite};
use crate::placement::{InstanceId, Layout, TilePos};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueKind {
    Overlap,
    WithoutPrerequisite,
    ExceedsMax,
    UnknownBuilding,
}

impl IssueKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Overlap => "Overlap",
            Self::WithoutPrerequisite => "Without prerequisite",
            Self::ExceedsMax => "Exceeds max allowed",
            Self::UnknownBuilding => "Unknown building",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub kind: IssueKind,
    pub instance_id: InstanceId,
    pub detail: String,
}

fn overlap_issues(layout: &Layout) -> Vec<Issue> {
    let ids: Vec<InstanceId> = layout.iter().map(|(id, _)| id).collect();
    let id_positions: HashMap<InstanceId, usize> =
        ids.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let mut overlap_pairs: Vec<(InstanceId, InstanceId, Vec<TilePos>)> = Vec::new();
    for (i, (id, b)) in layout.iter().enumerate() {
        let Some(dims) = crate::placement::rotation_dims(&b.building_identifier, b.rotation) else {
            continue;
        };
        for (other_id, cells) in layout.get_collisions(b.pos, dims) {
            // Report each pair once, from the later-processed side.
            let Some(&other_idx) = id_positions.get(&other_id) else {
                continue;
            };
            if i <= other_idx {
                continue;
            }
            let mut cells = cells;
            cells.sort_by_key(|c| (c.y, c.x));
            overlap_pairs.push((id, other_id, cells));
        }
    }
    overlap_pairs.sort_by_key(|(id, other, _)| (*id, *other));
    overlap_pairs
        .into_iter()
        .map(|(id, other, cells)| {
            let cell_list = cells
                .iter()
                .map(|c| format!("({}, {})", c.x, c.y))
                .collect::<Vec<_>>()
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
        })
        .collect()
}

fn prereq_issues(layout: &Layout, identifiers: &HashSet<String>) -> Vec<Issue> {
    let mut issues = Vec::new();
    let building_defs: &HashMap<_, _> = &BUILDING_DEFS;
    for (id, b) in layout.iter() {
        let Some(def) = building_defs.get(&b.building_identifier) else {
            continue;
        };
        let mut prereqs: Vec<&Prerequisite> = def.prerequisites.iter().collect();
        prereqs.sort_by_key(|p| p.to_string());
        for prereq in prereqs {
            // Skip prereqs with no known building identifiers (e.g. Tech_NNN entries).
            let has_known = prereq
                .alternatives
                .iter()
                .any(|alt| building_defs.contains_key(alt));
            if !has_known {
                continue;
            }
            if !prereq.is_satisfied(identifiers) {
                issues.push(Issue {
                    kind: IssueKind::WithoutPrerequisite,
                    instance_id: id,
                    detail: format!("requires {prereq}"),
                });
            }
        }
    }
    issues
}

fn max_issues(layout: &Layout) -> Vec<Issue> {
    let mut counts: HashMap<&str, Vec<InstanceId>> = HashMap::new();
    let building_defs: &HashMap<_, _> = &BUILDING_DEFS;
    for (id, b) in layout.iter() {
        if let Some(def) = building_defs.get(&b.building_identifier)
            && def.enforce_max_allowed
        {
            counts
                .entry(b.building_identifier.as_str())
                .or_default()
                .push(id);
        }
    }
    let mut counts_list: Vec<(&str, &Vec<InstanceId>)> =
        counts.iter().map(|(k, v)| (*k, v)).collect();
    counts_list.sort_by_key(|(k, _)| *k);
    let mut issues = Vec::new();
    for (identifier, ids) in counts_list {
        let Some(def) = building_defs.get(identifier) else {
            continue;
        };
        let max = def.max_allowed;
        // Sort by position (not instance id) so the flagged set does not depend
        // on creation order; overflow instances are the tail.
        let mut ids: Vec<(InstanceId, (i32, i32))> = ids
            .iter()
            .filter_map(|id| layout.get(*id).map(|b| (*id, (b.pos.y, b.pos.x))))
            .collect();
        ids.sort_by_key(|(id, (y, x))| (*y, *x, *id));
        let ids: Vec<InstanceId> = ids.into_iter().map(|(id, _)| id).collect();
        for instance_id in ids.into_iter().skip(max as usize) {
            issues.push(Issue {
                kind: IssueKind::ExceedsMax,
                instance_id,
                detail: format!("{identifier} (max {max})"),
            });
        }
    }
    issues
}

pub fn validate_layout(layout: &Layout) -> Vec<Issue> {
    let mut issues = Vec::new();
    let identifiers: HashSet<String> = layout
        .iter()
        .map(|(_, b)| b.building_identifier.clone())
        .collect();

    let building_defs: &HashMap<_, _> = &BUILDING_DEFS;
    for (id, b) in layout.iter() {
        if !building_defs.contains_key(&b.building_identifier) {
            issues.push(Issue {
                kind: IssueKind::UnknownBuilding,
                instance_id: id,
                detail: b.building_identifier.clone(),
            });
        }
    }
    issues.extend(overlap_issues(layout));
    issues.extend(prereq_issues(layout, &identifiers));
    issues.extend(max_issues(layout));
    issues
}

#[cfg(test)]
mod tests {
    fn overlap_issues_reference(layout: &Layout) -> Vec<Issue> {
        let mut seen_cells: HashMap<TilePos, InstanceId> = HashMap::new();
        let mut overlap_cells: HashMap<(InstanceId, InstanceId), Vec<TilePos>> = HashMap::new();
        let building_defs: &HashMap<_, _> = &BUILDING_DEFS;
        for (id, b) in layout.iter() {
            if !building_defs.contains_key(&b.building_identifier) {
                continue;
            }
            let Some(dims) = crate::placement::rotation_dims(&b.building_identifier, b.rotation)
            else {
                continue;
            };
            let cells = crate::spatial::torus_cells(b.pos, dims);
            for cell in cells.iter().copied() {
                if let Some(other_id) = seen_cells.get(&cell) {
                    if *other_id != id {
                        overlap_cells.entry((id, *other_id)).or_default().push(cell);
                    }
                } else {
                    seen_cells.insert(cell, id);
                }
            }
        }
        let mut overlap_pairs: Vec<(InstanceId, InstanceId, Vec<TilePos>)> = overlap_cells
            .into_iter()
            .map(|((id, other), mut cells)| {
                cells.sort_by_key(|c| (c.y, c.x));
                (id, other, cells)
            })
            .collect();
        overlap_pairs.sort_by_key(|(id, other, _)| (*id, *other));
        overlap_pairs
            .into_iter()
            .map(|(id, other, cells)| {
                let cell_list = cells
                    .iter()
                    .map(|c| format!("({}, {})", c.x, c.y))
                    .collect::<Vec<_>>()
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
            })
            .collect()
    }

    use super::*;
    use crate::buildings::BUILDING_DEFS;
    use crate::placement::{PlacedBuilding, Rotation};
    use std::assert_matches;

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
    fn empty_layout_has_no_issues() {
        let layout = Layout::default();
        assert_eq!(validate_layout(&layout), vec![]);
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
        let building_defs: &HashMap<_, _> = &BUILDING_DEFS;
        // Every reported pair in `new` must be a genuine pair of overlapping buildings.
        for issue in &new {
            let id = issue.instance_id;
            let b = layout.get(id).expect("building");
            let def = building_defs.get(&b.building_identifier).expect("def");
            let dims = b.rotation.dimensions(def.grid);
            let collisions = layout.get_collisions(b.pos, dims);
            assert!(collisions.iter().any(|(other, _)| {
                let other_b = layout.get(*other).expect("other");
                issue.detail.contains(&other_b.building_identifier)
            }));
        }
    }

    #[test]
    fn defs_used_in_tests_exist() {
        let all = &BUILDING_DEFS;
        assert_matches!(all.get("Academy"), Some(_));
        assert_matches!(all.get("School"), Some(_));
        assert_matches!(all.get("TownCenter_Tier2"), Some(_));
        assert_matches!(all.get("Barn"), Some(_));
        assert_matches!(all.get("Cheesemaker"), Some(_));
        assert_matches!(all.get("TownCenter"), Some(_));
    }
}
