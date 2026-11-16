// NEEDS-LIB-REGISTRATION: pub mod app_q3client_overlay_services; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client overlay + services live layer.
//! Ports of `src/app/bootstrap/q3-client/overlay.ts` (`drawQ3Overlay`,
//! `Q3OverlaySubmission`, `clippedCamera`) and
//! `src/app/bootstrap/q3-client/services.ts`
//! (`createApplicationQ3Services`, `ApplicationQ3ServiceOptions`):
//! overlay submission ordering, camera clipping, and service
//! construction facts over the existing `app_q3client_*` seams
//! (assets, cinematics, collision policy, scene admission) plus the
//! `scores` clip/command kernels. Scene recorder, renderer resources,
//! audio banks and material output stay host-bound; this module owns
//! the wiring facts.

use quake_content::q3_refdef::RDF_NOWORLDMODEL;
use quake_contracts::render::{Rect, SceneCamera};
use quake_core::draw_2d::{clip_picture, RectF, UvRect};

use crate::app_q3client_collision::CollisionMapSettings;
use crate::scores;

/// One overlay submission (`Q3OverlaySubmission`).
#[derive(Clone, Debug, PartialEq)]
pub enum OverlaySubmission {
    /// Framebuffer command (`set-color` / `stretch-pic`).
    Command {
        kind: String,
        rect: RectF,
        uv: UvRect,
    },
    /// HUD text for `seat_index`.
    Text { seat_index: u32 },
    /// HUD scene for `seat_index` with `render_flags`.
    Scene {
        seat_index: u32,
        render_flags: i32,
        camera: SceneCamera,
    },
}

/// One emitted overlay operation (host executes against the frame
/// builder; order is the source interleaving).
#[derive(Clone, Debug, PartialEq)]
pub enum OverlayOp {
    /// Framebuffer command pass-through.
    Command { kind: String, rect: RectF, uv: UvRect },
    /// Text draw view for a seat.
    Text { seat_index: u32 },
    /// Scene draw view with the clipped camera viewport.
    Scene {
        seat_index: u32,
        viewport: Rect,
        clear_depth: f64,
    },
}

/// Crop a camera to a clip rect, remapping the projection so the source
/// icon keeps its pixel size and position (TS `clippedCamera`).
pub fn clipped_camera(camera: &SceneCamera, clip: &Rect) -> Option<SceneCamera> {
    let area = camera.viewport.clone();
    let x = area.x.max(clip.x);
    let y = area.y.max(clip.y);
    let width = (area.x + area.width).min(clip.x + clip.width) - x;
    let height = (area.y + area.height).min(clip.y + clip.height) - y;
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    if x == area.x && y == area.y && width == area.width && height == area.height {
        return Some(camera.clone());
    }
    let sx = area.width / width;
    let sy = area.height / height;
    let tx = (2.0 * (area.x - x) + area.width - width) / width;
    let ty = -(2.0 * (area.y - y) + area.height - height) / height;
    let p = camera.projection;
    let mut projection = p;
    projection[0] = (sx * p[0] as f64 + tx * p[3] as f64) as f32;
    projection[1] = (sy * p[1] as f64 + ty * p[3] as f64) as f32;
    projection[4] = (sx * p[4] as f64 + tx * p[7] as f64) as f32;
    projection[5] = (sy * p[5] as f64 + ty * p[7] as f64) as f32;
    projection[8] = (sx * p[8] as f64 + tx * p[11] as f64) as f32;
    projection[9] = (sy * p[9] as f64 + ty * p[11] as f64) as f32;
    projection[12] = (sx * p[12] as f64 + tx * p[15] as f64) as f32;
    projection[13] = (sy * p[13] as f64 + ty * p[15] as f64) as f32;
    Some(SceneCamera {
        origin: camera.origin,
        axis: camera.axis.clone(),
        projection,
        viewport: Rect {
            x,
            y,
            width,
            height,
        },
        clip: camera.clip.clone(),
    })
}

