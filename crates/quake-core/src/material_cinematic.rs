// NEEDS-LIB-REGISTRATION: add `pub mod material_cinematic;` to crates/quake-core/src/lib.rs (orchestrator-owned; this task must not edit lib.rs).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Material cinematic source.
//! Port of `src/media/material.ts` (`MaterialCinematic`): the
//! material-target guard, enabled/pause coupling, per-frame
//! resolve (clear texture until the first frame exists), and
//! close/release. Renderer image allocation/upload and the
//! `CinematicPlayback` engine stay caller-provided behind the
//! [`CinematicPlayback`] / `Uploaded` seams (host remainder).

/// One decoded cinematic frame (`CinematicPlayback` tick product).
#[derive(Clone, Debug, PartialEq)]
pub struct CinematicFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub index: i64,
    pub loop_index: i64,
    pub source_time: f64,
    pub time: f64,
}

/// Image extents of the bound `RendererImage`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageDims {
    pub width: u32,
    pub height: u32,
}

/// Resolved texture operation (resolve or release leg).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageOperation {
    pub revision: i64,
    pub width: u32,
    pub height: u32,
    pub is_clear: bool,
    pub is_release: bool,
}

/// `CinematicPlayback` seam: target, tick/current/revision,
/// pause, and close. The RoQ engine lives host-side.
pub trait CinematicPlayback {
    /// Whether the playback target is a material (TS
    /// `playback.target.kind === "material"`).
    fn is_material_target(&self) -> bool;
    /// One engine tick; `None` means no new frame this tick.
    fn tick(&mut self) -> Option<CinematicFrame>;
    /// The engine's retained current frame.
    fn current_frame(&self) -> Option<CinematicFrame>;
    /// The engine revision for `CinematicImage.resolve`.
    fn revision(&self) -> i64;
    /// Pause toggling (`setEnabled` couples pause here).
    fn pause(&mut self, paused: bool);
    /// Engine teardown.
    fn close(&mut self);
}

/// `uploaded` sink (`ImageResourceOperation` callback).
pub type Uploaded = Box<dyn Fn(&ImageOperation)>;

/// `CinematicImage` value half: extents plus resolve/release
/// bookkeeping. Allocation is caller-provided (host remainder).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CinematicImage {
    dims: ImageDims,
    released: bool,
}

impl CinematicImage {
    pub fn new(dims: ImageDims) -> Self {
        Self {
            dims,
            released: false,
        }
    }

    pub fn dims(&self) -> ImageDims {
        self.dims
    }

    /// `resolve`: publishes the picture at `revision`; `is_clear`
    /// marks the pre-first-frame clear fill.
    pub fn resolve(
        &self,
        picture: &CinematicFrame,
        revision: i64,
    ) -> Result<ImageOperation, String> {
        if self.released {
            return Err("Cinematic image already released".to_string());
        }
        if picture.width != self.dims.width || picture.height != self.dims.height {
            return Err("Frame dimensions differ from pixels".to_string());
        }
        Ok(ImageOperation {
            revision,
            width: self.dims.width,
            height: self.dims.height,
            is_clear: picture.rgba.iter().all(|byte| *byte == 0),
            is_release: false,
        })
    }

    /// `release`: the release operation, or `None` when already released.
    pub fn release(&mut self) -> Option<ImageOperation> {
        if self.released {
            return None;
        }
        self.released = true;
        Some(ImageOperation {
            revision: -1,
            width: self.dims.width,
            height: self.dims.height,
            is_clear: false,
            is_release: true,
        })
    }
}

fn clear_picture(dims: ImageDims) -> CinematicFrame {
    CinematicFrame {
        width: dims.width,
        height: dims.height,
        rgba: vec![0u8; dims.width as usize * dims.height as usize * 4],
        index: 0,
        loop_index: 0,
        source_time: 0.0,
        time: 0.0,
    }
}

/// `MaterialCinematic` in `src/media/material.ts` over the
/// [`CinematicPlayback`] seam.
pub struct MaterialCinematic<P: CinematicPlayback> {
    playback: P,
    texture: CinematicImage,
    uploaded: Uploaded,
    enabled: bool,
    closed: bool,
}

impl<P: CinematicPlayback> MaterialCinematic<P> {
    /// Guards the material target exactly like the TS constructor.
    pub fn new(playback: P, dims: ImageDims, uploaded: Uploaded) -> Result<Self, String> {
        if !playback.is_material_target() {
            return Err("Material cinematic requires a material target".to_string());
        }
        Ok(Self {
            playback,
            texture: CinematicImage::new(dims),
            uploaded,
            enabled: true,
            closed: false,
        })
    }

    pub fn image_dims(&self) -> ImageDims {
        self.texture.dims()
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// `setEnabled`: couples the enabled flag to playback pause.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.playback.pause(!enabled);
    }

    /// `resolve`: ticks when enabled, retains the current frame
    /// otherwise, clears until a frame exists, and reports the
    /// resolution to both `apply` and the `uploaded` sink.
    pub fn resolve<F: FnMut(&ImageOperation)>(
        &mut self,
        apply: &mut F,
    ) -> Result<ImageOperation, String> {
        if self.closed {
            return Err("Material cinematic is closed".to_string());
        }
        let tick = if self.enabled {
            self.playback.tick()
        } else {
            None
        };
        let frame = tick.or_else(|| self.playback.current_frame());
        let (picture, revision) = match frame {
            Some(frame) => (frame, self.playback.revision()),
            None => (clear_picture(self.texture.dims()), -2),
        };
        let operation = self.texture.resolve(&picture, revision)?;
        apply(&operation);
        (self.uploaded)(&operation);
        Ok(operation)
    }

    /// `close`: releases the texture and closes the playback.
    /// Returns the release operation, or `None` when already closed.
    pub fn close(&mut self) -> Option<ImageOperation> {
        if self.closed {
            return None;
        }
        self.closed = true;
        let release = self.texture.release();
        self.playback.close();
        release
    }
}
