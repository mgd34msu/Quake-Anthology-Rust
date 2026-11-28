// SPDX-License-Identifier: GPL-2.0-or-later
//! Frontend worker renderer: packet queueing over the render-thread
//! transport. Port of `src/render/worker.ts` (facade + backend facet).
//!
//! `WorkerRenderer` drives `WireEncoder` and a `WorkerTransportPeer`
//! seam (TS `RenderWorkerTransport`; the Node `worker_threads` plumbing
//! is staged out in `worker_transport`). `WorkerDescription`/description
//! decode and the 8 MiB command-packet splitting are verbatim.
//!
//! The callback table (`callbacks`) stores handles confined to one
//! synchronous `call` round-trip: inserted and removed by
//! `with_object_opacity` in the same stack frame (the TS try/finally),
//! so the raw handles never outlive the cycle. The `draw_show_image`
//! wire resolves staged ordinal-only images through the encoder's
//! registry (registered via image ops first), matching the TS
//! `encoder.image()` contract.

use crate::execution::{
    ExecutionCommand as StagedCommand, PreparedBackendDraw, RenderViewState, RendererBackend,
    RendererDrawBuffer,
};
use crate::image_journal::RenderImageJournal;
use crate::resources::{ImageLevel, ImageResourceOperation, RendererResourceOwner};
use crate::submissions::{DrawBatch, Rect, RenderOperation, RendererImage};
use crate::worker_protocol::{
    decode_image_level, encode_view_state, wire_boolean, wire_integer, wire_list, wire_number,
    wire_record, wire_string, WireError, WireValue,
};
use std::rc::Rc;

/// Packet ceiling in `WorkerRenderer.execute` (`8 * 1024 * 1024`).
pub const PACKET_BYTES: usize = 8 * 1024 * 1024;

/// Transport seam staged for `RenderWorkerTransport` in
/// `render/worker-transport.ts`.
pub trait WorkerTransportPeer {
    fn issue(&mut self, payload: &WireValue);
    fn call(&mut self, payload: &WireValue) -> WireValue;
    fn synchronize(&mut self);
    fn close(&mut self);
    fn is_closed(&self) -> bool;
}

/// `DriverDescription` fold of `WorkerDescription.driver`.
#[derive(Debug, Clone, PartialEq)]
pub struct DriverDescription {
    pub vendor: String,
    pub renderer: String,
    pub version: String,
    pub shading_language: String,
}

/// `GlConfig` fold of `WorkerDescription.glConfig`.
#[derive(Debug, Clone, PartialEq)]
pub struct GlConfig {
    pub max_texture_size: u64,
    pub texture_units: u64,
    pub color_bits: u64,
    pub depth_bits: u64,
    pub stereo_enabled: bool,
}

/// `WorkerDescription` in `render/worker.ts`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkerDescription {
    pub backend: String,
    pub width: u64,
    pub height: u64,
    pub stencil_bits: u64,
    pub swap_interval: i8,
    pub driver: Option<DriverDescription>,
    pub gl_config: Option<GlConfig>,
}

fn err(message: &str) -> WireError {
    WireError(message.to_string())
}

fn wire_interval(value: &WireValue) -> Result<i8, WireError> {
    match value {
        WireValue::Number(next) if *next == -1.0 || *next == 0.0 || *next == 1.0 => Ok(*next as i8),
        _ => Err(err("Invalid render worker swap interval")),
    }
}

fn field2<'v>(record: &'v [(String, WireValue)], key: &str) -> Result<&'v WireValue, WireError> {
    record
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
        .ok_or_else(|| err("Invalid render worker record"))
}

