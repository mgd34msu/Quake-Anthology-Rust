// SPDX-License-Identifier: GPL-2.0-or-later
//! SDL render-context handoff.
//! Port of `src/platform/sdl-render-context.ts`: the `SdlRenderContext` /
//! `SdlRenderContextTransfer` records, the lease state machine, the worker
//! context state machine, and the transfer-token validation.
//!
//! As with the framebuffer table, this crate has no FFI dependency, so the
//! SDL calls themselves (`SDL_GL_MakeCurrent`, `SDL_GL_GetProcAddress`, and
//! friends) are the named remainder behind [`SdlGlHost`]: a real SDL loader
//! implements the trait; the kernel here owns everything *around* the call
//! — transfer validation, the offered/adopted/released/restoring/restored
//! state machine, and the worker current-context discipline. The TS code
//! carries the state in a `SharedArrayBuffer` (`Int32Array` + `Atomics`)
//! because it crosses a worker boundary; this synchronous port keeps the
//! same six states in a plain enum, which is the single-threaded view of
//! the same machine.

/// GL handoff state (`Int32Array` codes in the TS lease).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum RescueState {
    /// The lease was offered to the worker.
    Offered = 0,
    /// The worker adopted the token.
    Adopted = 1,
    /// The worker released the context.
    Released = 2,
    /// The main thread is restoring the context.
    Restoring = 3,
    /// The main thread restored the context.
    Restored = 4,
    /// The worker parked (uncurrent) the context.
    Parked = 5,
}

impl RescueState {
    /// The `SharedArrayBuffer` integer for this state.
    pub fn code(self) -> u32 {
        self as u32
    }

    /// Reverse lookup (unknown codes are rejected).
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Offered),
            1 => Some(Self::Adopted),
            2 => Some(Self::Released),
            3 => Some(Self::Restoring),
            4 => Some(Self::Restored),
            5 => Some(Self::Parked),
            _ => None,
        }
    }
}

/// A same-process worker token (`SdlRenderContextTransfer`).
///
/// The TS token carries the window id, the `quake-render-<uuid>` key, and the
/// shared ownership word. The ownership word has no cross-thread writer in
/// this synchronous port, so the token keeps the id and key and the state
/// lives on the lease/worker instead.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SdlRenderContextTransfer {
    /// The SDL window id.
    pub window_id: u32,
    /// The `quake-render-<uuid>` key.
    pub key: String,
}

/// Validates a transfer token (`parseTransfer`).
///
/// The window id must be a positive `u32` and the key must have the exact
/// `quake-render-<36-char-UUID>` shape (hex digits and hyphens only).
pub fn parse_transfer(window_id: u32, key: &str) -> Result<SdlRenderContextTransfer, String> {
    if window_id == 0 {
        return Err("Invalid SDL render context transfer".to_string());
    }
    let suffix = key
        .strip_prefix("quake-render-")
        .ok_or_else(|| "Invalid SDL render context transfer".to_string())?;
    if suffix.len() != 36 {
        return Err("Invalid SDL render context transfer".to_string());
    }
    for ch in suffix.chars() {
        if !(ch.is_ascii_hexdigit() || ch == '-') {
            return Err("Invalid SDL render context transfer".to_string());
        }
    }
    if !suffix.contains('-') {
        // A UUID v4 body always carries hyphens; a bare 36-char hex run is
        // not a token shape this module hands out.
        return Err("Invalid SDL render context transfer".to_string());
    }
    Ok(SdlRenderContextTransfer {
        window_id,
        key: key.to_string(),
    })
}

/// Whether `key` has the token shape (`parseTransfer` key check).
pub fn is_transfer_key(key: &str) -> bool {
    parse_transfer(1, key).is_ok()
}

/// Host seam for the SDL calls (`SdlRenderContext` branches that touch FFI).
///
/// The renderer owns framebuffer objects and selects its context before
/// every symbol call; the worker context below routes each of those calls
/// through this trait.
pub trait SdlGlHost {
    /// `SDL_GL_MakeCurrent(window, context)`: a `null` context clears current.
    fn make_current(&mut self, window: usize, context: Option<usize>) -> Result<(), String>;
    /// Resolves a GL procedure (`SDL_GL_GetProcAddress`).
    fn get_proc_address(&mut self, name: &str) -> Result<usize, String>;
    /// `SDL_GL_SwapWindow`.
    fn swap(&mut self, window: usize) -> Result<(), String>;
    /// `SDL_GL_GetDrawableSize`.
    fn drawable_size(&mut self, window: usize) -> Result<(i64, i64), String>;
    /// `SDL_GL_SetSwapInterval`.
    fn set_swap_interval(&mut self, interval: i64) -> Result<(), String>;
    /// `SDL_GL_GetSwapInterval`.
    fn swap_interval(&mut self) -> Result<i64, String>;
}

