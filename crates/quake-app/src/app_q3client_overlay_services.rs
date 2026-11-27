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
//!
//! Live remainder (`...Live` below): the typed overlay draw with
//! white `set-color` lead-in/out, contract-rect picture clipping,
//! per-submission seat/world gates, the text view and HUD scene view
//! shapes (target/time/clear/clip plane, clipped camera,
//! `renderText`, lights capped at 32, reserved refentity range and
//! renderer options), and the typed service assembly (recorder
//! config with default rail and null actor, resource world gating,
//! owner-stamped seat audio operations, client-sound routing, the
//! cgame framebuffer guard and `stretch-640` draw space, plus the
//! collision/cinematics constructors). Host-bound remainder:
//! `SceneFrameBuilder` execution, `prepareMaterialText` batches and
//! material contexts, `renderer.operations`/`finishSceneOperations`
//! execution, the recorder/resources/audio/`Draw2D` objects
//! themselves, the awaited `resourceHost`, `clusterPVS` and
//! `playMusic` calls, and the `actorAt`/`clock` callbacks.

use quake_content::q3_refdef::RDF_NOWORLDMODEL;
use quake_contracts::identity::{ActorId, SeatId};
use quake_contracts::math::{Axis, Vec3, Vec4};
use quake_contracts::render::{
    Rect, RenderClear, RenderCommand, RenderTarget, SceneCamera, TextureRect,
};
use quake_contracts::time::SourceTime;
use quake_core::draw_2d::{clip_picture, CoordinateSpace, RectF, UvRect};

use crate::app_presentation_host::SourceSceneOrderHost;
use crate::app_q3client_cinematics::CinematicOwner;
use crate::app_q3client_collision::{CgameSceneQueries, CollisionMapSettings, Q3ClientCollision};
use crate::app_q3client_scene::Q3SceneRenderOptions;
use crate::render_settings::{RailSettings, DEFAULT_RAIL_SETTINGS};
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
    Command {
        kind: String,
        rect: RectF,
        uv: UvRect,
    },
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
            OverlaySubmission::Text {
                seat_index: text_seat,
            } => {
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
                    return Err(
                        "Source HUD cannot replace a world view or another seat".to_string()
                    );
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

// --- Live overlay (`drawQ3Overlay` typed remainder) ---

/// Lead-in/out color (`{ x: 1, y: 1, z: 1, w: 1 }` in `overlay.ts`).
pub const WHITE_COLOR: Vec4 = Vec4 {
    x: 1.0,
    y: 1.0,
    z: 1.0,
    w: 1.0,
};

/// HUD scene light cap (`.slice(0, 32)` in `overlay.ts`).
pub const MAX_Q3_LIGHTS: usize = 32;

/// One HUD scene light (the `scene.lights.map(...)` copy in
/// `overlay.ts`: `origin`/`radius`/`color`/`additive` only, so the
/// scene-light profile is dropped).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3OverlayLight {
    pub origin: Vec3,
    pub radius: f64,
    pub color: Vec3,
    pub additive: bool,
}

/// Copy at most [`MAX_Q3_LIGHTS`] lights (`.map(...).slice(0, 32)`).
pub fn cap_q3_lights(lights: &[Q3OverlayLight]) -> Vec<Q3OverlayLight> {
    lights.iter().take(MAX_Q3_LIGHTS).copied().collect()
}

/// One overlay framebuffer command (`Extract<RenderCommand,
/// { kind: "set-color" | "stretch-pic" }>`). `image` names the
/// `RendererImage` the host resolves for the stretched picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3OverlayCommandLive {
    SetColor {
        color: Vec4,
    },
    StretchPic {
        rect: Rect,
        uv: TextureRect,
        image: String,
    },
}