/// `description` in `render/worker.ts`.
pub fn decode_description(value: &WireValue) -> Result<WorkerDescription, WireError> {
    let p = wire_record(value)?;
    let backend = p
        .iter()
        .find(|(name, _)| name == "backend")
        .map(|(_, value)| wire_string(value))
        .transpose()?
        .ok_or_else(|| err("Invalid render worker backend"))?;
    if backend != "cpu" && backend != "gl" {
        return Err(err("Invalid render worker backend"));
    }
    let interval = p
        .iter()
        .find(|(name, _)| name == "swapInterval")
        .map(|(_, value)| wire_interval(value))
        .transpose()?
        .ok_or_else(|| err("Invalid render worker swap interval"))?;
    let field = |name: &str| {
        p.iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    };
    let driver = match field("driver") {
        Some(WireValue::Null) | None => None,
        Some(value) => {
            let driver = wire_record(value)?;
            Some(DriverDescription {
                vendor: wire_string(field2(driver, "vendor")?)?,
                renderer: wire_string(field2(driver, "renderer")?)?,
                version: wire_string(field2(driver, "version")?)?,
                shading_language: wire_string(field2(driver, "shadingLanguage")?)?,
            })
        }
    };
    let gl_config = match field("glConfig") {
        Some(WireValue::Null) | None => None,
        Some(value) => {
            let config = wire_record(value)?;
            Some(GlConfig {
                max_texture_size: wire_integer(field2(config, "maxTextureSize")?)?,
                texture_units: wire_integer(field2(config, "textureUnits")?)?,
                color_bits: wire_integer(field2(config, "colorBits")?)?,
                depth_bits: wire_integer(field2(config, "depthBits")?)?,
                stereo_enabled: wire_boolean(field2(config, "stereoEnabled")?)?,
            })
        }
    };
    Ok(WorkerDescription {
        backend,
        width: wire_integer(field("width").ok_or_else(|| err("Invalid render worker integer"))?)?,
        height: wire_integer(field("height").ok_or_else(|| err("Invalid render worker integer"))?)?,
        stencil_bits: wire_integer(
            field("stencilBits").ok_or_else(|| err("Invalid render worker integer"))?,
        )?,
        swap_interval: interval,
        driver,
        gl_config,
    })
}

/// `wireBytes` in `render/worker.ts`.
pub fn wire_bytes(value: &WireValue) -> usize {
    match value {
        WireValue::Null | WireValue::Bool(_) | WireValue::Number(_) => 8,
        WireValue::U8(data) => data.len(),
        WireValue::F32(data) => data.len() * 4,
        WireValue::F64(data) => data.len() * 8,
        WireValue::Text(next) => next.len() * 2,
        WireValue::List(items) => {
            let mut bytes = 16;
            for item in items {
                bytes += wire_bytes(item);
            }
            bytes
        }
        WireValue::Record(fields) => {
            let mut bytes = 16;
            for (_, item) in fields {
                bytes += wire_bytes(item);
            }
            bytes
        }
    }
}

/// One frontend worker renderer over a transport peer.
pub struct WorkerRenderer {
    owner: Rc<RendererResourceOwner>,
    transport: Option<Box<dyn WorkerTransportPeer>>,
    metadata: Option<WorkerDescription>,
    encoder: crate::worker_protocol::WireEncoder,
    journal: RenderImageJournal,
    swap: Box<dyn FnMut(Option<ImageLevel>, &[u64])>,
    suffix: Vec<WireValue>,
    callback_depth: u32,
    next_draw: u64,
    next_callback: u64,
    callbacks: std::collections::HashMap<u64, *mut dyn FnMut(&mut dyn RendererBackend)>,
    draws: std::collections::HashSet<u64>,
    parked: bool,
    closed: bool,
}

impl WorkerRenderer {
    /// `new WorkerRenderer` (private in TS; construction staged
    /// behind `open`).
    pub fn new(
        owner: Rc<RendererResourceOwner>,
        transport: Box<dyn WorkerTransportPeer>,
        journal: RenderImageJournal,
        swap: Box<dyn FnMut(Option<ImageLevel>, &[u64])>,
    ) -> Self {
        WorkerRenderer {
            encoder: crate::worker_protocol::WireEncoder::new(owner.clone()),
            owner,
            transport: Some(transport),
            metadata: None,
            journal,
            swap,
            suffix: Vec::new(),
            callback_depth: 0,
            next_draw: 1,
            next_callback: 1,
            callbacks: std::collections::HashMap::new(),
            draws: std::collections::HashSet::new(),
            parked: false,
            closed: false,
        }
    }

    /// The renderer owner.
    pub fn owner(&self) -> &Rc<RendererResourceOwner> {
        &self.owner
    }

    /// Seed the initial description (TS: `transport.description` after
    /// `open`).
    pub fn seed_description(&mut self, description: WireValue) -> Result<(), WireError> {
        self.metadata = Some(decode_description(&description)?);
        Ok(())
    }

    /// Expose the wire encoder for the worker-side staging of
    /// `dispatchHost` (the runtime owns its own decoder).
    pub fn encoder_mut(&mut self) -> &mut crate::worker_protocol::WireEncoder {
        &mut self.encoder
    }

