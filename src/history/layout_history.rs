use crate::history::command::Command;
use crate::placement::layout::Layout;
use crate::placement::types::InstanceId;

const MAX_HISTORY: usize = 100;

#[derive(Debug, Default)]
pub(crate) struct LayoutHistory {
    undo: std::collections::VecDeque<Command>,
    redo: std::collections::VecDeque<Command>,
}

impl LayoutHistory {
    fn push_capped(stack: &mut std::collections::VecDeque<Command>, cmd: Command) {
        stack.push_back(cmd);
        while stack.len() > MAX_HISTORY {
            stack.pop_front();
        }
    }

    fn remap_stacks(
        undo: &mut std::collections::VecDeque<Command>,
        redo: &mut std::collections::VecDeque<Command>,
        old: InstanceId,
        new: InstanceId,
    ) -> bool {
        for cmd in undo {
            if !cmd.remap_id(old, new) {
                return false;
            }
        }
        for cmd in redo {
            if !cmd.remap_id(old, new) {
                return false;
            }
        }
        true
    }

    pub(crate) fn exec(&mut self, mut cmd: Command, layout: &mut Layout) -> Option<InstanceId> {
        cmd.apply(layout)?;
        let new_id = match &cmd {
            Command::Add { id: Some(i), .. } => Some(*i),
            _ => None,
        };
        Self::push_capped(&mut self.undo, cmd);
        self.redo.clear();
        new_id
    }

    /// Revert the most recent command. Returns the list of `(old_id, new_id)`
    /// remaps when the command re-created a building under a fresh id (Remove
    /// on undo). Returns `None` if the command failed to revert; the command is
    /// restored to the undo stack in that case.
    pub(crate) fn undo(&mut self, layout: &mut Layout) -> Option<Vec<(InstanceId, InstanceId)>> {
        let mut cmd = self.undo.pop_back()?;
        let Some(remaps) = cmd.revert(layout) else {
            self.undo.push_back(cmd);
            return None;
        };
        let mut applied = 0usize;
        let mut ok = true;
        for (old, new) in &remaps {
            if !Self::remap_stacks(&mut self.undo, &mut self.redo, *old, *new) {
                ok = false;
                break;
            }
            applied += 1;
        }
        if !ok {
            // Roll back the stack remaps already applied (reverse order) so
            // the stacks stay consistent with the layout; then roll back the
            // layout mutation. If the rollback itself fails the layout is
            // left inconsistent, which is surfaced via the `None` return.
            for (old, new) in remaps[..applied].iter().rev() {
                let _ignored = Self::remap_stacks(&mut self.undo, &mut self.redo, *new, *old);
            }
            let _rollback: Option<Vec<(InstanceId, InstanceId)>> = cmd.apply(layout);
            self.undo.push_back(cmd);
            return None;
        }
        Self::push_capped(&mut self.redo, cmd);
        Some(remaps)
    }

