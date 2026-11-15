// SPDX-License-Identifier: GPL-2.0-or-later
//! Loading state.
//! Port of `src/app/bootstrap/loading.ts` (`serviceLoading`):
//! the frame/deadline state of an asynchronous load.

/// `LoadingState` in `src/app/bootstrap/loading.ts`.
#[derive(Clone, Debug, Default)]
pub struct LoadingState {
    pub complete: bool,
    pub frame_pending: bool,
    pub failed: bool,
    /// Retains the service failure message (TS `state.failure.error`).
    pub failure: Option<String>,
    /// `state.wake` in TS: the operation wakes the service loop.
    pub wake: bool,
}

impl LoadingState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Next-frame handshake.
    pub fn next_frame(&mut self) -> bool {
        if self.failed {
            return false;
        }
        self.frame_pending = true;
        self.wake = true;
        true
    }

    pub fn frame_ready(&mut self) -> bool {
        let ready = self.frame_pending;
        self.frame_pending = false;
        self.wake = false;
        ready
    }

    pub fn fail(&mut self) {
        self.failed = true;
        self.complete = true;
        self.frame_pending = false;
        self.wake = true;
    }

    /// Fail with a retained error message (TS `state.failure = { error }`).
    pub fn fail_with(&mut self, error: impl Into<String>) {
        self.failed = true;
        self.complete = true;
        self.frame_pending = false;
        self.failure = Some(error.into());
        self.wake = true;
    }

    pub fn complete(&mut self) {
        self.complete = true;
        self.frame_pending = false;
        self.wake = true;
    }

    /// Maximum wait between service beats (idle heartbeat 50 ms).
    pub const SERVICE_INTERVAL_MS: u64 = 50;
    /// Fast wake when the operation requests a frame (0 ms yield in TS).
    pub const FRAME_YIELD_MS: u64 = 0;
}

/// Shared state for the threaded `serviceLoading` loop (`loading.ts`).
#[derive(Debug)]
struct InnerShared {
    complete: bool,
    frame_pending: bool,
    failure: Option<String>,
    wake: bool,
}

/// Thread-safe handshake between the loading operation and the service loop.
/// Port of `LoadingState` + `createNextFrame` closure over `Arc<Mutex<Inner>>` + `Condvar`.
pub struct LoadingShared {
    inner: std::sync::Mutex<InnerShared>,
    cv: std::sync::Condvar,
}

impl LoadingShared {
    pub fn new() -> Self {
        Self {
            inner: std::sync::Mutex::new(InnerShared {
                complete: false,
                frame_pending: false,
                failure: None,
                wake: false,
            }),
            cv: std::sync::Condvar::new(),
        }
    }

    /// `createNextFrame` in TS: returns a handshake that rejects when the
    /// service beat failed, otherwise yields a frame rendezvous.
    pub fn next_frame(&self) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();
        if let Some(failure) = &inner.failure {
            return Err(failure.clone());
        }
        if inner.complete {
            return Ok(());
        }
        inner.frame_pending = true;
        inner.wake = true;
        self.cv.notify_all();
        // Wait until the service loop resolves the frame (clears `frame_pending`)
        // or the operation completes / fails.
        loop {
            if let Some(failure) = &inner.failure {
                return Err(failure.clone());
            }
            if inner.complete {
                return Ok(());
            }
            if !inner.frame_pending {
                return Ok(());
            }
            inner = self.cv.wait(inner).unwrap();
        }
    }

    pub fn is_complete(&self) -> bool {
        self.inner.lock().unwrap().complete
    }

    fn mark_complete(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.complete = true;
        inner.frame_pending = false;
        inner.wake = true;
        self.cv.notify_all();
    }

    fn fail(&self, error: String) {
        let mut inner = self.inner.lock().unwrap();
        inner.failure = Some(error.clone());
        inner.complete = true;
        inner.frame_pending = false;
        inner.wake = true;
        self.cv.notify_all();
    }

    fn fail_with(&self, error: String) {
        self.fail(error);
    }
}

impl std::fmt::Debug for LoadingShared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadingShared").finish()
    }
}

