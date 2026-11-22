//! One conversation per device: a mutex-guarded state machine plus at most one
//! turn task (DESIGN.md 4.9.9, ADR-0043). There is no inbox and no standing
//! task. Every operation is a method that makes one short, synchronous change
//! under the lock and returns; `stop` never waits for the turn or the model
//! (RL-05).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use serde::Serialize;
use tokio::runtime::Handle;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;

use crate::events::{AiEvent, Item, Reference};
use crate::ports::{EventSink, Outbound, Protocol, Providers, Resolved};
use crate::reduce::reduce;
use crate::state::{Control, EndpointRef, Phase, State, Step, TurnStep, UserInput};
use crate::turn;

/// A message longer than this needs `confirm_large` (the "size check" of
/// DESIGN.md 4.11; the design gives no number, this is the conservative one).
pub const LARGE_SEND_BYTES: usize = 64 * 1024;

/// What a method returns instead of an event (DESIGN.md 4.9.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpError {
    /// The last turn is still running (or paused): no queue in v0.2.
    Busy,
    /// The device has no open connection yet.
    NoSession,
    NoEndpoint,
    /// The device's last connection closed.
    Closed,
    TooLarge,
    /// `Retry` after something that cannot be retried.
    NotRetryable,
    /// `ContinueSteps` when the turn is not paused at the step limit.
    NotPaused,
    /// `Consent` when no turn waits for it.
    NotWaiting,
    /// The answer to the consent question could not be stored, so nothing is sent.
    ConsentNotSaved,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EndpointView {
    pub id: String,
    pub name: String,
    pub model: String,
}

/// Everything the window needs to draw the conversation again after a reload.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub conversation: String,
    pub seq: u64,
    pub phase: Phase,
    pub items: Vec<Item>,
    pub can_retry: bool,
    pub endpoint: Option<EndpointView>,
    pub context_used: u64,
    pub context_limit: u64,
}

pub(crate) struct Inner {
    pub state: State,
    sinks: Vec<Box<dyn EventSink>>,
    abort: Option<AbortHandle>,
    pub cancel: Arc<AtomicBool>,
    pub consent: Option<oneshot::Sender<bool>>,
    wanted: Option<String>,
    protocol: Option<Protocol>,
    /// The `<serux_context>` block the model last saw.
    pub last_context: Option<String>,
}

impl Inner {
    /// Events go out under the lock, so `seq` order is delivery order.
    pub fn broadcast(&mut self, events: &[AiEvent]) {
        for event in events {
            self.sinks.retain(|sink| sink.send(event));
        }
    }

    pub fn apply_turn(&mut self, gen: u64, at_ms: u64, step: TurnStep) {
        self.apply(Step::Turn { gen, at_ms, step });
    }

    fn apply(&mut self, step: Step) {
        let events = reduce(&mut self.state, step);
        self.broadcast(&events);
    }
}

pub(crate) struct Shared {
    pub device: String,
    pub handle: Handle,
    pub outbound: Arc<dyn Outbound>,
    pub providers: Arc<dyn Providers>,
    started: Instant,
    inner: Mutex<Inner>,
}

impl Shared {
    /// A panic elsewhere must not lock the conversation up for good.
    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// A step of the running turn. Returns the phase it left the state in.
    pub fn turn_step(&self, gen: u64, step: TurnStep) -> Phase {
        let at_ms = self.now_ms();
        let mut g = self.lock();
        g.apply(Step::Turn { gen, at_ms, step });
        g.state.phase()
    }
}

#[derive(Clone)]
pub struct Conversation {
    shared: Arc<Shared>,
}

impl Conversation {
    pub fn new(
        device: &str,
        handle: Handle,
        outbound: Arc<dyn Outbound>,
        providers: Arc<dyn Providers>,
    ) -> Self {
        let inner = Inner {
            state: State::new(device),
            sinks: Vec::new(),
            abort: None,
            cancel: Arc::new(AtomicBool::new(false)),
            consent: None,
            wanted: None,
            protocol: None,
            last_context: None,
        };
        Self {
            shared: Arc::new(Shared {
                device: device.to_owned(),
                handle,
                outbound,
                providers,
                started: Instant::now(),
                inner: Mutex::new(inner),
            }),
        }
    }

    /// Register the window's channel and return what it must draw. Taken under
    /// the lock, so the channel gets exactly the events after the snapshot.
    pub fn attach(&self, sink: Box<dyn EventSink>) -> Snapshot {
        let mut g = self.shared.lock();
        g.sinks.push(sink);
        snapshot_of(&g.state)
    }

    pub fn snapshot(&self) -> Snapshot {
        snapshot_of(&self.shared.lock().state)
    }

    /// Start a turn with the person's message.
    pub fn send(
        &self,
        text: String,
        refs: Vec<Reference>,
        confirm_large: bool,
    ) -> Result<(), OpError> {
        self.check_idle()?;
        if !self.shared.outbound.has_session(&self.shared.device) {
            return Err(OpError::NoSession);
        }
        let wanted = self.shared.lock().wanted.clone();
        let res = self.resolve(wanted.as_deref())?;
        if text.len() > LARGE_SEND_BYTES && !confirm_large {
            return Err(OpError::TooLarge);
        }
        let mut g = self.shared.lock();
        check_phase(&g.state)?;
        let input = UserInput { text, refs };
        let endpoint = res.endpoint.clone();
        g.protocol = Some(res.protocol);
        self.control(&mut g, Control::Begin { input, endpoint });
        self.launch(&mut g, res);
        Ok(())
    }