    fn connection(&mut self) -> Result<&mut dyn WorkerTransportPeer, WireError> {
        match &mut self.transport {
            Some(transport) if !self.closed => Ok(&mut **transport),
            _ => Err(err("Render worker is not open")),
        }
    }

    /// `description` getter (throws before initialization).
    pub fn description(&self) -> Result<&WorkerDescription, WireError> {
        match &self.metadata {
            Some(metadata) => Ok(metadata),
            None => Err(err("Render worker is not initialized")),
        }
    }

    /// `call` in `render/worker.ts`.
    fn call(&mut self, payload: WireValue) -> Result<WireValue, WireError> {
        if self.parked {
            return Err(err("Render context is parked for an SDL window change"));
        }
        let transport = self.connection()?;
        Ok(transport.call(&payload))
    }

    /// `synchronize` in `render/worker.ts`.
    pub fn synchronize(&mut self) -> Result<(), WireError> {
        self.connection()?.synchronize();
        Ok(())
    }

    /// Host-request dispatch (`dispatchHost` in `render/worker.ts`).
    fn dispatch_host(&mut self, payload: &WireValue) -> Result<WireValue, WireError> {
        let request = wire_record(payload)?;
        let kind = request
            .iter()
            .find(|(name, _)| name == "kind")
            .map(|(_, value)| wire_string(value))
            .transpose()?
            .ok_or_else(|| err("Unknown render worker host request"))?;
        match kind.as_str() {
            "image-applied" => {
                let token = wire_integer(field2(request, "token")?)?;
                let operation = self.encoder.acknowledge(token)?;
                self.journal.record(operation).map_err(WireError)?;
                Ok(WireValue::Null)
            }
            "dynamic-image" => {
                // Staged: the encoder registry holds the identity; the
                // resolver arrives with the platform layer.
                let token = wire_integer(field2(request, "token")?)?;
                let _ = self.encoder.source(token)?;
                Ok(WireValue::Null)
            }
            "pending-images" => {
                let pending = std::mem::take(&mut self.suffix);
                Ok(WireValue::List(pending))
            }
            "opacity-callback" => {
                let callback = wire_integer(field2(request, "callback")?)?;
                let slot = self
                    .callbacks
                    .get(&callback)
                    .copied()
                    .ok_or_else(|| err("Unknown render worker opacity callback"))?;
                // The handle is confined to this synchronous call cycle
                // (inserted and removed by `with_object_opacity`).
                let backend: &mut dyn RendererBackend = self;
                unsafe { (&mut *slot)(backend) };
                Ok(WireValue::Null)
            }
            "swap" => {
                let image = match request
                    .iter()
                    .find(|(name, _)| name == "image")
                    .map(|(_, value)| value)
                {
                    Some(WireValue::Null) | None => None,
                    Some(value) => Some(decode_image_level(value)?),
                };
                let captures = match request
                    .iter()
                    .find(|(name, _)| name == "captures")
                    .map(|(_, value)| value)
                {
                    Some(value) => {
                        let captures = wire_list(value)?;
                        captures
                            .iter()
                            .map(wire_integer)
                            .collect::<Result<Vec<_>, _>>()?
                    }
                    None => Vec::new(),
                };
                (self.swap)(image, &captures);
                Ok(WireValue::Null)
            }
            _ => Err(err("Unknown render worker host request")),
        }
    }

    /// Synchronous host-request entry (`hostRequest` in
    /// `render/worker.ts`).
    pub fn host_request(&mut self, payload: &WireValue) -> WireValue {
        self.callback_depth += 1;
        let result = self.dispatch_host(payload);
        self.callback_depth -= 1;
        match result {
            Ok(value) => value,
            Err(error) => crate::worker_protocol::worker_failure(&error.0),
        }
    }

