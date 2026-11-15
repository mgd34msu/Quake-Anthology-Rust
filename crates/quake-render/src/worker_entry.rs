// NEEDS-LIB-REGISTRATION: add `pub mod worker_entry;` to crates/quake-render/src/lib.rs (orchestrator-owned; this task must not edit lib.rs).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Render worker entry: `serveRenderWorker` / `servePort` lifecycle.
//! Port of `src/render/worker-entry.ts` (the one-line bootstrap)
//! and the `serveRenderWorker` / `servePort` lifecycle in
//! `src/render/worker-transport.ts`: bootstrap validation,
//! initialize-once, dispatch parent checks, the terminal-failure
//! latch, the active flag (`signal[1]`), and the host-request
//! allocation. The `MessagePort` / `SharedArrayBuffer` /
//! `Atomics.wait` threading (receive/send, callback round-trips,
//! timeouts) stays host-side; [`ServePort`] models the lifecycle
//! state machine that remains testable without threads.

use crate::worker_protocol::{WireError, WireValue};
use crate::worker_transport::{WorkerFailureKind, WorkerMessage, WorkerResponse};

/// Validated bootstrap (`serveRenderWorker` bootstrap record).
/// `port_present` models the `MessagePort` instance leg; the
/// signal leg is the word count of the `Int32Array` over its
/// `SharedArrayBuffer`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ServeBootstrap {
    pub signal_words: usize,
    pub timeout_ms: f64,
}

/// `serveRenderWorker` bootstrap validation: worker parent
/// present, port present, signal words == 2, finite positive
/// timeout.
pub fn validate_serve_bootstrap(
    has_worker_parent: bool,
    port_present: bool,
    signal_words: Option<usize>,
    timeout_ms: Option<f64>,
) -> Result<ServeBootstrap, String> {
    if !has_worker_parent {
        return Err("Render worker bootstrap requires a worker parent".to_string());
    }
    let Some(words) = signal_words else {
        return Err("Invalid render worker bootstrap".to_string());
    };
    let Some(timeout) = timeout_ms else {
        return Err("Invalid render worker bootstrap".to_string());
    };
    if !port_present || words != 2 || !timeout.is_finite() || timeout <= 0.0 {
        return Err("Invalid render worker bootstrap".to_string());
    }
    Ok(ServeBootstrap { signal_words: words, timeout_ms: timeout })
}

/// Maps a runtime failure to the wire `Failure` shape
/// (`failure` in `worker-transport.ts`; the `HostFailure` token
/// leg is transport-local and has no runtime counterpart here).
pub fn failure_from_wire_error(error: &WireError) -> WorkerFailureKind {
    WorkerFailureKind::Error { name: "Error".to_string(), message: error.0.clone() }
}

/// Maps a lifecycle error message to the wire `Failure` shape.
pub fn failure_from_message(message: &str) -> WorkerFailureKind {
    WorkerFailureKind::Error { name: "Error".to_string(), message: message.to_string() }
}

/// Worker runtime seam (`RenderWorkerRuntime`):
/// `description` + `dispatch` + `close`. `createRenderWorkerRuntime`
/// stays the production constructor; tests use fakes.
pub trait WorkerRuntimeLike {
    fn description(&mut self) -> WireValue;
    fn dispatch(&mut self, payload: &WireValue) -> Result<WireValue, WireError>;
    fn close(&mut self) -> Result<(), WireError>;
}

/// `servePort` lifecycle state machine. `operations` tracks the
/// executing sequences (`signal[1]` active flag); `callbacks`
/// tracks in-flight host requests with their parent operations.
pub struct ServePort<R> {
    runtime: Option<R>,
    terminal: Option<WorkerFailureKind>,
    operations: Vec<u64>,
    callbacks: Vec<(u64, u64)>,
    next_request: u64,
}

impl<R: WorkerRuntimeLike> ServePort<R> {
    pub fn new() -> Self {
        Self { runtime: None, terminal: None, operations: Vec::new(), callbacks: Vec::new(), next_request: 1 }
    }

    /// `signal[1]` active flag: any executing operation.
    pub fn is_active(&self) -> bool {
        !self.operations.is_empty()
    }

    pub fn has_runtime(&self) -> bool {
        self.runtime.is_some()
    }

    pub fn terminal(&self) -> Option<&WorkerFailureKind> {
        self.terminal.as_ref()
    }

    pub fn operation_depth(&self) -> usize {
        self.operations.len()
    }

    pub fn callback_depth(&self) -> usize {
        self.callbacks.len()
    }

    /// Next host-request sequence (the TS `nextRequest` counter).
    pub fn next_request_sequence(&self) -> u64 {
        self.next_request
    }

    /// Allocates one host request for the innermost operation
    /// (`request` in `servePort`): requires an executing
    /// operation and records the callback parent.
    pub fn allocate_request(&mut self) -> Result<u64, String> {
        let parent = self
            .operations
            .last()
            .copied()
            .ok_or_else(|| "Worker callback requires an executing operation".to_string())?;
        let sequence = self.next_request;
        self.next_request += 1;
        self.callbacks.push((sequence, parent));
        Ok(sequence)
    }

