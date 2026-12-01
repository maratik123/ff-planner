use crate::placement::{InstanceId, Layout, PlacedBuilding, Rotation, TilePos};

/// A single undoable layout action with its inverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Add {
        placed: PlacedBuilding,
        id: Option<InstanceId>,
    },
    Remove {
        placed: PlacedBuilding,
        id: InstanceId,
    },
    Move {
        instance_id: InstanceId,
        from: TilePos,
        to: TilePos,
        from_rotation: Rotation,
        to_rotation: Rotation,
    },
    Batch(Vec<Self>),
}

impl Command {
    /// Apply the command. Returns the list of `(old_id, new_id)` pairs when
    /// the command re-created a building under a fresh id (Add on redo), so
    /// the caller can remap stale ids across the undo/redo stacks.
    /// Returns `None` if the command failed to apply (e.g. placement invalid).
    pub(crate) fn apply(&mut self, layout: &mut Layout) -> Option<Vec<(InstanceId, InstanceId)>> {
        match self {
            Self::Add { placed, id } => {
                let old = *id;
                let new_id =
                    layout.add(&placed.building_identifier, placed.pos, placed.rotation)?;
                *id = Some(new_id);
                let remaps = match old {
                    Some(old) if old != new_id => vec![(old, new_id)],
                    _ => vec![],
                };
                Some(remaps)
            }
            Self::Remove { id, .. } => {
                layout.remove(*id);
                Some(vec![])
            }
            Self::Move {
                instance_id,
                to,
                to_rotation,
                ..
            } => {
                layout.update_pos(*instance_id, *to, *to_rotation);
                Some(vec![])
            }
            Self::Batch(cmds) => {
                let mut remaps = Vec::new();
                for c in cmds {
                    let mut r = c.apply(layout)?;
                    remaps.append(&mut r);
                }
                Some(remaps)
            }
        }
    }

    /// Revert the command. Returns the list of `(old_id, new_id)` pairs when
    /// the command re-created a building under a fresh id (Remove on undo).
    /// Returns `None` if the command failed to revert.
    fn revert(&mut self, layout: &mut Layout) -> Option<Vec<(InstanceId, InstanceId)>> {
        match self {
            Self::Add { id: Some(id), .. } => {
                layout.remove(*id);
                Some(vec![])
            }
            Self::Add { .. } => Some(vec![]),
            Self::Remove { placed, id } => {
                let old = *id;
                let new_id =
                    layout.add(&placed.building_identifier, placed.pos, placed.rotation)?;
                *id = new_id;
                let remaps = if old == new_id {
                    vec![]
                } else {
                    vec![(old, new_id)]
                };
                Some(remaps)
            }
            Self::Move {
                instance_id,
                from,
                from_rotation,
                ..
            } => {
                layout.update_pos(*instance_id, *from, *from_rotation);
                Some(vec![])
            }
            Self::Batch(cmds) => {
                let mut remaps = Vec::new();
                for c in cmds.iter_mut().rev() {
                    let mut r = c.revert(layout)?;
                    remaps.append(&mut r);
                }
                Some(remaps)
            }
        }
    }
}

/// Remap `old` to `new` inside a command (recursively for batches).
fn remap_id(cmd: &mut Command, old: InstanceId, new: InstanceId) {
    match cmd {
        Command::Add { id: Some(i), .. } => {
            if *i == old {
                *i = new;
            }
        }
        Command::Add { .. } => {}
        Command::Remove { id, .. } => {
            if *id == old {
                *id = new;
            }
        }
        Command::Move { instance_id, .. } => {
            if *instance_id == old {
                *instance_id = new;
            }
        }
        Command::Batch(cmds) => {
            for c in cmds {
                remap_id(c, old, new);
            }
        }
    }
}

const MAX_HISTORY: usize = 100;

#[derive(Debug, Default)]
pub struct LayoutHistory {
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

    fn remap_stacks(&mut self, old: InstanceId, new: InstanceId) {
        for cmd in &mut self.undo {
            remap_id(cmd, old, new);
        }
        for cmd in &mut self.redo {
            remap_id(cmd, old, new);
        }
    }

    pub fn exec(&mut self, mut cmd: Command, layout: &mut Layout) -> Option<InstanceId> {
        if let Command::Add { placed, id } = &mut cmd {
            let new_id = layout.add(&placed.building_identifier, placed.pos, placed.rotation)?;
            *id = Some(new_id);
            Self::push_capped(&mut self.undo, cmd);
            self.redo.clear();
            Some(new_id)
        } else {
            cmd.apply(layout)?;
            Self::push_capped(&mut self.undo, cmd);
            self.redo.clear();
            None
        }
    }

    /// Revert the most recent command. Returns the list of `(old_id, new_id)`
    /// remaps when the command re-created a building under a fresh id (Remove
    /// on undo). Returns `None` if the command failed to revert; the command is
    /// restored to the undo stack in that case.
    pub fn undo(&mut self, layout: &mut Layout) -> Option<Vec<(InstanceId, InstanceId)>> {
        let mut cmd = self.undo.pop_back()?;
        let Some(remaps) = cmd.revert(layout) else {
            self.undo.push_back(cmd);
            return None;
        };
        for (old, new) in &remaps {
            self.remap_stacks(*old, *new);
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
    pub fn redo(&mut self, layout: &mut Layout) -> Option<Vec<(InstanceId, InstanceId)>> {
        let mut cmd = self.redo.pop_back()?;
        let Some(remaps) = cmd.apply(layout) else {
            self.redo.push_back(cmd);
            return None;
        };
        for (old, new) in &remaps {
            self.remap_stacks(*old, *new);
        }
        Self::push_capped(&mut self.undo, cmd);
        Some(remaps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn batch_undo_redo() {
        let mut layout = Layout::default();
        let id_a = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("a");
        let id_b = layout
            .add("Academy", TilePos { x: 10, y: 0 }, Rotation::Zero)
            .expect("b");
        let mut h = LayoutHistory::default();
        h.exec(
            Command::Batch(vec![
                Command::Move {
                    instance_id: id_a,
                    from: TilePos { x: 0, y: 0 },
                    to: TilePos { x: 0, y: 0 },
                    from_rotation: Rotation::Zero,
                    to_rotation: Rotation::R90,
                },
                Command::Move {
                    instance_id: id_b,
                    from: TilePos { x: 10, y: 0 },
                    to: TilePos { x: 10, y: 0 },
                    from_rotation: Rotation::Zero,
                    to_rotation: Rotation::R90,
                },
            ]),
            &mut layout,
        );
        assert_eq!(layout.get(id_a).expect("a").rotation, Rotation::R90);
        assert_eq!(layout.get(id_b).expect("b").rotation, Rotation::R90);
        assert_matches!(h.undo(&mut layout), Some(_));
        assert_eq!(layout.get(id_a).expect("a").rotation, Rotation::Zero);
        assert_eq!(layout.get(id_b).expect("b").rotation, Rotation::Zero);
        assert_matches!(h.redo(&mut layout), Some(_));
        assert_eq!(layout.get(id_a).expect("a").rotation, Rotation::R90);
        assert_eq!(layout.get(id_b).expect("b").rotation, Rotation::R90);
    }
}

#[cfg(test)]
mod failure_tests {
    use super::*;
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