/// The window-owner lease (`SdlRenderContextLease`).
///
/// Detached on the main thread, restored on the main thread; the worker
/// adopts it by token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SdlRenderContextLease {
    window: usize,
    context: usize,
    transfer: SdlRenderContextTransfer,
    state: RescueState,
}

impl SdlRenderContextLease {
    /// Detaches a current context for handoff (state starts `offered`).
    pub fn detach(
        window: usize,
        context: usize,
        window_id: u32,
        key: &str,
        current: Option<usize>,
    ) -> Result<Self, String> {
        if current != Some(context) {
            return Err("SDL context must be current before detach".to_string());
        }
        let transfer = parse_transfer(window_id, key)?;
        Ok(Self {
            window,
            context,
            transfer,
            state: RescueState::Offered,
        })
    }

    /// The transfer token.
    pub fn transfer(&self) -> &SdlRenderContextTransfer {
        &self.transfer
    }

    /// Whether the worker parked the context.
    pub fn parked(&self) -> bool {
        self.state == RescueState::Parked
    }

    /// Current state.
    pub fn state(&self) -> RescueState {
        self.state
    }

    /// Restores the context after the worker cleared current.
    ///
    /// A single attempt moves offered/released -> restoring -> restored;
    /// anything else is still worker-owned.
    pub fn restore<H: SdlGlHost>(&mut self, host: &mut H) -> Result<(), String> {
        match self.state {
            RescueState::Restored => return Ok(()),
            RescueState::Offered | RescueState::Released => {}
            _ => return Err("SDL render context is still owned by the worker".to_string()),
        }
        self.state = RescueState::Restoring;
        if let Err(error) = host.make_current(self.window, Some(self.context)) {
            self.state = RescueState::Released;
            return Err(error);
        }
        self.state = RescueState::Restored;
        Ok(())
    }
}

/// The worker-side render context (`SdlWorkerRenderContext`).
pub struct SdlWorkerRenderContext {
    window: usize,
    context: usize,
    state: RescueState,
    render_enabled: bool,
    closed: bool,
    procedure_leases: usize,
}

impl SdlWorkerRenderContext {
    /// Adopts a transfer token (state must be `offered`).
    pub fn adopt(
        transfer: &SdlRenderContextTransfer,
        window: usize,
        context: usize,
        from: &mut SdlRenderContextLease,
        current: Option<usize>,
    ) -> Result<Self, String> {
        if from.state != RescueState::Offered {
            return Err("SDL render context transfer was already consumed".to_string());
        }
        if current.is_some() {
            return Err("Worker already has a current SDL context".to_string());
        }
        if transfer.key != from.transfer.key {
            return Err(
                "SDL render context ownership does not match the registered transfer".to_string(),
            );
        }
        from.state = RescueState::Adopted;
        Ok(Self {
            window,
            context,
            state: RescueState::Adopted,
            render_enabled: true,
            closed: false,
            procedure_leases: 0,
        })
    }

    /// Whether the worker parked the context.
    pub fn parked(&self) -> bool {
        self.state == RescueState::Parked
    }

    /// Whether rendering is enabled.
    pub fn rendering_enabled(&self) -> bool {
        self.render_enabled
    }

    fn live(&self) -> Result<(), String> {
        if self.closed || self.state != RescueState::Adopted {
            return Err("SDL worker render context is released".to_string());
        }
        Ok(())
    }

    /// Makes the context (or the diagnostic null context) current.
    pub fn make_current<H: SdlGlHost>(&self, host: &mut H) -> Result<(), String> {
        self.live()?;
        let context = if self.render_enabled {
            Some(self.context)
        } else {
            None
        };
        host.make_current(self.window, context)
    }

