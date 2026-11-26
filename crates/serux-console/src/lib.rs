//! Console profiles, state machine, executor, writer lease. See DESIGN.md section 4.2.

mod execute;

#[cfg(test)]
mod execute_tests;

pub use execute::{
    execute, ActionEvent, ActionLog, AuditFailure, Channel, ExecError, Finish, SendPlan, Started,
};
