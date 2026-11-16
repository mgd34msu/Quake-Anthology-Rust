// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene frame builder.
//! Port of `src/render/commands/frame.ts`
//! (`SceneFrameBuilder`, `clipPicture`).
//!
//! The string-command shell (`begin`/`command`/`finish`) predates the
//! render seams; the registry-backed execution (`with_images`,
//! `begin_frame`, `resources`, `view`, `world_view`, `picture`,
//! `finish_frame`) runs the TS frame assembly over
//! `resources::SceneImageRegistry` and `execution::ExecutionCommand`.

use crate::execution::{ExecutionCommand, ExecutionView, RenderViewState, RendererDrawBuffer};
use crate::resources::{ImageResourceOperation, RendererImage, RendererResourceOwner, SceneImageRegistry};
use crate::scene_world::PreparedWorldView;
use quake_contracts::identity::SeatId;
use quake_contracts::math::Vec4;
use std::rc::Rc;

/// Rect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Texture rect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureRect {
    pub s1: f64,
    pub t1: f64,
    pub s2: f64,
    pub t2: f64,
}

/// Clipped picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClippedPicture {
    pub rect: Rect,
    pub uv: TextureRect,
}

/// `clipPicture`.
pub fn clip_picture(rect: Rect, uv: TextureRect, clip: Rect) -> Option<ClippedPicture> {
    if rect.width == 0 || rect.height == 0 {
        return None;
    }
    let left = rect.x.min(rect.x + rect.width).max(clip.x);
    let right = rect.x.max(rect.x + rect.width).min(clip.x + clip.width);
    let top = rect.y.min(rect.y + rect.height).max(clip.y);
    let bottom = rect.y.max(rect.y + rect.height).min(clip.y + clip.height);
    if left >= right || top >= bottom {
        return None;
    }
    Some(ClippedPicture {
        rect: Rect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        },
        uv: TextureRect {
            s1: uv.s1 + (uv.s2 - uv.s1) * (left - rect.x) as f64 / rect.width as f64,
            s2: uv.s1 + (uv.s2 - uv.s1) * (right - rect.x) as f64 / rect.width as f64,
            t1: uv.t1 + (uv.t2 - uv.t1) * (top - rect.y) as f64 / rect.height as f64,
            t2: uv.t1 + (uv.t2 - uv.t1) * (bottom - rect.y) as f64 / rect.height as f64,
        },
    })
}

/// `RenderFrame` in `contracts/render.ts`, staged on the render-local
/// command/owner types the executor consumes.
#[derive(Clone, Debug)]
pub struct SceneFrame {
    pub owner: Rc<RendererResourceOwner>,
    pub sequence: u64,
    pub commands: Vec<ExecutionCommand>,
}

/// `SceneFrameBuilder` in `src/render/commands/frame.ts`: one ordered
/// frame may contain independent seats, previews, and portal children.
#[derive(Clone)]
pub struct SceneFrameBuilder {
    active: bool,
    commands: Vec<String>,
    sequence: u64,
    images: Option<Rc<SceneImageRegistry>>,
    frame_commands: Vec<ExecutionCommand>,
}

impl std::fmt::Debug for SceneFrameBuilder {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SceneFrameBuilder")
            .field("active", &self.active)
            .field("sequence", &self.sequence)
            .field("commands", &self.commands.len())
            .field("frame_commands", &self.frame_commands.len())
            .field("images", &self.images.is_some())
            .finish()
    }
}

impl SceneFrameBuilder {
    pub fn new() -> Self {
        Self {
            active: false,
            commands: Vec::new(),
            sequence: 0,
            images: None,
            frame_commands: Vec::new(),
        }
    }

    /// `new SceneFrameBuilder(images)` in `frame.ts`.
    pub fn with_images(images: Rc<SceneImageRegistry>) -> Self {
        Self {
            active: false,
            commands: Vec::new(),
            sequence: 0,
            images: Some(images),
            frame_commands: Vec::new(),
        }
    }

