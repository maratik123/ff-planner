use std::collections::BTreeSet;

use crate::history::command::{Command, move_command};
use crate::placement::types::InstanceId;

use super::state::DragState;

/// Build the Move commands for the valid entries. Stale entries are skipped;
/// no-op moves are dropped.
pub(crate) fn build_move_cmds(
    drag: &DragState,
    valid_ids: &BTreeSet<InstanceId>,
) -> Option<Command> {
    let session = drag.session.as_ref()?;
    let mut cmds = Vec::new();
    for &instance_id in valid_ids {
        let Some(e) = drag.entries.get(&instance_id) else {
            continue;
        };
        let Some((to, _)) = session.target_pos_for(instance_id, drag.rotation, drag.delta) else {
            continue;
        };
        let to_rot = e.orig_rotation + drag.rotation;
        if let Some(cmd) = move_command(instance_id, e.orig_pos, e.orig_rotation, to, to_rot) {
            cmds.push(cmd);
        }
    }
    if cmds.is_empty() {
        None
    } else {
        Some(Command::Batch(cmds))
    }
}
