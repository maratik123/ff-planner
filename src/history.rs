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
    Rotate {
        instance_id: InstanceId,
        from: Rotation,
        to: Rotation,
    },
    Batch(Vec<Self>),
}

impl Command {
    pub fn apply(&self, layout: &mut Layout) {
        match self {
            Self::Add { placed, id: Some(id) } => {
                layout.insert_unchecked(*id, placed.clone());
            }
            Self::Add { .. } => {}
            Self::Remove { id, .. } => {
                layout.detach(*id);
            }
            Self::Move {
                instance_id,
                to,
                to_rotation,
                ..
            } => {
                layout.update_pos(*instance_id, *to, *to_rotation);
            }
            Self::Rotate {
                instance_id, to, ..
            } => {
                if let Some(b) = layout.get(*instance_id) {
                    let pos = b.pos;
                    layout.update_pos(*instance_id, pos, *to);
                }
            }
            Self::Batch(cmds) => {
                for c in cmds {
                    c.apply(layout);
                }
            }
        }
    }

    pub fn revert(&self, layout: &mut Layout) {
        match self {
            Self::Add { id: Some(id), .. } => {
                layout.detach(*id);
            }
            Self::Add { .. } => {}
            Self::Remove { placed, id } => {
                layout.insert_unchecked(*id, placed.clone());
            }
            Self::Move {
                instance_id,
                from,
                from_rotation,
                ..
            } => {
                layout.update_pos(*instance_id, *from, *from_rotation);
            }
            Self::Rotate {
                instance_id, from, ..
            } => {
                if let Some(b) = layout.get(*instance_id) {
                    let pos = b.pos;
                    layout.update_pos(*instance_id, pos, *from);
                }
            }
            Self::Batch(cmds) => {
                for c in cmds.iter().rev() {
                    c.revert(layout);
                }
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

    pub fn exec(&mut self, mut cmd: Command, layout: &mut Layout) -> Option<InstanceId> {
        if let Command::Add { placed, id } = &mut cmd {
            let new_id = layout.add(
                &placed.building_identifier,
                placed.pos,
                placed.rotation,
            )?;
            *id = Some(new_id);
            Self::push_capped(&mut self.undo, cmd);
            self.redo.clear();
            Some(new_id)
        } else {
            cmd.apply(layout);
            Self::push_capped(&mut self.undo, cmd);
            self.redo.clear();
            None
        }
    }

    pub fn undo(&mut self, layout: &mut Layout) -> bool {
        let Some(cmd) = self.undo.pop_back() else {
            return false;
        };
        cmd.revert(layout);
        Self::push_capped(&mut self.redo, cmd);
        true
    }

    pub fn redo(&mut self, layout: &mut Layout) -> bool {
        let Some(cmd) = self.redo.pop_back() else {
            return false;
        };
        cmd.apply(layout);
        Self::push_capped(&mut self.undo, cmd);
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let id = layout.iter().next().expect("one building").0;
        assert_eq!(layout.len(), 1);
        assert!(h.undo(&mut layout));
        assert_eq!(layout.len(), 0);
        assert!(h.redo(&mut layout));
        assert_eq!(layout.len(), 1);
        assert_eq!(
            layout.get(id).expect("unwrap").building_identifier,
            "Academy"
        );
    }

    #[test]
    fn add_redo_reuses_original_id() {
        let mut layout = Layout::default();
        let mut h = LayoutHistory::default();
        let placed = PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        h.exec(Command::Add { placed, id: None }, &mut layout);
        let id = layout.iter().next().expect("one building").0;
        assert!(h.undo(&mut layout));
        assert!(h.redo(&mut layout));
        assert_eq!(layout.get(id).expect("unwrap").pos, TilePos { x: 0, y: 0 });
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
        assert!(h.undo(&mut layout));
        assert_eq!(layout.len(), 1);
        assert_eq!(layout.get(id).expect("unwrap"), &placed);
        assert!(h.redo(&mut layout));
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
        assert!(layout.get(id).is_none());
        assert!(h.undo(&mut layout));
        assert_eq!(
            layout.get(id).expect("unwrap").building_identifier,
            "Academy"
        );
        assert!(h.redo(&mut layout));
        assert!(layout.get(id).is_none());
    }

    #[test]
    fn rotate_undo_redo() {
        let mut layout = Layout::default();
        let id = layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("unwrap");
        let mut h = LayoutHistory::default();
        h.exec(
            Command::Rotate {
                instance_id: id,
                from: Rotation::Zero,
                to: Rotation::R90,
            },
            &mut layout,
        );
        assert_eq!(layout.get(id).expect("unwrap").rotation, Rotation::R90);
        assert!(h.undo(&mut layout));
        assert_eq!(layout.get(id).expect("unwrap").rotation, Rotation::Zero);
        assert!(h.redo(&mut layout));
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
        assert!(h.undo(&mut layout));
        assert_eq!(layout.get(id).expect("unwrap").pos, TilePos { x: 0, y: 0 });
        assert!(h.redo(&mut layout));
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
        assert!(h.undo(&mut layout));
        let b = layout.get(id).expect("unwrap");
        assert_eq!(b.pos, TilePos { x: 0, y: 0 });
        assert_eq!(b.rotation, Rotation::Zero);
        assert!(h.redo(&mut layout));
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
            Command::Rotate {
                instance_id: id,
                from: Rotation::Zero,
                to: Rotation::R90,
            },
            &mut layout,
        );
        assert!(h.undo(&mut layout));
        assert!(h.can_redo());
        h.exec(
            Command::Rotate {
                instance_id: id,
                from: Rotation::Zero,
                to: Rotation::R180,
            },
            &mut layout,
        );
        assert!(!h.can_redo());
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
                Command::Rotate {
                    instance_id: id,
                    from,
                    to,
                },
                &mut layout,
            );
        }
        let mut count = 0;
        while h.undo(&mut layout) {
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
                Command::Rotate {
                    instance_id: id,
                    from,
                    to,
                },
                &mut layout,
            );
        }
        let mut undo_count = 0;
        while h.undo(&mut layout) {
            undo_count += 1;
        }
        assert_eq!(undo_count, 100);
        let mut redo_count = 0;
        while h.redo(&mut layout) {
            redo_count += 1;
        }
        assert_eq!(redo_count, 100);
        let mut undo_count2 = 0;
        while h.undo(&mut layout) {
            undo_count2 += 1;
        }
        assert_eq!(undo_count2, 100);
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
                Command::Rotate {
                    instance_id: id_a,
                    from: Rotation::Zero,
                    to: Rotation::R90,
                },
                Command::Rotate {
                    instance_id: id_b,
                    from: Rotation::Zero,
                    to: Rotation::R90,
                },
            ]),
            &mut layout,
        );
        assert_eq!(layout.get(id_a).expect("a").rotation, Rotation::R90);
        assert_eq!(layout.get(id_b).expect("b").rotation, Rotation::R90);
        assert!(h.undo(&mut layout));
        assert_eq!(layout.get(id_a).expect("a").rotation, Rotation::Zero);
        assert_eq!(layout.get(id_b).expect("b").rotation, Rotation::Zero);
        assert!(h.redo(&mut layout));
        assert_eq!(layout.get(id_a).expect("a").rotation, Rotation::R90);
        assert_eq!(layout.get(id_b).expect("b").rotation, Rotation::R90);
    }
}