    /// Stop. Nothing here waits: the event is out before the call returns.
    pub fn stop(&self) {
        let mut g = self.shared.lock();
        self.cut(&mut g);
        self.control(&mut g, Control::Abort);
    }

    /// Run the last turn again after an error that can be retried.
    pub fn retry(&self) -> Result<(), OpError> {
        self.check_phase_now()?;
        if !self.shared.lock().state.can_retry() {
            return Err(OpError::NotRetryable);
        }
        let wanted = self.shared.lock().wanted.clone();
        let res = self.resolve(wanted.as_deref())?;
        let mut g = self.shared.lock();
        check_phase(&g.state)?;
        if !g.state.can_retry() {
            return Err(OpError::NotRetryable);
        }
        let endpoint = res.endpoint.clone();
        self.control(&mut g, Control::Retry { endpoint });
        self.launch(&mut g, res);
        Ok(())
    }

    /// Go on after the step limit paused the turn.
    pub fn continue_steps(&self) -> Result<(), OpError> {
        if self.shared.lock().state.phase() != Phase::PausedAtStepLimit {
            return self.check_phase_now().and(Err(OpError::NotPaused));
        }
        let wanted = self.shared.lock().wanted.clone();
        let res = self.resolve(wanted.as_deref())?;
        let mut g = self.shared.lock();
        if g.state.phase() != Phase::PausedAtStepLimit {
            return Err(OpError::NotPaused);
        }
        let endpoint = res.endpoint.clone();
        self.control(&mut g, Control::ContinueSteps { endpoint });
        self.launch(&mut g, res);
        Ok(())
    }

    /// The window's answer to `NeedConsent`. The consent itself was stored by
    /// the app; this only lets the waiting turn go on or end.
    pub fn consent(&self, allow: bool) -> Result<(), OpError> {
        let mut g = self.shared.lock();
        let tx = g.consent.take().ok_or(OpError::NotWaiting)?;
        // The turn may have been stopped a moment ago: then nobody listens.
        let _ = tx.send(allow);
        Ok(())
    }

    /// Next messages go to another endpoint. The same protocol keeps the
    /// history; another protocol starts a new conversation (invariant 6).
    pub fn switch_endpoint(&self, endpoint_id: &str) -> Result<(), OpError> {
        self.check_phase_now()?;
        let res = self.resolve(Some(endpoint_id))?;
        let mut g = self.shared.lock();
        check_phase(&g.state)?;
        let crosses = g.protocol.is_some_and(|p| p != res.protocol);
        if crosses {
            self.cut(&mut g);
            self.control(&mut g, Control::Reset);
            g.last_context = None;
        }
        g.wanted = Some(endpoint_id.to_owned());
        g.protocol = Some(res.protocol);
        self.control(
            &mut g,
            Control::Switched {
                endpoint: res.endpoint,
            },
        );
        Ok(())
    }

    /// Forget the history and start over.
    pub fn new_chat(&self) {
        let mut g = self.shared.lock();
        self.cut(&mut g);
        self.control(&mut g, Control::Abort);
        self.control(&mut g, Control::Reset);
        g.last_context = None;
    }

    /// The device's last connection closed (AC-75). Called by the app.
    pub fn end(&self) {
        let mut g = self.shared.lock();
        self.cut(&mut g);
        self.control(&mut g, Control::Close);
    }

    fn resolve(&self, wanted: Option<&str>) -> Result<Resolved, OpError> {
        let providers = &self.shared.providers;
        providers
            .resolve(&self.shared.device, wanted)
            .map_err(|_| OpError::NoEndpoint)
    }

    fn check_idle(&self) -> Result<(), OpError> {
        check_phase(&self.shared.lock().state)
    }

    fn check_phase_now(&self) -> Result<(), OpError> {
        self.check_idle()
    }

    fn control(&self, g: &mut Inner, op: Control) {
        let at_ms = self.shared.now_ms();
        g.apply(Step::Control { at_ms, op });
    }

    /// Cut the running turn off: flag, task, pending consent. No await.
    fn cut(&self, g: &mut Inner) {
        g.cancel.store(true, Ordering::SeqCst);
        if let Some(handle) = g.abort.take() {
            handle.abort();
        }
        g.consent = None;
    }

    fn launch(&self, g: &mut Inner, res: Resolved) {
        let gen = g.state.gen();
        g.cancel = Arc::new(AtomicBool::new(false));
        let task = turn::run(self.shared.clone(), gen, res, g.cancel.clone());
        g.abort = Some(self.shared.handle.spawn(task).abort_handle());
    }
}

fn check_phase(state: &State) -> Result<(), OpError> {
    match state.phase() {
        Phase::Idle => Ok(()),
        Phase::Closed => Err(OpError::Closed),
        _ => Err(OpError::Busy),
    }
}

fn snapshot_of(state: &State) -> Snapshot {
    Snapshot {
        conversation: state.conversation().to_owned(),
        seq: state.seq(),
        phase: state.phase(),
        items: state.items().to_vec(),
        can_retry: state.can_retry(),
        endpoint: state.endpoint().map(view_of),
        context_used: state.meter().used(),
        context_limit: state.meter().limit(),
    }
}

fn view_of(e: &EndpointRef) -> EndpointView {
    EndpointView {
        id: e.id.clone(),
        name: e.name.clone(),
        model: e.model.clone(),
    }
}