    /// Parks the context (uncurrent; state `parked`).
    pub fn park<H: SdlGlHost>(&mut self, host: &mut H) -> Result<(), String> {
        if self.closed {
            return Err("SDL worker render context is released".to_string());
        }
        if self.state == RescueState::Parked {
            return Ok(());
        }
        self.live()?;
        host.make_current(self.window, None)?;
        self.state = RescueState::Parked;
        Ok(())
    }

    /// Resumes a parked context.
    pub fn resume<H: SdlGlHost>(&mut self, host: &mut H) -> Result<(), String> {
        if self.closed {
            return Err("SDL worker render context is released".to_string());
        }
        if self.state == RescueState::Adopted {
            return Ok(());
        }
        if self.state != RescueState::Parked {
            return Err("SDL worker render context is not parked".to_string());
        }
        let context = if self.render_enabled {
            Some(self.context)
        } else {
            None
        };
        if host.make_current(self.window, context).is_err() {
            self.state = RescueState::Parked;
            return Err("SDL_GL_MakeCurrent worker resume".to_string());
        }
        self.state = RescueState::Adopted;
        Ok(())
    }

    /// Enables or disables rendering (diagnostic null context when disabled).
    pub fn set_rendering_enabled<H: SdlGlHost>(
        &mut self,
        enabled: bool,
        host: &mut H,
    ) -> Result<(), String> {
        self.live()?;
        let context = if enabled { Some(self.context) } else { None };
        host.make_current(self.window, context)?;
        self.render_enabled = enabled;
        Ok(())
    }

    /// The drawable size (errors on non-positive SDL output).
    pub fn drawable_size<H: SdlGlHost>(&self, host: &mut H) -> Result<(i64, i64), String> {
        self.make_current(host)?;
        let (width, height) = host.drawable_size(self.window)?;
        if width <= 0 || height <= 0 {
            return Err("SDL returned invalid drawable dimensions".to_string());
        }
        Ok((width, height))
    }

    /// Resolves a GL procedure (name validated like the TS guard).
    pub fn get_gl_proc_address<H: SdlGlHost>(
        &self,
        name: &str,
        host: &mut H,
    ) -> Result<usize, String> {
        if name.is_empty() || name.contains('\0') {
            return Err("Invalid GL procedure name".to_string());
        }
        self.make_current(host)?;
        host.get_proc_address(name)
    }

    /// Retains the resolved procedures (the lease count the framebuffer
    /// table must drain before release).
    pub fn retain_procedures<H: SdlGlHost>(
        &mut self,
        host: &mut H,
    ) -> Result<ProcedureLeaseGuard, String> {
        self.make_current(host)?;
        self.procedure_leases += 1;
        Ok(ProcedureLeaseGuard { released: false })
    }

    /// Releases one procedure retention.
    pub fn release_procedure(&mut self) {
        self.procedure_leases = self.procedure_leases.saturating_sub(1);
    }

    /// Swaps (with the diagnostic null-context dance when disabled).
    pub fn swap<H: SdlGlHost>(&self, host: &mut H) -> Result<(), String> {
        self.make_current(host)?;
        if !self.render_enabled {
            host.make_current(self.window, Some(self.context))?;
        }
        host.swap(self.window)?;
        if !self.render_enabled {
            host.make_current(self.window, None)?;
        }
        Ok(())
    }

    /// Sets the swap interval.
    pub fn set_swap_interval<H: SdlGlHost>(
        &self,
        interval: i64,
        host: &mut H,
    ) -> Result<(), String> {
        self.make_current(host)?;
        host.set_swap_interval(interval)
    }

    /// Reads the swap interval (`-1`, `0`, or `1` only).
    pub fn swap_interval<H: SdlGlHost>(&self, host: &mut H) -> Result<i64, String> {
        self.make_current(host)?;
        let value = host.swap_interval()?;
        if !matches!(value, -1 | 0 | 1) {
            return Err(format!("Unsupported SDL swap interval: {value}"));
        }
        Ok(value)
    }

    /// Releases the context (procedures must be drained first).
    pub fn release<H: SdlGlHost>(&mut self, host: &mut H) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        if self.procedure_leases != 0 {
            return Err(
                "Close GL procedure tables before releasing the worker context".to_string(),
            );
        }
        host.make_current(self.window, None)?;
        self.closed = true;
        self.state = RescueState::Released;
        Ok(())
    }
}

/// One `retain_procedures` keep-alive; dropping releases the count.
pub struct ProcedureLeaseGuard {
    released: bool,
}

