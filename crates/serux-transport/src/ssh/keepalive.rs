//! How an SSH link notices that the server is gone (F-SSH-05, T33).
//!
//! The server is probed every `interval` while it is silent. After `max_missed`
//! probes without any answer the connection is closed and the link reports
//! `Disconnected`. A link that is closed this way is not reopened by Serux: a
//! person reconnects, because reconnecting resends credentials and the host key
//! has to be checked again (RL-07).

use std::time::Duration;

use super::error::SshError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SshKeepalive {
    interval: Duration,
    max_missed: usize,
}

impl Default for SshKeepalive {
    /// 15 s between probes and 3 unanswered probes: a dead link is reported
    /// within a minute, and a brief stall does not drop a healthy session.
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(15),
            max_missed: 3,
        }
    }
}

impl SshKeepalive {
    /// Refuses a zero interval (probes would never be sent, or would fire at
    /// once) and a zero allowance (the first probe would close the connection).
    pub fn try_new(interval: Duration, max_missed: usize) -> Result<Self, SshError> {
        if interval.is_zero() || max_missed == 0 {
            return Err(SshError::InvalidSetting(
                "keepalive needs a non-zero interval and at least one probe".to_owned(),
            ));
        }
        Ok(Self {
            interval,
            max_missed,
        })
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }

    pub fn max_missed(&self) -> usize {
        self.max_missed
    }

    /// The longest a dead link can go unnoticed: the silence before the first
    /// probe plus one interval for each probe that may go unanswered.
    pub fn worst_case_detection(&self) -> Duration {
        let probes = u32::try_from(self.max_missed).unwrap_or(u32::MAX);
        self.interval.saturating_mul(probes.saturating_add(1))
    }
}