    /// `execute` in `render/worker.ts`: 8 MiB packet splitting with an
    /// indivisible oversized-command barrier.
    pub fn execute(
        &mut self,
        commands: &[StagedCommand],
        captures: &[u64],
        suffix_operations: &[ImageResourceOperation],
    ) -> Result<(), WireError> {
        if self.callback_depth != 0 {
            return Err(err("Cannot submit a frame during a render callback"));
        }
        self.synchronize()?;
        if self.draws.is_empty() {
            self.encoder.clear_sources();
        }
        for operation in suffix_operations {
            self.suffix.push(self.encoder.image_operation(operation));
        }
        let mut pending: Vec<WireValue> = Vec::new();
        let mut bytes = 0usize;
        let mut armed: &[u64] = captures;
        for command in commands {
            let encoded = self.encoder.command(
                command,
                if matches!(command, StagedCommand::SwapBuffers { .. }) {
                    armed
                } else {
                    &[]
                },
            );
            if matches!(command, StagedCommand::SwapBuffers { .. }) {
                armed = &[];
            }
            let size = wire_bytes(&encoded);
            if !pending.is_empty() && bytes + size > PACKET_BYTES {
                self.issue_packet(&pending, false)?;
                pending = Vec::new();
                bytes = 0;
            }
            pending.push(encoded);
            bytes += size;
            if bytes > PACKET_BYTES {
                self.issue_packet(&pending, false)?;
                pending = Vec::new();
                bytes = 0;
                self.synchronize()?;
            }
        }
        self.issue_packet(&pending, true)
    }

    fn issue_packet(
        &mut self,
        commands: &[WireValue],
        final_packet: bool,
    ) -> Result<(), WireError> {
        let payload = WireValue::record(vec![
            ("kind", WireValue::text("execute")),
            ("commands", WireValue::List(commands.to_vec())),
            ("final", WireValue::Bool(final_packet)),
        ]);
        self.connection()?.issue(&payload);
        Ok(())
    }

    /// `resize` in `render/worker.ts`.
    pub fn resize(&mut self, width: u64, height: u64) -> Result<(), WireError> {
        let (old_width, old_height) = {
            let description = self.description()?;
            (description.width, description.height)
        };
        if width == old_width && height == old_height {
            return Ok(());
        }
        let payload = WireValue::record(vec![
            ("kind", WireValue::text("resize")),
            ("width", WireValue::Number(width as f64)),
            ("height", WireValue::Number(height as f64)),
        ]);
        let result = self.call(payload)?;
        self.metadata = Some(decode_description(&result)?);
        Ok(())
    }

    /// `setOutputGamma` in `render/worker.ts`.
    pub fn set_output_gamma(&mut self, gamma: f64) -> Result<(), WireError> {
        self.call(WireValue::record(vec![
            ("kind", WireValue::text("gamma")),
            ("gamma", WireValue::Number(gamma)),
        ]))?;
        Ok(())
    }

    /// `setSwapInterval` in `render/worker.ts`.
    pub fn set_swap_interval(&mut self, interval: i8) -> Result<(), WireError> {
        self.call(WireValue::record(vec![
            ("kind", WireValue::text("swap-interval")),
            ("interval", WireValue::Number(interval as f64)),
        ]))?;
        let result = self.call(WireValue::record(vec![(
            "kind",
            WireValue::text("description"),
        )]))?;
        self.metadata = Some(decode_description(&result)?);
        Ok(())
    }

    /// `readPixels` in `render/worker.ts`.
    pub fn read_pixels(&mut self) -> Result<ImageLevel, WireError> {
        let result = self.call(WireValue::record(vec![("kind", WireValue::text("pixels"))]))?;
        decode_image_level(&result)
    }

    /// `withParkedContexts` in `render/worker.ts`: parks registered GL
    /// contexts around SDL window changes. Rust staging takes the
    /// registered contexts explicitly; auto-registration lands with the
    /// GL/SDL platform.
    pub fn with_parked_contexts<T>(
        renderers: &mut [WorkerRenderer],
        operation: impl FnOnce() -> T,
    ) -> Result<T, WireError> {
        let mut parked: Vec<usize> = Vec::new();
        let mut failure: Option<WireError> = None;
        for (index, renderer) in renderers.iter_mut().enumerate() {
            if renderer.parked {
                continue;
            }
            if renderer.callback_depth != 0 {
                failure = Some(err("Cannot change SDL windows during a render callback"));
                break;
            }
            let payload = WireValue::record(vec![("kind", WireValue::text("park"))]);
            match renderer.connection() {
                Ok(transport) => {
                    transport.call(&payload);
                    renderer.parked = true;
                    parked.push(index);
                }
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            }
        }
        let result = if failure.is_none() {
            Ok(operation())
        } else {
            Err(failure.take().unwrap())
        };
        let mut resume_failures: Vec<WireError> = Vec::new();
        for index in parked.iter().rev() {
            let renderer = &mut renderers[*index];
            if renderer.closed {
                continue;
            }
            let payload = WireValue::record(vec![("kind", WireValue::text("resume"))]);
            match renderer.connection() {
                Ok(transport) => {
                    transport.call(&payload);
                    renderer.parked = false;
                }
                Err(error) => resume_failures.push(error),
            }
        }
        if !resume_failures.is_empty() {
            return Err(WireError(
                "SDL window change could not resume its render workers".to_string(),
            ));
        }
        result
    }