fn rect_f(rect: &Rect) -> RectF {
    RectF {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

fn rect_from_f(rect: RectF) -> Rect {
    Rect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

fn uv_rect(uv: &TextureRect) -> UvRect {
    UvRect {
        s: uv.s1,
        t: uv.t1,
        s2: uv.s2,
        t2: uv.t2,
    }
}

fn texture_rect(uv: UvRect) -> TextureRect {
    TextureRect {
        s1: uv.s,
        t1: uv.t,
        s2: uv.s2,
        t2: uv.t2,
    }
}

/// Clip one picture to the overlay viewport (`clipPicture(command.rect,
/// command.uv, viewport)`); `None` drops the picture.
pub fn clip_overlay_picture(
    rect: &Rect,
    uv: &TextureRect,
    viewport: &Rect,
) -> Option<(Rect, TextureRect)> {
    let (clipped_rect, clipped_uv) = clip_picture(&rect_f(rect), &uv_rect(uv), &rect_f(viewport))?;
    Some((rect_from_f(clipped_rect), texture_rect(clipped_uv)))
}

/// Material HUD text (`MaterialTextDraw` in `text/draw2d.ts`); the
/// compiled material stays host-bound behind `picture_name` /
/// `picture_order`.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialTextDrawLive {
    pub seat: SeatId,
    pub rect: Rect,
    pub uv: TextureRect,
    pub color: Vec4,
    pub picture_name: String,
    pub picture_order: u32,
}

/// HUD scene legs the overlay reads (`Q3PresentedScene`): `seat`,
/// `source.renderFlags`, `camera`, `source.text`, `lights` and
/// `admission.entities.length`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3OverlaySceneLive {
    pub seat: SeatId,
    pub render_flags: i32,
    pub camera: SceneCamera,
    pub render_text: Vec<String>,
    pub lights: Vec<Q3OverlayLight>,
    pub entity_count: usize,
}

/// One typed overlay submission (`Q3OverlaySubmission`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q3OverlaySubmissionLive {
    Command(Q3OverlayCommandLive),
    Text(MaterialTextDrawLive),
    Scene(Q3OverlaySceneLive),
}

/// One emitted typed overlay operation (the `frames.command` /
/// `frames.view` calls in source order; the frame builder, material
/// text batches and renderer operations stay host-bound, so the view
/// operations carry every input those calls consume).
#[derive(Clone, Debug, PartialEq)]
pub enum Q3OverlayOpLive {
    /// `frames.command(...)`.
    Command(Q3OverlayCommandLive),
    /// Text `frames.view(...)`: no clear, no clip plane, empty
    /// `beforeView`; the host runs `prepareMaterialText(draw,
    /// viewport, materialContext({ camera: context_camera, target,
    /// time }))` for the single draw operation.
    TextView {
        target: RenderTarget,
        time: SourceTime,
        viewport: Rect,
        clear: Option<RenderClear>,
        clip_plane: Option<Vec4>,
        before_view_count: usize,
        draw: MaterialTextDrawLive,
        context_camera: SceneCamera,
    },
    /// Scene `frames.view(...)`: depth-only clear in the clipped
    /// camera viewport; the host runs `renderer.operations` over a
    /// fresh surface admission with `render_options` and the reserved
    /// entity range, then `finishSceneOperations`.
    SceneView {
        target: RenderTarget,
        time: SourceTime,
        viewport: Rect,
        clear: Option<RenderClear>,
        clip_plane: Option<Vec4>,
        before_view_count: usize,
        camera: SceneCamera,
        render_text: Vec<String>,
        q3_lights: Vec<Q3OverlayLight>,
        entity_range_first: usize,
        entity_count: usize,
        material_registrations: usize,
        render_options: Q3SceneRenderOptions,
    },
}

/// View time (`{ kind: "milliseconds", value: options.time }`).
pub fn overlay_time(time_ms: f64) -> SourceTime {
    SourceTime::milliseconds(time_ms)
}

/// View target (`{ kind: "seat", seat: options.seat }`).
pub fn overlay_target(seat: &SeatId) -> RenderTarget {
    RenderTarget::Seat { seat: seat.clone() }
}