/// Draw one HUD overlay (`drawQ3Overlay`): validates seats and flags,
/// clips pictures and scene cameras to the viewport, and preserves
/// submission order. Returns the emitted operations.
pub fn draw_q3_overlay(
    submissions: &[OverlaySubmission],
    viewport: &Rect,
    seat_index: u32,
) -> Result<Vec<OverlayOp>, String> {
    let mut ops = Vec::new();
    // `frames.command({ kind: "set-color", color: (1,1,1,1) })` lead-in.
    ops.push(OverlayOp::Command {
        kind: "set-color".to_string(),
        rect: RectF {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        uv: UvRect {
            s: 0.0,
            t: 0.0,
            s2: 0.0,
            t2: 0.0,
        },
    });
    for submission in submissions {
        match submission {
            OverlaySubmission::Command { kind, rect, uv } => {
                if kind == "set-color" {
                    ops.push(OverlayOp::Command {
                        kind: kind.clone(),
                        rect: *rect,
                        uv: *uv,
                    });
                } else {
                    let clip = RectF {
                        x: viewport.x,
                        y: viewport.y,
                        width: viewport.width,
                        height: viewport.height,
                    };
                    if let Some((clipped_rect, clipped_uv)) = clip_picture(rect, uv, &clip) {
                        ops.push(OverlayOp::Command {
                            kind: kind.clone(),
                            rect: clipped_rect,
                            uv: clipped_uv,
                        });
                    }
                }
            }
            OverlaySubmission::Text { seat_index: text_seat } => {
                if *text_seat != seat_index {
                    return Err("Source HUD text belongs to another seat".to_string());
                }
                ops.push(OverlayOp::Text {
                    seat_index: *text_seat,
                });
            }
            OverlaySubmission::Scene {
                seat_index: scene_seat,
                render_flags,
                camera,
            } => {
                if (*render_flags as u32 & RDF_NOWORLDMODEL) == 0 || *scene_seat != seat_index {
                    return Err("Source HUD cannot replace a world view or another seat".to_string());
                }
                let Some(clipped) = clipped_camera(camera, viewport) else {
                    continue;
                };
                ops.push(OverlayOp::Scene {
                    seat_index: *scene_seat,
                    viewport: clipped.viewport,
                    clear_depth: 1.0,
                });
            }
        }
    }
    ops.push(OverlayOp::Command {
        kind: "set-color".to_string(),
        rect: RectF {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        uv: UvRect {
            s: 0.0,
            t: 0.0,
            s2: 0.0,
            t2: 0.0,
        },
    });
    Ok(ops)
}

/// Service construction options (`ApplicationQ3ServiceOptions`, facts
/// subset; media/audio/queries/clock stay host-bound).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ServiceOptions {
    pub seat_index: u32,
    pub viewport: Rect,
    pub collision_settings: CollisionMapSettings,
    /// Resource handles mode for `Q3RendererResources`.
    pub resource_handles: Option<String>,
    pub remap_shader: bool,
    pub has_system_cinematics: bool,
}

impl Default for Q3ServiceOptions {
    fn default() -> Self {
        Self {
            seat_index: 0,
            viewport: Rect {
                x: 0.0,
                y: 0.0,
                width: 640.0,
                height: 480.0,
            },
            collision_settings: CollisionMapSettings::default(),
            resource_handles: None,
            remap_shader: false,
            has_system_cinematics: false,
        }
    }
}

/// Constructed services (`createApplicationQ3Services` return facts;
/// recorder/resources/audio/draw/collision/cinematic objects stay
/// host-bound).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Services {
    pub seat_index: u32,
    pub viewport: Rect,
    /// Scene recorder far plane (`Q3_FAR_CLIP`).
    pub far_clip: f64,
    /// Scene recorder near plane (`Q3_NEAR_CLIP`).
    pub near_clip: f64,
    pub resource_handles: Option<String>,
    pub remap_shader: bool,
    pub collision: CollisionMapSettings,
    pub has_cinematics: bool,
}

/// Wire the service set (`createApplicationQ3Services` legs): far/near
/// planes come from the scores kernels, and framebuffer commands pass
/// the cgame guard.
pub fn create_application_q3_services(options: &Q3ServiceOptions) -> Q3Services {
    Q3Services {
        seat_index: options.seat_index,
        viewport: options.viewport.clone(),
        far_clip: scores::Q3_FAR_CLIP,
        near_clip: scores::Q3_NEAR_CLIP,
        resource_handles: options.resource_handles.clone(),
        remap_shader: options.remap_shader,
        collision: options.collision_settings.clone(),
        has_cinematics: options.has_system_cinematics,
    }
}

/// Framebuffer command accepted for cgame output (swap-buffers rejected).
pub fn cgame_command_accepted(kind: &str) -> bool {
    scores::cgame_command_ok(kind)
}

/// Background track name (`intro` + `loop`).
pub fn music_track_name(intro: &str, loop_: &str) -> String {
    scores::music_track(intro, loop_)
}

/// Far-plane distance for the scene recorder.
pub const Q3_FAR_PLANE: f64 = scores::Q3_FAR_CLIP;
/// Near-plane distance for the scene recorder.
pub const Q3_NEAR_PLANE: f64 = scores::Q3_NEAR_CLIP;