    /// `close` in `render/worker.ts`.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        if let Some(transport) = &mut self.transport {
            transport.close();
        }
        if self
            .transport
            .as_ref()
            .map(|t| t.is_closed())
            .unwrap_or(true)
        {
            self.closed = true;
            self.encoder.clear();
            self.callbacks.clear();
            self.draws.clear();
        }
    }

    /// `width` in `render/worker.ts`.
    pub fn width(&self) -> Result<u64, WireError> {
        Ok(self.description()?.width)
    }

    /// `height` in `render/worker.ts`.
    pub fn height(&self) -> Result<u64, WireError> {
        Ok(self.description()?.height)
    }

    /// `stencilBits` in `render/worker.ts`.
    pub fn stencil_bits(&self) -> Result<u64, WireError> {
        Ok(self.description()?.stencil_bits)
    }
}

impl RendererBackend for WorkerRenderer {
    fn width(&self) -> u32 {
        self.metadata.as_ref().map(|d| d.width as u32).unwrap_or(0)
    }

    fn height(&self) -> u32 {
        self.metadata.as_ref().map(|d| d.height as u32).unwrap_or(0)
    }

    fn stencil_bits(&self) -> u32 {
        self.metadata
            .as_ref()
            .map(|d| d.stencil_bits as u32)
            .unwrap_or(0)
    }

    fn apply_image_resource(&mut self, operation: &ImageResourceOperation) {
        let payload = WireValue::record(vec![
            ("kind", WireValue::text("image")),
            ("operation", self.encoder.image_operation(operation)),
        ]);
        let _ = self.call(payload);
    }

    fn prepare_geometry(&mut self, batch: &DrawBatch) -> Box<dyn PreparedBackendDraw> {
        let id = self.next_draw;
        self.next_draw += 1;
        let payload = WireValue::record(vec![
            ("kind", WireValue::text("prepare")),
            ("id", WireValue::Number(id as f64)),
            ("batch", self.encoder.batch(batch)),
        ]);
        let _ = self.call(payload);
        self.draws.insert(id);
        Box::new(WorkerPrepared {
            id,
            renderer: self as *mut WorkerRenderer,
        })
    }