    /// Re-apply the most recently undone command. Returns the list of
    /// `(old_id, new_id)` remaps when the command re-created a building under a
    /// fresh id (Add on redo). Returns `None` if the command failed to apply;
    /// the command is restored to the redo stack in that case.
    ///
    /// The remap path is kept as defense-in-depth: in the natural flow the
    /// selection is already pruned after undo of an Add, so `remap_selection`
    /// in `app.rs` is a no-op, but future callers may hold stale ids.
    pub(crate) fn redo(&mut self, layout: &mut Layout) -> Option<Vec<(InstanceId, InstanceId)>> {
        let mut cmd = self.redo.pop_back()?;
        let Some(remaps) = cmd.apply(layout) else {
            self.redo.push_back(cmd);
            return None;
        };
        let mut applied = 0usize;
        let mut ok = true;
        for (old, new) in &remaps {
            if !Self::remap_stacks(&mut self.undo, &mut self.redo, *old, *new) {
                ok = false;
                break;
            }
            applied += 1;
        }
        if !ok {
            // Roll back the stack remaps already applied (reverse order) so
            // the stacks stay consistent with the layout; then roll back the
            // layout mutation. If the rollback itself fails the layout is
            // left inconsistent, which is surfaced via the `None` return.
            for (old, new) in remaps[..applied].iter().rev() {
                let _ignored = Self::remap_stacks(&mut self.undo, &mut self.redo, *new, *old);
            }
            let _rollback: Option<Vec<(InstanceId, InstanceId)>> = cmd.revert(layout);
            self.redo.push_back(cmd);
            return None;
        }
        Self::push_capped(&mut self.undo, cmd);
        Some(remaps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::types::{PlacedBuilding, Rotation, TilePos};
    use std::assert_matches;

    #[test]
    fn exec_add_undo_redo() {
        let mut layout = Layout::default();
        let mut h = LayoutHistory::default();
        let placed = PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        h.exec(Command::Add { placed, id: None }, &mut layout);
        assert_eq!(layout.len(), 1);
        assert_matches!(h.undo(&mut layout), Some(_));
        assert_eq!(layout.len(), 0);
        assert_matches!(h.redo(&mut layout), Some(_));
        assert_eq!(layout.len(), 1);
        assert_eq!(
            layout
                .iter()
                .next()
                .expect("one building")
                .1
                .building_identifier,
            "Academy"
        );
    }

    #[test]
    fn add_redo_may_return_new_id() {
        let mut layout = Layout::default();
        let mut h = LayoutHistory::default();
        let placed = PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        h.exec(Command::Add { placed, id: None }, &mut layout);
        assert_matches!(h.undo(&mut layout), Some(_));
        assert_matches!(h.redo(&mut layout), Some(_));
        assert_eq!(layout.len(), 1);
        assert_eq!(
            layout
                .iter()
                .next()
                .expect("one building")
                .1
                .building_identifier,
            "Academy"
        );
    }

    #[test]
    fn redo_add_with_new_id_then_move_rotate_remove() {
        let mut layout = Layout::default();
        let mut h = LayoutHistory::default();
        let placed = PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        h.exec(Command::Add { placed, id: None }, &mut layout);
        assert_matches!(h.undo(&mut layout), Some(_));
        assert_matches!(h.redo(&mut layout), Some(_));
        let new_id = layout.iter().next().expect("one building").0;
        h.exec(
            Command::Move {
                instance_id: new_id,
                from: TilePos { x: 0, y: 0 },
                to: TilePos { x: 2, y: 2 },
                from_rotation: Rotation::Zero,
                to_rotation: Rotation::Zero,
            },
            &mut layout,
        );
        assert_eq!(
            layout.get(new_id).expect("moved").pos,
            TilePos { x: 2, y: 2 }
        );
        h.exec(
            Command::Move {
                instance_id: new_id,
                from: TilePos { x: 2, y: 2 },
                to: TilePos { x: 2, y: 2 },
                from_rotation: Rotation::Zero,
                to_rotation: Rotation::R90,
            },
            &mut layout,
        );
        assert_eq!(layout.get(new_id).expect("rotated").rotation, Rotation::R90);
        let placed = layout.get(new_id).cloned().expect("placed");
        h.exec(Command::Remove { placed, id: new_id }, &mut layout);
        assert_eq!(layout.len(), 0);
    }

    #[test]
    fn undo_remove_restores_building() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("unwrap");
        let placed = layout.get(id).cloned().expect("unwrap");
        let mut h = LayoutHistory::default();
        h.exec(
            Command::Remove {
                placed: placed.clone(),
                id,
            },
            &mut layout,
        );
        assert_eq!(layout.len(), 0);
        assert_matches!(h.undo(&mut layout), Some(_));
        assert_eq!(layout.len(), 1);
        assert_eq!(layout.iter().next().expect("one building").1, &placed);
        assert_matches!(h.redo(&mut layout), Some(_));
        assert_eq!(layout.len(), 0);
    }

    #[test]
    fn remove_redo_reuses_original_id() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("unwrap");
        let placed = layout.get(id).cloned().expect("unwrap");
        let mut h = LayoutHistory::default();
        h.exec(Command::Remove { placed, id }, &mut layout);
        assert_matches!(layout.get(id), None);
        assert_matches!(h.undo(&mut layout), Some(_));
        assert_eq!(layout.len(), 1);
        assert_matches!(h.redo(&mut layout), Some(_));
        assert_matches!(layout.get(id), None);
    }

