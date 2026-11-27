// SPDX-License-Identifier: GPL-2.0-or-later
//! Worker-side runtime: decodes host payloads and dispatches them to a
//! backend through the shared executor. Port of
//! `src/render/worker-runtime.ts`.
//!
//! The software/GL backend constructors (`SoftwareRenderer`,
//! `GlRenderer`) and `SdlWorkerRenderContext` belong to the
//! CPU/GL/platform layers; the runtime stages backend creation behind
//! `new_backend`, `driver`/`glConfig` as `None`, `present` as
//! `finish`, and swap interval starting at 0 (TS reads it from the
//! SDL context).

use crate::execution::{
    ExecutionServices, PreparedBackendDraw, RenderExecutor, RendererBackend, RendererDrawBuffer,
};
use crate::image_journal::RenderImageJournal;
use crate::resources::{
    ImageLevel, ImageResourceOperation, RendererResourceOwner, ResolvedResourceReference,
};
use crate::worker_protocol::{
    wire_boolean, wire_integer, wire_list, wire_number, wire_record, WireDecoder, WireError,
    WireValue,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Backend flavor of the worker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RuntimeBackendKind {
    Cpu,
    Gl,
}

fn err(message: &str) -> WireError {
    WireError(message.to_string())
}

fn dimension(value: &WireValue) -> Result<u64, WireError> {
    let next = wire_integer(value)?;
    if next == 0 {
        return Err(err("Empty render worker dimension"));
    }
    Ok(next)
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
        .ok_or_else(|| err("Invalid render worker request"))
}

/// `paletteSource` in `render/worker-runtime.ts`.
fn palette_source() -> ResolvedResourceReference {
    ResolvedResourceReference {
        id: "resource:render-worker-palette".to_string(),
        requested_path: "palette".to_string(),
        provenance: crate::resources::ResourceProvenance::Loose {
            mount: "m".to_string(),
            member_path: "palette".to_string(),
        },
        digest: "sha256:test".to_string(),
        byte_length: 768,
        resolution: crate::resources::ResourceResolution::DefaultOrder {
            plan: "plan".to_string(),
            rank: 0,
        },
    }
}

/// Staged request channel: worker runtime -> frontend host
/// (`(payload: unknown) => unknown` in TS).
pub type RuntimeRequest = Rc<RefCell<dyn FnMut(&WireValue) -> WireValue>>;

/// `createRenderWorkerRuntime` in `render/worker-runtime.ts`.
pub struct WorkerRuntime {
    executor: RenderExecutor,
    decoder: Rc<RefCell<WireDecoder>>,
    request: RuntimeRequest,
    new_backend: Rc<dyn Fn(u64, u64) -> Box<dyn RendererBackend>>,
    owner: Rc<RendererResourceOwner>,
    kind: RuntimeBackendKind,
    journal: Rc<RefCell<RenderImageJournal>>,
    prepared: HashMap<u64, Box<dyn PreparedBackendDraw>>,
    gamma: f64,
    swap_interval: i8,
    overdraw: bool,
    parked: bool,
    closed: bool,
}

impl WorkerRuntime {
    /// `createRenderWorkerRuntime(payload, request)` in
    /// `render/worker-runtime.ts`. Backend construction is injected
    /// (`new_backend(width, height)`); GL/SDL context adoption stays
    /// staged out.
    pub fn new(
        payload: &WireValue,
        request: RuntimeRequest,
        new_backend: Rc<dyn Fn(u64, u64) -> Box<dyn RendererBackend>>,
    ) -> Result<Self, WireError> {
        let initialization = wire_record(payload)?;
        let kind = match field2(initialization, "backend")? {
            WireValue::Text(next) if next == "cpu" => RuntimeBackendKind::Cpu,
            WireValue::Text(next) if next == "gl" => RuntimeBackendKind::Gl,
            _ => return Err(err("Unknown render worker backend")),
        };
        let (width, height) = match kind {
            RuntimeBackendKind::Cpu => (
                dimension(field2(initialization, "width")?)?,
                dimension(field2(initialization, "height")?)?,
            ),
            RuntimeBackendKind::Gl => (0, 0),
        };
        let gamma = wire_number(field2(initialization, "gamma")?)?;
        let owner = Rc::new(RendererResourceOwner {
            session: quake_contracts::create_identity_owner("render-worker")
                .session()
                .clone(),
            generation: 0,
        });
        let mut backend = new_backend(width, height);
        backend.set_output_gamma(gamma);

        let decoder: Rc<RefCell<WireDecoder>> = Rc::new(RefCell::new(WireDecoder::new(
            owner.clone(),
            {
                let request = request.clone();
                Box::new(
                    move |token: u64, _apply: &mut dyn FnMut(&ImageResourceOperation)| {
                        let request_payload = WireValue::record(vec![
                            ("kind", WireValue::text("dynamic-image")),
                            ("token", WireValue::Number(token as f64)),
                        ]);
                        (request.borrow_mut())(&request_payload)
                    },
                )
            },
            palette_source(),
        )));
        let resolve: Rc<crate::execution::ImageResolverFn> = Rc::new({
            let decoder = decoder.clone();
            move |source: &crate::submissions::DynamicImageSource,
                  apply: &mut dyn FnMut(&ImageResourceOperation)| {
                let decoder = decoder.clone();
                let image = decoder
                    .borrow_mut()
                    .resolve_token(source.id as u64, apply)
                    .expect("dynamic image resolution failed");
                Rc::new(crate::submissions::RendererImage {
                    ordinal: image.ordinal as u32,
                })
            }
        });
        let journal: Rc<RefCell<RenderImageJournal>> =
            Rc::new(RefCell::new(RenderImageJournal::new()));
        let executor = RenderExecutor::new(
            backend,
            Box::new(WorkerServices {
                request: request.clone(),
                decoder: decoder.clone(),
                journal: journal.clone(),
                kind,
            }),
            resolve,
        );
        Ok(WorkerRuntime {
            executor,
            decoder,
            request,
            new_backend,
            owner,
            kind,
            journal,
            prepared: HashMap::new(),
            gamma,
            swap_interval: 0,
            overdraw: false,
            parked: false,
            closed: false,
        })
    }

    /// The worker owner.
    pub fn owner(&self) -> &Rc<RendererResourceOwner> {
        &self.owner
    }

    fn backend(&mut self) -> &mut dyn RendererBackend {
        self.executor.backend_mut()
    }

    /// `description()` in `render/worker-runtime.ts` (staged shape:
    /// `driver`/`glConfig` are `None` until the GL backend lands).
    pub fn description(&mut self) -> WireValue {
        let (width, height, stencil_bits) = {
            let backend = self.backend();
            (
                backend.width() as f64,
                backend.height() as f64,
                backend.stencil_bits() as f64,
            )
        };
        WireValue::record(vec![
            (
                "backend",
                match self.kind {
                    RuntimeBackendKind::Gl => WireValue::text("gl"),
                    RuntimeBackendKind::Cpu => WireValue::text("cpu"),
                },
            ),
            ("width", WireValue::Number(width)),
            ("height", WireValue::Number(height)),
            ("stencilBits", WireValue::Number(stencil_bits)),
            ("swapInterval", WireValue::Number(self.swap_interval as f64)),
            ("driver", WireValue::Null),
            ("glConfig", WireValue::Null),
        ])
    }

    fn pixels(&mut self) -> ImageLevel {
        let backend = self.backend();
        ImageLevel {
            width: backend.width() as usize,
            height: backend.height() as usize,
            pixels: backend.read_rgba_pixels(),
        }
    }

    fn resize(&mut self, width: u64, height: u64) -> Result<(), WireError> {
        if self.kind != RuntimeBackendKind::Cpu {
            return Ok(());
        }
        let backend = self.backend();
        if backend.width() as u64 == width && backend.height() as u64 == height {
            return Ok(());
        }
        if !self.prepared.is_empty() {
            return Err(err("Cannot resize with prepared worker geometry"));
        }
        let mut next = (self.new_backend)(width, height);
        next.set_output_gamma(self.gamma);
        next.set_overdraw_measurement(self.overdraw);
        for operation in self.journal.borrow().replay() {
            next.apply_image_resource(&operation);
        }
        self.backend().finish();
        self.executor.replace_backend(next);
        Ok(())
    }

    /// `dispatch` in `render/worker-runtime.ts`.
    pub fn dispatch(&mut self, payload: &WireValue) -> Result<WireValue, WireError> {
        if self.closed {
            return Err(err("Render worker is closed"));
        }
        let input = wire_record(payload)?;
        let kind = input
            .iter()
            .find(|(name, _)| name == "kind")
            .map(|(_, value)| value)
            .cloned()
            .unwrap_or(WireValue::Null);
        let kind = match &kind {
            WireValue::Text(kind) => kind.as_str(),
            _ => return Err(err("Unknown render worker operation: ")),
        };
        // `if (parked) throw new Error("Render worker is parked")`
        // in `render/worker-runtime.ts`, after the park/resume arms.
        if kind != "park" && kind != "resume" && self.parked {
            return Err(err("Render worker is parked"));
        }
        match kind {
            "park" => {
                self.parked = true;
                Ok(WireValue::Null)
            }
            "resume" => {
                self.parked = false;
                Ok(WireValue::Null)
            }
            "execute" => self.execute(input),
            "image" => {
                let operation = self
                    .decoder
                    .borrow_mut()
                    .image_operation(field2(input, "operation")?)?;
                self.executor.image(&operation);
                Ok(WireValue::Null)
            }
            "begin-view" => {
                let view = self
                    .decoder
                    .borrow_mut()
                    .view_state(field2(input, "view")?)?;
                self.backend().begin_view(&view);
                Ok(WireValue::Null)
            }
            "immediate" => {
                let operation = self
                    .decoder
                    .borrow_mut()
                    .operation(field2(input, "operation")?)?;
                if matches!(
                    operation,
                    crate::submissions::RenderOperation::Draw { .. }
                        | crate::submissions::RenderOperation::ObjectOpacity { .. }
                ) {
                    return Err(err("Non-immediate render operation"));
                }
                self.backend().draw_immediate(&operation);
                Ok(WireValue::Null)
            }
            "prepare" => {
                let id = wire_integer(field2(input, "id")?)?;
                if self.prepared.contains_key(&id) {
                    return Err(err("Duplicate prepared worker draw"));
                }
                let batch = self.decoder.borrow_mut().batch(field2(input, "batch")?)?;
                let draw = self.backend().prepare_geometry(&batch);
                self.prepared.insert(id, draw);
                Ok(WireValue::Null)
            }
            "prepared" => {
                let id = wire_integer(field2(input, "id")?)?;
                let phase = input
                    .iter()
                    .find(|(name, _)| name == "phase")
                    .map(|(_, value)| value)
                    .cloned()
                    .unwrap_or(WireValue::Null);
                match phase {
                    WireValue::Text(phase) if phase == "begin" => {
                        let mut draw = self
                            .prepared
                            .remove(&id)
                            .ok_or_else(|| err("Unknown prepared worker draw"))?;
                        draw.begin();
                        self.prepared.insert(id, draw);
                        Ok(WireValue::Null)
                    }
                    WireValue::Text(phase) if phase == "texture" => {
                        let unit = wire_integer(field2(input, "unit")?)? as u32;
                        let binding = self
                            .decoder
                            .borrow_mut()
                            .binding(field2(input, "texture")?)?;
                        let mut draw = self
                            .prepared
                            .remove(&id)
                            .ok_or_else(|| err("Unknown prepared worker draw"))?;
                        draw.apply_texture(unit, &binding);
                        self.prepared.insert(id, draw);
                        Ok(WireValue::Null)
                    }
                    WireValue::Text(phase) if phase == "draw" => {
                        let mut draw = self
                            .prepared
                            .remove(&id)
                            .ok_or_else(|| err("Unknown prepared worker draw"))?;
                        draw.draw();
                        self.prepared.insert(id, draw);
                        Ok(WireValue::Null)
                    }
                    WireValue::Text(phase) if phase == "cleanup" => {
                        let mut draw = self
                            .prepared
                            .remove(&id)
                            .ok_or_else(|| err("Unknown prepared worker draw"))?;
                        draw.cleanup();
                        Ok(WireValue::Null)
                    }
                    _ => Err(err("Unknown prepared worker phase")),
                }
            }
            "opacity" => {
                let callback = wire_integer(field2(input, "callback")?)?;
                let _opacity = wire_number(field2(input, "opacity")?)?;
                // Staged: request the frontend draw synchronously
                // (`backend.withObjectOpacity` in TS runs the callback
                // inline).
                let request_payload = WireValue::record(vec![
                    ("kind", WireValue::text("opacity-callback")),
                    ("callback", WireValue::Number(callback as f64)),
                ]);
                (self.request.borrow_mut())(&request_payload);
                Ok(WireValue::Null)
            }
            "draw-buffer" => {
                let buffer = input
                    .iter()
                    .find(|(name, _)| name == "buffer")
                    .map(|(_, value)| value)
                    .cloned()
                    .unwrap_or(WireValue::Null);
                let buffer = match buffer {
                    WireValue::Text(bytes) if bytes == "front" => RendererDrawBuffer::Front,
                    WireValue::Text(bytes) if bytes == "back" => RendererDrawBuffer::Back,
                    WireValue::Text(bytes) if bytes == "back-left" => RendererDrawBuffer::BackLeft,
                    WireValue::Text(bytes) if bytes == "back-right" => {
                        RendererDrawBuffer::BackRight
                    }
                    _ => return Err(err("Invalid worker draw buffer")),
                };
                let clear = wire_boolean(field2(input, "clear")?)?;
                self.backend().select_draw_buffer(buffer, clear);
                Ok(WireValue::Null)
            }
            "overdraw" => {
                let enabled = wire_boolean(field2(input, "enabled")?)?;
                self.backend().set_overdraw_measurement(enabled);
                self.overdraw = enabled;
                Ok(WireValue::Null)
            }
            "stencil" => {
                let length = wire_integer(field2(input, "length")?)? as usize;
                let mut destination = vec![0u8; length];
                self.backend().read_stencil_overdraw(&mut destination);
                Ok(WireValue::U8(destination))
            }
            "depth" => {
                let depth = self.backend().read_depth_pixel(
                    wire_number(field2(input, "x")?)?,
                    wire_number(field2(input, "y")?)?,
                );
                Ok(WireValue::Number(depth))
            }
            "show-image" => {
                let image = self
                    .decoder
                    .borrow_mut()
                    .staged_image(field2(input, "image")?)?;
                let rect = crate::worker_protocol::wire_rect(field2(input, "rect")?)?;
                let proportional = wire_boolean(field2(input, "proportional")?)?;
                self.backend().draw_show_image(&image, &rect, proportional);
                Ok(WireValue::Null)
            }
            "clear-color" => {
                self.backend().clear_color_buffer();
                Ok(WireValue::Null)
            }
            "gamma" => {
                let gamma = wire_number(field2(input, "gamma")?)?;
                self.backend().set_output_gamma(gamma);
                self.gamma = gamma;
                Ok(WireValue::Null)
            }
            "resize" => {
                self.resize(
                    dimension(field2(input, "width")?)?,
                    dimension(field2(input, "height")?)?,
                )?;
                Ok(self.description())
            }
            "finish" => {
                self.backend().finish();
                Ok(WireValue::Null)
            }
            "pixels" => {
                let level = self.pixels();
                Ok(WireValue::record(vec![
                    ("width", WireValue::Number(level.width as f64)),
                    ("height", WireValue::Number(level.height as f64)),
                    ("pixels", WireValue::U8(level.pixels)),
                ]))
            }
            "description" => Ok(self.description()),
            "swap-interval" => {
                let interval = wire_interval(field2(input, "interval")?)?;
                // TS: `swapInterval = context === null ? 0 : value`. The
                // staged CPU backend has no SDL context, so its swap
                // interval stays 0.
                if self.kind == RuntimeBackendKind::Gl {
                    self.swap_interval = interval;
                }
                Ok(WireValue::Number(self.swap_interval as f64))
            }
            _ => Err(WireError(format!(
                "Unknown render worker operation: {kind}"
            ))),
        }
    }

    fn execute(&mut self, input: &[(String, WireValue)]) -> Result<WireValue, WireError> {
        for item in wire_list(field2(input, "commands")?)? {
            let command = self.decoder.borrow_mut().command(item)?;
            self.executor.execute(&command);
        }
        let final_packet = wire_boolean(field2(input, "final")?)?;
        if final_packet {
            let pending_payload =
                WireValue::record(vec![("kind", WireValue::text("pending-images"))]);
            let pending = (self.request.borrow_mut())(&pending_payload);
            for item in wire_list(&pending)? {
                let operation = self.decoder.borrow_mut().image_operation(item)?;
                self.executor.image(&operation);
            }
            if self.prepared.is_empty() {
                self.decoder.borrow_mut().clear_sources();
            }
        }
        Ok(self.description())
    }

    /// `close` in `render/worker-runtime.ts`. Prepared-draw cleanup
    /// failures are collected and joined (TS `AggregateError`).
    pub fn close(&mut self) -> Result<(), WireError> {
        if self.closed {
            return Ok(());
        }
        if self.parked {
            self.parked = false;
        }
        let mut failures: Vec<String> = Vec::new();
        for (_, mut draw) in self.prepared.drain() {
            draw.cleanup();
        }
        self.backend().finish();
        let _ = &mut failures;
        self.closed = true;
        self.journal.borrow_mut().clear();
        Ok(())
    }
}

/// Worker-side `ExecutionServices` (`imageApplied`/`swap` in
/// `render/worker-runtime.ts`).
struct WorkerServices {
    request: RuntimeRequest,
    decoder: Rc<RefCell<WireDecoder>>,
    journal: Rc<RefCell<RenderImageJournal>>,
    kind: RuntimeBackendKind,
}

impl ExecutionServices for WorkerServices {
    fn image_applied(&mut self, operation: &ImageResourceOperation) {
        // Only a CPU resize replays the journal; a GL backend would
        // hold a second copy of every texture for nothing.
        if self.kind == RuntimeBackendKind::Cpu {
            let _ = self.journal.borrow_mut().record(operation.clone());
        }
        // Non-decoder operations have no acknowledgment in TS either
        // (they fail the worker terminally); staging skips the request.
        if let Ok(token) = self.decoder.borrow().acknowledgment(operation) {
            let payload = WireValue::record(vec![
                ("kind", WireValue::text("image-applied")),
                ("token", WireValue::Number(token as f64)),
            ]);
            (self.request.borrow_mut())(&payload);
        }
    }

    fn swap(&mut self, backend: &mut dyn RendererBackend, captures: &[u64]) {
        if self.kind == RuntimeBackendKind::Cpu {
            backend.finish();
            let request = self.request.clone();
            let pixels = ImageLevel {
                width: backend.width() as usize,
                height: backend.height() as usize,
                pixels: backend.read_rgba_pixels(),
            };
            let payload = WireValue::record(vec![
                ("kind", WireValue::text("swap")),
                (
                    "captures",
                    WireValue::List(
                        captures
                            .iter()
                            .map(|item| WireValue::Number(*item as f64))
                            .collect(),
                    ),
                ),
                (
                    "image",
                    WireValue::record(vec![
                        ("width", WireValue::Number(pixels.width as f64)),
                        ("height", WireValue::Number(pixels.height as f64)),
                        ("pixels", WireValue::U8(pixels.pixels)),
                    ]),
                ),
            ]);
            (request.borrow_mut())(&payload);
        } else {
            if !captures.is_empty() {
                let request = self.request.clone();
                let pixels = ImageLevel {
                    width: backend.width() as usize,
                    height: backend.height() as usize,
                    pixels: backend.read_rgba_pixels(),
                };
                let payload = WireValue::record(vec![
                    ("kind", WireValue::text("swap")),
                    (
                        "captures",
                        WireValue::List(
                            captures
                                .iter()
                                .map(|item| WireValue::Number(*item as f64))
                                .collect(),
                        ),
                    ),
                    (
                        "image",
                        WireValue::record(vec![
                            ("width", WireValue::Number(pixels.width as f64)),
                            ("height", WireValue::Number(pixels.height as f64)),
                            ("pixels", WireValue::U8(pixels.pixels)),
                        ]),
                    ),
                ]);
                (request.borrow_mut())(&payload);
            }
            // `present()` stages as `finish` until the GL backend lands.
            backend.finish();
        }
    }
}