/// `serviceLoading` in TS: keeps the native window serviced while an
/// asynchronous loading operation owns it. The operation runs on a
/// worker thread; the main thread loops `service()` until completion,
/// resolving `next_frame` rendezvouses and waking on `state.wake`
/// with the 50 ms idle heartbeat falling back to a 0 ms yield on
/// frame requests (TS `setTimeout(finish, 50)` vs `setTimeout(finish, 0)`).
///
/// The operation is a closure receiving `Arc<LoadingShared>` and
/// awaiting `next_frame()`; the service closure is `() -> ()` and its
/// panic is retained as the operation's failure (TS `catch` sets
/// `state.failure { error }` and rejects the frame).
pub fn service_loading<T: Send + 'static>(
    operation: impl FnOnce(std::sync::Arc<LoadingShared>) -> Result<T, String> + Send + 'static,
    mut service: impl FnMut(),
) -> Result<T, String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    struct ServiceGuard {
        failure: Option<String>,
    }

    let shared = std::sync::Arc::new(LoadingShared::new());
    let (tx, rx) = mpsc::channel();
    let op_shared = shared.clone();
    let failed_flag = std::sync::Arc::new(AtomicBool::new(false));
    let failed_flag_clone = failed_flag.clone();

    let handle = std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            operation(op_shared.clone())
        }));
        // `pending.finally(() => { state.complete = true; state.wake?.(); })`
        op_shared.mark_complete();
        let _ = tx.send(result);
    });

    let mut service_failure: Option<String> = None;

    // TS loop: while (!state.complete) { service(); waiting?.resolve(); await wake/50ms }
    loop {
        let complete = shared.is_complete();
        let has_failure = shared.inner.lock().unwrap().failure.is_some();
        if complete && !has_failure {
            // Check if operation already finished and no pending frame remains.
            // Continue to drain one final service beat if the operation just completed.
            // Break when complete is observed.
            // We still need to allow the operation thread to finish; the `rx` recv below joins.
            // But to mimic TS (loop exits when complete), break immediately.
            // The extra service beat after completion is not needed.
            break;
        }
        if has_failure {
            break;
        }

        // `service()` beat (TS try block).
        let guard = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            service();
            ServiceGuard { failure: None }
        }));
        match guard {
            Ok(ServiceGuard { failure: None }) => {}
            Ok(ServiceGuard { failure: Some(err) }) => {
                service_failure = Some(err);
            }
            Err(panic) => {
                let message = if let Some(s) = panic.downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = panic.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "Loading service failed".to_string()
                };
                service_failure = Some(message);
            }
        }
        if let Some(ref failure) = service_failure {
            shared.fail(failure.clone());
            failed_flag.store(true, Ordering::SeqCst);
            // TS: state.failure = { error }; state.frame?.reject(error); await result; throw error
            break;
        }

        // `waiting?.resolve()` — resolve the rendezvoused frame.
        {
            let mut inner = shared.inner.lock().unwrap();
            if inner.frame_pending && inner.failure.is_none() {
                let had_pending = inner.frame_pending;
                inner.frame_pending = false;
                inner.wake = false;
                if had_pending {
                    shared.cv.notify_all();
                }
            }
        }

        // Await wake or 50 ms heartbeat. TS sets `state.wake` then
        // `if (state.frame !== undefined || state.complete) state.wake()`.
        // Here `wake` is set by `next_frame` before waiting; the service
        // loop wakes early via the Condvar.
        {
            let inner = shared.inner.lock().unwrap();
            if inner.complete {
                // short-circuit: complete wakes immediately
                drop(inner);
                continue;
            }
            // If a frame is pending, the operation is waiting for resolve;
            // use the 0 ms yield path — wake immediately to resolve it.
            let has_pending = inner.frame_pending;
            drop(inner);
            if has_pending {
                // Frame yield: 0 ms (next iteration will resolve it)
                // Still need a brief yield so the operation can observe.
                std::thread::sleep(Duration::from_millis(LoadingState::FRAME_YIELD_MS));
                continue;
            }
            // Idle heartbeat: 50 ms unless woken by `next_frame`.
            let inner = shared.inner.lock().unwrap();
            let (guard, _timeout) = shared
                .cv
                .wait_timeout_while(inner, Duration::from_millis(LoadingState::SERVICE_INTERVAL_MS), |inner| {
                    !inner.complete && inner.failure.is_none() && !inner.frame_pending
                })
                .unwrap();
            drop(guard);
        }
    }

    let result = rx.recv();

    // Join the operation thread (TS `await result`).
    let _ = handle.join();

    if let Some(failure) = service_failure {
        // TS catch path retained the service error even when the operation
        // also failed; it `await result` then `throw error`.
        return Err(failure);
    }

    match result {
        Ok(Ok(Ok(value))) => Ok(value),
        Ok(Ok(Err(err))) => {
            // Operation error propagates unless the service already failed.
            if let Some(failure) = shared.inner.lock().unwrap().failure.clone() {
                return Err(failure);
            }
            Err(err)
        }
        Ok(Err(panic)) => {
            let message = if let Some(s) = panic.downcast_ref::<&str>() {
                s.to_string()
            } else if let Some(s) = panic.downcast_ref::<String>() {
                s.clone()
            } else {
                "Loading operation panicked".to_string()
            };
            if let Some(failure) = shared.inner.lock().unwrap().failure.clone() {
                return Err(failure);
            }
            Err(message)
        }
        Err(_) => {
            if let Some(failure) = shared.inner.lock().unwrap().failure.clone() {
                return Err(failure);
            }
            Err("Loading operation panicked".to_string())
        }
    }
}

