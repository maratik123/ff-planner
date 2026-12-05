use crate::placement::layout::Layout;
use crate::placement::types::{InstanceId, PlacedBuilding, Rotation, TilePos};

/// A single undoable layout action with its inverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    /// `id` is `None` until `exec`/`apply` assigns a fresh id (`layout.add`
    /// always creates a new instance); an incoming `Some(id)` is ignored.
    Add {
        placed: PlacedBuilding,
        id: Option<InstanceId>,
    },
    /// `placed` is only used by `revert` (to restore the building); `apply`
    /// removes purely by `id` and ignores it.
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
    /// Visit each leaf command (non-`Batch`), recursing into nested batches.
    /// `reverse` iterates batches in reverse order (for revert).
    /// Returns `false` if the callback returns `false`.
    fn for_each_mut(&mut self, reverse: bool, f: &mut impl FnMut(&mut Self) -> bool) -> bool {
        match self {
            Self::Batch(cmds) => {
                if reverse {
                    for c in cmds.iter_mut().rev() {
                        if !c.for_each_mut(reverse, f) {
                            return false;
                        }
                    }
                } else {
                    for c in cmds.iter_mut() {
                        if !c.for_each_mut(reverse, f) {
                            return false;
                        }
                    }
                }
                true
            }
            _ => f(self),
        }
    }

    /// Apply or revert a batch atomically: apply to a scratch copy first so a
    /// failing leaf (e.g. a move whose target overlaps a not-yet-moved
    /// sibling) leaves the real layout untouched. `reverse` iterates in
    /// reverse order and uses the `from` positions (revert).
    fn apply_batch(
        cmds: &mut [Self],
        layout: &mut Layout,
        reverse: bool,
    ) -> Option<Vec<(InstanceId, InstanceId)>> {
        let mut scratch = layout.clone();
        let mut remaps = Vec::new();
        let n = cmds.len();
        for i in 0..n {
            let idx = if reverse { n - 1 - i } else { i };
            let c = &mut cmds[idx];
            if let Self::Move {
                instance_id,
                from,
                from_rotation,
                to,
                to_rotation,
                ..
            } = c
            {
                let (pos, rot) = if reverse {
                    (*from, *from_rotation)
                } else {
                    (*to, *to_rotation)
                };
                if !scratch.set_pos_unchecked(*instance_id, pos, rot) {
                    return None;
                }
            } else {
                let r = if reverse {
                    c.revert(&mut scratch)
                } else {
                    c.apply(&mut scratch)
                }?;
                remaps.extend(r);
            }
        }
        *layout = scratch;
        Some(remaps)
    }

    fn apply_leaf(
        &mut self,
        layout: &mut Layout,
        reverse: bool,
    ) -> Option<Vec<(InstanceId, InstanceId)>> {
        let mut remaps = Vec::new();
        let ok = self.for_each_mut(reverse, &mut |c| match c {
            Self::Add { placed, id } => {
                if reverse {
                    match *id {
                        Some(id) => layout.remove(id),
                        None => true,
                    }
                } else {
                    let old = *id;
                    let Some(new_id) =
                        layout.add(&placed.building_identifier, placed.pos, placed.rotation)
                    else {
                        return false;
                    };
                    *id = Some(new_id);
                    if let Some(old) = old
                        && old != new_id
                    {
                        remaps.push((old, new_id));
                    }
                    true
                }
            }
            Self::Remove { placed, id } => {
                if reverse {
                    let old = *id;
                    let Some(new_id) =
                        layout.add(&placed.building_identifier, placed.pos, placed.rotation)
                    else {
                        return false;
                    };
                    *id = new_id;
                    if old != new_id {
                        remaps.push((old, new_id));
                    }
                    true
                } else {
                    layout.remove(*id)
                }
            }
            Self::Move {
                instance_id,
                from,
                from_rotation,
                to,
                to_rotation,
            } => {
                let (pos, rot) = if reverse {
                    (*from, *from_rotation)
                } else {
                    (*to, *to_rotation)
                };
                layout.update_pos(*instance_id, pos, rot)
            }
            // for_each_mut only visits leaves, so Batch is unreachable here.
            Self::Batch(_) => unreachable!("for_each_mut only visits leaf commands"),
        });
        ok.then_some(remaps)
    }

    /// Apply the command. Returns the list of `(old_id, new_id)` pairs when
    /// the command re-created a building under a fresh id (Add on redo), so
    /// the caller can remap stale ids across the undo/redo stacks.
    /// Returns `None` if the command failed to apply (e.g. placement invalid).
    pub(crate) fn apply(&mut self, layout: &mut Layout) -> Option<Vec<(InstanceId, InstanceId)>> {
        if let Self::Batch(cmds) = self {
            return Self::apply_batch(cmds, layout, false);
        }
        self.apply_leaf(layout, false)
    }

    /// Revert the command. Returns the list of `(old_id, new_id)` pairs when
    /// the command re-created a building under a fresh id (Remove on undo).
    /// Returns `None` if the command failed to revert.
    pub(crate) fn revert(&mut self, layout: &mut Layout) -> Option<Vec<(InstanceId, InstanceId)>> {
        if let Self::Batch(cmds) = self {
            return Self::apply_batch(cmds, layout, true);
        }
        self.apply_leaf(layout, true)
    }

    /// Remap `old` to `new` inside the command (recursively for batches).
    /// Returns `false` if a nested callback failed (currently never).
    pub(crate) fn remap_id(&mut self, old: InstanceId, new: InstanceId) -> bool {
        self.for_each_mut(false, &mut |c| {
            match c {
                Self::Add { id: Some(i), .. } => {
                    if *i == old {
                        *i = new;
                    }
                }
                Self::Add { .. } => {}
                // for_each_mut only visits leaves, so Batch is unreachable here.
                Self::Batch(_) => unreachable!("for_each_mut only visits leaf commands"),
                Self::Remove { id, .. } => {
                    if *id == old {
                        *id = new;
                    }
                }
                Self::Move { instance_id, .. } => {
                    if *instance_id == old {
                        *instance_id = new;
                    }
                }
            }
            true
        })
    }
}