/// HUD scene clear (`{ depth: 1, color: null, stencil: false }`).
pub fn hud_scene_clear() -> RenderClear {
    RenderClear {
        depth: 1.0,
        color: None,
        stencil: false,
    }
}

/// HUD scene renderer options (`{ noWorldModel: true,
/// splitScreen: false, supplementalViewWeapon: false }`).
pub fn hud_scene_render_options() -> Q3SceneRenderOptions {
    Q3SceneRenderOptions {
        no_world_model: true,
        split_screen: false,
        supplemental_view_weapon: false,
        ..Q3SceneRenderOptions::default()
    }
}

/// Draw one HUD overlay (`drawQ3Overlay`): white `set-color` lead-in
/// and lead-out around the submissions in source order. Pictures clip
/// to `viewport` (fully clipped pictures drop), text and scenes for
/// another seat fail, a scene without `RDF_NOWORLDMODEL` fails, and a
/// fully clipped scene camera skips its view. `camera` only feeds the
/// text material context; `material_registrations` is the scene-order
/// registry size (`assets.materialRegistrations`).
pub fn draw_q3_overlay_live(
    submissions: &[Q3OverlaySubmissionLive],
    viewport: &Rect,
    seat: &SeatId,
    time_ms: f64,
    camera: &SceneCamera,
    material_registrations: usize,
) -> Result<Vec<Q3OverlayOpLive>, String> {
    let time = overlay_time(time_ms);
    let target = overlay_target(seat);
    let mut ops = Vec::new();
    ops.push(Q3OverlayOpLive::Command(Q3OverlayCommandLive::SetColor {
        color: WHITE_COLOR,
    }));
    for submission in submissions {
        match submission {
            Q3OverlaySubmissionLive::Command(Q3OverlayCommandLive::SetColor { color }) => {
                ops.push(Q3OverlayOpLive::Command(Q3OverlayCommandLive::SetColor {
                    color: *color,
                }));
            }
            Q3OverlaySubmissionLive::Command(Q3OverlayCommandLive::StretchPic {
                rect,
                uv,
                image,
            }) => {
                if let Some((clipped_rect, clipped_uv)) = clip_overlay_picture(rect, uv, viewport) {
                    ops.push(Q3OverlayOpLive::Command(Q3OverlayCommandLive::StretchPic {
                        rect: clipped_rect,
                        uv: clipped_uv,
                        image: image.clone(),
                    }));
                }
            }
            Q3OverlaySubmissionLive::Text(draw) => {
                if !draw.seat.equals(seat) {
                    return Err("Source HUD text belongs to another seat".to_string());
                }
                ops.push(Q3OverlayOpLive::TextView {
                    target: target.clone(),
                    time,
                    viewport: viewport.clone(),
                    clear: None,
                    clip_plane: None,
                    before_view_count: 0,
                    draw: draw.clone(),
                    context_camera: camera.clone(),
                });
            }
            Q3OverlaySubmissionLive::Scene(scene) => {
                if (scene.render_flags as u32 & RDF_NOWORLDMODEL) == 0 || !scene.seat.equals(seat) {
                    return Err(
                        "Source HUD cannot replace a world view or another seat".to_string()
                    );
                }
                let Some(clipped) = clipped_camera(&scene.camera, viewport) else {
                    continue;
                };
                let mut order = SourceSceneOrderHost::new(material_registrations);
                let entity_range_first = order.reserve_entities(scene.entity_count)?;
                ops.push(Q3OverlayOpLive::SceneView {
                    target: target.clone(),
                    time,
                    viewport: clipped.viewport.clone(),
                    clear: Some(hud_scene_clear()),
                    clip_plane: None,
                    before_view_count: 0,
                    camera: clipped,
                    render_text: scene.render_text.clone(),
                    q3_lights: cap_q3_lights(&scene.lights),
                    entity_range_first,
                    entity_count: scene.entity_count,
                    material_registrations,
                    render_options: hud_scene_render_options(),
                });
            }
        }
    }
    ops.push(Q3OverlayOpLive::Command(Q3OverlayCommandLive::SetColor {
        color: WHITE_COLOR,
    }));
    Ok(ops)
}

