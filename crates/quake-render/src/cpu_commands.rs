// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU command target: ordered command dispatch. Port of
//! `src/render/cpu/commands.ts` (ordered commands follow id Software
//! tr_cmds.c and tr_backend.c).
//!
//! `CpuBackend` stages the `SoftwareRenderer` surface this target
//! drives; `RenderFrame` stages `contracts/render.ts` `RenderFrame`
//! with the prior `ExecutionCommand` staging (its `sequence` is not
//! read here). `CpuPresenter` stages the `CpuPresenter` window facet.

use crate::cpu_fog::CpuFramebuffer;
use crate::execution::{ExecutionCommand as StagedCommand, RenderViewState, RendererDrawBuffer};
use crate::resources::{ImageResourceOperation, RendererResourceOwner};
use crate::submissions::{DrawBatch, Rect, RenderOperation, RendererImage};
use quake_contracts::math::Vec4;
use std::rc::Rc;

/// `SoftwareRenderer` facet driven by `CpuRenderTarget` (`CpuBackend`).
pub trait CpuBackend {
    fn owner(&self) -> &RendererResourceOwner;
    fn width(&self) -> u32;
    fn height(&self) -> u32;
    fn draw(&mut self, batch: &DrawBatch) -> Result<(), String>;
    fn with_object_opacity(
        &mut self,
        opacity: f64,
        draw: &mut dyn FnMut(&mut dyn CpuBackend) -> Result<(), String>,
    ) -> Result<(), String>;
    fn draw_immediate(&mut self, operation: &RenderOperation) -> Result<(), String>;
    fn apply_image_resource(&mut self, operation: &ImageResourceOperation) -> Result<(), String>;
    fn select_draw_buffer(&mut self, buffer: RendererDrawBuffer, clear: bool)
        -> Result<(), String>;
    fn draw_stretch_pic(
        &mut self,
        image: &RendererImage,
        rect: &Rect,
        uv: (f64, f64, f64, f64),
        color: Vec4,
    ) -> Result<(), String>;
    fn begin_view(&mut self, view: &RenderViewState) -> Result<(), String>;
    fn finish(&mut self) -> Result<(), String>;
    fn close(&mut self);
    fn pixels(&self) -> &CpuFramebuffer;
}

/// `CpuPresenter` in `render/cpu/commands.ts` (`Pick<SdlWindow, ...>`).
pub trait CpuPresenter {
    fn backend_name(&self) -> &str;
    fn drawable_size(&self) -> (u32, u32);
    fn present(&mut self, pixels: &CpuFramebuffer);
}

/// `RenderFrame` in `contracts/render.ts` (staged).
#[derive(Debug, Clone, PartialEq)]
pub struct CpuFrame {
    pub owner: Rc<RendererResourceOwner>,
    pub commands: Vec<StagedCommand>,
}

/// `CpuRenderTarget` in `render/cpu/commands.ts`.
pub struct CpuRenderTarget {
    backend: Box<dyn CpuBackend>,
    presenter: Option<Box<dyn CpuPresenter>>,
    color: Vec4,
}

impl CpuRenderTarget {
    /// `new CpuRenderTarget(backend, presenter)` in
    /// `render/cpu/commands.ts`.
    pub fn new(
        backend: Box<dyn CpuBackend>,
        presenter: Option<Box<dyn CpuPresenter>>,
    ) -> Result<Self, String> {
        if let Some(presenter) = &presenter {
            if presenter.backend_name() != "cpu" {
                return Err("CPU rendering requires an SDL CPU window".to_string());
            }
        }
        Ok(CpuRenderTarget {
            backend,
            presenter,
            color: Vec4 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
                w: 1.0,
            },
        })
    }

    fn operations(&mut self, operations: &[RenderOperation]) -> Result<(), String> {
        for operation in operations {
            match operation {
                RenderOperation::Draw { batches } => {
                    for batch in batches {
                        self.backend.draw(batch)?;
                    }
                }
                RenderOperation::ObjectOpacity { opacity, batches } => {
                    let opacity = *opacity;
                    let mut draw = |backend: &mut dyn CpuBackend| -> Result<(), String> {
                        for batch in batches {
                            backend.draw(batch)?;
                        }
                        Ok(())
                    };
                    self.backend.with_object_opacity(opacity, &mut draw)?;
                }
                other => self.backend.draw_immediate(other)?,
            }
        }
        Ok(())
    }

    /// `execute` in `render/cpu/commands.ts`.
    pub fn execute(&mut self, frame: &CpuFrame) -> Result<(), String> {
        let owner = self.backend.owner();
        // TS `identity` is a unique symbol; the shared `Rc` allocation is
        // its Rust equivalent (both backends return `&Rc` contents).
        if !std::ptr::eq(Rc::as_ptr(&frame.owner), owner)
            || owner.session != frame.owner.session
            || owner.generation != frame.owner.generation
        {
            return Err("CPU frame belongs to another renderer owner".to_string());
        }
        for command in &frame.commands {
            match command {
                StagedCommand::ImageResource { operation } => {
                    self.backend.apply_image_resource(operation)?;
                }
                StagedCommand::DrawBuffer { buffer, clear } => {
                    self.backend.select_draw_buffer(*buffer, *clear)?;
                }
                StagedCommand::SetColor { color } => {
                    self.color = *color;
                }
                StagedCommand::StretchPic { rect, uv, image } => {
                    let color = self.color;
                    self.backend.draw_stretch_pic(image, rect, *uv, color)?;
                }
                StagedCommand::View { view } => {
                    self.operations(&view.before_view)?;
                    self.backend.begin_view(&view.state)?;
                    self.operations(&view.operations)?;
                }
                StagedCommand::SwapBuffers { .. } => {
                    self.present()?;
                }
            }
        }
        Ok(())
    }

    /// `present` in `render/cpu/commands.ts`.
    pub fn present(&mut self) -> Result<(), String> {
        self.backend.finish()?;
        let Some(presenter) = &mut self.presenter else {
            return Ok(());
        };
        let (width, height) = presenter.drawable_size();
        if width != self.backend.width() || height != self.backend.height() {
            return Err("CPU framebuffer dimensions must match the SDL drawable".to_string());
        }
        let pixels = self.backend.pixels();
        presenter.present(pixels);
        Ok(())
    }

    /// `close` in `render/cpu/commands.ts`.
    pub fn close(&mut self) {
        self.backend.close();
    }
}