/// Build a single Move command from `(from_pos, from_rotation)` to `(to_pos, to_rotation)`.
/// Returns `None` if the move is a no-op.
pub(crate) fn move_command(
    instance_id: InstanceId,
    from_pos: TilePos,
    from_rotation: Rotation,
    to_pos: TilePos,
    to_rotation: Rotation,
) -> Option<Command> {
    if to_pos == from_pos && to_rotation == from_rotation {
        return None;
    }
    Some(Command::Move {
        instance_id,
        from: from_pos,
        to: to_pos,
        from_rotation,
        to_rotation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::layout_history::LayoutHistory;
    use std::assert_matches;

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

    #[test]
    fn exec_add_with_some_id_overwrites_with_fresh_id() {
        let mut layout = Layout::default();
        let stale_id = layout
            .add("Academy", TilePos { x: 100, y: 100 }, Rotation::Zero)
            .expect("stale");
        let mut h = LayoutHistory::default();
        let placed = PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        let new_id = h
            .exec(
                Command::Add {
                    placed,
                    id: Some(stale_id),
                },
                &mut layout,
            )
            .expect("add");
        assert_ne!(new_id, stale_id);
        assert_eq!(layout.len(), 2);
        assert_matches!(layout.get(new_id), Some(_));
        assert_matches!(layout.get(stale_id), Some(_));
    }

    #[test]
    fn remove_apply_ignores_placed_payload() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        let mut stale_placed = layout.get(id).cloned().expect("placed");
        stale_placed.pos = TilePos { x: 50, y: 50 };
        let mut h = LayoutHistory::default();
        h.exec(
            Command::Remove {
                placed: stale_placed,
                id,
            },
            &mut layout,
        );
        assert_matches!(layout.get(id), None);
        // Apply (redo) must remove by id, not by placed payload.
        assert_matches!(h.undo(&mut layout), Some(_));
        let new_id = layout.iter().next().expect("one building").0;
        assert_matches!(h.redo(&mut layout), Some(_));
        assert_matches!(layout.get(new_id), None);
    }
}