/// Synchronous `serviceLoading` driver for tests and sync hosts
/// (mirrors `service_loading` in `app_hosts_b.rs` but over `LoadingState`).
pub fn service_loading_sync<T>(
    mut operation: impl FnMut(&mut LoadingState) -> Result<T, String>,
    mut service: impl FnMut(),
) -> Result<T, String> {
    let mut state = LoadingState::new();
    let result = operation(&mut state);
    if state.failed {
        return Err(state
            .failure
            .clone()
            .unwrap_or_else(|| "Loading service failed".to_string()));
    }
    state.complete = true;
    while !state.complete {
        service();
        if state.frame_pending {
            state.frame_pending = false;
        }
        break;
    }
    result
}

/// Step pump for hosts that drive the loop externally (`LoadingPump` in TS).
pub struct LoadingPump {
    pub state: LoadingState,
}

impl LoadingPump {
    pub fn new() -> Self {
        Self { state: LoadingState::new() }
    }

    /// TS wake discipline: 0 ms when a frame was requested, otherwise 50 ms.
    pub fn wait_milliseconds(&self) -> u64 {
        if self.state.frame_pending {
            LoadingState::FRAME_YIELD_MS
        } else {
            LoadingState::SERVICE_INTERVAL_MS
        }
    }
}

impl Default for LoadingPump {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn loading_state() {
        let mut state = LoadingState::new();
        assert!(!state.complete);
        assert!(state.next_frame());
        assert!(state.frame_ready());
        assert!(!state.frame_ready());
        state.complete();
        assert!(state.complete);
        let mut state = LoadingState::new();
        state.fail();
        assert!(!state.next_frame());
        assert!(state.failed);
    }

    #[test]
    fn loading_state_failure_retained() {
        let mut state = LoadingState::new();
        assert!(state.next_frame());
        state.fail_with("boom");
        assert!(state.failed);
        assert_eq!(state.failure.as_deref(), Some("boom"));
        assert!(!state.next_frame());
        // failure keeps frame pending cleared — fail_with clears frame_pending
        assert!(!state.frame_ready());
        assert!(state.complete);
    }

    #[test]
    fn loading_pump_wake_discipline() {
        let mut pump = LoadingPump::new();
        assert_eq!(pump.wait_milliseconds(), LoadingState::SERVICE_INTERVAL_MS);
        pump.state.next_frame();
        assert_eq!(pump.wait_milliseconds(), LoadingState::FRAME_YIELD_MS);
    }

    #[test]
    fn threaded_service_loading_interleaves() {
        let service_calls = Arc::new(AtomicUsize::new(0));
        let service_calls_cloned = service_calls.clone();
        let result = service_loading(
            move |handle| {
                handle.next_frame().expect("frame should resolve");
                handle.next_frame().expect("second frame should resolve");
                Ok(42)
            },
            move || {
                service_calls_cloned.fetch_add(1, Ordering::SeqCst);
            },
        )
        .unwrap();
        assert_eq!(result, 42);
        assert!(service_calls.load(Ordering::SeqCst) > 0, "service should beat while loading");
    }

    #[test]
    fn threaded_service_loading_operation_error() {
        let result = service_loading(
            |_handle| Err::<i32, _>("operation failed".to_string()),
            || {},
        )
        .expect_err("operation error should propagate");
        assert_eq!(result, "operation failed");
    }

    #[test]
    fn threaded_service_loading_service_failure_rejects_frame() {
        let mut calls = 0usize;
        let result = service_loading(
            |handle| handle.next_frame().map(|_| 1),
            move || {
                calls += 1;
                if calls == 2 {
                    panic!("service boom");
                }
            },
        );
        assert_eq!(result.unwrap_err(), "service boom");
    }

    #[test]
    fn threaded_service_loading_immediate_complete() {
        let service_calls = Arc::new(AtomicUsize::new(0));
        let cloned = service_calls.clone();
        let result = service_loading(
            |_handle| Ok::<i32, String>(7),
            move || {
                cloned.fetch_add(1, Ordering::SeqCst);
            },
        )
        .unwrap();
        assert_eq!(result, 7);
    }
}
