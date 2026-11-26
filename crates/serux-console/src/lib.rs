//! Console profiles, state machine, executor, writer lease. See DESIGN.md section 4.2.

mod execute;
mod profile;
mod ssh_exec;
mod state;
mod sudo;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;

#[cfg(test)]
mod dirty_tests;
#[cfg(test)]
mod execute_tests;
#[cfg(test)]
mod profile_tests;
#[cfg(test)]
mod ssh_exec_tests;
#[cfg(test)]
mod state_tests;

pub use execute::{
    execute, ActionEvent, ActionLog, AuditFailure, Channel, ExecError, Finish, SendPlan, Started,
};
pub use profile::{Completion, CredentialKind, Profile, ProfileError, ProfileKind, Strategy};
pub use ssh_exec::{run_ssh_exec, ExecChannel, ExecReport, SudoSupport};
pub use state::{ConsoleState, NotIdle, StateMachine, STATE_TIMEOUT_MS};
pub use sudo::password_line;