    #[test]
    fn undo_remove_remaps_stale_ids_across_stacks() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let placed = layout.get(id).cloned().expect("unwrap");
        let mut h = LayoutHistory::default();
        h.exec(
            Command::Remove {
                placed: placed.clone(),
                id,
            },
            &mut layout,
        );
        assert_matches!(h.undo(&mut layout), Some(_));
        assert_eq!(layout.len(), 1);
        let new_id = layout.iter().next().expect("one building").0;
        // A subsequent Move should find the re-created building.
        h.exec(
            Command::Move {
                instance_id: new_id,
                from: TilePos { x: 0, y: 0 },
                to: TilePos { x: 5, y: 5 },
                from_rotation: Rotation::Zero,
                to_rotation: Rotation::Zero,
            },
            &mut layout,
        );
        assert_eq!(
            layout.get(new_id).expect("building").pos,
            TilePos { x: 5, y: 5 }
        );
        assert_matches!(h.undo(&mut layout), Some(_));
        assert_eq!(
            layout.get(new_id).expect("building").pos,
            TilePos { x: 0, y: 0 }
        );
    }

    #[test]
    fn rotate_undo_redo() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("unwrap");
        let mut h = LayoutHistory::default();
        h.exec(
            Command::Move {
                instance_id: id,
                from: TilePos { x: 0, y: 0 },
                to: TilePos { x: 0, y: 0 },
                from_rotation: Rotation::Zero,
                to_rotation: Rotation::R90,
            },
            &mut layout,
        );
        assert_eq!(layout.get(id).expect("unwrap").rotation, Rotation::R90);
        assert_matches!(h.undo(&mut layout), Some(_));
        assert_eq!(layout.get(id).expect("unwrap").rotation, Rotation::Zero);
        assert_matches!(h.redo(&mut layout), Some(_));
        assert_eq!(layout.get(id).expect("unwrap").rotation, Rotation::R90);
    }

    #[test]
    fn move_undo_redo() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("unwrap");
        let mut h = LayoutHistory::default();
        h.exec(
            Command::Move {
                instance_id: id,
                from: TilePos { x: 0, y: 0 },
                to: TilePos { x: 5, y: 5 },
                from_rotation: Rotation::Zero,
                to_rotation: Rotation::Zero,
            },
            &mut layout,
        );
        assert_eq!(layout.get(id).expect("unwrap").pos, TilePos { x: 5, y: 5 });
        assert_matches!(h.undo(&mut layout), Some(_));
        assert_eq!(layout.get(id).expect("unwrap").pos, TilePos { x: 0, y: 0 });
        assert_matches!(h.redo(&mut layout), Some(_));
        assert_eq!(layout.get(id).expect("unwrap").pos, TilePos { x: 5, y: 5 });
    }

    #[test]
    fn move_with_rotation_undo_redo() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("unwrap");
        let mut h = LayoutHistory::default();
        h.exec(
            Command::Move {
                instance_id: id,
                from: TilePos { x: 0, y: 0 },
                to: TilePos { x: 5, y: 5 },
                from_rotation: Rotation::Zero,
                to_rotation: Rotation::R90,
            },
            &mut layout,
        );
        let b = layout.get(id).expect("unwrap");
        assert_eq!(b.pos, TilePos { x: 5, y: 5 });
        assert_eq!(b.rotation, Rotation::R90);
        assert_matches!(h.undo(&mut layout), Some(_));
        let b = layout.get(id).expect("unwrap");
        assert_eq!(b.pos, TilePos { x: 0, y: 0 });
        assert_eq!(b.rotation, Rotation::Zero);
        assert_matches!(h.redo(&mut layout), Some(_));
        let b = layout.get(id).expect("unwrap");
        assert_eq!(b.pos, TilePos { x: 5, y: 5 });
        assert_eq!(b.rotation, Rotation::R90);
    }

    #[test]
    fn new_exec_clears_redo() {
        let mut layout = Layout::default();
        let mut h = LayoutHistory::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("unwrap");
        h.exec(
            Command::Move {
                instance_id: id,
                from: TilePos { x: 0, y: 0 },
                to: TilePos { x: 0, y: 0 },
                from_rotation: Rotation::Zero,
                to_rotation: Rotation::R90,
            },
            &mut layout,
        );
        assert_matches!(h.undo(&mut layout), Some(_));
        assert_ne!(h.redo, []);
        h.exec(
            Command::Move {
                instance_id: id,
                from: TilePos { x: 0, y: 0 },
                to: TilePos { x: 0, y: 0 },
                from_rotation: Rotation::Zero,
                to_rotation: Rotation::R180,
            },
            &mut layout,
        );
        assert_eq!(h.redo, []);
    }

    #[test]
    fn history_capped_at_100() {
        let mut layout = Layout::default();
        let mut h = LayoutHistory::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("unwrap");
        for i in 0..150i32 {
            let from = if i % 2 == 0 {
                Rotation::Zero
            } else {
                Rotation::R180
            };
            let to = if i % 2 == 0 {
                Rotation::R180
            } else {
                Rotation::Zero
            };
            h.exec(
                Command::Move {
                    instance_id: id,
                    from: TilePos { x: 0, y: 0 },
                    to: TilePos { x: 0, y: 0 },
                    from_rotation: from,
                    to_rotation: to,
                },
                &mut layout,
            );
        }
        let mut count = 0;
        while h.undo(&mut layout).is_some() {
            count += 1;
        }
        assert_eq!(count, 100);
    }

    #[test]
    fn redo_stack_capped_at_100_and_undo_capped_after_redo() {
        let mut layout = Layout::default();
        let mut h = LayoutHistory::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("unwrap");
        for i in 0..150i32 {
            let from = if i % 2 == 0 {
                Rotation::Zero
            } else {
                Rotation::R180
            };
            let to = if i % 2 == 0 {
                Rotation::R180
            } else {
                Rotation::Zero
            };
            h.exec(
                Command::Move {
                    instance_id: id,
                    from: TilePos { x: 0, y: 0 },
                    to: TilePos { x: 0, y: 0 },
                    from_rotation: from,
                    to_rotation: to,
                },
                &mut layout,
            );
        }
        let mut undo_count = 0;
        while h.undo(&mut layout).is_some() {
            undo_count += 1;
        }
        assert_eq!(undo_count, 100);
        let mut redo_count = 0;
        while h.redo(&mut layout).is_some() {
            redo_count += 1;
        }
        assert_eq!(redo_count, 100);
        let mut undo_count2 = 0;
        while h.undo(&mut layout).is_some() {
            undo_count2 += 1;
        }
        assert_eq!(undo_count2, 100);
    }

    #[test]
    fn redo_add_remaps_full_undo_stack_and_caps() {
        let mut layout = Layout::default();
        let mut h = LayoutHistory::default();
        let placed = PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        let id = h
            .exec(Command::Add { placed, id: None }, &mut layout)
            .expect("add");
        for i in 0..99 {
            let from = if i % 2 == 0 {
                Rotation::Zero
            } else {
                Rotation::R180
            };
            let to = if i % 2 == 0 {
                Rotation::R180
            } else {
                Rotation::Zero
            };
            h.exec(
                Command::Move {
                    instance_id: id,
                    from: TilePos { x: 0, y: 0 },
                    to: TilePos { x: 0, y: 0 },
                    from_rotation: from,
                    to_rotation: to,
                },
                &mut layout,
            );
        }
        // Undo all Moves, then the Add: redo stack holds 99 Moves + Add.
        let mut count = 0;
        while h.undo(&mut layout).is_some() {
            count += 1;
        }
        assert_eq!(count, 100);
        assert_eq!(h.redo.len(), 100);
        let remaps = h.redo(&mut layout).expect("redo");
        assert_eq!(remaps.len(), 1);
        let new_id = remaps[0].1;
        assert_eq!(h.undo.len(), 1);
        assert_eq!(h.redo.len(), 99);
        for cmd in &h.redo {
            if let Command::Move { instance_id, .. } = cmd {
                assert_eq!(*instance_id, new_id);
            }
        }
        // The redone Add is present with the fresh id.
        assert_matches!(layout.get(new_id), Some(_));
    }
}