    /// Releases the innermost host request (`callbacks.pop()`).
    pub fn release_request(&mut self) {
        self.callbacks.pop();
    }

    /// Validates a callback reply (`Unexpected render worker
    /// callback reply` leg): sequence and parent must match the
    /// innermost request. Failure legs restore as errors.
    pub fn accept_reply(
        &mut self,
        sequence: u64,
        parent: Option<u64>,
        response: &WorkerResponse,
    ) -> Result<WireValue, String> {
        let Some((expected_sequence, expected_parent)) = self.callbacks.last().copied() else {
            return Err("Unexpected render worker callback reply".to_string());
        };
        if sequence != expected_sequence || parent != Some(expected_parent) {
            return Err("Unexpected render worker callback reply".to_string());
        }
        match response {
            WorkerResponse::Success { payload } => Ok(payload.clone()),
            WorkerResponse::Failure { failure } => Err(match failure {
                WorkerFailureKind::Error { message, .. } => message.clone(),
                WorkerFailureKind::Host { token } => format!("Renderer host callback {token} failed"),
            }),
        }
    }

    fn expected_parent(&self) -> Option<u64> {
        self.callbacks.last().map(|(_, parent)| *parent)
    }

    fn latch(&mut self, failure: WorkerFailureKind) -> WorkerFailureKind {
        if self.terminal.is_none() {
            self.terminal = Some(failure.clone());
        }
        self.terminal.clone().unwrap_or(failure)
    }

    fn fail(&mut self, message: &str) -> WorkerResponse {
        let failure = self.latch(failure_from_message(message));
        WorkerResponse::Failure { failure }
    }

    fn fail_wire(&mut self, error: &WireError) -> WorkerResponse {
        let failure = self.latch(failure_from_wire_error(error));
        WorkerResponse::Failure { failure }
    }

    /// `execute(message)` in `servePort`: runs one decode-validated
    /// command and answers the `Complete` response. The caller
    /// sends the response on the port (host remainder); this
    /// function owns the lifecycle state transitions only.
    pub fn execute(
        &mut self,
        message: &WorkerMessage,
        initialize: &mut impl FnMut(&WireValue) -> Result<R, WireError>,
    ) -> WorkerResponse {
        let (sequence, parent, kind) = match message {
            WorkerMessage::Close { sequence } => (*sequence, None, "close"),
            WorkerMessage::Dispatch { sequence, parent, .. } => (*sequence, *parent, "dispatch"),
            WorkerMessage::Initialize { sequence, parent, .. } => (*sequence, *parent, "initialize"),
            WorkerMessage::Request { sequence, .. } => (*sequence, None, "request"),
            WorkerMessage::Reply { sequence, .. } => (*sequence, None, "reply"),
            WorkerMessage::Complete { sequence, .. } => (*sequence, None, "complete"),
        };
        self.operations.push(sequence);
        let response = self.execute_inner(message, kind, parent, initialize);
        self.operations.pop();
        response
    }

    fn execute_inner(
        &mut self,
        message: &WorkerMessage,
        kind: &str,
        parent: Option<u64>,
        initialize: &mut impl FnMut(&WireValue) -> Result<R, WireError>,
    ) -> WorkerResponse {
        if kind == "close" {
            if !self.callbacks.is_empty() {
                return self.fail("Cannot close a suspended render callback");
            }
            if let Some(mut runtime) = self.runtime.take() {
                if let Err(error) = runtime.close() {
                    // The runtime is still retired (TS drops the
                    // reference before reporting the failure).
                    return self.fail_wire(&error);
                }
            }
            return WorkerResponse::Success { payload: WireValue::Null };
        }
        if kind != "dispatch" && kind != "initialize" {
            return self.fail("Unexpected render worker command");
        }
        if parent != self.expected_parent() {
            return self.fail("Render worker dispatch has an invalid callback parent");
        }
        if let Some(failure) = self.terminal.clone() {
            return WorkerResponse::Failure { failure };
        }
        match message {
            WorkerMessage::Initialize { payload, .. } if self.runtime.is_none() && parent.is_none() => {
                match initialize(payload) {
                    Ok(mut runtime) => {
                        let description = runtime.description();
                        self.runtime = Some(runtime);
                        WorkerResponse::Success { payload: description }
                    }
                    Err(error) => self.fail_wire(&error),
                }
            }
            WorkerMessage::Dispatch { payload, .. } => {
                match self.runtime.as_mut() {
                    Some(runtime) => match runtime.dispatch(payload) {
                        Ok(payload) => WorkerResponse::Success { payload },
                        Err(error) => self.fail_wire(&error),
                    },
                    None => self.fail("Unexpected render worker lifecycle command"),
                }
            }
            _ => self.fail("Unexpected render worker lifecycle command"),
        }
    }
}

