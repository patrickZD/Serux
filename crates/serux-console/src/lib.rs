//! Console profiles, state machine, executor, writer lease. See DESIGN.md section 4.2.

mod execute;
mod ssh_exec;
mod sudo;

#[cfg(test)]
mod execute_tests;
#[cfg(test)]
mod ssh_exec_tests;

pub use execute::{
    execute, ActionEvent, ActionLog, AuditFailure, Channel, ExecError, Finish, SendPlan, Started,
};
pub use ssh_exec::{run_ssh_exec, ExecChannel, ExecReport, SudoSupport};
pub use sudo::password_line;