#[cfg(test)]
mod failure_tests {
    use super::*;
    use crate::placement::types::{PlacedBuilding, Rotation, TilePos};
    use std::assert_matches;

    #[test]
    fn undo_failure_restores_command_to_undo_stack() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let placed = layout.get(id).cloned().expect("placed");
        let mut h = LayoutHistory::default();
        h.exec(Command::Remove { placed, id }, &mut layout);
        assert_eq!(layout.len(), 0);
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("occupy");
        assert_matches!(h.undo(&mut layout), None);
        assert_ne!(h.undo, []);
        assert_eq!(h.redo, []);
        assert_eq!(layout.len(), 1);
    }

    #[test]
    fn redo_failure_restores_command_to_redo_stack() {
        let mut layout = Layout::default();
        let mut h = LayoutHistory::default();
        let placed = PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        h.exec(Command::Add { placed, id: None }, &mut layout);
        assert_matches!(h.undo(&mut layout), Some(_));
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("occupy");
        assert_matches!(h.redo(&mut layout), None);
        assert_eq!(h.undo, []);
        assert_ne!(h.redo, []);
        assert_eq!(layout.len(), 1);
    }

    #[test]
    fn undo_remove_returns_remaps() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let placed = layout.get(id).cloned().expect("placed");
        let mut h = LayoutHistory::default();
        h.exec(Command::Remove { placed, id }, &mut layout);
        let remaps = h.undo(&mut layout).expect("remaps");
        let new_id = layout.iter().next().expect("one building").0;
        assert_eq!(remaps, vec![(id, new_id)]);
    }

    #[test]
    fn redo_add_returns_remaps() {
        let mut layout = Layout::default();
        let mut h = LayoutHistory::default();
        let placed = PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        h.exec(Command::Add { placed, id: None }, &mut layout);
        let old_id = layout.iter().next().expect("one building").0;
        assert_matches!(h.undo(&mut layout), Some(_));
        let remaps = h.redo(&mut layout).expect("remaps");
        let new_id = layout.iter().next().expect("one building").0;
        assert_eq!(remaps, vec![(old_id, new_id)]);
    }
}

