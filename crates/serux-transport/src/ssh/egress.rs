//! The check that runs in front of every SSH connection (DESIGN.md 4.18.1, T44,
//! RL-13, RL-24).
//!
//! `SshSettings::new` takes one, so no caller can reach `SshLink::connect`
//! without having said what is allowed, the same way a host key check cannot be
//! skipped. The transport crate does not decide the policy: the guard is a
//! function the app gives it, built on `serux-network::check`.

use std::fmt;
use std::sync::Arc;

use serux_network::{Target, Verdict};

type Check = dyn Fn(&Target) -> Verdict + Send + Sync;

/// Decides whether a target may be connected to. Cheap to clone.
#[derive(Clone)]
pub struct EgressGuard(Arc<Check>);

impl EgressGuard {
    pub fn new(check: impl Fn(&Target) -> Verdict + Send + Sync + 'static) -> Self {
        Self(Arc::new(check))
    }

    /// A guard that allows every usable target. For tests and tools that run
    /// against a server they started themselves; the app never builds one.
    pub fn allow_all() -> Self {
        Self::new(|target| serux_network::check(serux_network::Mode::Full, &[], target))
    }

    /// What this guard says about `target`. The transport asks it before every
    /// connection; the app can ask it too, to test the guard it built.
    pub fn verdict(&self, target: &Target) -> Verdict {
        (self.0)(target)
    }
}

impl fmt::Debug for EgressGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EgressGuard")
    }
}