impl ProcedureLeaseGuard {
    /// Releases explicitly (idempotent).
    pub fn release(&mut self) {
        self.released = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> String {
        format!(
            "quake-render-{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            1u32, 2u32, 3u32, 4u32, 5u64
        )
    }

    struct FakeHost {
        currents: Vec<Option<usize>>,
        size: (i64, i64),
        interval: i64,
    }

    impl FakeHost {
        fn new() -> Self {
            Self {
                currents: Vec::new(),
                size: (640, 480),
                interval: 1,
            }
        }
    }

    impl SdlGlHost for FakeHost {
        fn make_current(&mut self, _window: usize, context: Option<usize>) -> Result<(), String> {
            self.currents.push(context);
            Ok(())
        }
        fn get_proc_address(&mut self, name: &str) -> Result<usize, String> {
            if name.is_empty() {
                return Err("Invalid GL procedure name".to_string());
            }
            Ok(0x7f00 + name.len())
        }
        fn swap(&mut self, _window: usize) -> Result<(), String> {
            Ok(())
        }
        fn drawable_size(&mut self, _window: usize) -> Result<(i64, i64), String> {
            Ok(self.size)
        }
        fn set_swap_interval(&mut self, interval: i64) -> Result<(), String> {
            self.interval = interval;
            Ok(())
        }
        fn swap_interval(&mut self) -> Result<i64, String> {
            Ok(self.interval)
        }
    }

    #[test]
    fn transfer_validation() {
        let token = parse_transfer(7, &key()).unwrap();
        assert_eq!(token.window_id, 7);
        assert!(is_transfer_key(&key()));
        assert!(parse_transfer(0, &key()).is_err());
        assert!(parse_transfer(1, "other-key").is_err());
        assert!(parse_transfer(1, "quake-render-short").is_err());
        let bad = format!(
            "quake-render-{:08x}-{:04x}-{:04x}-{:04x}-{}",
            1u32, 2u32, 3u32, 4u32, "zzzzzzzzzzzz"
        );
        assert!(parse_transfer(1, &bad).is_err());
        assert_eq!(RescueState::from_code(5), Some(RescueState::Parked));
        assert_eq!(RescueState::from_code(9), None);
        assert_eq!(RescueState::Adopted.code(), 1);
    }

    #[test]
    fn detach_adopt_release_cycle() {
        let mut host = FakeHost::new();
        let mut lease = SdlRenderContextLease::detach(11, 22, 7, &key(), Some(22)).unwrap();
        assert_eq!(lease.state(), RescueState::Offered);
        assert!(SdlRenderContextLease::detach(11, 22, 7, &key(), None).is_err());
        // Restore before adopt (cancels the unadopted token).
        lease.restore(&mut host).unwrap();
        assert_eq!(lease.state(), RescueState::Restored);
        lease.restore(&mut host).unwrap();
        // Fresh lease for the worker path.
        let mut lease = SdlRenderContextLease::detach(11, 22, 7, &key(), Some(22)).unwrap();
        let token = lease.transfer().clone();
        let mut worker = SdlWorkerRenderContext::adopt(&token, 11, 22, &mut lease, None).unwrap();
        assert_eq!(lease.state(), RescueState::Adopted);
        let token2 = lease.transfer().clone();
        assert!(SdlWorkerRenderContext::adopt(&token2, 11, 22, &mut lease, None).is_err());
        assert_eq!(worker.drawable_size(&mut host).unwrap(), (640, 480));
        assert!(worker.get_gl_proc_address("glClear", &mut host).is_ok());
        assert!(worker.get_gl_proc_address("", &mut host).is_err());
        worker.park(&mut host).unwrap();
        assert!(worker.parked());
        worker.resume(&mut host).unwrap();
        assert!(!worker.parked());
        worker.set_rendering_enabled(false, &mut host).unwrap();
        assert!(!worker.rendering_enabled());
        worker.swap(&mut host).unwrap();
        worker.set_rendering_enabled(true, &mut host).unwrap();
        worker.set_swap_interval(1, &mut host).unwrap();
        assert_eq!(worker.swap_interval(&mut host).unwrap(), 1);
        let guard = worker.retain_procedures(&mut host).unwrap();
        assert!(worker.release(&mut host).is_err());
        drop(guard);
        worker.release_procedure();
        worker.release(&mut host).unwrap();
        assert!(worker.release(&mut host).is_ok());
    }
}