#[cfg(test)]
mod failure_tests_round3 {
    use super::*;
    use crate::placement::types::{PlacedBuilding, Rotation, TilePos};
    use std::assert_matches;

    #[test]
    fn exec_failed_move_not_pushed() {
        let mut layout = Layout::default();
        let id_a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let _id_b = layout
            .add("Academy", TilePos { x: 5, y: 5 }, Rotation::Zero)
            .expect("b");
        let mut h = LayoutHistory::default();
        let r = h.exec(
            Command::Move {
                instance_id: id_a,
                from: TilePos { x: 0, y: 0 },
                to: TilePos { x: 5, y: 5 },
                from_rotation: Rotation::Zero,
                to_rotation: Rotation::Zero,
            },
            &mut layout,
        );
        assert_matches!(r, None);
        assert_eq!(h.undo, []);
        assert_eq!(h.redo, []);
        assert_eq!(layout.get(id_a).expect("a").pos, TilePos { x: 0, y: 0 });
    }

    #[test]
    fn exec_failed_remove_not_pushed() {
        let mut layout = Layout::default();
        let mut h = LayoutHistory::default();
        let stale_id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        assert!(layout.remove(stale_id));
        let r = h.exec(
            Command::Remove {
                placed: PlacedBuilding {
                    building_identifier: "Academy".to_owned(),
                    pos: TilePos { x: 0, y: 0 },
                    rotation: Rotation::Zero,
                },
                id: stale_id,
            },
            &mut layout,
        );
        assert_matches!(r, None);
        assert_eq!(h.undo, []);
        assert_eq!(h.redo, []);
    }

    #[test]
    fn undo_failed_move_restores_command() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let mut h = LayoutHistory::default();
        h.exec(
            Command::Move {
                instance_id: id,
                from: TilePos { x: 0, y: 0 },
                to: TilePos { x: 5, y: 5 },
                from_rotation: Rotation::Zero,
                to_rotation: Rotation::Zero,
            },
            &mut layout,
        );
        layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("occupy");
        assert_matches!(h.undo(&mut layout), None);
        assert_ne!(h.undo, []);
        assert_eq!(h.redo, []);
        assert_eq!(layout.get(id).expect("moved").pos, TilePos { x: 5, y: 5 });
    }

    #[test]
    fn redo_failed_move_restores_command() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let mut h = LayoutHistory::default();
        h.exec(
            Command::Move {
                instance_id: id,
                from: TilePos { x: 0, y: 0 },
                to: TilePos { x: 5, y: 5 },
                from_rotation: Rotation::Zero,
                to_rotation: Rotation::Zero,
            },
            &mut layout,
        );
        assert_matches!(h.undo(&mut layout), Some(_));
        layout
            .add("Academy", TilePos { x: 5, y: 5 }, Rotation::Zero)
            .expect("occupy");
        assert_matches!(h.redo(&mut layout), None);
        assert_eq!(h.undo, []);
        assert_ne!(h.redo, []);
        assert_eq!(layout.get(id).expect("at from").pos, TilePos { x: 0, y: 0 });
    }
}
