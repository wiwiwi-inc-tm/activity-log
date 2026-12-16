//! A child and what it starts, as one process group.

use std::{
    os::unix::process::CommandExt,
    process::{Child, Command},
};

use rustix::process::{Pid, Signal, kill_process_group};

pub(super) struct Tree {
    group: Pid,
}

/// Starts the child as the leader of a group of its own, which its children join.
pub(super) fn prepare(command: &mut Command) {
    command.process_group(0);
}

pub(super) fn adopt(child: &Child) -> std::io::Result<Tree> {
    Ok(Tree {
        group: Pid::from_child(child),
    })
}

impl Tree {
    /// Kills every process left in the group.
    pub(super) fn kill(&self) {
        let _ = kill_process_group(self.group, Signal::KILL);
    }
}