    fn with_object_opacity(
        &mut self,
        opacity: f64,
        draw: &mut dyn FnMut(&mut dyn RendererBackend),
    ) {
        let callback = self.next_callback;
        self.next_callback += 1;
        // SAFETY: lifetime laundering for the TS try/finally table — the
        // entry is inserted and removed by this same call frame, and
        // the closure is only invoked from `host_request` during the
        // synchronous `call` round-trip below. The raw handle never
        // outlives this frame.
        let slot: *mut (dyn FnMut(&mut dyn RendererBackend) + 'static) = unsafe {
            std::mem::transmute::<
                *mut dyn FnMut(&mut dyn RendererBackend),
                *mut (dyn FnMut(&mut dyn RendererBackend) + 'static),
            >(draw)
        };
        self.callbacks.insert(callback, slot);
        struct CallbackGuard {
            callbacks: *mut std::collections::HashMap<
                u64,
                *mut (dyn FnMut(&mut dyn RendererBackend) + 'static),
            >,
            id: u64,
        }
        impl Drop for CallbackGuard {
            fn drop(&mut self) {
                // SAFETY: `self.callbacks` outlives the guard within `with_object_opacity`.
                unsafe {
                    (*self.callbacks).remove(&self.id);
                }
            }
        }
        let _guard = CallbackGuard {
            callbacks: &mut self.callbacks as *mut _,
            id: callback,
        };
        let payload = WireValue::record(vec![
            ("kind", WireValue::text("opacity")),
            ("opacity", WireValue::Number(opacity)),
            ("callback", WireValue::Number(callback as f64)),
        ]);
        let _ = self.call(payload);
    }

    fn begin_view(&mut self, view: &RenderViewState) {
        let payload = WireValue::record(vec![
            ("kind", WireValue::text("begin-view")),
            ("view", encode_view_state(view)),
        ]);
        let _ = self.call(payload);
    }

    fn draw_immediate(&mut self, operation: &RenderOperation) {
        let payload = WireValue::record(vec![
            ("kind", WireValue::text("immediate")),
            ("operation", self.encoder.operation(operation)),
        ]);
        let _ = self.call(payload);
    }

    fn select_draw_buffer(&mut self, buffer: RendererDrawBuffer, clear: bool) {
        let payload = WireValue::record(vec![
            ("kind", WireValue::text("draw-buffer")),
            (
                "buffer",
                match buffer {
                    RendererDrawBuffer::Front => WireValue::text("front"),
                    RendererDrawBuffer::Back => WireValue::text("back"),
                    RendererDrawBuffer::BackLeft => WireValue::text("back-left"),
                    RendererDrawBuffer::BackRight => WireValue::text("back-right"),
                },
            ),
            ("clear", WireValue::Bool(clear)),
        ]);
        let _ = self.call(payload);
    }

    fn read_stencil_overdraw(&mut self, destination: &mut [u8]) {
        let payload = WireValue::record(vec![
            ("kind", WireValue::text("stencil")),
            ("length", WireValue::Number(destination.len() as f64)),
        ]);
        if let Ok(WireValue::U8(data)) = self.call(payload) {
            let copy_len = destination.len().min(data.len());
            destination[..copy_len].copy_from_slice(&data[..copy_len]);
        }
    }

    fn read_depth_pixel(&mut self, window_x: f64, window_y: f64) -> f64 {
        let payload = WireValue::record(vec![
            ("kind", WireValue::text("depth")),
            ("x", WireValue::Number(window_x)),
            ("y", WireValue::Number(window_y)),
        ]);
        match self.call(payload) {
            Ok(result) => wire_number(&result).unwrap_or(0.0),
            Err(_) => 0.0,
        }
    }

    fn draw_show_image(&mut self, image: &RendererImage, rect: &Rect, proportional: bool) {
        let payload = WireValue::record(vec![
            ("kind", WireValue::text("show-image")),
            ("image", self.encoder.staged_image(image.ordinal)),
            ("rect", crate::worker_protocol::wire_rect_encode(rect)),
            ("proportional", WireValue::Bool(proportional)),
        ]);
        let _ = self.call(payload);
    }

    fn clear_color_buffer(&mut self) {
        let _ = self.call(WireValue::record(vec![(
            "kind",
            WireValue::text("clear-color"),
        )]));
    }

    fn finish(&mut self) {
        let _ = self.call(WireValue::record(vec![("kind", WireValue::text("finish"))]));
    }

    fn set_output_gamma(&mut self, gamma: f64) {
        let _ = self.set_output_gamma(gamma);
    }

    fn set_overdraw_measurement(&mut self, enabled: bool) {
        let _ = self.call(WireValue::record(vec![
            ("kind", WireValue::text("overdraw")),
            ("enabled", WireValue::Bool(enabled)),
        ]));
    }

    fn read_rgba_pixels(&mut self) -> Vec<u8> {
        match self.read_pixels() {
            Ok(level) => level.pixels,
            Err(_) => Vec::new(),
        }
    }
}

/// One live prepared draw: callbacks into the owning renderer by draw
/// id. The handle is consumed by the same stack frame that created it
/// (executor draw cycle), so the back-pointer is confined to that
/// cycle (TS closures close over the renderer identically).
struct WorkerPrepared {
    id: u64,
    renderer: *mut WorkerRenderer,
}

impl WorkerPrepared {
    fn call(&mut self, extra: Vec<(&str, WireValue)>) {
        let mut fields = vec![
            ("kind", WireValue::text("prepared")),
            ("id", WireValue::Number(self.id as f64)),
        ];
        fields.extend(extra);
        unsafe { (*self.renderer).call(WireValue::record(fields)) }.ok();
    }
}

impl PreparedBackendDraw for WorkerPrepared {
    fn begin(&mut self) {
        self.call(vec![("phase", WireValue::text("begin"))]);
    }

    fn apply_texture(&mut self, unit: u32, binding: &crate::submissions::TextureBinding) {
        let wire = unsafe { (*self.renderer).encoder.binding(binding) };
        self.call(vec![
            ("phase", WireValue::text("texture")),
            ("unit", WireValue::Number(unit as f64)),
            ("texture", wire),
        ]);
    }

    fn draw(&mut self) {
        self.call(vec![("phase", WireValue::text("draw"))]);
    }

    fn cleanup(&mut self) {
        let id = self.id;
        self.call(vec![("phase", WireValue::text("cleanup"))]);
        unsafe {
            (*self.renderer).draws.remove(&id);
        }
    }
}