// --- Live services (`createApplicationQ3Services` typed remainder) ---

/// Resource handle mode (`resourceHandles?: "renderer" | "client"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceHandles {
    Renderer,
    Client,
}

impl ResourceHandles {
    pub fn name(self) -> &'static str {
        match self {
            ResourceHandles::Renderer => "renderer",
            ResourceHandles::Client => "client",
        }
    }

    pub fn from_name(name: &str) -> Option<ResourceHandles> {
        match name {
            "renderer" => Some(ResourceHandles::Renderer),
            "client" => Some(ResourceHandles::Client),
            _ => None,
        }
    }
}

/// Typed handle mode recorded on [`Q3ServiceOptions`].
pub fn resource_handles_of(options: &Q3ServiceOptions) -> Option<ResourceHandles> {
    options
        .resource_handles
        .as_deref()
        .and_then(ResourceHandles::from_name)
}

/// Scene recorder construction (`new Q3SceneRecorder({...})` value
/// legs; fog selections read the media world, printing goes to the
/// media print, and publication goes to `output.scene`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SceneRecorderConfig {
    pub seat_index: u32,
    pub viewport: Rect,
    pub far_clip: f64,
    pub near_clip: f64,
    pub rail: RailSettings,
}

/// Recorder config: seat and viewport verbatim, far 16384, near 4
/// and `DEFAULT_RAIL_SETTINGS`.
pub fn scene_recorder_config(seat_index: u32, viewport: &Rect) -> Q3SceneRecorderConfig {
    Q3SceneRecorderConfig {
        seat_index,
        viewport: viewport.clone(),
        far_clip: scores::Q3_FAR_CLIP,
        near_clip: scores::Q3_NEAR_CLIP,
        rail: DEFAULT_RAIL_SETTINGS,
    }
}

/// Recorder actor lookup (`actor: () => null`): never an actor.
pub fn recorder_actor() -> Option<u32> {
    None
}

/// Native clip models exist only for shared scene queries that
/// return them (`queries instanceof SharedSceneQueries ?
/// queries.nativeQ3ClipModels() : null`).
pub fn native_clip_available(queries_are_shared: bool, native_clip_present: bool) -> bool {
    queries_are_shared && native_clip_present
}

/// Renderer resources carry the world (and its `clusterPVS`) only
/// for a `q3-bsp` map with native clip models
/// (`map.kind === "q3-bsp" && clip !== null`).
pub fn resources_world_attached(map_kind: &str, has_native_clip: bool) -> bool {
    map_kind == "q3-bsp" && has_native_clip
}

/// Resource construction (`new Q3RendererResources(host, world?,
/// handles)`): the remap callback joins the host only when supplied.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ResourcesPlan {
    pub has_world: bool,
    pub has_remap_shader: bool,
    pub resource_handles: Option<ResourceHandles>,
}

/// Assemble the resource plan from the gated legs.
pub fn resources_plan(
    map_kind: &str,
    queries_are_shared: bool,
    native_clip_present: bool,
    remap_shader: bool,
    resource_handles: Option<ResourceHandles>,
) -> Q3ResourcesPlan {
    Q3ResourcesPlan {
        has_world: resources_world_attached(
            map_kind,
            native_clip_available(queries_are_shared, native_clip_present),
        ),
        has_remap_shader: remap_shader,
        resource_handles,
    }
}

/// One seat audio output (`Q3SeatAudioOperation` legs emitted by
/// `services.ts`; `sound` names the host `PlaySound`/`LoopSound`
/// payload and `owner` is the stamped provider, when any).
#[derive(Clone, Debug, PartialEq)]
pub enum Q3SeatAudioOp {
    Play {
        sound: String,
        owner: Option<String>,
    },
    Loop {
        sound: String,
        owner: Option<String>,
    },
    Position {
        actor: ActorId,
        origin: Vec3,
    },
    StopLoop {
        actor: ActorId,
    },
    ClearLoops {
        kill_all: bool,
    },
}