    /// The image registry this builder drains (`builder.images`).
    pub fn images(&self) -> Option<&Rc<SceneImageRegistry>> {
        self.images.as_ref()
    }

    fn require_active(&self) -> Result<(), String> {
        if self.active {
            Ok(())
        } else {
            Err("Begin a scene frame before submitting commands".to_string())
        }
    }

    fn require_images(&self) -> Result<&Rc<SceneImageRegistry>, String> {
        self.images
            .as_ref()
            .ok_or_else(|| "Scene frame builder has no image registry".to_string())
    }

    /// `begin(buffer, clear)` in `frame.ts`: open the frame on a draw
    /// buffer, then drain pending image operations into it.
    pub fn begin_frame(&mut self, buffer: RendererDrawBuffer, clear: bool) -> Result<(), String> {
        if self.active {
            return Err("A scene frame is already being prepared".to_string());
        }
        let operations = self.require_images()?.drain_operations()?;
        self.active = true;
        self.frame_commands = vec![ExecutionCommand::DrawBuffer { buffer, clear }];
        self.resources(operations)
    }

    /// `resources(operations)` in `frame.ts`.
    pub fn resources(&mut self, operations: Vec<ImageResourceOperation>) -> Result<(), String> {
        self.require_active()?;
        for operation in operations {
            self.frame_commands.push(ExecutionCommand::ImageResource {
                operation: Rc::new(operation),
            });
        }
        Ok(())
    }

    /// `view(view)` in `frame.ts`: a seat target from another session
    /// is rejected, pending image operations drain first, then the
    /// view is queued. The staged `ExecutionView` carries no target,
    /// so the seat (when the view targets one) is passed alongside.
    pub fn view(&mut self, view: ExecutionView, seat: Option<&SeatId>) -> Result<(), String> {
        self.require_active()?;
        let images = self.require_images()?.clone();
        if let Some(seat) = seat {
            if !images.owner.session.belongs_to(seat.token()) {
                return Err("Render seat belongs to another session".to_string());
            }
        }
        self.resources(images.drain_operations()?)?;
        self.frame_commands.push(ExecutionCommand::View { view });
        Ok(())
    }