impl<R: WorkerRuntimeLike> Default for ServePort<R> {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether the host should close the port after this completion
/// (`close` + success legs of `servePort`).
pub fn should_close_port(message: &WorkerMessage, response: &WorkerResponse) -> bool {
    matches!(message, WorkerMessage::Close { .. }) && matches!(response, WorkerResponse::Success { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeRuntime {
        description: WireValue,
        dispatch: Vec<WireValue>,
        close_calls: u32,
        fail_dispatch: bool,
    }

    impl WorkerRuntimeLike for FakeRuntime {
        fn description(&mut self) -> WireValue {
            self.description.clone()
        }
        fn dispatch(&mut self, payload: &WireValue) -> Result<WireValue, WireError> {
            self.dispatch.push(payload.clone());
            if self.fail_dispatch {
                Err(WireError("boom".to_string()))
            } else {
                Ok(payload.clone())
            }
        }
        fn close(&mut self) -> Result<(), WireError> {
            self.close_calls += 1;
            Ok(())
        }
    }

    fn fake() -> FakeRuntime {
        FakeRuntime {
            description: WireValue::text("fake"),
            dispatch: Vec::new(),
            close_calls: 0,
            fail_dispatch: false,
        }
    }

    #[test]
    fn bootstrap_validation() {
        assert!(validate_serve_bootstrap(true, true, Some(2), Some(30000.0)).is_ok());
        assert_eq!(
            validate_serve_bootstrap(false, true, Some(2), Some(1.0)).unwrap_err(),
            "Render worker bootstrap requires a worker parent"
        );
        assert_eq!(
            validate_serve_bootstrap(true, false, Some(2), Some(1.0)).unwrap_err(),
            "Invalid render worker bootstrap"
        );
        assert_eq!(
            validate_serve_bootstrap(true, true, Some(3), Some(1.0)).unwrap_err(),
            "Invalid render worker bootstrap"
        );
        assert_eq!(
            validate_serve_bootstrap(true, true, Some(2), Some(0.0)).unwrap_err(),
            "Invalid render worker bootstrap"
        );
        assert_eq!(
            validate_serve_bootstrap(true, true, None, Some(1.0)).unwrap_err(),
            "Invalid render worker bootstrap"
        );
    }

    #[test]
    fn lifecycle_initialize_dispatch_close() {
        let mut port: ServePort<FakeRuntime> = ServePort::new();
        assert!(!port.is_active());
        let mut initialize = |_payload: &WireValue| Ok::<_, WireError>(fake());
        // Dispatch before initialize fails the lifecycle leg.
        let response = port.execute(
            &WorkerMessage::Dispatch { sequence: 1, parent: None, payload: WireValue::Null },
            &mut initialize,
        );
        assert!(matches!(response, WorkerResponse::Failure { .. }));
        // Terminal latches: later commands replay the failure.
        assert!(port.terminal().is_some());
        // Fresh port: initialize then dispatch then close.
        let mut port: ServePort<FakeRuntime> = ServePort::new();
        let response = port.execute(
            &WorkerMessage::Initialize { sequence: 1, parent: None, payload: WireValue::Null },
            &mut initialize,
        );
        match response {
            WorkerResponse::Success { payload } => assert_eq!(payload, WireValue::text("fake")),
            WorkerResponse::Failure { .. } => panic!("initialize must succeed"),
        }
        assert!(port.has_runtime());
        let response = port.execute(
            &WorkerMessage::Dispatch { sequence: 2, parent: None, payload: WireValue::text("run") },
            &mut initialize,
        );
        assert!(matches!(response, WorkerResponse::Success { .. }));
        let close = WorkerMessage::Close { sequence: 3 };
        let response = port.execute(&close, &mut initialize);
        assert!(matches!(response, WorkerResponse::Success { .. }));
        assert!(!port.has_runtime());
        assert!(!port.is_active());
        assert!(should_close_port(&close, &response));
    }

    #[test]
    fn callback_allocation_and_parent_gate() {
        let mut port: ServePort<FakeRuntime> = ServePort::new();
        assert!(port.allocate_request().is_err());
        let mut initialize = |_payload: &WireValue| Ok::<_, WireError>(fake());
        let _ = port.execute(
            &WorkerMessage::Initialize { sequence: 10, parent: None, payload: WireValue::Null },
            &mut initialize,
        );
        // Simulate an executing operation for callback allocation.
        port.operations.push(10);
        let sequence = port.allocate_request().unwrap();
        assert_eq!(sequence, 1);
        assert_eq!(port.callback_depth(), 1);
        let payload = WireValue::text("host-answer");
        let accepted = port
            .accept_reply(sequence, Some(10), &WorkerResponse::Success { payload: payload.clone() })
            .unwrap();
        assert_eq!(accepted, payload);
        assert!(port.accept_reply(999, Some(10), &WorkerResponse::Success { payload: payload.clone() }).is_err());
        port.operations.pop();
        port.release_request();
        assert_eq!(port.callback_depth(), 0);
    }
}