impl Q3SeatAudioOp {
    pub fn kind(&self) -> &'static str {
        match self {
            Q3SeatAudioOp::Play { .. } => "play",
            Q3SeatAudioOp::Loop { .. } => "loop",
            Q3SeatAudioOp::Position { .. } => "position",
            Q3SeatAudioOp::StopLoop { .. } => "stop-loop",
            Q3SeatAudioOp::ClearLoops { .. } => "clear-loops",
        }
    }
}

/// Play output; the owner provider stamps the sound when set
/// (`owner === undefined ? sound : { ...sound, owner }`).
pub fn audio_play_op(sound: &str, owner: Option<&str>) -> Q3SeatAudioOp {
    Q3SeatAudioOp::Play {
        sound: sound.to_string(),
        owner: owner.map(|value| value.to_string()),
    }
}

/// Loop output, owner-stamped like [`audio_play_op`].
pub fn audio_loop_op(sound: &str, owner: Option<&str>) -> Q3SeatAudioOp {
    Q3SeatAudioOp::Loop {
        sound: sound.to_string(),
        owner: owner.map(|value| value.to_string()),
    }
}

/// Actor position output (`updateActor`).
pub fn audio_position_op(actor: ActorId, origin: Vec3) -> Q3SeatAudioOp {
    Q3SeatAudioOp::Position { actor, origin }
}

/// Stop-loop output (`stopLoop`; the seat argument is unused).
pub fn audio_stop_loop_op(actor: ActorId) -> Q3SeatAudioOp {
    Q3SeatAudioOp::StopLoop { actor }
}

/// Clear-loops output (`clearLoopingSounds`, straight to
/// `output.audio`, bypassing the presentation target).
pub fn audio_clear_loops_op(kill_all: bool) -> Q3SeatAudioOp {
    Q3SeatAudioOp::ClearLoops { kill_all }
}

/// Listener output (`output.listener(origin, axis)`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ListenerOutput {
    pub origin: Vec3,
    pub axis: Axis,
}

/// Client-sound `setListener`; the client number is unused
/// (`(_client, origin, axis) => output.listener(origin, axis)`).
pub fn set_listener_output(_client: i32, origin: Vec3, axis: Axis) -> Q3ListenerOutput {
    Q3ListenerOutput { origin, axis }
}

/// Where one `Q3ClientSound` method routes: the six playback
/// methods delegate to the `Q3PresentationAudio` target (same
/// arguments), `clearLoopingSounds` goes straight to `output.audio`,
/// `setListener` to `output.listener`, and `startBackgroundTrack`
/// to `audio.playMusic(media.content, ...)` (see
/// [`music_track_name`]). The bank is `media.bank`, the actor lookup
/// is `options.actorAt` and the frame number is `clock.frameNumber`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ClientSoundRoute {
    PresentationAudio,
    OutputAudio,
    OutputListener,
    Music,
}

/// Route for a `Q3ClientSound` method name; `None` names no method.
pub fn client_sound_route(method: &str) -> Option<Q3ClientSoundRoute> {
    match method {
        "startSound"
        | "startSourceSound"
        | "startLocalSound"
        | "addLoopSound"
        | "updateSoundPosition"
        | "stopLoopingSound" => Some(Q3ClientSoundRoute::PresentationAudio),
        "clearLoopingSounds" => Some(Q3ClientSoundRoute::OutputAudio),
        "setListener" => Some(Q3ClientSoundRoute::OutputListener),
        "startBackgroundTrack" => Some(Q3ClientSoundRoute::Music),
        _ => None,
    }
}

/// Draw coordinate space name (`new Draw2D(..., "stretch-640")`).
pub const DRAW_SPACE_NAME: &str = "stretch-640";