    /// `world(prepared)` in `frame.ts` over the staged
    /// `PreparedWorldView`: queue the view's image operations, then
    /// the view itself (default clear: no colour, depth 1, no
    /// stencil, as in `prepareView`).
    pub fn world_view(
        &mut self,
        prepared: &PreparedWorldView,
        image_operations: Vec<ImageResourceOperation>,
        seat: Option<&SeatId>,
    ) -> Result<(), String> {
        self.resources(image_operations)?;
        let view = ExecutionView {
            state: RenderViewState {
                viewport: crate::submissions::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 0.0,
                    height: 0.0,
                },
                clear_depth: Some(1.0),
                clear_color: None,
                clear_stencil: prepared.stencil_clear,
                clip_plane: prepared.clip_plane.map(|plane| Vec4 {
                    x: plane.x as f32,
                    y: plane.y as f32,
                    z: plane.z as f32,
                    w: plane.w as f32,
                }),
                view_projection: Some(prepared.view_projection),
            },
            before_view: Vec::new(),
            operations: prepared.operations.clone(),
        };
        self.view(view, seat)
    }

    /// `picture(...)` in `frame.ts`: local seat coordinates are
    /// clipped against the viewport before they enter the global 2D
    /// queue. `image` is the registry handle that is required;
    /// `stretch_image` is the staged executor image for the queued
    /// stretch-pic command.
    pub fn picture(
        &mut self,
        seat: &SeatId,
        viewport: Rect,
        rect: Rect,
        image: &Rc<RendererImage>,
        stretch_image: crate::submissions::RendererImage,
        uv: TextureRect,
        color: Vec4,
    ) -> Result<(), String> {
        let images = self.require_images()?.clone();
        if !images.owner.session.belongs_to(seat.token()) {
            return Err("HUD seat belongs to another session".to_string());
        }
        images.require(image)?;
        let Some(clipped) = clip_picture(
            rect,
            uv,
            Rect {
                x: 0,
                y: 0,
                width: viewport.width,
                height: viewport.height,
            },
        ) else {
            return Ok(());
        };
        self.frame_command(ExecutionCommand::SetColor { color })?;
        self.frame_command(ExecutionCommand::StretchPic {
            rect: crate::submissions::Rect {
                x: f64::from(viewport.x + clipped.rect.x),
                y: f64::from(viewport.y + clipped.rect.y),
                width: f64::from(clipped.rect.width),
                height: f64::from(clipped.rect.height),
            },
            uv: (clipped.uv.s1, clipped.uv.t1, clipped.uv.s2, clipped.uv.t2),
            image: stretch_image,
        })
    }

    /// `command(command)` in `frame.ts` (swap-buffers is excluded in
    /// TS by type; here it is rejected at runtime).
    pub fn frame_command(&mut self, command: ExecutionCommand) -> Result<(), String> {
        self.require_active()?;
        if matches!(command, ExecutionCommand::SwapBuffers { .. }) {
            return Err("Swap buffers is emitted when the frame finishes".to_string());
        }
        self.frame_commands.push(command);
        Ok(())
    }

    /// `finish(present)` in `frame.ts`.
    pub fn finish_frame(&mut self, present: bool) -> Result<SceneFrame, String> {
        self.require_active()?;
        let owner = self.require_images()?.owner.clone();
        if present {
            self.frame_commands.push(ExecutionCommand::SwapBuffers {
                captures: Vec::new(),
            });
        }
        let frame = SceneFrame {
            owner,
            sequence: self.sequence,
            commands: std::mem::take(&mut self.frame_commands),
        };
        self.sequence += 1;
        self.commands.clear();
        self.active = false;
        Ok(frame)
    }

    /// `discard()` in `frame.ts`.
    pub fn discard(&mut self) {
        self.commands.clear();
        self.frame_commands.clear();
        self.active = false;
    }

    pub fn begin(&mut self) -> Result<(), String> {
        if self.active {
            return Err("A scene frame is already being prepared".to_string());
        }
        self.active = true;
        self.commands.clear();
        Ok(())
    }

    pub fn command(&mut self, kind: &str) -> Result<(), String> {
        if !self.active {
            return Err("Begin a scene frame before submitting commands".to_string());
        }
        self.commands.push(kind.to_string());
        Ok(())
    }

    pub fn finish(&mut self, present: bool) -> Result<u64, String> {
        if !self.active {
            return Err("Begin a scene frame before submitting commands".to_string());
        }
        if present {
            self.commands.push("swap-buffers".to_string());
        }
        let sequence = self.sequence;
        self.sequence += 1;
        self.commands.clear();
        self.frame_commands.clear();
        self.active = false;
        Ok(sequence)
    }
}

impl Default for SceneFrameBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_and_builder() {
        let rect = Rect { x: 10, y: 10, width: 20, height: 20 };
        let uv = TextureRect { s1: 0.0, t1: 0.0, s2: 1.0, t2: 1.0 };
        let clip = Rect { x: 0, y: 0, width: 15, height: 15 };
        let clipped = clip_picture(rect, uv, clip).unwrap();
        assert_eq!(clipped.rect, Rect { x: 10, y: 10, width: 5, height: 5 });
        assert_eq!(clipped.uv.s2, 0.25);
        let outside = clip_picture(rect, uv, Rect { x: 100, y: 100, width: 5, height: 5 });
        assert!(outside.is_none());
        let mut builder = SceneFrameBuilder::new();
        assert!(builder.command("view").is_err());
        assert!(builder.begin().is_ok());
        assert!(builder.begin().is_err());
        assert!(builder.command("view").is_ok());
        assert_eq!(builder.finish(true).unwrap(), 0);
    }
}
