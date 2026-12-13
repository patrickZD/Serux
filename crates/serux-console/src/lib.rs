//! Console profiles, state machine, executor, writer lease. See DESIGN.md section 4.2.

mod execute;
mod fold;
mod lease;
mod line_check;
mod login;
mod profile;
mod sentinel;
mod ssh_exec;
mod state;
mod sudo;
mod sudo_serial;
#[cfg(test)]
mod test_support;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
mod wait;

#[cfg(test)]
mod dirty_tests;
#[cfg(test)]
mod execute_tests;
#[cfg(test)]
mod fold_tests;
#[cfg(test)]
mod lease_tests;
#[cfg(test)]
mod line_check_tests;
#[cfg(test)]
mod login_tests;
#[cfg(test)]
mod profile_tests;
#[cfg(test)]
mod sentinel_tests;
#[cfg(test)]
mod ssh_exec_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod sudo_serial_tests;

pub use execute::{
    execute, ActionEvent, ActionLog, AuditFailure, Channel, ExecError, Finish, SendPlan, Started,
};
pub use fold::{ai_line, ai_line_at, SentinelFold, OSC_AI};
pub use lease::{Denied, Holder, TakeoverFlag, WriteLease, TAKEOVER_LATENCY_MS, USER_IDLE_MS};
pub use line_check::{check as check_serial_line, Reject, MAX_SERIAL_CMD_BYTES};
pub use login::{run_login, LoginAnswer, LoginError, LoginReport, LoginRun, LoginSecrets};
pub use profile::{Completion, CredentialKind, Profile, ProfileError, ProfileKind, Strategy};
pub use sentinel::{run_serial, SerialError, SerialReport, SerialRun, ASYNC_KERNEL_NOTE};
pub use ssh_exec::{run_ssh_exec, ExecChannel, ExecReport, SudoSupport};
pub use state::{ConsoleState, NotIdle, StateMachine, STATE_TIMEOUT_MS};
pub use sudo::{password_line, rewrite_for_echo};
pub use sudo_serial::SerialSudo;
pub use wait::{wait_for, WaitEnd, WaitError, WaitFor, WaitRequest, Waited, MAX_PATTERN_CHARS};