/// Draw coordinate space for the cgame `Draw2D` over the seat
/// viewport; material draws forward to `output.text`.
pub fn draw_coordinate_space() -> CoordinateSpace {
    CoordinateSpace::Stretch640
}

/// Forward one cgame framebuffer command by kind: `swap-buffers`
/// fails, every other kind forwards to `output.command`.
pub fn forward_cgame_command(kind: &str) -> Result<(), String> {
    if kind == "swap-buffers" {
        return Err("Cgame cannot present the shared framebuffer".to_string());
    }
    Ok(())
}

/// Forward one typed cgame command: [`RenderCommand::SwapBuffers`]
/// fails with the framebuffer error, the rest forward.
pub fn forward_cgame_render_command(command: &RenderCommand) -> Result<(), String> {
    if matches!(command, RenderCommand::SwapBuffers) {
        return Err("Cgame cannot present the shared framebuffer".to_string());
    }
    Ok(())
}

/// Cgame collision world (`collision: q3ClientCollision(queries,
/// collisionSettings)`).
pub fn client_collision<Q: CgameSceneQueries>(
    queries: Q,
    settings: CollisionMapSettings,
) -> Q3ClientCollision<Q> {
    Q3ClientCollision::new(queries, settings)
}

/// Cinematic owner (`new ApplicationQ3Cinematics(media, audio, seat,
/// clock.now, systemCinematics)`; media/audio/clock stay with the
/// host owner, so this wires the seat and optional system host).
pub fn create_cinematics(
    seat_label: &str,
    has_system: bool,
    system_can_restore: bool,
) -> CinematicOwner {
    let mut owner = CinematicOwner::with_seat(seat_label);
    owner.set_system_host(has_system, system_can_restore);
    owner
}

/// Typed service options (`ApplicationQ3ServiceOptions` legs with
/// media/audio/queries/actor/clock/output kept host-bound: map kind
/// and shared-query/native-clip presence stand in for the queries).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ServiceLiveOptions {
    pub owner: Option<String>,
    pub resource_handles: Option<ResourceHandles>,
    pub remap_shader: bool,
    pub has_system_cinematics: bool,
    pub collision_settings: CollisionMapSettings,
    pub seat_index: u32,
    pub viewport: Rect,
    pub map_kind: String,
    pub queries_are_shared: bool,
    pub native_clip_present: bool,
}

/// Typed service set (`createApplicationQ3Services` return legs;
/// construct the live collision with [`client_collision`] and the
/// live cinematics with [`create_cinematics`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ServicesLive {
    pub recorder: Q3SceneRecorderConfig,
    pub resources: Q3ResourcesPlan,
    /// Provider stamped onto play/loop sounds, when set.
    pub owner: Option<String>,
    pub draw_space: CoordinateSpace,
    pub draw_seat_index: u32,
    pub draw_viewport: Rect,
    pub collision: CollisionMapSettings,
    pub cinematics_seat_index: u32,
    pub has_system_cinematics: bool,
}

/// Assemble the typed service set (`createApplicationQ3Services`):
/// recorder, gated resources, owner-stamped sound outputs, the
/// guarded `stretch-640` draw over the seat viewport, collision
/// settings and cinematics seat/system wiring.
pub fn create_application_q3_services_live(options: &Q3ServiceLiveOptions) -> Q3ServicesLive {
    Q3ServicesLive {
        recorder: scene_recorder_config(options.seat_index, &options.viewport),
        resources: resources_plan(
            &options.map_kind,
            options.queries_are_shared,
            options.native_clip_present,
            options.remap_shader,
            options.resource_handles,
        ),
        owner: options.owner.clone(),
        draw_space: draw_coordinate_space(),
        draw_seat_index: options.seat_index,
        draw_viewport: options.viewport.clone(),
        collision: options.collision_settings.clone(),
        cinematics_seat_index: options.seat_index,
        has_system_cinematics: options.has_system_cinematics,
    }
}
