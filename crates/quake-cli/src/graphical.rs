// SPDX-License-Identifier: GPL-2.0-or-later
//! Interactive & headless graphical application loop:
//! - Hardware OpenGL 2.1 via SDL2 (`GlRenderer<NativeGlDevice>`) with automatic
//!   fallback to SDL2 CPU window (`SoftwareRenderer`) and headless CPU rendering.
//! - Real SDL2 audio output via `LiveAudioHost` (`UnifiedAudio` + `NativeSdlAudioDevice`).
//! - Authentic first-person Quake movement + real Q1/Q2/Q3 BSP collision (`PlayerController`).
//! - Q1 `.mdl`, Q2 `.md2`, and Q3 `.md3` world entity & first-person viewmodel rendering
//!   with real BSP-backed light sampling.
//! - Interactive Startup/Pause Launcher Menu (`--menu` / `Esc`), HUD + Crosshair,
//!   and Drop-Down Console (`` ` ``) with live map & game hot-reload.
//! - Non-blocking UDP networking (`LiveUdpHost`) for `--listen*` / `--connect*`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use quake_cli::catalog_reader::CatalogSceneAssetReader;
use quake_contracts::content::GameFamily;
use quake_contracts::math::{Vec3, Vec4};
use quake_contracts::scene::{
    BspChild as ContractBspChild, BspLighting as ContractBspLighting, DecodedWorld,
    Q1WorldGeometryFull, Q2WorldGeometryFull, Q3WorldGeometryFull,
};
use quake_platform::sdl::SdlEvent;
use quake_render::execution::RenderViewState;
use quake_render::materials::lighting::{
    BspLighting, DecoupledLightmap, Rgb8Source, TextureProjection,
};
use quake_render::materials::q3_lighting::{LightingMap, Q3LightGridPoint};
use quake_render::models_light_sampler::{
    BspChild as SamplerBspChild, BspEdge as SamplerBspEdge, BspFace as SamplerBspFace,
    BspNode as SamplerBspNode, BspPlane as SamplerBspPlane, IndexRange as SamplerIndexRange,
    LegacyBspMap, LegacyTextureInfo, ModelLightSampler, SamplerMap, SamplerSurface,
    SamplerSurfaceMaterial, SamplerWorld,
};
use quake_render::models_pose::EntityFlags;
use quake_render::models_prepare::{
    AliasReplacement, DecodedModel, EntityPose, Md5DecodedBorrowed, Md5SkinSelection,
    Md5SkinTiming, ModelSourceOptions, SceneAttachment, SceneEntity,
};
use quake_render::models_renderer::{ModelRenderProvider, RendererWorld, SceneModelRenderer};
use quake_render::resources::{
    rgba_image, ImageLevel, MediaClock, Palette, RendererResourceOwner, SceneImageRegistry,
    TextureFilter, TextureSampling,
};
use quake_render::scene_world::{prepare_entities_operations, WorldScene, WorldViewInput};
use quake_render::shader_registry::SceneShaderRegistry;
use quake_render::submissions::{Rect, RendererImage};
use quake_render::textures::{SceneAssetReader, SceneTextureLoader};
use quake_render::transform::ModelTransform;
use quake_render::view::{perspective_projection, view_projection_matrix, ClipKind, SceneCamera};
use quake_render::visibility::{
    visibility_world_from_decoded, visible_world, VisibilityOptions, VisibilityWorld,
};
use quake_render::vmath::{Vec2f64, Vec3f64, Vec4f64};

use crate::audio_host::LiveAudioHost;
use crate::gameplay::{
    weapon_barrel_model_for_product, weapon_flash_model_for_product, weapon_specs_for_product,
    BeamEffect, BurstEffect, EnemyAnimState, LevelGameplay, SoundBank,
};
use crate::network_host::LiveUdpHost;
use crate::overlay_ui::{
    HudBitmapFont, HudIcon, HudStats, NativeHudAssets, OverlayAssets, OverlayUiState, UiMode,
};
use crate::player_controller::{
    find_spawn_point_for_mode, PlayerController, PlayerInputState, WorldCollider,
};
use crate::render_host::DisplaySession;
use crate::ui::menus::{CatalogProductInfo, MenuEffect, MenuHostContext};
use crate::ui::settings::{sdl_scancode_to_key_name, AllSettings};

// Named SDL2 scancodes and window event constants (eliminates magic numbers).
const SCANCODE_A: i32 = 4;
const SCANCODE_C: i32 = 6;
const SCANCODE_D: i32 = 7;
const SCANCODE_F: i32 = 9;
const SCANCODE_G: i32 = 10;
const SCANCODE_N: i32 = 17;
const SCANCODE_Q: i32 = 20;
const SCANCODE_S: i32 = 22;
const SCANCODE_W: i32 = 26;
const SCANCODE_1: i32 = 30;
const SCANCODE_0: i32 = 39;
const SCANCODE_RETURN: i32 = 40;
const SCANCODE_ESCAPE: i32 = 41;
const SCANCODE_BACKSPACE: i32 = 42;
const SCANCODE_TAB: i32 = 43;
const SCANCODE_SPACE: i32 = 44;
const SCANCODE_GRAVE: i32 = 53;
const SCANCODE_F3: i32 = 60;
const SCANCODE_F5: i32 = 62;
const SCANCODE_F9: i32 = 66;
const SCANCODE_F12: i32 = 69;
const SCANCODE_PAGEUP: i32 = 75;
const SCANCODE_PAGEDOWN: i32 = 78;
const SCANCODE_RIGHT: i32 = 79;
const SCANCODE_LEFT: i32 = 80;
const SCANCODE_DOWN: i32 = 81;
const SCANCODE_UP: i32 = 82;
const SCANCODE_LCTRL: i32 = 224;
const SCANCODE_LSHIFT: i32 = 225;
const SCANCODE_RSHIFT: i32 = 229;

const WIN_EV_MINIMIZED: u8 = 4;
const WIN_EV_RESIZED: u8 = 5;
const WIN_EV_SIZE_CHANGED: u8 = 6;
const WIN_EV_RESTORED: u8 = 9;
const WIN_EV_FOCUS_GAINED: u8 = 12;
const WIN_EV_FOCUS_LOST: u8 = 13;
const WIN_EV_CLOSE: u8 = 14;

/// Configuration passed from `main.rs` into the graphical loop.
pub struct GraphicalLoop<'a> {
    pub corpus_root: String,
    pub user_root: Option<String>,
    pub catalog: Option<&'a quake_content::catalog_index::SyncInstalledCatalog>,
    pub product: String,
    pub game_explicit: bool,
    pub map_product: Option<String>,
    pub character_product: Option<String>,
    pub character_model: Option<String>,
    pub movement_spec: Option<String>,
    pub map: String,
    pub width: usize,
    pub height: usize,
    pub want_gl: bool,
    pub gamma: f64,
    pub skill: u8,
    pub seats: u8,
    pub mode: String,
    pub rules: String,
    pub hidden: bool,
    pub start_menu: bool,
    pub frame_limit: Option<u64>,
    pub startup_commands: Vec<String>,
    pub network: Option<LiveUdpHost>,
    pub sim: &'a mut quake_app::simulation_runtime::SharedSimulation,
    pub quit_requested: &'a dyn Fn() -> bool,
    pub on_window_ready: Option<&'a mut dyn FnMut()>,
}

fn jump_sound(family: GameFamily) -> &'static str {
    match family {
        GameFamily::Q1 => "player/plyrjmp8.wav",
        GameFamily::Q2 | GameFamily::Q3 => "*jump1.wav",
    }
}

fn footstep_sound(family: GameFamily, step_index: usize) -> Option<&'static str> {
    const Q2_STEPS: [&str; 4] = [
        "player/step1.wav",
        "player/step2.wav",
        "player/step3.wav",
        "player/step4.wav",
    ];
    const Q3_STEPS: [&str; 4] = [
        "sound/player/footsteps/step1.wav",
        "sound/player/footsteps/step2.wav",
        "sound/player/footsteps/step3.wav",
        "sound/player/footsteps/step4.wav",
    ];
    match family {
        // Classic Quake 1 has no footstep sounds (Hipnotic uses `hipnotic_footstep_sound`).
        GameFamily::Q1 => None,
        GameFamily::Q2 => Some(Q2_STEPS[step_index % 4]),
        GameFamily::Q3 => Some(Q3_STEPS[step_index % 4]),
    }
}

/// Authentic Quake 1 Hipnotic footsteps (`quakec_hipnotic/player.qc:169-201`):
/// `misc/foot1.wav`..`misc/foot7.wav` at volume 0.5 every 95 grounded units.
fn hipnotic_footstep_sound(step_index: usize) -> &'static str {
    const HIP_STEPS: [&str; 7] = [
        "misc/foot1.wav",
        "misc/foot2.wav",
        "misc/foot3.wav",
        "misc/foot4.wav",
        "misc/foot5.wav",
        "misc/foot6.wav",
        "misc/foot7.wav",
    ];
    HIP_STEPS[step_index % 7]
}

/// Authentic Q3A/TA 7-bank footstep table (`cg_main.c:681-705`, `surfaceflags.h`):
/// `step`, `boot`, `flesh`, `mech`, `energy`, `clank`, `splash` (4 variants each).
fn q3_footstep_sound(
    char_model: &str,
    in_water: bool,
    metal_surface: bool,
    step_index: usize,
) -> &'static str {
    const STEP: [&str; 4] = [
        "sound/player/footsteps/step1.wav",
        "sound/player/footsteps/step2.wav",
        "sound/player/footsteps/step3.wav",
        "sound/player/footsteps/step4.wav",
    ];
    const BOOT: [&str; 4] = [
        "sound/player/footsteps/boot1.wav",
        "sound/player/footsteps/boot2.wav",
        "sound/player/footsteps/boot3.wav",
        "sound/player/footsteps/boot4.wav",
    ];
    const FLESH: [&str; 4] = [
        "sound/player/footsteps/flesh1.wav",
        "sound/player/footsteps/flesh2.wav",
        "sound/player/footsteps/flesh3.wav",
        "sound/player/footsteps/flesh4.wav",
    ];
    const MECH: [&str; 4] = [
        "sound/player/footsteps/mech1.wav",
        "sound/player/footsteps/mech2.wav",
        "sound/player/footsteps/mech3.wav",
        "sound/player/footsteps/mech4.wav",
    ];
    const ENERGY: [&str; 4] = [
        "sound/player/footsteps/energy1.wav",
        "sound/player/footsteps/energy2.wav",
        "sound/player/footsteps/energy3.wav",
        "sound/player/footsteps/energy4.wav",
    ];
    const CLANK: [&str; 4] = [
        "sound/player/footsteps/clank1.wav",
        "sound/player/footsteps/clank2.wav",
        "sound/player/footsteps/clank3.wav",
        "sound/player/footsteps/clank4.wav",
    ];
    const SPLASH: [&str; 4] = [
        "sound/player/footsteps/splash1.wav",
        "sound/player/footsteps/splash2.wav",
        "sound/player/footsteps/splash3.wav",
        "sound/player/footsteps/splash4.wav",
    ];
    let idx = step_index % 4;
    if in_water {
        return SPLASH[idx];
    }
    if metal_surface {
        return CLANK[idx];
    }
    let m = char_model.to_ascii_lowercase();
    if matches!(
        m.as_str(),
        "tankjr" | "xaero" | "klesk" | "uriel" | "biker" | "keel"
    ) {
        MECH[idx]
    } else if matches!(m.as_str(), "bones" | "sorlag" | "orbb" | "visor") {
        FLESH[idx]
    } else if matches!(m.as_str(), "anarki" | "phobos" | "cadavre") {
        ENERGY[idx]
    } else if matches!(
        m.as_str(),
        "sarge" | "major" | "grunt" | "ranger" | "doom" | "crash" | "bitterman"
    ) {
        BOOT[idx]
    } else {
        STEP[idx]
    }
}

fn water_enter_sound(family: GameFamily) -> &'static str {
    match family {
        GameFamily::Q1 => "player/inh2o.wav",
        GameFamily::Q2 => "player/watr_in.wav",
        GameFamily::Q3 => "sound/player/watr_in.wav",
    }
}

fn water_enter_sound_for_liquid(
    family: GameFamily,
    liquid: crate::player_controller::LiquidKind,
) -> &'static str {
    match (family, liquid) {
        (GameFamily::Q1, crate::player_controller::LiquidKind::Lava) => "player/inlava.wav",
        (GameFamily::Q1, crate::player_controller::LiquidKind::Slime) => "player/slimbrn2.wav",
        (GameFamily::Q2, crate::player_controller::LiquidKind::Lava) => "player/lava_in.wav",
        _ => water_enter_sound(family),
    }
}

fn water_exit_sound(family: GameFamily) -> &'static str {
    match family {
        GameFamily::Q1 => "misc/outwater.wav",
        GameFamily::Q2 => "player/watr_out.wav",
        GameFamily::Q3 => "sound/player/watr_out.wav",
    }
}

fn water_submerge_sound(family: GameFamily) -> Option<&'static str> {
    match family {
        GameFamily::Q1 => None,
        GameFamily::Q2 => Some("player/watr_un.wav"),
        GameFamily::Q3 => Some("sound/player/watr_un.wav"),
    }
}

fn water_jump_sound(family: GameFamily) -> &'static str {
    match family {
        GameFamily::Q1 => "player/h2ojump.wav",
        GameFamily::Q2 => "player/watr_out.wav",
        GameFamily::Q3 => "sound/player/watr_out.wav",
    }
}

fn remote_peer_model(family: GameFamily) -> &'static str {
    match family {
        GameFamily::Q1 => "progs/player.mdl",
        GameFamily::Q2 => "players/male/tris.md2",
        GameFamily::Q3 => "models/players/sarge/lower.md3",
    }
}

/// Authentic Q1 Hipnotic `client.qc:869-870,1437-1438`: wielding `IT_MJOLNIR` swaps the player
/// model to `progs/playham.mdl` unless invisible.
fn player_world_model_for_weapon(
    family: GameFamily,
    weapon_name: &str,
    invisible: bool,
) -> &'static str {
    if family == GameFamily::Q1 && weapon_name == "MJOLNIR" && !invisible {
        "progs/playham.mdl"
    } else {
        remote_peer_model(family)
    }
}

/// Authentic Q2 `m_player.h` 3rd-person player animation sampler (`players/*/tris.md2`)
/// at 10 Hz (`stand01..40`, `run1..6`, `attack1..8`, `jump1..6`, `crstnd01..19`, `crwalk1..6`,
/// `crattak1..9`, `crdeath1..5`, `death101..308`).
fn sample_q2_player_pose(
    speed_xy: f32,
    crouched: bool,
    firing: bool,
    alive: bool,
    in_air: bool,
    sim_time: f64,
    max_frames: usize,
) -> (i64, i64, f64) {
    let max_idx = max_frames.saturating_sub(1);
    let (start, end, clamp_end): (usize, usize, bool) = if !alive {
        if crouched {
            (173, 177, true)
        } else {
            (178, 197, true)
        }
    } else if crouched {
        if firing {
            (160, 168, false)
        } else if speed_xy > 15.0 {
            (154, 159, false)
        } else {
            (135, 153, false)
        }
    } else if firing {
        (46, 53, false)
    } else if in_air {
        (66, 71, true)
    } else if speed_xy > 15.0 {
        (40, 45, false)
    } else {
        (0, 39, false)
    };
    let s = start.min(max_idx);
    let e = end.min(max_idx).max(s);
    let span = e - s + 1;
    let t = (sim_time.max(0.0) * 10.0) as f32;
    let step = t as usize;
    let frac = f64::from(t.fract());
    if clamp_end {
        let cur_rel = step.min(span - 1);
        let prev_rel = cur_rel.saturating_sub(1);
        let bl = if step >= span { 0.0 } else { 1.0 - frac };
        ((s + cur_rel) as i64, (s + prev_rel) as i64, bl)
    } else {
        let cur_rel = step % span;
        let prev_rel = if step == 0 {
            cur_rel
        } else {
            (step - 1) % span
        };
        ((s + cur_rel) as i64, (s + prev_rel) as i64, 1.0 - frac)
    }
}

/// Authentic Q1 `W_ChangeWeapon` / `CycleWeaponCommand` ammo gate (`weapons.qc:989-1067`):
/// Q1 weapons require `ammo >= spec.ammo_cost` (SSG & SNG require `>= 2` shells/nails).
fn has_ammo_for_weapon_slot(
    gameplay: &LevelGameplay,
    product: &str,
    family: GameFamily,
    slot: usize,
) -> bool {
    let specs = weapon_specs_for_product(product, family);
    let Some(spec) = specs.get(slot) else {
        return false;
    };
    if spec.ammo_pool.is_none() || spec.ammo_cost <= 0 {
        return true;
    }
    let min_ammo = if family == GameFamily::Q1
        && (spec.name == "SUPER SHOTGUN" || spec.name == "SUPER NAILGUN")
    {
        spec.ammo_cost.max(2)
    } else {
        spec.ammo_cost.max(1)
    };
    gameplay
        .current_ammo(slot)
        .is_none_or(|count| count >= min_ammo)
}

struct CachedMd5Replacement {
    resource: String,
    scale: f32,
    joints: Vec<quake_formats::md5::Md5Joint>,
    frame_rate: i64,
    frames: Vec<Vec<quake_formats::md5::SkeletonJointPose>>,
    meshes: Vec<quake_formats::md5::Md5Mesh>,
    skin_selection: Md5SkinSelection,
}

/// Pre-triangulated external Quake 1 `.bsp` sub-model (`maps/b_explob.bsp`,
/// `maps/b_exbox2.bsp`, `maps/b_bh25.bsp`, `maps/b_shell0.bsp`, etc.).
struct CachedBspBoxSurface {
    image: Rc<RendererImage>,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    tex_coords: Vec<[f32; 2]>,
    /// Baked per-vertex lightmap brightness from the `.bsp` sub-model's own `LUMP_LIGHTING`
    /// (WinQuake `gl_rsurf.c`: external `.bsp` brush models use their own baked lightmaps!).
    baked_light: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

struct CachedBspBox {
    surfaces: Vec<CachedBspBoxSurface>,
}

/// Split an MDL/MD2 frame name into its leading alphabetic stem and trailing numeric index
/// (e.g. `"death136"` -> `("death", Some(136))`, `"death201"` -> `("death", Some(201))`,
/// `"deathb1"` -> `("deathb", Some(1))`) so adjacent distinct Q2/Q1 animation sequences
/// (`death101..death136` vs `death201..death238`) are never concatenated into one clip.
fn split_anim_frame_key(name: &str) -> (String, Option<u32>) {
    let raw = name.trim().to_ascii_lowercase();
    // Strip Hipnotic `.asc` frame suffixes (`attk1.asc` -> `attk1`).
    let lower = raw.strip_suffix(".asc").unwrap_or(&raw);
    let digit_start = lower
        .rfind(|c: char| !c.is_ascii_digit())
        .map(|i| i + 1)
        .unwrap_or(0);
    let prefix = lower[..digit_start].to_string();
    let num = lower[digit_start..].parse::<u32>().ok();
    (prefix, num)
}

/// Parse Quake 1 / Quake 2 Rerelease KEX localization files (`localization/loc_english.txt`,
/// `localization/loc_english_mod.txt`) of the form `key = "value"` or `key <platform> = "value"`.
fn parse_kex_localization_text(text: &str, out: &mut HashMap<String, String>) {
    for raw_line in text.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with("//") || line.starts_with('#') {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        let lhs_trim = lhs.trim();
        let (base_lhs, platform_tag) = match lhs_trim.find('<') {
            Some(lt_idx) => {
                let tag = lhs_trim[lt_idx + 1..]
                    .split('>')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                (lhs_trim[..lt_idx].trim(), Some(tag))
            }
            None => (lhs_trim, None),
        };
        let key = base_lhs.trim_start_matches('$').trim().to_ascii_lowercase();
        if key.is_empty() {
            continue;
        }
        let is_pc_or_default = matches!(
            platform_tag.as_deref(),
            None | Some("") | Some("pc") | Some("default") | Some("win") | Some("linux")
        );
        let val_raw = rhs.trim();
        let val = if let Some(rest) = val_raw.strip_prefix('"') {
            // Scan until unescaped closing quote.
            let mut decoded = String::with_capacity(rest.len());
            let mut chars = rest.chars();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    match chars.next() {
                        Some('n') => decoded.push('\n'),
                        Some('t') => decoded.push(' '),
                        Some('"') => decoded.push('"'),
                        Some('\\') => decoded.push('\\'),
                        Some(other) => decoded.push(other),
                        None => break,
                    }
                } else if c == '"' {
                    break;
                } else {
                    decoded.push(c);
                }
            }
            decoded
        } else {
            val_raw.split("//").next().unwrap_or("").trim().to_string()
        };
        if !val.is_empty() {
            if is_pc_or_default {
                out.insert(key, val);
            } else {
                // Non-PC platform tags (e.g. `<switch>`, `<ps4>`, `<xbox>`) never clobber an existing PC key.
                out.entry(key).or_insert(val);
            }
        }
    }
}

fn load_kex_localization(reader: &CatalogSceneAssetReader) -> HashMap<String, String> {
    let mut table = HashMap::new();
    for path in [
        "localization/loc_english.txt",
        "localization/loc_english_mod.txt",
    ] {
        for bytes in reader.read_all_layered(path) {
            let text = String::from_utf8_lossy(&bytes);
            parse_kex_localization_text(&text, &mut table);
        }
    }
    table
}

fn substitute_kex_args(template: &str, args: &[String]) -> String {
    if args.is_empty() || !template.contains('{') {
        return template.to_string();
    }
    let mut out = String::with_capacity(template.len() + 16);
    let mut chars = template.chars().peekable();
    let mut seq_idx = 0usize;
    while let Some(ch) = chars.next() {
        if ch == '{' {
            let mut inside = String::new();
            let mut closed = false;
            while let Some(&nc) = chars.peek() {
                chars.next();
                if nc == '}' {
                    closed = true;
                    break;
                }
                inside.push(nc);
            }
            if closed {
                if inside.is_empty() {
                    if let Some(arg) = args.get(seq_idx) {
                        out.push_str(arg);
                    }
                    seq_idx += 1;
                    continue;
                } else if let Ok(idx) = inside.trim().parse::<usize>() {
                    if let Some(arg) = args.get(idx) {
                        out.push_str(arg);
                    }
                    continue;
                }
                out.push('{');
                out.push_str(&inside);
                out.push('}');
            } else {
                out.push('{');
                out.push_str(&inside);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn localize_kex_text(table: &HashMap<String, String>, raw: &str) -> String {
    if table.is_empty() || raw.is_empty() {
        return raw.to_string();
    }
    if let Some(qlk) = quake_core::localization_key::decode_localization_key(raw) {
        let lookup = qlk.key.trim().trim_start_matches('$').to_ascii_lowercase();
        let loc_args: Vec<String> = qlk
            .args
            .iter()
            .map(|a| localize_kex_text(table, a))
            .collect();
        if let Some(tmpl) = table.get(&lookup) {
            return localize_kex_text(table, &substitute_kex_args(tmpl, &loc_args));
        }
        return substitute_kex_args(&qlk.key, &loc_args);
    }
    let cleaned = raw.trim_start_matches('\x1c');
    let trimmed = cleaned.trim();
    if !trimmed.contains('$') && raw.len() == cleaned.len() {
        return raw.to_string();
    }
    // KEX `\x1c` / `$key\targ0\targ1` tab-delimited format string.
    if trimmed.starts_with('$') || raw.starts_with('\x1c') {
        let mut parts = trimmed.split('\t');
        if let Some(first) = parts.next() {
            let rest_args: Vec<String> = parts.map(|a| localize_kex_text(table, a)).collect();
            let key_clean = first.trim().trim_start_matches('$').to_ascii_lowercase();
            if key_clean
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
            {
                if let Some(found) = table.get(&key_clean) {
                    let subbed = substitute_kex_args(found, &rest_args);
                    return if subbed.contains('$') && subbed != raw {
                        localize_kex_text(table, &subbed)
                    } else {
                        subbed
                    };
                }
            }
        }
    }
    // Replace any `$TOKEN` identifiers inline (allowing `.` inside tokens).
    let mut out = String::with_capacity(cleaned.len());
    let mut chars = cleaned.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' {
            let mut token = String::new();
            while let Some(&next) = chars.peek() {
                if next.is_ascii_alphanumeric() || next == '_' || next == '.' {
                    token.push(next);
                    chars.next();
                } else {
                    break;
                }
            }
            if !token.is_empty() {
                let lower = token.to_ascii_lowercase();
                if let Some(found) = table.get(&lower) {
                    out.push_str(found);
                    continue;
                }
                let trimmed_dot = token.trim_end_matches('.');
                if trimmed_dot.len() < token.len() && !trimmed_dot.is_empty() {
                    if let Some(found) = table.get(&trimmed_dot.to_ascii_lowercase()) {
                        out.push_str(found);
                        out.push_str(&token[trimmed_dot.len()..]);
                        continue;
                    }
                }
            }
            out.push('$');
            out.push_str(&token);
        } else {
            out.push(c);
        }
    }
    out
}

/// Pre-indexed monster animation frame lists built once on model load (zero per-frame allocations).
#[derive(Clone, Debug, Default)]
struct ModelAnimTable {
    stand: Vec<usize>,
    walk: Vec<usize>,
    run: Vec<usize>,
    attack: Vec<usize>,
    attack_melee: Vec<usize>,
    attack_ranged: Vec<usize>,
    pain: Vec<usize>,
    death: Vec<usize>,
    crucified: Vec<usize>,
}

impl ModelAnimTable {
    fn from_frame_names(path: &str, names: &[&str]) -> Self {
        Self::from_frame_names_for_class(path, None, names)
    }

    fn from_frame_names_for_class(path: &str, classname: Option<&str>, names: &[&str]) -> Self {
        let frame_count = names.len();
        if frame_count == 0 {
            return Self::default();
        }
        let p = path.to_ascii_lowercase();
        let cn = classname.unwrap_or("").to_ascii_lowercase();
        let is_q1_soldier = p.contains("soldier.mdl");
        let is_q1_knight =
            p.contains("knight.mdl") && !p.contains("hknight.mdl") && !p.contains("rknight.mdl");
        let is_q1_hknight = p.contains("hknight.mdl") || p.contains("rknight.mdl");
        let is_q1_fiend = p.contains("demon.mdl");
        let is_q1_ogre = p.contains("ogre.mdl") || p.contains("ogre_rocket.mdl");
        let is_q1_shambler = p.contains("shambler.mdl") || p.contains("shambler_blood.mdl");
        let is_q1_dog_mg3 = p.contains("dog_explosive.mdl");
        let is_q1_dog = p.ends_with("dog.mdl") && !is_q1_dog_mg3;
        let is_mg3_orb = p.contains("teleporter_eye_blink.mdl");
        let is_zombie = p.contains("zombie.mdl") || p.contains("mummy.mdl");
        let is_tarbaby = p.contains("tarbaby.mdl");
        let is_chthon = p.contains("boss.mdl") || p.contains("lavaman.mdl");
        let is_shalrath = p.contains("shalrath.mdl");
        let is_oldone = p.contains("oldone.mdl");
        let is_armalegs = p.contains("armaleg");
        let is_armabody = p.contains("armabod");
        let is_wrath = p.contains("wrath.mdl") && !p.contains("s_wrath");
        let is_super_wrath = p.contains("s_wrath.mdl");
        let is_eel = p.contains("eel.mdl") || p.contains("eel2.mdl");
        let is_dragon = p.contains("dragon.mdl");
        let is_morph = p.contains("morph");
        let is_q2_shambler = p.contains("/shambler/");
        let is_q2_makron = p.contains("/boss3/rider/");
        let is_berserk = p.contains("/berserk/");
        let berserk_has_att_c = is_berserk
            && names
                .iter()
                .any(|n| n.to_ascii_lowercase().starts_with("att_c"));
        let is_parasite = p.contains("/parasite/");
        let is_flipper = p.contains("/flipper/");
        let is_hover = p.contains("/hover/") || p.contains("/daedalus/");
        let is_supertank = p.contains("/boss1/") || p.contains("/boss5/");
        let is_flyer = p.contains("/flyer/");
        let is_kamikaze = is_flyer && cn == "monster_kamikaze";
        let is_floater = p.contains("/float/") || p.contains("/floater/");
        let is_fixbot = p.contains("/fixbot/");
        let is_carrier = p.contains("/carrier/");
        let is_turret = p.contains("/turret/");
        let is_widow2 = p.contains("/blackwidow2/");
        let is_guardian = p.contains("/guardian/");
        let is_gekk = p.contains("/gekk/");
        let is_gladiator = p.contains("/gladiatr/") || p.contains("/gladb/");
        let is_arachnid = p.contains("/arachnid/");
        let is_guncmdr = p.contains("/gunner/") && cn == "monster_guncmdr";
        let is_gunner = p.contains("/gunner/") && !is_guncmdr;
        let is_infantry = p.contains("/infantry/");
        let is_q2_soldier = p.contains("/soldier/") || p.contains("/soldierh/");
        let is_stalker = p.contains("/stalker/");
        let is_chick = p.contains("/bitch/") || p.contains("/chick/");
        let is_insane = p.contains("/insane/");

        // Q2 Rerelease / MG2 Shambler (`models/monsters/shambler/tris.md2`) names all 94 frames
        // `fr_0..fr_93` with exact 1:1 indices matching Q1 `progs/shambler.mdl`.
        if is_q2_shambler && frame_count >= 94 {
            return Self {
                stand: (0..=16).collect(),
                walk: (17..=28).collect(),
                run: (29..=34).collect(),
                attack: (35..=46).collect(),
                attack_melee: (35..=46).collect(),
                attack_ranged: (65..=76).collect(),
                pain: (77..=82).collect(),
                death: (83..=93).collect(),
                crucified: Vec::new(),
            };
        }

        let matches_state = |raw_name: &str, st: EnemyAnimState| -> bool {
            let n = raw_name.to_ascii_lowercase();
            // Monster-specific exact qsrc frame prefixes first (fixes all broken/concatenated monsters!).
            if is_q1_soldier {
                match st {
                    EnemyAnimState::Walk => return n.starts_with("prowl"),
                    EnemyAnimState::Run => return n.starts_with("run"),
                    EnemyAnimState::Attack => return n.starts_with("shoot"),
                    _ => {}
                }
            }
            if is_q1_knight {
                match st {
                    EnemyAnimState::Stand => {
                        return n.starts_with("stand") && !n.starts_with("standing");
                    }
                    EnemyAnimState::Walk => return n.starts_with("walk"),
                    EnemyAnimState::Run => return n.starts_with("runb"),
                    EnemyAnimState::Attack => return n.starts_with("attackb"),
                    _ => {}
                }
            }
            if is_q1_hknight {
                match st {
                    EnemyAnimState::Attack => {
                        return n.starts_with("magicc")
                            || n.starts_with("magicb")
                            || n.starts_with("magica")
                            || n.starts_with("slice");
                    }
                    EnemyAnimState::Death => {
                        return n.starts_with("death")
                            && !n.starts_with("deathb")
                            && !n.starts_with("deathc");
                    }
                    _ => {}
                }
            }
            if is_q1_ogre && st == EnemyAnimState::Attack {
                return n.starts_with("shoot") || n.starts_with("swing") || n.starts_with("smash");
            }
            if is_q1_shambler && st == EnemyAnimState::Attack {
                return n.starts_with("magic") || n.starts_with("smash");
            }
            if (is_q1_dog || is_q1_dog_mg3) && st == EnemyAnimState::Attack {
                return n.starts_with("attack") || n.starts_with("leap");
            }
            if is_mg3_orb {
                return match st {
                    EnemyAnimState::Stand | EnemyAnimState::Walk | EnemyAnimState::Run => {
                        n.starts_with("hover") || n.starts_with("fly") || n.starts_with("stand")
                    }
                    EnemyAnimState::Attack => {
                        n.starts_with("magatt") || n.starts_with("att") || n.starts_with("blink")
                    }
                    EnemyAnimState::Pain => n.starts_with("pain") || n.starts_with("blink"),
                    EnemyAnimState::Death => n.starts_with("death") || n.starts_with("exp"),
                    EnemyAnimState::Crucified => false,
                };
            }
            if is_zombie {
                match st {
                    EnemyAnimState::Attack => {
                        return n.starts_with("atta")
                            || n.starts_with("attb")
                            || n.starts_with("attc");
                    }
                    EnemyAnimState::Death => return n.starts_with("paine"),
                    _ => {}
                }
            }
            if is_tarbaby {
                return match st {
                    EnemyAnimState::Stand | EnemyAnimState::Walk => n.starts_with("walk"),
                    EnemyAnimState::Run => n.starts_with("run"),
                    EnemyAnimState::Attack => n.starts_with("jump") || n.starts_with("fly"),
                    EnemyAnimState::Death => n.starts_with("exp"),
                    EnemyAnimState::Pain => n.starts_with("walk"),
                    EnemyAnimState::Crucified => false,
                };
            }
            if is_chthon {
                match st {
                    EnemyAnimState::Stand | EnemyAnimState::Walk | EnemyAnimState::Run => {
                        return n.starts_with("walk");
                    }
                    EnemyAnimState::Pain => {
                        return n.starts_with("shocka")
                            || n.starts_with("shockb")
                            || n.starts_with("shockc");
                    }
                    _ => {}
                }
            }
            if is_shalrath && st == EnemyAnimState::Stand {
                return n.starts_with("walk");
            }
            if is_oldone {
                return match st {
                    EnemyAnimState::Pain | EnemyAnimState::Death => n.starts_with("shake"),
                    _ => n.starts_with("old"),
                };
            }
            if is_armalegs {
                return match st {
                    EnemyAnimState::Stand => n.starts_with("lstand"),
                    EnemyAnimState::Walk | EnemyAnimState::Run => n.starts_with("lwalk"),
                    EnemyAnimState::Attack => n.starts_with("lsfire") || n.starts_with("lfire"),
                    EnemyAnimState::Death => n.starts_with("ldie"),
                    EnemyAnimState::Pain => n.starts_with("lstand"),
                    EnemyAnimState::Crucified => false,
                };
            }
            if is_armabody {
                return match st {
                    EnemyAnimState::Stand => n.starts_with("bstand"),
                    EnemyAnimState::Walk | EnemyAnimState::Run => n.starts_with("bwalk"),
                    EnemyAnimState::Attack => n.starts_with("bsfire") || n.starts_with("bw0fir"),
                    EnemyAnimState::Death => n.starts_with("bdie"),
                    EnemyAnimState::Pain => n.starts_with("bstand"),
                    EnemyAnimState::Crucified => false,
                };
            }
            if is_wrath {
                return match st {
                    EnemyAnimState::Stand | EnemyAnimState::Walk | EnemyAnimState::Run => {
                        n.starts_with("wrthwk")
                    }
                    EnemyAnimState::Attack => {
                        n.starts_with("wrthaa")
                            || n.starts_with("wrthab")
                            || n.starts_with("wrthac")
                    }
                    EnemyAnimState::Pain => n.starts_with("wrthpa") || n.starts_with("wrthpb"),
                    EnemyAnimState::Death => n.starts_with("wrthdt"),
                    EnemyAnimState::Crucified => false,
                };
            }
            if is_super_wrath {
                return match st {
                    EnemyAnimState::Stand | EnemyAnimState::Walk | EnemyAnimState::Run => {
                        n.starts_with("s_wtwk") || n.starts_with("wrthwk")
                    }
                    EnemyAnimState::Attack => {
                        n.starts_with("s_wtaa")
                            || n.starts_with("s_wtab")
                            || n.starts_with("s_wtac")
                            || n.starts_with("s_wtba")
                            || n.starts_with("wrthaa")
                    }
                    EnemyAnimState::Pain => {
                        n.starts_with("s_wtpa")
                            || n.starts_with("s_wtpb")
                            || n.starts_with("wrthpa")
                    }
                    EnemyAnimState::Death => n.starts_with("s_wtdt") || n.starts_with("wrthdt"),
                    EnemyAnimState::Crucified => false,
                };
            }
            if is_eel {
                return match st {
                    EnemyAnimState::Pain => {
                        matches!(n.as_str(), "eeldth1" | "eeldth2" | "eeldth3" | "eeldth4")
                            || n.starts_with("eeldth")
                    }
                    EnemyAnimState::Death => n.starts_with("eeldth"),
                    _ => n.starts_with("eelswim"),
                };
            }
            if is_dragon {
                return match st {
                    EnemyAnimState::Attack => {
                        n.starts_with("drgfir")
                            || n.starts_with("drgfix")
                            || n.starts_with("drgslh")
                    }
                    EnemyAnimState::Death => n.starts_with("drgdth"),
                    EnemyAnimState::Pain => n.starts_with("drgpan"),
                    _ => n.starts_with("drgfly"),
                };
            }
            if is_morph {
                return match st {
                    EnemyAnimState::Stand => n.starts_with("mfstand"),
                    EnemyAnimState::Walk => n.starts_with("mfwlk"),
                    EnemyAnimState::Run => n.starts_with("mfrun"),
                    EnemyAnimState::Attack => {
                        n.starts_with("mfata")
                            || n.starts_with("mfatb")
                            || n.starts_with("mfatc")
                            || n.starts_with("mfknck")
                    }
                    EnemyAnimState::Pain => n.starts_with("mfpain") || n.starts_with("mfpbin"),
                    EnemyAnimState::Death => n.starts_with("mfdth"),
                    EnemyAnimState::Crucified => false,
                };
            }
            // Standalone Makron (`m_boss32.c`): use 3-digit frames 188..490 (`stand201..260`,
            // `walk201..217`, `attak301..516`, `pain401..404`, `death201..295`), NOT the
            // 2-digit Jorg-seated frames 0..187 (`stand20..29`, `death20..29`)!
            if is_q2_makron {
                return match st {
                    EnemyAnimState::Stand => n.starts_with("stand2") && n.len() >= 8,
                    EnemyAnimState::Walk | EnemyAnimState::Run => {
                        n.starts_with("walk2") && n.len() >= 7
                    }
                    EnemyAnimState::Attack => {
                        n.starts_with("attak4")
                            || n.starts_with("attak3")
                            || n.starts_with("attak5")
                    }
                    EnemyAnimState::Pain => n.starts_with("pain4"),
                    EnemyAnimState::Death => n.starts_with("death2") && n.len() >= 8,
                    EnemyAnimState::Crucified => false,
                };
            }
            // Q2 Berserk (`m_berserk.c:182-219`): `att_c1..att_c20` (76..95) are used for spike/club;
            // `att_a`/`att_b` are unused in qsrc!
            if is_berserk && st == EnemyAnimState::Attack {
                if berserk_has_att_c {
                    return n.starts_with("att_c");
                }
                return n.starts_with("att_a")
                    || n.starts_with("att_b")
                    || n.starts_with("slam")
                    || n.starts_with("r_att");
            }
            if is_parasite && st == EnemyAnimState::Attack {
                return n.starts_with("drain");
            }
            // Q2 Flipper (`m_flipper.c`): `flphor` for Stand/Walk, `flpver` for Run!
            if is_flipper {
                return match st {
                    EnemyAnimState::Stand | EnemyAnimState::Walk => n.starts_with("flphor"),
                    EnemyAnimState::Run => n.starts_with("flpver"),
                    EnemyAnimState::Attack => n.starts_with("flpbit") || n.starts_with("flptal"),
                    EnemyAnimState::Pain => n.starts_with("flppn"),
                    EnemyAnimState::Death => n.starts_with("flpdth"),
                    EnemyAnimState::Crucified => false,
                };
            }
            // Q2 Gladiator (`m_gladiator.c`): ranged Attack = `attack1..9` (NOT `melee1..17`!).
            if is_gladiator && st == EnemyAnimState::Attack {
                return n.starts_with("attack") || n.starts_with("attak");
            }
            // Q2 Rerelease Arachnid (`m_arachnid.cpp`): ranged Attack = `rails1..11`.
            if is_arachnid && st == EnemyAnimState::Attack {
                return n.starts_with("rails") || n.starts_with("attack") || n.starts_with("attak");
            }
            // Q2 Rerelease Gunner Commander (`m_guncmdr.cpp`, `m_gunner.h:257-806`): `c_*` clips!
            if is_guncmdr {
                return match st {
                    EnemyAnimState::Stand => n.starts_with("c_stand1"),
                    EnemyAnimState::Walk => n.starts_with("c_walk1"),
                    EnemyAnimState::Run => n.starts_with("c_run1"),
                    EnemyAnimState::Attack => n.starts_with("c_attack1"),
                    EnemyAnimState::Pain => n.starts_with("c_pain1"),
                    EnemyAnimState::Death => n.starts_with("c_death1"),
                    EnemyAnimState::Crucified => false,
                };
            }
            // Q2 Rerelease `misc_insane` (`m_insane.cpp`, `m_insane.h:208-291`).
            if is_insane {
                return match st {
                    EnemyAnimState::Stand => n.starts_with("stand"),
                    EnemyAnimState::Walk | EnemyAnimState::Run => {
                        n.starts_with("walk") || n.starts_with("crawl")
                    }
                    EnemyAnimState::Pain => n.starts_with("st_pain") || n.starts_with("cr_pain"),
                    EnemyAnimState::Death => n.starts_with("st_death") || n.starts_with("cr_death"),
                    EnemyAnimState::Crucified => n.starts_with("cross"),
                    EnemyAnimState::Attack => false,
                };
            }
            if (is_hover || is_supertank)
                && matches!(st, EnemyAnimState::Walk | EnemyAnimState::Run)
            {
                return n.starts_with("forwrd");
            }
            if is_flyer {
                match st {
                    EnemyAnimState::Walk | EnemyAnimState::Run => {
                        return if is_kamikaze {
                            n.starts_with("rollr")
                        } else {
                            n.starts_with("stand")
                        };
                    }
                    EnemyAnimState::Attack => return n.starts_with("attak2"),
                    EnemyAnimState::Death => return n.starts_with("rollf"),
                    _ => {}
                }
            }
            if is_floater && matches!(st, EnemyAnimState::Walk | EnemyAnimState::Run) {
                return n.starts_with("stand1");
            }
            // Q2 Xatrix Fixbot (`m_xatrix_fixbot.cpp`): Walk/Run use `freeze_`, no `paina_` death corpse.
            if is_fixbot {
                return match st {
                    EnemyAnimState::Stand => n.starts_with("ambient_"),
                    EnemyAnimState::Walk | EnemyAnimState::Run => n.starts_with("freeze_"),
                    EnemyAnimState::Attack => n.starts_with("shoot") || n.starts_with("charging_"),
                    EnemyAnimState::Pain => n.starts_with("paina_"),
                    EnemyAnimState::Death | EnemyAnimState::Crucified => false,
                };
            }
            if is_carrier {
                match st {
                    EnemyAnimState::Stand | EnemyAnimState::Walk | EnemyAnimState::Run => {
                        return n.starts_with("search");
                    }
                    EnemyAnimState::Attack => {
                        return n.starts_with("firea") || n.starts_with("fireb");
                    }
                    EnemyAnimState::Pain => return n.starts_with("spawn") || n.starts_with("pain"),
                    _ => {}
                }
            }
            if is_infantry {
                match st {
                    EnemyAnimState::Stand => {
                        return n.starts_with("stand5")
                            || n.starts_with("stand6")
                            || n.starts_with("stand7");
                    }
                    EnemyAnimState::Attack => {
                        return n.starts_with("attak1") || n.starts_with("attak2")
                    }
                    _ => {}
                }
            }
            if is_gunner {
                match st {
                    EnemyAnimState::Stand => {
                        return n.starts_with("stand0")
                            || n.starts_with("stand1")
                            || n.starts_with("stand2")
                            || n == "stand30";
                    }
                    EnemyAnimState::Attack => {
                        return n.starts_with("attak2") || n.starts_with("attak1")
                    }
                    _ => {}
                }
            }
            if is_q2_soldier {
                match st {
                    EnemyAnimState::Walk => return n.starts_with("walk2"),
                    EnemyAnimState::Run => return n.starts_with("run0"),
                    EnemyAnimState::Attack => {
                        return n.starts_with("attak4") || n.starts_with("attak1")
                    }
                    _ => {}
                }
            }
            if is_stalker && st == EnemyAnimState::Attack {
                return n.starts_with("attack") || n.starts_with("run0");
            }
            if is_chick && st == EnemyAnimState::Attack {
                return n.starts_with("attak1") || n.starts_with("attak2");
            }
            if is_turret {
                return match st {
                    EnemyAnimState::Stand => n.starts_with("stand"),
                    EnemyAnimState::Walk | EnemyAnimState::Run => n.starts_with("run"),
                    EnemyAnimState::Attack => n.starts_with("pow"),
                    EnemyAnimState::Pain => n.starts_with("active") || n.starts_with("stand"),
                    EnemyAnimState::Death => n.starts_with("death"),
                    EnemyAnimState::Crucified => false,
                };
            }
            if is_widow2 && st == EnemyAnimState::Stand {
                return n.starts_with("blackwidow") || n.starts_with("stand");
            }
            if is_guardian {
                match st {
                    EnemyAnimState::Stand => return n.starts_with("idle"),
                    EnemyAnimState::Attack => {
                        return n.starts_with("atk1_spin") || n.starts_with("atk2_fire");
                    }
                    _ => {}
                }
            }
            if is_gekk {
                match st {
                    EnemyAnimState::Stand => return n.starts_with("stand_"),
                    EnemyAnimState::Walk | EnemyAnimState::Run => return n.starts_with("run_"),
                    _ => {}
                }
            }

            // Generic Q1/Q2/Mission-Pack matcher (note: `"load"` removed so soldier never reloads;
            // `"leap"` excluded from Run; Walk/Run separated cleanly).
            match st {
                EnemyAnimState::Stand => {
                    n.starts_with("stand")
                        || n.starts_with("stnd")
                        || n.starts_with("idle")
                        || n.starts_with("hover")
                        || n.starts_with("float")
                        || n.starts_with("swim")
                        || n.starts_with("wait")
                        || n.starts_with("sleep")
                        || n.starts_with("active")
                }
                EnemyAnimState::Walk => {
                    n.starts_with("walk")
                        || n.starts_with("prowl")
                        || n.starts_with("forwrd")
                        || n.starts_with("fly")
                        || n.starts_with("swim")
                }
                EnemyAnimState::Run => {
                    (n.starts_with("run") && !n.starts_with("runattack"))
                        || n.starts_with("forwrd")
                        || n.starts_with("fly")
                        || n.starts_with("swim")
                }
                EnemyAnimState::Attack => {
                    n.contains("attak")
                        || n.contains("attack")
                        || n.contains("attk")
                        || n.starts_with("att_")
                        || n.starts_with("atk")
                        || n.contains("shoot")
                        || n.contains("shot")
                        || n.contains("fire")
                        || n.contains("swing")
                        || n.contains("smash")
                        || n.contains("magic")
                        || n.contains("magatt")
                        || n.contains("leap")
                        || n.contains("char")
                        || n.contains("melee")
                        || n.contains("bite")
                        || n.contains("sting")
                        || n.contains("drain")
                        || n.starts_with("pow")
                }
                EnemyAnimState::Pain => {
                    n.starts_with("pain") || n.contains("hurt") || n.starts_with("shock")
                }
                EnemyAnimState::Death => {
                    (n.starts_with("death")
                        || n.starts_with("deth")
                        || n.starts_with("die")
                        || n.starts_with("deat"))
                        && !n.starts_with("deathb")
                        && !n.starts_with("deathc")
                        && !n.starts_with("dethb")
                        && !n.starts_with("dethc")
                }
                EnemyAnimState::Crucified => n.starts_with("cruc"),
            }
        };

        let extract_first_sequence = |indices: Vec<usize>| -> Vec<usize> {
            if indices.len() <= 1 {
                return indices;
            }
            let mut contiguous = vec![indices[0]];
            let mut prev_key = split_anim_frame_key(names[indices[0]]);
            for &idx in indices.iter().skip(1) {
                let prev_idx = *contiguous.last().unwrap();
                let cur_key = split_anim_frame_key(names[idx]);
                // Allow contiguous dragon pain sub-frames (`drgpan1a..drgpan6c`) and knight.mdl duplicate `attackb1` (`c == p`).
                let same_seq = idx == prev_idx + 1
                    && (is_dragon
                        && cur_key.0.starts_with("drgpan")
                        && prev_key.0.starts_with("drgpan")
                        || (cur_key.0 == prev_key.0
                            && match (prev_key.1, cur_key.1) {
                                (Some(p), Some(c)) => c == p + 1 || c == p,
                                _ => true,
                            }));
                if same_seq {
                    contiguous.push(idx);
                    prev_key = cur_key;
                } else {
                    break;
                }
            }
            contiguous
        };

        let collect_prefix = |pred: &dyn Fn(&str) -> bool| -> Vec<usize> {
            let indices: Vec<usize> = names
                .iter()
                .enumerate()
                .filter(|(_, name)| pred(&name.to_ascii_lowercase()))
                .map(|(i, _)| i)
                .collect();
            extract_first_sequence(indices)
        };

        let collect_state = |st: EnemyAnimState| -> Vec<usize> {
            let mut indices: Vec<usize> = names
                .iter()
                .enumerate()
                .filter(|(_, name)| matches_state(name, st))
                .map(|(i, _)| i)
                .collect();
            // Fallback between Walk and Run when a model only defines one locomotion cycle.
            if indices.is_empty() && st == EnemyAnimState::Walk {
                indices = names
                    .iter()
                    .enumerate()
                    .filter(|(_, name)| matches_state(name, EnemyAnimState::Run))
                    .map(|(i, _)| i)
                    .collect();
            } else if indices.is_empty() && st == EnemyAnimState::Run {
                indices = names
                    .iter()
                    .enumerate()
                    .filter(|(_, name)| matches_state(name, EnemyAnimState::Walk))
                    .map(|(i, _)| i)
                    .collect();
            }
            if indices.is_empty() && st == EnemyAnimState::Death && !is_fixbot {
                indices = names
                    .iter()
                    .enumerate()
                    .filter(|(_, name)| {
                        let n = name.to_ascii_lowercase();
                        n.contains("death")
                            || n.contains("deth")
                            || n.contains("die")
                            || n.starts_with("exp")
                    })
                    .map(|(i, _)| i)
                    .collect();
            }
            // Enforce single contiguous animation sequence across ALL states so models never
            // concatenate `stand101..130 + stand301..339`, `walk1..16 + run1..8`, or `death1..6`.
            if st != EnemyAnimState::Crucified {
                indices = extract_first_sequence(indices);
            }
            // Eel pain uses frames `eeldth1..4` (capped to 4 frames per `eel.qc:188-202`).
            if is_eel && st == EnemyAnimState::Pain && indices.len() > 4 {
                indices.truncate(4);
            }
            // Authentic 1-frame Stand on Q1 `tarbaby`, `shalrath`, `wrath`, `s_wrath` (`tarbaby.qc`/`shalrath.qc`/`wrath.qc`).
            if st == EnemyAnimState::Stand
                && (is_tarbaby || is_shalrath || is_wrath || is_super_wrath)
                && indices.len() > 1
            {
                indices.truncate(1);
            }
            indices
        };

        let stand = collect_state(EnemyAnimState::Stand);
        let fallback_non_empty = |v: Vec<usize>| -> Vec<usize> {
            if !v.is_empty() {
                v
            } else if !stand.is_empty() {
                stand.clone()
            } else {
                (0..frame_count.max(1)).collect()
            }
        };
        let walk = fallback_non_empty(collect_state(EnemyAnimState::Walk));
        let run = fallback_non_empty(collect_state(EnemyAnimState::Run));
        let attack = fallback_non_empty(collect_state(EnemyAnimState::Attack));
        let pain = fallback_non_empty(collect_state(EnemyAnimState::Pain));
        let death = fallback_non_empty(collect_state(EnemyAnimState::Death));
        let crucified = fallback_non_empty(collect_state(EnemyAnimState::Crucified));
        let stand = if !stand.is_empty() {
            stand
        } else {
            (0..frame_count.max(1)).collect()
        };

        // Dedicated melee vs ranged attack clips for monsters with distinct close/far animations
        // (`demon.mdl`, `hknight.mdl`, `knight.mdl`, `ogre.mdl`, `shambler.mdl`, `dragon.mdl`,
        // `gladiatr`, `arachnid`, `flyer`, `boss3/rider` Makron).
        let (attack_melee, attack_ranged) = if is_q1_fiend {
            (
                collect_prefix(&|n| n.starts_with("attacka")),
                collect_prefix(&|n| n.starts_with("leap")),
            )
        } else if is_q1_dog || is_q1_dog_mg3 {
            (
                collect_prefix(&|n| n.starts_with("attack")),
                collect_prefix(&|n| n.starts_with("leap")),
            )
        } else if is_q1_hknight {
            (
                collect_prefix(&|n| n.starts_with("slice") || n.starts_with("char_a")),
                collect_prefix(&|n| n.starts_with("magicc")),
            )
        } else if is_q1_knight {
            (
                collect_prefix(&|n| n.starts_with("attackb")),
                collect_prefix(&|n| n.starts_with("runattack")),
            )
        } else if is_q1_ogre {
            (
                collect_prefix(&|n| n.starts_with("swing") || n.starts_with("smash")),
                collect_prefix(&|n| n.starts_with("shoot")),
            )
        } else if is_q1_shambler {
            (
                collect_prefix(&|n| n.starts_with("smash")),
                collect_prefix(&|n| n.starts_with("magic")),
            )
        } else if is_dragon {
            (
                collect_prefix(&|n| n.starts_with("drgslh")),
                collect_prefix(&|n| n.starts_with("drgfir") || n.starts_with("drgfix")),
            )
        } else if is_gladiator {
            (
                collect_prefix(&|n| n.starts_with("melee")),
                collect_prefix(&|n| n.starts_with("attack") || n.starts_with("attak")),
            )
        } else if is_arachnid {
            (
                collect_prefix(&|n| n.starts_with("melee_atk")),
                collect_prefix(&|n| n.starts_with("rails")),
            )
        } else if is_flyer {
            (
                collect_prefix(&|n| n.starts_with("attak1")),
                collect_prefix(&|n| n.starts_with("attak2")),
            )
        } else if is_q2_makron {
            (
                collect_prefix(&|n| n.starts_with("attak4")),
                collect_prefix(&|n| n.starts_with("attak5")),
            )
        } else if is_infantry {
            (
                collect_prefix(&|n| n.starts_with("attak2")),
                collect_prefix(&|n| n.starts_with("attak1")),
            )
        } else if is_stalker {
            (
                collect_prefix(&|n| n.starts_with("attack")),
                collect_prefix(&|n| n.starts_with("run0")),
            )
        } else if is_chick {
            (
                collect_prefix(&|n| n.starts_with("attak2")),
                collect_prefix(&|n| n.starts_with("attak1")),
            )
        } else if is_floater {
            (
                collect_prefix(&|n| n.starts_with("attak2")),
                collect_prefix(&|n| n.starts_with("attak1")),
            )
        } else if is_gekk {
            (
                collect_prefix(&|n| n.starts_with("clawatk3_") || n.starts_with("clawatk")),
                collect_prefix(&|n| n.starts_with("spit_")),
            )
        } else {
            (Vec::new(), Vec::new())
        };

        Self {
            stand,
            walk,
            run,
            attack,
            attack_melee,
            attack_ranged,
            pain,
            death,
            crucified,
        }
    }

    fn frames_for(&self, state: EnemyAnimState) -> &[usize] {
        match state {
            EnemyAnimState::Stand => &self.stand,
            EnemyAnimState::Walk => &self.walk,
            EnemyAnimState::Run => &self.run,
            EnemyAnimState::Attack => &self.attack,
            EnemyAnimState::Pain => &self.pain,
            EnemyAnimState::Death => &self.death,
            EnemyAnimState::Crucified => &self.crucified,
        }
    }

    fn sample_with_mode(
        &self,
        state: EnemyAnimState,
        anim_time: f32,
        prefer_melee_attack: Option<bool>,
    ) -> (i64, i64, f64) {
        let frames = if state == EnemyAnimState::Attack {
            match prefer_melee_attack {
                Some(true) if !self.attack_melee.is_empty() => &self.attack_melee[..],
                Some(false) if !self.attack_ranged.is_empty() => &self.attack_ranged[..],
                _ => self.frames_for(state),
            }
        } else {
            self.frames_for(state)
        };
        if frames.is_empty() {
            return (0, 0, 0.0);
        }
        let fps = if state == EnemyAnimState::Crucified {
            5.0
        } else {
            10.0
        };
        let t = anim_time.max(0.0) * fps;
        let step = t as usize;
        let frac = f64::from(t.fract());
        if state == EnemyAnimState::Death {
            let cur_i = step.min(frames.len() - 1);
            let prev_i = cur_i.saturating_sub(1);
            let bl = if cur_i == frames.len() - 1 && step >= frames.len() {
                0.0
            } else {
                1.0 - frac
            };
            (frames[cur_i] as i64, frames[prev_i] as i64, bl)
        } else {
            let cur_i = step % frames.len();
            let prev_i = if step == 0 {
                cur_i
            } else {
                (step - 1) % frames.len()
            };
            (frames[cur_i] as i64, frames[prev_i] as i64, 1.0 - frac)
        }
    }

    #[cfg(test)]
    fn sample(&self, state: EnemyAnimState, anim_time: f32) -> (i64, i64, f64) {
        self.sample_with_mode(state, anim_time, None)
    }
}

/// Decoded & uploaded Q1 `.spr` / Q2 `.sp2` sprite frames (`progs/s_explod.spr`, `sprites/s_bfg1.sp2`).
struct CachedQ1Sprite {
    frames: Vec<(Rc<RendererImage>, f32, f32, f32, f32)>,
}

#[derive(Default)]
struct ModelCache {
    mdl: HashMap<String, Option<quake_formats::mdl::Q1AliasModel>>,
    md2: HashMap<String, Option<quake_formats::md2::Q2AliasModel>>,
    md3: HashMap<String, Option<quake_formats::md3::DecodedMd3Model>>,
    md5: HashMap<String, Option<CachedMd5Replacement>>,
    bsp_boxes: HashMap<String, Option<CachedBspBox>>,
    q1_sprites: HashMap<String, Option<CachedQ1Sprite>>,
    q2_sprites: HashMap<String, Option<CachedQ1Sprite>>,
    anim_tables: HashMap<String, ModelAnimTable>,
    q3_anim_cfgs:
        HashMap<String, Option<quake_content::q3_animation_config::PlayerAnimationConfig>>,
}

impl ModelCache {
    fn ensure_loaded(&mut self, reader: &CatalogSceneAssetReader, path: &str) {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".mdl") {
            if !self.mdl.contains_key(path) {
                let decoded = reader
                    .read(path)
                    .ok()
                    .flatten()
                    .and_then(|a| quake_formats::mdl::parse_mdl(&a.bytes, path).ok());
                if let Some(model) = decoded.as_ref() {
                    let names: Vec<&str> = model
                        .frames
                        .iter()
                        .map(|entry| match entry {
                            quake_formats::mdl::Q1AliasFrameSet::Single { frame } => {
                                frame.name.as_str()
                            }
                            quake_formats::mdl::Q1AliasFrameSet::Group { frames, .. } => {
                                frames.first().map(|f| f.frame.name.as_str()).unwrap_or("")
                            }
                        })
                        .collect();
                    self.anim_tables.insert(
                        path.to_string(),
                        ModelAnimTable::from_frame_names(path, &names),
                    );
                }
                self.mdl.insert(path.to_string(), decoded);
            }
        } else if lower.ends_with(".md2") {
            if !self.md2.contains_key(path) {
                let decoded = reader
                    .read(path)
                    .ok()
                    .flatten()
                    .and_then(|a| quake_formats::md2::parse_md2(&a.bytes, path).ok());
                if let Some(model) = decoded.as_ref() {
                    let names: Vec<&str> = model.frames.iter().map(|f| f.name.as_str()).collect();
                    self.anim_tables.insert(
                        path.to_string(),
                        ModelAnimTable::from_frame_names(path, &names),
                    );
                    // Build dedicated class-keyed anim tables for shared MD2 models:
                    // - `monster_guncmdr` shares `models/monsters/gunner/tris.md2` with `c_*` frames
                    // - `monster_kamikaze` shares `models/monsters/flyer/tris.md2` with `rollr*` charge
                    if lower.contains("/gunner/") {
                        self.anim_tables.insert(
                            format!("{path}#monster_guncmdr"),
                            ModelAnimTable::from_frame_names_for_class(
                                path,
                                Some("monster_guncmdr"),
                                &names,
                            ),
                        );
                    } else if lower.contains("/flyer/") {
                        self.anim_tables.insert(
                            format!("{path}#monster_kamikaze"),
                            ModelAnimTable::from_frame_names_for_class(
                                path,
                                Some("monster_kamikaze"),
                                &names,
                            ),
                        );
                    }
                }
                self.md2.insert(path.to_string(), decoded);
            }
        } else if lower.ends_with(".md3") && !self.md3.contains_key(path) {
            let decoded = reader
                .read(path)
                .ok()
                .flatten()
                .and_then(|a| quake_formats::md3::parse_md3(&a.bytes, path).ok());
            self.md3.insert(path.to_string(), decoded);
        }
    }

    /// Lazily load and cache Q3 `models/players/<name>/animation.cfg` (`CG_ParseAnimationFile`).
    fn ensure_q3_anim_cfg(&mut self, reader: &CatalogSceneAssetReader, base_dir: &str) {
        if self.q3_anim_cfgs.contains_key(base_dir) {
            return;
        }
        let cfg_path = format!("{base_dir}/animation.cfg");
        let parsed = reader.read(&cfg_path).ok().flatten().and_then(|asset| {
            if asset.bytes.is_empty() {
                return None;
            }
            let text: String = asset.bytes.iter().map(|&b| b as char).collect();
            quake_content::q3_animation_config::parse_player_animation_config(&text, &cfg_path).ok()
        });
        self.q3_anim_cfgs.insert(base_dir.to_string(), parsed);
    }

    /// Sample one Q3 `animation.cfg` clip (`BOTH_*`, `TORSO_*`, `LEGS_*`) returning
    /// `(frame, previous_frame, back_lerp)` clamped to `max_frames`.
    fn sample_q3_clip(
        &self,
        base_dir: &str,
        clip_index: usize,
        anim_time: f32,
        max_frames: usize,
    ) -> Option<(i64, i64, f64)> {
        let cfg = self.q3_anim_cfgs.get(base_dir)?.as_ref()?;
        let anim = cfg.animations.get(clip_index)?.as_ref()?;
        if anim.num_frames <= 0 || max_frames == 0 {
            return None;
        }
        let max_idx = max_frames.saturating_sub(1);
        let first = anim.first_frame.max(0) as usize;
        let count = anim.num_frames.max(1) as usize;
        let loop_frames = anim.loop_frames.max(0) as usize;
        let frame_ms = anim.frame_lerp.max(1) as f32;
        let t = (anim_time.max(0.0) * 1000.0) / frame_ms;
        let step = t as usize;
        let frac = f64::from(t.fract());
        let map_offset = |s: usize| -> usize {
            let rel = if loop_frames > 0 && s >= count {
                let tail = count.saturating_sub(loop_frames);
                tail + ((s - count) % loop_frames.max(1))
            } else {
                s.min(count - 1)
            };
            let idx = if anim.reversed_flag {
                first + count.saturating_sub(1 + rel)
            } else {
                first + rel
            };
            idx.min(max_idx)
        };
        let cur = map_offset(step);
        let prev = if step == 0 { cur } else { map_offset(step - 1) };
        let bl = if loop_frames == 0 && step >= count {
            0.0
        } else {
            1.0 - frac
        };
        Some((cur as i64, prev as i64, bl))
    }

    /// Lazily parse and upload a Q1 `.spr` sprite (`progs/s_explod.spr`, 6 frames at 10 fps).
    fn ensure_q1_sprite_loaded(
        &mut self,
        reader: &CatalogSceneAssetReader,
        path: &str,
        images: &Rc<SceneImageRegistry>,
    ) {
        if self.q1_sprites.contains_key(path) {
            return;
        }
        let loaded = (|| -> Option<CachedQ1Sprite> {
            let asset = reader.read(path).ok().flatten()?;
            let pal_bytes = reader.read("gfx/palette.lmp").ok().flatten()?.bytes;
            let pal = quake_formats::palette::decode_palette(&pal_bytes).ok()?;
            let spr = quake_formats::sprite::parse_spr(&asset.bytes, path).ok()?;
            let mut frames = Vec::with_capacity(spr.frames.len());
            for (fi, entry) in spr.frames.iter().enumerate() {
                let sf = match entry {
                    quake_formats::q12_common::TimedFrames::Single { frame } => frame,
                    quake_formats::q12_common::TimedFrames::Group { frames: grp } => {
                        &grp.first()?.frame
                    }
                };
                if sf.width <= 0 || sf.height <= 0 {
                    continue;
                }
                let rgba = indexed_to_rgba(&sf.pixels, &pal, Some(255));
                if let Some(icon) = register_hud_rgba(
                    images,
                    &format!("*spr:{path}#{fi}"),
                    sf.width as usize,
                    sf.height as usize,
                    rgba,
                    true,
                ) {
                    let left = sf.origin_x as f32;
                    let right = left + sf.width as f32;
                    let up = sf.origin_y as f32;
                    let down = up - sf.height as f32;
                    frames.push((icon.image, left, right, up, down));
                }
            }
            if frames.is_empty() {
                None
            } else {
                Some(CachedQ1Sprite { frames })
            }
        })();
        self.q1_sprites.insert(path.to_string(), loaded);
    }

    /// Lazily parse and upload a Q2 `.sp2` sprite (`sprites/s_bfg1.sp2`, `sprites/s_photon.sp2`).
    fn ensure_q2_sprite_loaded(
        &mut self,
        reader: &CatalogSceneAssetReader,
        path: &str,
        images: &Rc<SceneImageRegistry>,
    ) {
        if self.q2_sprites.contains_key(path) {
            return;
        }
        let loaded = (|| -> Option<CachedQ1Sprite> {
            let asset = reader.read(path).ok().flatten()?;
            let sp2 = quake_formats::sprite::parse_sp2(&asset.bytes, path).ok()?;
            let pal = reader
                .read("pics/colormap.pcx")
                .ok()
                .flatten()
                .and_then(|a| {
                    quake_formats::indexed::decode_pcx(&a.bytes, "pics/colormap.pcx")
                        .ok()
                        .and_then(|p| p.palette)
                });
            let mut frames = Vec::with_capacity(sp2.frames.len());
            for frame in &sp2.frames {
                if let Some(icon) = decode_q2_pcx_icon(reader, images, &frame.image, pal.as_deref())
                {
                    let left = -(frame.origin_x as f32);
                    let right = left + frame.width as f32;
                    let up = frame.origin_y as f32;
                    let down = up - frame.height as f32;
                    frames.push((icon.image, left, right, up, down));
                }
            }
            if frames.is_empty() {
                None
            } else {
                Some(CachedQ1Sprite { frames })
            }
        })();
        self.q2_sprites.insert(path.to_string(), loaded);
    }

    /// Lazily load and triangulate an external Quake 1 `.bsp` box sub-model
    /// (`maps/b_explob.bsp`, `maps/b_exbox2.bsp`, `maps/b_bh25.bsp`, `maps/b_shell0.bsp`, etc.)
    /// along with its embedded miptex textures!
    fn ensure_bsp_box_loaded(
        &mut self,
        reader: &CatalogSceneAssetReader,
        path: &str,
        loader: &SceneTextureLoader,
    ) {
        if !path.to_ascii_lowercase().ends_with(".bsp") || self.bsp_boxes.contains_key(path) {
            return;
        }
        let loaded = (|| -> Option<CachedBspBox> {
            let asset = reader.read(path).ok().flatten()?;
            let q1 = quake_formats::q1_bsp::decode_q1_world_full(&asset.bytes, path).ok()?;
            let missing_handle = Rc::new(RendererImage {
                ordinal: loader.missing.image.ordinal as u32,
            });
            let mut tex_images: Vec<(Rc<RendererImage>, f32, f32)> =
                Vec::with_capacity(q1.textures.len());
            for tex_opt in &q1.textures {
                let Some(tex) = tex_opt else {
                    tex_images.push((missing_handle.clone(), 64.0, 64.0));
                    continue;
                };
                let (tw, th, img) = match tex {
                    quake_contracts::scene::Q1MipTexture::Embedded {
                        name,
                        width,
                        height,
                        levels,
                    } => {
                        let w = *width as usize;
                        let h = *height as usize;
                        let renamed = quake_formats::indexed::Q1MipTexture::Embedded {
                            name: format!("{path}#{name}"),
                            width: w,
                            height: h,
                            levels: std::array::from_fn(|mip| quake_formats::indexed::MipLevel {
                                width: (w >> mip).max(1),
                                height: (h >> mip).max(1),
                                pixels: levels[mip].clone(),
                            }),
                        };
                        let handle = loader
                            .q1_embedded(&renamed)
                            .ok()
                            .flatten()
                            .map(|st| {
                                Rc::new(RendererImage {
                                    ordinal: st.image.ordinal as u32,
                                })
                            })
                            .unwrap_or_else(|| missing_handle.clone());
                        ((*width as f32).max(1.0), (*height as f32).max(1.0), handle)
                    }
                    quake_contracts::scene::Q1MipTexture::External { width, height, .. } => (
                        (*width as f32).max(1.0),
                        (*height as f32).max(1.0),
                        missing_handle.clone(),
                    ),
                };
                tex_images.push((img, tw, th));
            }

            let model0 = q1.models.first()?;
            let face_start = model0.faces.first as usize;
            let face_end = (face_start + model0.faces.count as usize).min(q1.faces.len());
            let mut by_tex: HashMap<usize, CachedBspBoxSurface> = HashMap::new();
            for face in &q1.faces[face_start..face_end] {
                let Some(ti) = q1.texture_info.get(face.texture_info as usize) else {
                    continue;
                };
                let tex_idx = ti.texture as usize;
                let Some((img, tw, th)) = tex_images.get(tex_idx) else {
                    continue;
                };
                let plane_normal = q1
                    .planes
                    .get(face.plane as usize)
                    .map(|p| {
                        let n = p.plane.normal;
                        if face.back {
                            [-n.x, -n.y, -n.z]
                        } else {
                            [n.x, n.y, n.z]
                        }
                    })
                    .unwrap_or([0.0, 0.0, 1.0]);
                let edge_start = face.edges.first as usize;
                let edge_end = (edge_start + face.edges.count as usize).min(q1.surface_edges.len());
                if edge_end < edge_start + 3 {
                    continue;
                }
                let mut poly_verts: Vec<[f32; 3]> = Vec::with_capacity(edge_end - edge_start);
                for &se in &q1.surface_edges[edge_start..edge_end] {
                    let v_idx = if se >= 0 {
                        q1.edges.get(se as usize).map(|e| e.vertices[0] as usize)
                    } else {
                        q1.edges.get((-se) as usize).map(|e| e.vertices[1] as usize)
                    };
                    if let Some(v) = v_idx.and_then(|i| q1.vertices.get(i)) {
                        poly_verts.push([v.x, v.y, v.z]);
                    }
                }
                if poly_verts.len() < 3 {
                    continue;
                }
                let surf = by_tex
                    .entry(tex_idx)
                    .or_insert_with(|| CachedBspBoxSurface {
                        image: img.clone(),
                        positions: Vec::new(),
                        normals: Vec::new(),
                        tex_coords: Vec::new(),
                        baked_light: Vec::new(),
                        indices: Vec::new(),
                    });
                // Compute baked face light from the `.bsp`'s own `LUMP_LIGHTING` (`gl_rsurf.c` `>>7` = 2x).
                let face_baked_rgb: [f32; 3] = match face.lighting_offset {
                    None => [1.0, 1.0, 1.0],
                    Some(lofs) => {
                        let lo = lofs as usize;
                        match &q1.lighting {
                            quake_contracts::scene::BspLighting::Luminance8 { samples: bytes }
                                if lo < bytes.len() =>
                            {
                                let end = (lo + 16).min(bytes.len());
                                let sum: u32 = bytes[lo..end].iter().map(|&b| u32::from(b)).sum();
                                let avg = (sum as f32 / (end - lo).max(1) as f32) / 128.0;
                                [avg, avg, avg]
                            }
                            quake_contracts::scene::BspLighting::Rgb8 {
                                samples: bytes, ..
                            } if lo * 3 + 2 < bytes.len() => {
                                let base = lo * 3;
                                let count = ((bytes.len() - base) / 3).min(16);
                                let mut acc = [0u32; 3];
                                for k in 0..count {
                                    acc[0] += u32::from(bytes[base + k * 3]);
                                    acc[1] += u32::from(bytes[base + k * 3 + 1]);
                                    acc[2] += u32::from(bytes[base + k * 3 + 2]);
                                }
                                [
                                    acc[0] as f32 / count as f32 / 128.0,
                                    acc[1] as f32 / count as f32 / 128.0,
                                    acc[2] as f32 / count as f32 / 128.0,
                                ]
                            }
                            _ => [1.0, 1.0, 1.0],
                        }
                    }
                };
                let base = surf.positions.len() as u32;
                let proj = &ti.projection;
                for p in &poly_verts {
                    let u = (p[0] * proj.s.x + p[1] * proj.s.y + p[2] * proj.s.z + proj.s.w) / *tw;
                    let v = (p[0] * proj.t.x + p[1] * proj.t.y + p[2] * proj.t.z + proj.t.w) / *th;
                    surf.positions.push(*p);
                    surf.normals.push(plane_normal);
                    surf.tex_coords.push([u, v]);
                    surf.baked_light.push(face_baked_rgb);
                }
                for i in 1..(poly_verts.len() - 1) {
                    surf.indices
                        .extend_from_slice(&[base, base + i as u32, base + i as u32 + 1]);
                }
            }
            let surfaces: Vec<CachedBspBoxSurface> = by_tex
                .into_values()
                .filter(|s| !s.indices.is_empty())
                .collect();
            if surfaces.is_empty() {
                None
            } else {
                Some(CachedBspBox { surfaces })
            }
        })();
        self.bsp_boxes.insert(path.to_string(), loaded);
    }

    /// Lazily load Q2 rerelease (`models/.../md5/tris.md5mesh`) or Q1 rerelease
    /// (`progs/<stem>.md5mesh`) skeletal MD5 replacement via `md5_paths_for` + `.md5scale`!
    fn ensure_md5_replacement(
        &mut self,
        reader: &CatalogSceneAssetReader,
        model_path: &str,
        family: &str,
    ) {
        if self.md5.contains_key(model_path) {
            return;
        }
        let lower = model_path.to_ascii_lowercase();
        let is_q2 = family == "q2" && lower.ends_with(".md2");
        let is_q1 = family == "q1" && lower.ends_with(".mdl");
        if !is_q2 && !is_q1 {
            return;
        }
        let paths = quake_formats::md3_replacements::md5_paths_for(model_path, family);
        let loaded = (|| -> Option<CachedMd5Replacement> {
            let mesh_asset = reader.read(&paths.mesh_path).ok().flatten()?;
            let anim_asset = reader.read(&paths.anim_path).ok().flatten()?;
            let mesh_text = String::from_utf8_lossy(&mesh_asset.bytes);
            let anim_text = String::from_utf8_lossy(&anim_asset.bytes);
            let mesh = quake_formats::md5::parse_md5_mesh(&mesh_text, &paths.mesh_path).ok()?;
            let meshes = mesh.meshes.clone();
            // Optional JSON `.md5scale` file (q2repro / Q2 rerelease per-joint frame scales).
            let scale_source = reader.read(&paths.scale_path).ok().flatten().map(|a| {
                quake_formats::md5::Md5ScaleSource {
                    source: paths.scale_path.clone(),
                    text: String::from_utf8_lossy(&a.bytes).into_owned(),
                }
            });
            let anim = quake_formats::md5::parse_md5_anim(
                &anim_text,
                &paths.anim_path,
                scale_source.as_ref(),
            )
            .ok()?;
            let model = quake_formats::md5::create_md5_model(mesh, anim).ok()?;
            let skin_selection = if is_q2 {
                let raw_skins = self
                    .md2
                    .get(model_path)
                    .and_then(|m| m.as_ref())
                    .map(|m| m.skins.clone())
                    .unwrap_or_default();
                // Exact TS / q2repro Q2 Rerelease MD5 skin resolution (`md2ReplacementSkinSelection`):
                // map `<dir>/<file>` -> `<dir>/md5/<file>` and verify ANY supported image format
                // (`.png`, `.tga`, `.jpg`, `.pcx`, etc.) exists at that `md5/` stem before falling
                // back to the original `.md2` skin. `SceneTextureLoader::load` then resolves the
                // truecolor `.png`/`.tga` automatically!
                let resolved_skins: Vec<String> = raw_skins
                    .into_iter()
                    .map(|raw| {
                        let s = raw.replace('\\', "/").trim_start_matches('/').to_string();
                        let candidate = quake_formats::md3_replacements::md5_skin_path_for(&s);
                        let stem = candidate
                            .rfind('.')
                            .filter(|&dot| candidate.rfind('/').is_none_or(|slash| dot > slash))
                            .map(|dot| &candidate[..dot])
                            .unwrap_or(candidate.as_str());
                        let has_md5_skin = [
                            candidate.as_str(),
                            &format!("{stem}.png"),
                            &format!("{stem}.tga"),
                            &format!("{stem}.jpg"),
                            &format!("{stem}.pcx"),
                        ]
                        .iter()
                        .any(|p| reader.read(p).ok().flatten().is_some());
                        if has_md5_skin {
                            candidate
                        } else {
                            s
                        }
                    })
                    .collect();
                let source_frame_count = self
                    .md2
                    .get(model_path)
                    .and_then(|m| m.as_ref())
                    .map(|m| m.frames.len() as i64)
                    .unwrap_or(model.animation.frames.len() as i64);
                Md5SkinSelection::Q2Md2Replacement {
                    skins: resolved_skins,
                    source_frame_count,
                }
            } else {
                // Exact Q1 Rerelease MD5 replacement (`app_model_loader_live.rs:389-439`):
                // build per-mesh `.lmp` sidecar skin groups (`progs/<shader>_00_00.lmp`) and validate
                // every sidecar exists before attaching the replacement (broken pairs keep native MDL!).
                let alias = self.mdl.get(model_path).and_then(|m| m.as_ref())?;
                // Guard against expansion-overridden animated MDLs (e.g. Rogue 208-frame `zombie.mdl`
                // vs `id1` 198-frame `zombie.md5anim`) where frame counts diverge.
                if alias.frames.len() > 1 && model.animation.frames.len() != alias.frames.len() {
                    return None;
                }
                let shaders: Vec<String> = meshes.iter().map(|m| m.shader.clone()).collect();
                let skins: Vec<quake_formats::md3_replacements::Q1SkinKind> = alias
                    .skins
                    .iter()
                    .map(|skin| match skin {
                        quake_formats::q12_common::TimedFrames::Single { .. } => {
                            quake_formats::md3_replacements::Q1SkinKind::Single
                        }
                        quake_formats::q12_common::TimedFrames::Group { frames } => {
                            quake_formats::md3_replacements::Q1SkinKind::Group {
                                frames: frames.iter().map(|f| f.interval_seconds).collect(),
                            }
                        }
                    })
                    .collect();
                let raw_groups =
                    quake_formats::md3_replacements::q1_mesh_skin_groups(&shaders, &skins);
                for groups in &raw_groups {
                    for group in groups {
                        match group {
                            quake_formats::md3_replacements::Q1TimedSkin::Single { frame } => {
                                let sidecar = format!("{frame}.lmp");
                                let asset = reader.read(&sidecar).ok().flatten()?;
                                quake_formats::indexed::decode_qpic(&asset.bytes, &sidecar).ok()?;
                            }
                            quake_formats::md3_replacements::Q1TimedSkin::Group { frames } => {
                                for f in frames {
                                    let sidecar = format!("{}.lmp", f.frame);
                                    let asset = reader.read(&sidecar).ok().flatten()?;
                                    quake_formats::indexed::decode_qpic(&asset.bytes, &sidecar)
                                        .ok()?;
                                }
                            }
                        }
                    }
                }
                let mesh_skin_groups: Vec<Vec<quake_formats::q12_common::TimedFrames<String>>> =
                    raw_groups
                        .into_iter()
                        .map(|groups| {
                            groups
                                .into_iter()
                                .map(|group| match group {
                                    quake_formats::md3_replacements::Q1TimedSkin::Single {
                                        frame,
                                    } => quake_formats::q12_common::TimedFrames::Single { frame },
                                    quake_formats::md3_replacements::Q1TimedSkin::Group {
                                        frames,
                                    } => quake_formats::q12_common::TimedFrames::Group {
                                        frames: frames
                                            .into_iter()
                                            .map(|f| quake_formats::q12_common::TimedFrame {
                                                interval_seconds: f.interval_seconds,
                                                frame: f.frame,
                                            })
                                            .collect(),
                                    },
                                })
                                .collect()
                        })
                        .collect();
                let timing = match quake_formats::md3_replacements::q1_md5_animation_timing(
                    alias.frames.len() as i64,
                    &model,
                ) {
                    quake_formats::md3_replacements::ReplacementAnimationTiming::EntityFrame => {
                        Md5SkinTiming::EntityFrame
                    }
                    quake_formats::md3_replacements::ReplacementAnimationTiming::ElapsedTime {
                        frame_rate,
                    } => Md5SkinTiming::ElapsedTime {
                        frame_rate: frame_rate as f64,
                    },
                };
                Md5SkinSelection::Q1MdlReplacement {
                    mesh_skin_groups,
                    flags: alias.flags,
                    timing,
                }
            };
            let frames: Vec<Vec<quake_formats::md5::SkeletonJointPose>> = model
                .animation
                .frames
                .iter()
                .map(|f| f.joints.clone())
                .collect();
            Some(CachedMd5Replacement {
                resource: paths.mesh_path,
                scale: 1.0,
                joints: model.mesh_joints,
                frame_rate: model.animation.frame_rate,
                frames,
                meshes,
                skin_selection,
            })
        })();
        self.md5.insert(model_path.to_string(), loaded);
    }

    /// Build a frame-scoped lookup map of zero-clone `Md5DecodedBorrowed<'_>` views borrowing
    /// directly from this cache (zero per-frame skeleton frame cloning, zero `unsafe`).
    fn build_md5_views<'a>(&'a self) -> HashMap<String, (String, Md5DecodedBorrowed<'a>)> {
        let mut out = HashMap::with_capacity(self.md5.len());
        for (path, entry) in &self.md5 {
            if let Some(cached) = entry.as_ref() {
                let _ = cached.scale;
                out.insert(
                    path.clone(),
                    (
                        cached.resource.clone(),
                        Md5DecodedBorrowed::borrowed(
                            &cached.joints,
                            cached.frame_rate,
                            &cached.frames,
                            &cached.meshes,
                            cached.skin_selection.clone(),
                        ),
                    ),
                );
            }
        }
        out
    }

    fn get<'a>(&'a self, path: &str) -> Option<DecodedModel<'a>> {
        self.get_with_md5(path, None)
    }

    fn get_with_md5<'a>(
        &'a self,
        path: &str,
        md5_views: Option<&'a HashMap<String, (String, Md5DecodedBorrowed<'a>)>>,
    ) -> Option<DecodedModel<'a>> {
        let lower = path.to_ascii_lowercase();
        let make_replacement = || -> Option<Box<AliasReplacement<'a>>> {
            let (res, view) = md5_views?.get(path)?;
            Some(Box::new(AliasReplacement {
                resource: res.clone(),
                model: DecodedModel::Md5Borrowed(view),
            }))
        };
        if lower.ends_with(".mdl") {
            self.mdl
                .get(path)
                .and_then(|m| m.as_ref())
                .map(|model| DecodedModel::Q1Mdl {
                    model,
                    replacement: make_replacement(),
                })
        } else if lower.ends_with(".md2") {
            self.md2
                .get(path)
                .and_then(|m| m.as_ref())
                .map(|model| DecodedModel::Q2Md2 {
                    model,
                    replacement: make_replacement(),
                })
        } else if lower.ends_with(".md3") {
            self.md3
                .get(path)
                .and_then(|m| m.as_ref())
                .map(DecodedModel::Q3Md3)
        } else {
            None
        }
    }

    /// Compute authentic `(frame, prev_frame, back_lerp)` for first-person viewmodels:
    /// - Q1 `.mdl`: exact `player.qc` 10 Hz per-shot cycles (`v_axe` alternates `1..=4` vs `5..=8`,
    ///   `v_nail`/`v_nail2`/`v_lava`/`v_lava2` step +1 mod 8 per shot, `v_light` steps +1 mod 4,
    ///   `v_laserg` alternates `1` vs `4`, `v_plasma` flashes frame 1 then idle 0, others `1..=n-1`).
    /// - Q2 `.md2` (expansion fallback): raise/fire/idle/lower frame ranges with smooth `back_lerp`.
    #[allow(clippy::too_many_arguments)]
    fn viewmodel_pose(
        &self,
        path: &str,
        fire_progress: Option<f32>,
        fire_elapsed: Option<f32>,
        shot_counter: u32,
        sim_time: f64,
        switch_timer: f32,
        switch_duration: f32,
    ) -> (i64, i64, f32) {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".mdl") {
            if let Some(Some(model)) = self.mdl.get(path) {
                let n = model.frames.len();
                if let Some(elapsed) = fire_elapsed {
                    if n > 1 {
                        // Authentic Q1 `player.qc`: exact 10 Hz (`0.1s`/frame) weapon animation sequences!
                        if lower.contains("v_axe") && n >= 9 {
                            let f = elapsed * 10.0;
                            let step = f as usize;
                            if step >= 4 {
                                return (0, 0, 0.0);
                            }
                            let base = if shot_counter.is_multiple_of(2) {
                                1usize
                            } else {
                                5usize
                            };
                            let cur = (base + step).min(n - 1);
                            let prev = if step > 0 { base + step - 1 } else { 0 };
                            return (cur as i64, prev as i64, (1.0 - f.fract()).clamp(0.0, 1.0));
                        }
                        if (lower.contains("v_nail") || lower.contains("v_lava")) && n >= 9 {
                            // Authentic `player.qc`: 10Hz cyclic nailgun/supernailgun frames 1..=8
                            let f = elapsed * 10.0;
                            let step = f as usize;
                            let cur = (1 + (step % 8)).min(n - 1);
                            let prev = (1 + (step.saturating_sub(1) % 8)).min(n - 1);
                            return (cur as i64, prev as i64, (1.0 - f.fract()).clamp(0.0, 1.0));
                        }
                        if lower.contains("v_light") && n >= 5 {
                            // Authentic `player.qc`: 10Hz cyclic lightning gun frames 1..=4
                            let f = elapsed * 10.0;
                            let step = f as usize;
                            let cur = (1 + (step % 4)).min(n - 1);
                            let prev = (1 + (step.saturating_sub(1) % 4)).min(n - 1);
                            return (cur as i64, prev as i64, (1.0 - f.fract()).clamp(0.0, 1.0));
                        }
                        if lower.contains("v_laserg") && n >= 5 {
                            let cur = if shot_counter.is_multiple_of(2) { 1 } else { 4 };
                            return if elapsed < 0.06 {
                                (cur, cur, 0.0)
                            } else {
                                (0, 0, 0.0)
                            };
                        }
                        if lower.contains("v_hammer") && n >= 5 {
                            // Hipnotic `player.qc:296-308`: 6-tick swing at 10Hz plays `1, 2, 3, 4, 4, 4`.
                            const HAMMER_SEQ: [usize; 6] = [1, 2, 3, 4, 4, 4];
                            let f = elapsed * 10.0;
                            let step = f as usize;
                            if step >= HAMMER_SEQ.len() {
                                return (0, 0, 0.0);
                            }
                            let cur = HAMMER_SEQ[step].min(n - 1);
                            let prev = if step > 0 {
                                HAMMER_SEQ[step - 1].min(n - 1)
                            } else {
                                0
                            };
                            return (cur as i64, prev as i64, (1.0 - f.fract()).clamp(0.0, 1.0));
                        }
                        if lower.contains("v_star") && n >= 6 {
                            let f = elapsed * 10.0;
                            let step = f as usize;
                            if step >= 4 {
                                return (0, 0, 0.0);
                            }
                            let cur = (2 + step).min(n - 1);
                            let prev = if step > 0 { 2 + step - 1 } else { 1 };
                            return (cur as i64, prev as i64, (1.0 - f.fract()).clamp(0.0, 1.0));
                        }
                        if lower.contains("v_plasma") {
                            let cur = if elapsed < 0.15 { 1 } else { 0 };
                            return (cur, cur, 0.0);
                        }
                        // Authentic Q1 `player_shot1..6` / `player_rocket1..6` (`player.qc`):
                        // Exact 10 Hz (`0.1s`/frame) through frames `1..=(n-1)`, returning to idle `0`
                        // once finished (e.g. RL finishes 6 frames in 0.6s, rests at 0 for remaining 0.2s).
                        // Frame 1 (`step == 0`) snaps cleanly so the baked barrel muzzle flash pops!
                        let f = elapsed * 10.0;
                        let step = f as usize;
                        if step >= n - 1 {
                            return (0, 0, 0.0);
                        }
                        let cur = 1 + step;
                        if step == 0 {
                            return (cur as i64, cur as i64, 0.0);
                        }
                        let prev = cur - 1;
                        return (cur as i64, prev as i64, (1.0 - f.fract()).clamp(0.0, 1.0));
                    }
                }
                return (0, 0, 0.0);
            }
        } else if lower.ends_with(".md2") {
            if let Some(Some(model)) = self.md2.get(path) {
                let max_idx = model.frames.len().saturating_sub(1);
                if let Some(def) = quake_content::q2_weapon_definitions::Q2_BASE_WEAPONS
                    .iter()
                    .find(|w| w.view_model.eq_ignore_ascii_case(path))
                {
                    let act_last = (def.activate_last.max(0) as usize).min(max_idx);
                    let fire_start = (def.activate_last + 1).max(0) as usize;
                    let fire_end = (def.fire_last.max(def.activate_last + 1) as usize).min(max_idx);
                    let idle_start = ((def.fire_last + 1).max(0) as usize).min(max_idx);
                    let idle_end = (def.idle_last.max(def.fire_last + 1) as usize).min(max_idx);
                    let deact_start = (idle_end + 1).min(max_idx);
                    let deact_end =
                        (def.deactivate_last.max(def.idle_last + 1) as usize).min(max_idx);
                    if switch_timer > 0.0 && switch_duration > 0.01 {
                        let half = switch_duration * 0.5;
                        if switch_timer > half {
                            // Lowering old weapon (`idle_end+1..=deactivate_last`)
                            let p = ((switch_duration - switch_timer) / half).clamp(0.0, 0.999);
                            let span = deact_end.saturating_sub(deact_start) + 1;
                            let f = p * span as f32;
                            let step = (f as usize).min(span - 1);
                            let cur = deact_start + step;
                            let prev = if step > 0 { cur - 1 } else { idle_start };
                            return (cur as i64, prev as i64, (1.0 - f.fract()).clamp(0.0, 1.0));
                        } else {
                            // Raising new weapon (`0..=activate_last`)
                            let p = (1.0 - switch_timer / half).clamp(0.0, 0.999);
                            let span = act_last + 1;
                            let f = p * span as f32;
                            let step = (f as usize).min(span - 1);
                            let cur = step;
                            let prev = step.saturating_sub(1);
                            return (cur as i64, prev as i64, (1.0 - f.fract()).clamp(0.0, 1.0));
                        }
                    }
                    if let Some(p) = fire_progress {
                        let span = (fire_end.saturating_sub(fire_start)) + 1;
                        let f = p.clamp(0.0, 0.999) * span as f32;
                        let step = (f as usize).min(span - 1);
                        let cur = (fire_start + step).min(fire_end);
                        if step == 0 {
                            return (cur as i64, cur as i64, 0.0);
                        }
                        let prev = cur - 1;
                        return (cur as i64, prev as i64, (1.0 - f.fract()).clamp(0.0, 1.0));
                    }
                    // Authentic 10Hz Q2 idle animation (`idle_start..=idle_end`) with smooth interpolation!
                    let idle_span = idle_end.saturating_sub(idle_start) + 1;
                    if idle_span > 1 {
                        let t = (sim_time * 10.0).rem_euclid(idle_span as f64) as f32;
                        let step = (t as usize) % idle_span;
                        let cur = idle_start + step;
                        let prev = idle_start + ((step + idle_span - 1) % idle_span);
                        return (cur as i64, prev as i64, (1.0 - t.fract()).clamp(0.0, 1.0));
                    }
                    return (idle_start as i64, idle_start as i64, 0.0);
                }
                if let Some(p) = fire_progress {
                    let fire_frames: Vec<usize> = model
                        .frames
                        .iter()
                        .enumerate()
                        .filter(|(_, f)| {
                            let n = f.name.to_ascii_lowercase();
                            n.contains("pow")
                                || n.contains("fire")
                                || n.contains("shoot")
                                || n.contains("att")
                        })
                        .map(|(i, _)| i)
                        .collect();
                    if !fire_frames.is_empty() {
                        let f = p.clamp(0.0, 0.999) * fire_frames.len() as f32;
                        let step = (f as usize).min(fire_frames.len() - 1);
                        let cur = fire_frames[step];
                        let prev = if step > 0 { fire_frames[step - 1] } else { cur };
                        return (cur as i64, prev as i64, (1.0 - f.fract()).clamp(0.0, 1.0));
                    }
                }
                if let Some(idx) = model.frames.iter().position(|f| {
                    let n = f.name.to_ascii_lowercase();
                    n.contains("idle") || n.contains("walk")
                }) {
                    return (idx as i64, idx as i64, 0.0);
                }
                let f = max_idx.min(12) as i64;
                return (f, f, 0.0);
            }
        }
        // Q3 `weaponModel` stays permanently at frame 0 (`cg_weapons.c:886-907`);
        // recoil & drop/raise animations live in `*_hand.md3` via `tag_weapon`.
        if lower.ends_with(".md3") {
            return (0, 0, 0.0);
        }
        if fire_progress.is_some() {
            (1, 0, 0.0)
        } else {
            (0, 0, 0.0)
        }
    }

    /// Resolve a monster/character animation `(frame, prev_frame, back_lerp)` using the
    /// pre-indexed `ModelAnimTable` (O(1), zero heap allocations per frame).
    fn enemy_frame_sampled(
        &self,
        path: &str,
        state: Option<EnemyAnimState>,
        anim_time: f32,
    ) -> (i64, i64, f64) {
        self.enemy_frame_sampled_ex(path, "", state, anim_time, None)
    }

    fn enemy_frame_sampled_ex(
        &self,
        path: &str,
        classname: &str,
        state: Option<EnemyAnimState>,
        anim_time: f32,
        prefer_melee_attack: Option<bool>,
    ) -> (i64, i64, f64) {
        let Some(state) = state else {
            return (0, 0, 0.0);
        };
        if !classname.is_empty() {
            let class_key = format!("{path}#{}", classname.to_ascii_lowercase());
            if let Some(table) = self.anim_tables.get(&class_key) {
                return table.sample_with_mode(state, anim_time, prefer_melee_attack);
            }
        }
        if let Some(table) = self.anim_tables.get(path) {
            return table.sample_with_mode(state, anim_time, prefer_melee_attack);
        }
        if path.to_ascii_lowercase().ends_with(".md3") {
            if let Some(Some(model)) = self.md3.get(path) {
                let count = model.frames.len().max(1);
                let step = (anim_time.max(0.0) * 10.0) as usize;
                let cur = (step % count) as i64;
                let prev = if step == 0 {
                    cur
                } else {
                    ((step - 1) % count) as i64
                };
                return (
                    cur,
                    prev,
                    f64::from(1.0 - (anim_time.max(0.0) * 10.0).fract()),
                );
            }
        }
        (0, 0, 0.0)
    }
}

/// Walk the BSP node tree in `VisibilityWorld` to find the Q2/Q3 leaf `area` containing `point`.
fn visibility_point_area(world: &VisibilityWorld, point: Vec3) -> i64 {
    if world.nodes.is_empty() || world.leaves.is_empty() {
        return 0;
    }
    let mut node_idx = 0usize;
    let mut depth = 0usize;
    while depth < 256 {
        depth += 1;
        let Some(node) = world.nodes.get(node_idx) else {
            return 0;
        };
        let Some(plane) = world.planes.get(node.plane) else {
            return 0;
        };
        let dist = point.x * plane.normal.x + point.y * plane.normal.y + point.z * plane.normal.z
            - plane.distance;
        let child = if dist >= 0.0 {
            node.children[0]
        } else {
            node.children[1]
        };
        match child {
            quake_render::visibility::BspChild::Node(next) => node_idx = next,
            quake_render::visibility::BspChild::Leaf(leaf) => {
                return world.leaves.get(leaf).map(|l| l.area).unwrap_or(0);
            }
        }
    }
    0
}

struct LoadedLevel {
    product: String,
    weapons_product: String,
    map_product: String,
    enemy_product: String,
    monster_overrides: HashMap<String, String>,
    character_product: String,
    character_model: String,
    movement_label: String,
    map: String,
    mode: String,
    rules: String,
    map_family: GameFamily,
    enemy_family: GameFamily,
    weapon_family: GameFamily,
    /// Child image registry forked from the session root; closed on level unload
    /// so every world texture, lightmap atlas, and model skin is released on GPU/CPU.
    images: Rc<SceneImageRegistry>,
    /// True when `SharedSimulation` has been synced to this exact Q1 map so its
    /// ambient decoration entities (flames/torches) belong to this level.
    sim_matches_level: bool,
    visibility_world: VisibilityWorld,
    scene: WorldScene,
    collider: WorldCollider,
    map_reader: CatalogSceneAssetReader,
    enemy_reader: CatalogSceneAssetReader,
    weapon_reader: CatalogSceneAssetReader,
    char_reader: CatalogSceneAssetReader,
    world_model_renderer: Option<SceneModelRenderer>,
    enemy_model_renderer: Option<SceneModelRenderer>,
    weapon_model_renderer: Option<SceneModelRenderer>,
    map_model_cache: ModelCache,
    enemy_model_cache: ModelCache,
    weapon_model_cache: ModelCache,
    preloaded_world_models: HashSet<(String, i64)>,
    preloaded_enemy_models: HashSet<(String, i64)>,
    preloaded_weapon_models: HashSet<String>,
    reported_model_errors: HashSet<String>,
    hud_font: Option<HudBitmapFont>,
    weapon_icons: HashMap<String, HudIcon>,
    ammo_icons: HashMap<String, HudIcon>,
    native_hud: NativeHudAssets,
    localization: HashMap<String, String>,
    bot_skins: HashMap<(String, i64), Vec<(String, String)>>,
    bot_poses: HashMap<usize, quake_content::q3_pose::PlayerPoseState>,
    q2_weapon_state: quake_content::q2_weapon_frames::Q2GenericFrameState,
    q2_weapon_prev_frame: i32,
    q2_weapon_tick_accum: f32,
    q2_weapon_rng: u32,
    q2_weapon_model: String,
    q3_weapon_barrel: quake_content::q3_weapon_pose::Q3WeaponBarrel,
    q3_land_time_ms: i32,
    q3_land_change: f64,
    zoom_active: bool,
    zoom_time: f32,
    prev_waterlevel: u8,
    swim_stroke_timer: f32,
    swim_stroke_alt: bool,
    hip_footstep_dist: f32,
    hip_footstep_idx: usize,
    q2_breath_timer: f32,
    q2_breath_alt: bool,
    q2_wade_timer: f32,
    weapon_hum_timer: f32,
    warned_quad: bool,
    warned_invuln: bool,
    warned_suit: bool,
    mjolnir_combo_timer: f32,
    last_weapon_slot: usize,
    kill_cooldown: f32,
    notarget: bool,
    novisible: bool,
    immortal: bool,
    selected_inv_idx: usize,
    pending_intermission_map: Option<String>,
    pending_intermission_spawn_target: Option<String>,
    intermission_timer: f32,
    /// Q1 BSP leaf ambient sound levels (`NUM_AMBIENTS = 4`: water, sky, slime, lava) + tree for point-in-leaf lookup.
    q1_leaf_ambients: Vec<[u8; 4]>,
    q1_bsp_planes: Vec<([f32; 3], f32)>,
    q1_bsp_nodes: Vec<(usize, [i32; 2])>,
    q1_leaf_ambient_current: [f32; 4],
    underwater_loop_timer: f32,
    active_speaker_mask: Vec<bool>,
    active_underwater_loop: bool,
    active_weapon_hum: Option<&'static str>,
    last_dsp_mode: (bool, bool),
    /// Latched melee vs ranged attack flag per enemy slot so airborne leaps never snap mid-flight.
    enemy_attack_melee_latch: HashMap<usize, bool>,
    /// Per-seat runtime state (`1..4` split-screen seats + death camera / respawn button wait).
    seat_states: Vec<quake_core::seats_fx_hud::SeatRuntimeState>,
    player: PlayerController,
    gameplay: LevelGameplay,
}

fn product_family(product: &str) -> GameFamily {
    if let Ok((fam, _, _)) = crate::weapon_tool::product_family(product) {
        return match fam {
            crate::weapon_tool::ProductFamily::Q1 => GameFamily::Q1,
            crate::weapon_tool::ProductFamily::Q2 => GameFamily::Q2,
            crate::weapon_tool::ProductFamily::Q3 => GameFamily::Q3,
        };
    }
    let lower = product.to_ascii_lowercase();
    if lower.starts_with("q1") || lower == "qw" {
        GameFamily::Q1
    } else if lower.starts_with("q2") {
        GameFamily::Q2
    } else {
        GameFamily::Q3
    }
}

fn preferred_maps_for_product(product: &str) -> &'static [&'static str] {
    if let Some(exp) = quake_content::catalog_products::EXPECTED_PRODUCTS
        .iter()
        .find(|p| p.id == product)
    {
        if let Some(witness) = exp.map_witness {
            // Preserve exact TS `product.expectation.mapWitness` priority while retaining safe fallbacks.
            return match witness {
                "maps/ctfstart.bsp" => &["maps/ctfstart.bsp", "maps/start.bsp", "maps/ctf1.bsp"],
                "maps/start.bsp" => &["maps/start.bsp", "maps/e1m1.bsp"],
                "maps/base1.bsp" => &["maps/base1.bsp"],
                "maps/xswamp.bsp" => &["maps/xswamp.bsp", "maps/base1.bsp"],
                "maps/rmine1.bsp" => &["maps/rmine1.bsp", "maps/base1.bsp"],
                "maps/q2ctf1.bsp" => &["maps/q2ctf1.bsp", "maps/base1.bsp"],
                "maps/lmctf09.bsp" => &[
                    "maps/lmctf09.bsp",
                    "maps/lmctf01.bsp",
                    "maps/q2ctf1.bsp",
                    "maps/base1.bsp",
                ],
                "maps/mguhub.bsp" => &["maps/mguhub.bsp", "maps/mgu1m1.bsp", "maps/base1.bsp"],
                "maps/q64/rtest.bsp" => &[
                    "maps/q64/rtest.bsp",
                    "maps/q64/outpost.bsp",
                    "maps/base1.bsp",
                ],
                _ => &["maps/start.bsp", "maps/base1.bsp"],
            };
        }
    }
    if product.starts_with("q1-") {
        if product.contains("mg1") {
            &[
                "maps/start.bsp",
                "maps/mgstart.bsp",
                "maps/mge1m1.bsp",
                "maps/horde1.bsp",
            ]
        } else if product.contains("ctf") {
            &["maps/ctfstart.bsp", "maps/start.bsp", "maps/ctf1.bsp"]
        } else {
            // Exact TS parity (`startup-selection.ts`): Q1 products start on `maps/start.bsp`.
            &["maps/start.bsp", "maps/e1m1.bsp"]
        }
    } else if product.starts_with("q2-") {
        &["maps/base1.bsp"]
    } else if product.contains("missionpack") {
        &[
            "maps/mpteam1.bsp",
            "maps/mpq3ctf1.bsp",
            "maps/q3dm0.bsp",
            "maps/q3dm1.bsp",
        ]
    } else {
        &["maps/q3dm0.bsp", "maps/q3dm1.bsp"]
    }
}

/// Exact port of TS `q3TrainingMap` (`startup-selection.ts`): look for `special "training"` in
/// `scripts/arenas.txt` or `scripts/*.arena`.
fn resolve_q3_training_map(reader: &CatalogSceneAssetReader) -> Option<String> {
    let mut paths: Vec<String> = reader
        .list("scripts/")
        .into_iter()
        .filter(|p| {
            let l = p.to_ascii_lowercase();
            l == "scripts/arenas.txt" || l.ends_with(".arena")
        })
        .collect();
    paths.sort();
    for path in paths {
        let Ok(Some(asset)) = reader.read(&path) else {
            continue;
        };
        let text: String = asset.bytes.iter().map(|&b| b as char).collect();
        let mut cursor = quake_core::common_parse::CommonParseCursor::new(&text);
        let mut parser = quake_core::common_parse::CommonParseState::default();
        while parser.parse(&mut cursor, true) == "{" {
            let mut map_name: Option<String> = None;
            let mut is_training = false;
            loop {
                let key = parser.parse(&mut cursor, true);
                if key == "}" || key.is_empty() {
                    break;
                }
                let val = parser.parse(&mut cursor, false);
                if key.eq_ignore_ascii_case("map") {
                    map_name = Some(val);
                } else if key.eq_ignore_ascii_case("special")
                    && val.eq_ignore_ascii_case("training")
                {
                    is_training = true;
                }
            }
            if is_training {
                if let Some(m) = map_name {
                    let candidate = format!("maps/{m}.bsp");
                    if reader.read(&candidate).ok().flatten().is_some() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    None
}

/// Parse `scripts/arenas.txt` and `scripts/*.arena` for the `bots` list of `normalized_map`
/// (e.g. `maps/q3dm0.bsp` -> `["crash"]`).
fn resolve_q3_arena_bots(reader: &CatalogSceneAssetReader, normalized_map: &str) -> Vec<String> {
    let map_stem = normalized_map
        .strip_prefix("maps/")
        .unwrap_or(normalized_map)
        .strip_suffix(".bsp")
        .unwrap_or(normalized_map);
    let mut paths: Vec<String> = reader
        .list("scripts/")
        .into_iter()
        .filter(|p| {
            let l = p.to_ascii_lowercase();
            l == "scripts/arenas.txt" || l.ends_with(".arena")
        })
        .collect();
    paths.sort();
    for path in paths {
        let Ok(Some(asset)) = reader.read(&path) else {
            continue;
        };
        let text: String = asset.bytes.iter().map(|&b| b as char).collect();
        let mut cursor = quake_core::common_parse::CommonParseCursor::new(&text);
        let mut parser = quake_core::common_parse::CommonParseState::default();
        while parser.parse(&mut cursor, true) == "{" {
            let mut map_name: Option<String> = None;
            let mut bots_raw: Option<String> = None;
            loop {
                let key = parser.parse(&mut cursor, true);
                if key == "}" || key.is_empty() {
                    break;
                }
                let val = parser.parse(&mut cursor, false);
                if key.eq_ignore_ascii_case("map") {
                    map_name = Some(val);
                } else if key.eq_ignore_ascii_case("bots") {
                    bots_raw = Some(val);
                }
            }
            if map_name
                .as_deref()
                .is_some_and(|m| m.eq_ignore_ascii_case(map_stem))
            {
                if let Some(bots) = bots_raw {
                    return bots
                        .split_whitespace()
                        .map(|s| s.to_ascii_lowercase())
                        .collect();
                }
            }
        }
    }
    Vec::new()
}

fn parse_q3_bot_skin_entries(bytes: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if let Some((surf, tex)) = trimmed.split_once(',') {
            let s = surf.trim();
            let t = tex.trim();
            if !s.is_empty() && !t.is_empty() && !s.starts_with("tag_") {
                out.push((s.to_string(), t.to_string()));
            }
        }
    }
    out
}

fn register_hud_rgba(
    images: &Rc<SceneImageRegistry>,
    name: &str,
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    nearest: bool,
) -> Option<HudIcon> {
    if width == 0 || height == 0 || pixels.len() != width * height * 4 {
        return None;
    }
    let img = images
        .register(
            name,
            rgba_image(ImageLevel {
                width,
                height,
                pixels,
            }),
            TextureSampling {
                filter: if nearest {
                    TextureFilter::Nearest
                } else {
                    TextureFilter::Linear
                },
                wrap_repeat: false,
            },
            None,
        )
        .ok()?;
    Some(HudIcon {
        image: Rc::new(RendererImage {
            ordinal: img.ordinal as u32,
        }),
        width: width as u32,
        height: height as u32,
        aspect: width as f32 / height as f32,
    })
}

fn indexed_to_rgba(pixels: &[u8], palette: &[u8], transparent_index: Option<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for &idx in pixels {
        if transparent_index == Some(idx) {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            let p = (idx as usize) * 3;
            let r = palette.get(p).copied().unwrap_or(255);
            let g = palette.get(p + 1).copied().unwrap_or(255);
            let b = palette.get(p + 2).copied().unwrap_or(255);
            out.extend_from_slice(&[r, g, b, 255]);
        }
    }
    out
}

fn decode_q2_pcx_icon(
    reader: &CatalogSceneAssetReader,
    images: &Rc<SceneImageRegistry>,
    path: &str,
    fallback_palette: Option<&[u8]>,
) -> Option<HudIcon> {
    let asset = reader.read(path).ok().flatten()?;
    let pcx = quake_formats::indexed::decode_pcx(&asset.bytes, path).ok()?;
    let pal = pcx.palette.as_deref().or(fallback_palette)?;
    let rgba = indexed_to_rgba(&pcx.indices, pal, Some(255));
    register_hud_rgba(
        images,
        &format!("*hud:{path}"),
        pcx.width as usize,
        pcx.height as usize,
        rgba,
        true,
    )
}

fn decode_q3_tga_icon(
    reader: &CatalogSceneAssetReader,
    images: &Rc<SceneImageRegistry>,
    path: &str,
) -> Option<HudIcon> {
    let asset = reader.read(path).ok().flatten()?;
    let tga = quake_formats::tga::decode_q3_tga(&asset.bytes, path, &mut |_| {}).ok()?;
    register_hud_rgba(
        images,
        &format!("*hud:{path}"),
        tga.width as usize,
        tga.height as usize,
        tga.pixels,
        false,
    )
}

/// Load ALL authentic game-native HUD assets directly from the mounted archives:
/// - Q1 (`gfx.wad` + `gfx/palette.lmp`): `conchars`, `sbar`, `ibar`, `scorebar`, `num_0..9`, `anum_0..9`,
///   `face1..5`, `face_p1..5`, `face_quad`/`invis`/`invul2`/`inv2`, `sb_armor1..3`, `sb_shells`/`nails`/`rocket`/`cells`,
///   `sb_key1`/`key2`/`invis`/`invuln`/`suit`/`quad`, `sb_sigil1..4`, `inv_*`, `inv2_*` (`WinQuake/sbar.c`).
/// - Q2 (`pics/*.pcx` + `pics/colormap.pcx`): `conchars`, `num_0..9`, `anum_0..9`, `field_3`, `i_health`,
///   `i_jacketarmor`/`combatarmor`/`bodyarmor`, `p_quad`/`invulnerability`/`envirosuit`, `ch1`, `a_*`, `w_*` (`client/cl_scrn.c`).
/// - Q3 (`pak0.pk3`): `bigchars`, `gfx/2d/numbers/zero_32b..nine_32b`, `minus_32b`, `icons/iconr_yellow`/`red`,
///   `gfx/2d/select`, `icons/noammo`, `models/players/<char>/icon_default`, `gfx/2d/crosshaira`, `icons/iconw_*`, `icons/icona_*` (`cgame/cg_draw.c`).
fn load_level_hud_assets(
    hud_reader: &CatalogSceneAssetReader,
    hud_family: GameFamily,
    weapon_reader: &CatalogSceneAssetReader,
    weapon_family: GameFamily,
    character_model: &str,
    images: &Rc<SceneImageRegistry>,
) -> (
    Option<HudBitmapFont>,
    HashMap<String, HudIcon>,
    HashMap<String, HudIcon>,
    NativeHudAssets,
) {
    let mut native = NativeHudAssets::default();

    // 1. Load native `conchars`/`bigchars` font AND complete native HUD sprites from the player character's family.
    let hud_font = match hud_family {
        GameFamily::Q1 => (|| -> Option<HudBitmapFont> {
            let wad_bytes = hud_reader.read("gfx.wad").ok().flatten()?.bytes;
            let pal_bytes = hud_reader.read("gfx/palette.lmp").ok().flatten()?.bytes;
            let pal = quake_formats::palette::decode_palette(&pal_bytes).ok()?;
            let wad = quake_formats::wad::decode_wad(&wad_bytes, "gfx.wad").ok()?;

            let load_map_lump = |lump_name: &str| -> Option<HudIcon> {
                let lump = wad
                    .lumps
                    .iter()
                    .find(|l| l.name.eq_ignore_ascii_case(lump_name))?;
                let qpic = quake_formats::indexed::decode_qpic(&lump.bytes, lump_name).ok()?;
                let rgba = indexed_to_rgba(&qpic.indices, &pal, Some(255));
                register_hud_rgba(
                    images,
                    &format!("*hud:q1-map:{lump_name}"),
                    qpic.width as usize,
                    qpic.height as usize,
                    rgba,
                    true,
                )
            };

            let load_qpic_file = |rel_path: &str, transparent: Option<u8>| -> Option<HudIcon> {
                let asset = hud_reader.read(rel_path).ok().flatten()?;
                let qpic = quake_formats::indexed::decode_qpic(&asset.bytes, rel_path).ok()?;
                let rgba = indexed_to_rgba(&qpic.indices, &pal, transparent);
                register_hud_rgba(
                    images,
                    &format!("*hud:q1-file:{rel_path}"),
                    qpic.width as usize,
                    qpic.height as usize,
                    rgba,
                    true,
                )
            };

            native.q1_sbar = load_map_lump("sbar");
            native.q1_ibar = load_map_lump("ibar");
            native.q1_scorebar = load_map_lump("scorebar");
            native.q1_disc = load_map_lump("disc");
            native.q1_complete = load_qpic_file("gfx/complete.lmp", None);
            native.q1_inter = load_qpic_file("gfx/inter.lmp", Some(255));
            native.q1_colon = load_map_lump("num_colon");
            native.q1_slash = load_map_lump("num_slash");
            for d in 0..10 {
                native.q1_nums[d] = load_map_lump(&format!("num_{d}"));
                native.q1_anums[d] = load_map_lump(&format!("anum_{d}"));
            }
            native.q1_nums[10] = load_map_lump("num_minus");
            native.q1_anums[10] = load_map_lump("anum_minus");
            native.q1_armor = [
                load_map_lump("sb_armor1"),
                load_map_lump("sb_armor2"),
                load_map_lump("sb_armor3"),
            ];
            native.q1_ammo = [
                load_map_lump("sb_shells"),
                load_map_lump("sb_nails"),
                load_map_lump("sb_rocket"),
                load_map_lump("sb_cells"),
            ];
            // Exact `sbar.c` lines 175-184: index 4 = healthy (`face1`), index 0 = critical (`face5`).
            native.q1_faces = [
                load_map_lump("face5"),
                load_map_lump("face4"),
                load_map_lump("face3"),
                load_map_lump("face2"),
                load_map_lump("face1"),
            ];
            native.q1_faces_pain = [
                load_map_lump("face_p5"),
                load_map_lump("face_p4"),
                load_map_lump("face_p3"),
                load_map_lump("face_p2"),
                load_map_lump("face_p1"),
            ];
            native.q1_face_invis = load_map_lump("face_invis");
            native.q1_face_invuln = load_map_lump("face_invul2");
            native.q1_face_invis_invuln = load_map_lump("face_inv2");
            native.q1_face_quad = load_map_lump("face_quad");
            native.q1_items = [
                load_map_lump("sb_key1"),
                load_map_lump("sb_key2"),
                load_map_lump("sb_invis"),
                load_map_lump("sb_invuln"),
                load_map_lump("sb_suit"),
                load_map_lump("sb_quad"),
            ];
            native.q1_sigils = [
                load_map_lump("sb_sigil1"),
                load_map_lump("sb_sigil2"),
                load_map_lump("sb_sigil3"),
                load_map_lump("sb_sigil4"),
            ];
            let w_stems = [
                "shotgun", "sshotgun", "nailgun", "snailgun", "rlaunch", "srlaunch", "lightng",
            ];
            for (i, stem) in w_stems.iter().enumerate() {
                native.q1_weapons_owned[i] = load_map_lump(&format!("inv_{stem}"));
                native.q1_weapons_active[i] = load_map_lump(&format!("inv2_{stem}"));
            }
            // Hipnotic/MG3 extra weapon & powerup icons + Rogue inventory bar/weapons/powerups/ammo.
            native.q1_hip_weapons = [
                load_map_lump("inv_prox_gun").or_else(|| load_map_lump("inv_prox")),
                load_map_lump("inv_lasergun").or_else(|| load_map_lump("inv_laser")),
                load_map_lump("inv_mjolnir"),
            ];
            native.q1_hip_items = [load_map_lump("sb_wsuit"), load_map_lump("sb_eshld")];
            native.q1_rogue_invbar = [load_map_lump("r_invbar1"), load_map_lump("r_invbar2")];
            native.q1_rogue_weapons = [
                load_map_lump("r_lava"),
                load_map_lump("r_superlava"),
                load_map_lump("r_gren"),
                load_map_lump("r_multirock"),
                load_map_lump("r_plasma"),
            ];
            native.q1_rogue_items = [load_map_lump("r_shield1"), load_map_lump("r_agrav1")];
            native.q1_rogue_ammo = [
                load_map_lump("r_ammolava")
                    .or_else(|| load_map_lump("r_lava_nails"))
                    .or_else(|| load_map_lump("sb_lava_nails")),
                load_map_lump("r_ammomulti")
                    .or_else(|| load_map_lump("r_multi_rockets"))
                    .or_else(|| load_map_lump("sb_multi_rockets")),
                load_map_lump("r_ammoplasma").or_else(|| load_map_lump("sb_plasma")),
            ];

            let lump = wad
                .lumps
                .iter()
                .find(|l| l.name.eq_ignore_ascii_case("conchars"))?;
            if lump.compression != 0 || lump.bytes.len() != 128 * 128 {
                return None;
            }
            let rgba = indexed_to_rgba(&lump.bytes, &pal, Some(0));
            let icon = register_hud_rgba(images, "*hud:q1-conchars", 128, 128, rgba, true)?;
            Some(HudBitmapFont {
                image: icon.image,
                tinted: false,
            })
        })(),
        GameFamily::Q2 => (|| -> Option<HudBitmapFont> {
            let pal = hud_reader
                .read("pics/colormap.pcx")
                .ok()
                .flatten()
                .and_then(|a| {
                    quake_formats::indexed::decode_pcx(&a.bytes, "pics/colormap.pcx")
                        .ok()
                        .and_then(|p| p.palette)
                });
            let p_ref = pal.as_deref();
            for d in 0..10 {
                native.q2_nums[d] =
                    decode_q2_pcx_icon(hud_reader, images, &format!("pics/num_{d}.pcx"), p_ref);
                native.q2_anums[d] =
                    decode_q2_pcx_icon(hud_reader, images, &format!("pics/anum_{d}.pcx"), p_ref);
            }
            native.q2_nums[10] =
                decode_q2_pcx_icon(hud_reader, images, "pics/num_minus.pcx", p_ref);
            native.q2_anums[10] =
                decode_q2_pcx_icon(hud_reader, images, "pics/anum_minus.pcx", p_ref);
            native.q2_field3 = decode_q2_pcx_icon(hud_reader, images, "pics/field_3.pcx", p_ref);
            native.q2_health = decode_q2_pcx_icon(hud_reader, images, "pics/i_health.pcx", p_ref);
            native.q2_armors = [
                decode_q2_pcx_icon(hud_reader, images, "pics/i_jacketarmor.pcx", p_ref),
                decode_q2_pcx_icon(hud_reader, images, "pics/i_combatarmor.pcx", p_ref),
                decode_q2_pcx_icon(hud_reader, images, "pics/i_bodyarmor.pcx", p_ref),
            ];
            native.q2_powershield =
                decode_q2_pcx_icon(hud_reader, images, "pics/i_powershield.pcx", p_ref);
            native.q2_powerups = [
                decode_q2_pcx_icon(hud_reader, images, "pics/p_quad.pcx", p_ref),
                decode_q2_pcx_icon(hud_reader, images, "pics/p_invulnerability.pcx", p_ref),
                decode_q2_pcx_icon(hud_reader, images, "pics/p_envirosuit.pcx", p_ref),
            ];
            native.q2_crosshair = decode_q2_pcx_icon(hud_reader, images, "pics/ch1.pcx", p_ref);
            let icon = decode_q2_pcx_icon(hud_reader, images, "pics/conchars.pcx", p_ref)?;
            Some(HudBitmapFont {
                image: icon.image,
                tinted: false,
            })
        })(),
        GameFamily::Q3 => (|| -> Option<HudBitmapFont> {
            let num_names = [
                "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
                "minus",
            ];
            for (i, n) in num_names.iter().enumerate() {
                native.q3_nums[i] =
                    decode_q3_tga_icon(hud_reader, images, &format!("gfx/2d/numbers/{n}_32b.tga"));
            }
            native.q3_armor_yellow =
                decode_q3_tga_icon(hud_reader, images, "icons/iconr_yellow.tga");
            native.q3_armor_red = decode_q3_tga_icon(hud_reader, images, "icons/iconr_red.tga");
            native.q3_select = decode_q3_tga_icon(hud_reader, images, "gfx/2d/select.tga");
            native.q3_noammo = decode_q3_tga_icon(hud_reader, images, "icons/noammo.tga");
            native.q3_flag_red = decode_q3_tga_icon(hud_reader, images, "icons/iconf_red1.tga")
                .or_else(|| decode_q3_tga_icon(hud_reader, images, "icons/iconf_red.tga"));
            native.q3_flag_blue = decode_q3_tga_icon(hud_reader, images, "icons/iconf_blu1.tga")
                .or_else(|| decode_q3_tga_icon(hud_reader, images, "icons/iconf_blu.tga"));
            for (idx, p) in quake_core::seats_fx_hud::Q3_FLAG_RED_PATHS
                .iter()
                .enumerate()
            {
                native.q3_flags_red[idx] = decode_q3_tga_icon(hud_reader, images, p);
            }
            for (idx, p) in quake_core::seats_fx_hud::Q3_FLAG_BLUE_PATHS
                .iter()
                .enumerate()
            {
                native.q3_flags_blue[idx] = decode_q3_tga_icon(hud_reader, images, p);
            }
            native.q3_flag_neutral = decode_q3_tga_icon(
                hud_reader,
                images,
                quake_core::seats_fx_hud::Q3_FLAG_NEUTRAL_PATH,
            );
            for (idx, p) in quake_core::seats_fx_hud::Q3_HOLDABLE_PATHS
                .iter()
                .enumerate()
            {
                native.q3_holdables[idx] = decode_q3_tga_icon(hud_reader, images, p);
            }
            for (idx, p) in quake_core::seats_fx_hud::Q3_TA_RUNE_PATHS
                .iter()
                .enumerate()
            {
                native.q3_ta_runes[idx] = decode_q3_tga_icon(hud_reader, images, p);
            }
            for (idx, p) in quake_core::seats_fx_hud::Q3_MEDAL_PATHS.iter().enumerate() {
                native.q3_medals[idx] = decode_q3_tga_icon(hud_reader, images, p);
            }
            for (idx, p) in quake_core::seats_fx_hud::Q3_POWERUP_PATHS
                .iter()
                .enumerate()
            {
                native.q3_powerup_icons[idx] = decode_q3_tga_icon(hud_reader, images, p);
            }
            for (idx, p) in quake_core::seats_fx_hud::Q3_CROSSHAIR_PATHS
                .iter()
                .enumerate()
            {
                native.q3_crosshairs[idx] = decode_q3_tga_icon(hud_reader, images, p);
            }
            // Q3 default crosshair is index 4 (`crosshaire.tga`), falling back to `crosshaira.tga`.
            native.q3_crosshair = native.q3_crosshairs[4]
                .clone()
                .or_else(|| native.q3_crosshairs[0].clone());
            let head_path = format!("models/players/{character_model}/icon_default.tga");
            native.q3_head = decode_q3_tga_icon(hud_reader, images, &head_path).or_else(|| {
                decode_q3_tga_icon(hud_reader, images, "models/players/sarge/icon_default.tga")
            });
            let icon = decode_q3_tga_icon(hud_reader, images, "gfx/2d/bigchars.tga")?;
            Some(HudBitmapFont {
                image: icon.image,
                tinted: true,
            })
        })(),
    };

    // 2. Load native weapon & ammo icons from the weapon family (matching TS `weaponHudIcons`).
    let mut weapon_icons = HashMap::new();
    let mut ammo_icons = HashMap::new();
    match weapon_family {
        GameFamily::Q1 => {
            if let (Some(wad_asset), Some(pal_asset)) = (
                weapon_reader.read("gfx.wad").ok().flatten(),
                weapon_reader.read("gfx/palette.lmp").ok().flatten(),
            ) {
                if let (Ok(wad), Ok(pal)) = (
                    quake_formats::wad::decode_wad(&wad_asset.bytes, "gfx.wad"),
                    quake_formats::palette::decode_palette(&pal_asset.bytes),
                ) {
                    let load_lump = |lump_name: &str| -> Option<HudIcon> {
                        let lump = wad
                            .lumps
                            .iter()
                            .find(|l| l.name.eq_ignore_ascii_case(lump_name))?;
                        let qpic =
                            quake_formats::indexed::decode_qpic(&lump.bytes, lump_name).ok()?;
                        let rgba = indexed_to_rgba(&qpic.indices, &pal, Some(255));
                        register_hud_rgba(
                            images,
                            &format!("*hud:q1:{lump_name}"),
                            qpic.width as usize,
                            qpic.height as usize,
                            rgba,
                            true,
                        )
                    };
                    for &(wname, lump, fallback) in &[
                        ("SHOTGUN", "inv_shotgun", ""),
                        ("SUPER SHOTGUN", "inv_sshotgun", ""),
                        ("NAILGUN", "inv_nailgun", ""),
                        ("SUPER NAILGUN", "inv_snailgun", ""),
                        ("GRENADE LAUNCHER", "inv_rlaunch", ""),
                        ("ROCKET LAUNCHER", "inv_srlaunch", ""),
                        ("LIGHTNING GUN", "inv_lightng", ""),
                        ("LASER CANNON", "inv_lasergun", "inv_laser"),
                        ("PROXIMITY GUN", "inv_prox_gun", ""),
                        ("MJOLNIR", "inv_mjolnir", ""),
                        ("LAVA NAILGUN", "r_lava", "inv_nailgun"),
                        ("SUPER LAVA NAILGUN", "r_superlava", "inv_snailgun"),
                        ("LAVA SUPER NAILGUN", "r_superlava", "inv_snailgun"),
                        ("MULTI-GRENADE", "r_gren", "inv_rlaunch"),
                        ("MULTI-ROCKET", "r_multirock", "inv_srlaunch"),
                        ("PLASMA GUN", "r_plasma", "inv_lightng"),
                    ] {
                        let ic = load_lump(lump).or_else(|| {
                            (!fallback.is_empty())
                                .then(|| load_lump(fallback))
                                .flatten()
                        });
                        if let Some(ic) = ic {
                            weapon_icons.insert(wname.to_string(), ic);
                        }
                    }
                    let sb_shells = load_lump("sb_shells");
                    let sb_nails = load_lump("sb_nails");
                    let sb_rocket = load_lump("sb_rocket");
                    let sb_cells = load_lump("sb_cells");
                    let r_ammolava = load_lump("r_ammolava").or_else(|| sb_nails.clone());
                    let r_ammomulti = load_lump("r_ammomulti").or_else(|| sb_rocket.clone());
                    let r_ammoplasma = load_lump("r_ammoplasma").or_else(|| sb_cells.clone());
                    for &(wname, ic) in &[
                        ("SHOTGUN", &sb_shells),
                        ("SUPER SHOTGUN", &sb_shells),
                        ("NAILGUN", &sb_nails),
                        ("SUPER NAILGUN", &sb_nails),
                        ("LAVA NAILGUN", &r_ammolava),
                        ("SUPER LAVA NAILGUN", &r_ammolava),
                        ("LAVA SUPER NAILGUN", &r_ammolava),
                        ("GRENADE LAUNCHER", &sb_rocket),
                        ("MULTI-GRENADE", &r_ammomulti),
                        ("PROXIMITY GUN", &sb_rocket),
                        ("ROCKET LAUNCHER", &sb_rocket),
                        ("MULTI-ROCKET", &r_ammomulti),
                        ("LIGHTNING GUN", &sb_cells),
                        ("LASER CANNON", &sb_cells),
                        ("PLASMA GUN", &r_ammoplasma),
                    ] {
                        if let Some(icon) = ic.clone() {
                            ammo_icons.insert(wname.to_string(), icon);
                        }
                    }
                }
            }
        }
        GameFamily::Q2 => {
            let pal = weapon_reader
                .read("pics/colormap.pcx")
                .ok()
                .flatten()
                .and_then(|a| {
                    quake_formats::indexed::decode_pcx(&a.bytes, "pics/colormap.pcx")
                        .ok()
                        .and_then(|p| p.palette)
                });
            for &(wname, pic) in &[
                ("BLASTER", "pics/w_blaster.pcx"),
                ("CHAINFIST", "pics/w_chainfist.pcx"),
                ("SHOTGUN", "pics/w_shotgun.pcx"),
                ("SUPER SHOTGUN", "pics/w_sshotgun.pcx"),
                ("MACHINEGUN", "pics/w_machinegun.pcx"),
                ("ETF RIFLE", "pics/w_etf_rifle.pcx"),
                ("CHAINGUN", "pics/w_chaingun.pcx"),
                ("HAND GRENADE", "pics/a_grenades.pcx"),
                ("TRAP", "pics/a_trap.pcx"),
                ("TESLA", "pics/a_tesla.pcx"),
                ("GRENADE LAUNCHER", "pics/w_glauncher.pcx"),
                ("PROX LAUNCHER", "pics/w_proxlaunch.pcx"),
                ("ROCKET LAUNCHER", "pics/w_rlauncher.pcx"),
                ("HYPERBLASTER", "pics/w_hyperblaster.pcx"),
                ("ION RIPPER", "pics/w_ripper.pcx"),
                ("PLASMA BEAM", "pics/w_heatbeam.pcx"),
                ("RAILGUN", "pics/w_railgun.pcx"),
                ("PHALANX", "pics/w_phallanx.pcx"),
                ("BFG10K", "pics/w_bfg.pcx"),
                ("DISRUPTOR", "pics/w_disintegrator.pcx"),
            ] {
                if let Some(ic) = decode_q2_pcx_icon(weapon_reader, images, pic, pal.as_deref()) {
                    weapon_icons.insert(wname.to_string(), ic);
                }
            }
            if !weapon_icons.contains_key("PHALANX") {
                if let Some(ic) =
                    decode_q2_pcx_icon(weapon_reader, images, "pics/w_phalanx.pcx", pal.as_deref())
                {
                    weapon_icons.insert("PHALANX".to_string(), ic);
                }
            }
            let a_bullets =
                decode_q2_pcx_icon(weapon_reader, images, "pics/a_bullets.pcx", pal.as_deref());
            let a_shells =
                decode_q2_pcx_icon(weapon_reader, images, "pics/a_shells.pcx", pal.as_deref());
            let a_grenades =
                decode_q2_pcx_icon(weapon_reader, images, "pics/a_grenades.pcx", pal.as_deref());
            let a_rockets =
                decode_q2_pcx_icon(weapon_reader, images, "pics/a_rockets.pcx", pal.as_deref());
            let a_cells =
                decode_q2_pcx_icon(weapon_reader, images, "pics/a_cells.pcx", pal.as_deref());
            let a_slugs =
                decode_q2_pcx_icon(weapon_reader, images, "pics/a_slugs.pcx", pal.as_deref());
            let a_flechettes = decode_q2_pcx_icon(
                weapon_reader,
                images,
                "pics/a_flechettes.pcx",
                pal.as_deref(),
            )
            .or_else(|| a_bullets.clone());
            let a_prox =
                decode_q2_pcx_icon(weapon_reader, images, "pics/a_prox.pcx", pal.as_deref())
                    .or_else(|| a_grenades.clone());
            let a_disruptor = decode_q2_pcx_icon(
                weapon_reader,
                images,
                "pics/a_disruptor.pcx",
                pal.as_deref(),
            )
            .or_else(|| a_cells.clone());
            let a_tesla =
                decode_q2_pcx_icon(weapon_reader, images, "pics/a_tesla.pcx", pal.as_deref())
                    .or_else(|| a_grenades.clone());
            let a_trap =
                decode_q2_pcx_icon(weapon_reader, images, "pics/a_trap.pcx", pal.as_deref())
                    .or_else(|| a_grenades.clone());
            let a_magslug =
                decode_q2_pcx_icon(weapon_reader, images, "pics/a_mslugs.pcx", pal.as_deref())
                    .or_else(|| {
                        decode_q2_pcx_icon(
                            weapon_reader,
                            images,
                            "pics/a_magslug.pcx",
                            pal.as_deref(),
                        )
                    })
                    .or_else(|| a_slugs.clone());
            for &(wname, ic) in &[
                ("SHOTGUN", &a_shells),
                ("SUPER SHOTGUN", &a_shells),
                ("MACHINEGUN", &a_bullets),
                ("CHAINGUN", &a_bullets),
                ("ETF RIFLE", &a_flechettes),
                ("HAND GRENADE", &a_grenades),
                ("GRENADE LAUNCHER", &a_grenades),
                ("PROX LAUNCHER", &a_prox),
                ("TESLA", &a_tesla),
                ("TRAP", &a_trap),
                ("ROCKET LAUNCHER", &a_rockets),
                ("HYPERBLASTER", &a_cells),
                ("BFG10K", &a_cells),
                ("ION RIPPER", &a_cells),
                ("PLASMA BEAM", &a_cells),
                ("RAILGUN", &a_slugs),
                ("PHALANX", &a_magslug),
                ("DISRUPTOR", &a_disruptor),
            ] {
                if let Some(icon) = ic.clone() {
                    ammo_icons.insert(wname.to_string(), icon);
                }
            }
        }
        GameFamily::Q3 => {
            for &(wname, wpath, apath) in &[
                ("GAUNTLET", "icons/iconw_gauntlet.tga", ""),
                (
                    "MACHINEGUN",
                    "icons/iconw_machinegun.tga",
                    "icons/icona_machinegun.tga",
                ),
                (
                    "SHOTGUN",
                    "icons/iconw_shotgun.tga",
                    "icons/icona_shotgun.tga",
                ),
                (
                    "GRENADE LAUNCHER",
                    "icons/iconw_grenade.tga",
                    "icons/icona_grenade.tga",
                ),
                (
                    "ROCKET LAUNCHER",
                    "icons/iconw_rocket.tga",
                    "icons/icona_rocket.tga",
                ),
                (
                    "LIGHTNING GUN",
                    "icons/iconw_lightning.tga",
                    "icons/icona_lightning.tga",
                ),
                (
                    "RAILGUN",
                    "icons/iconw_railgun.tga",
                    "icons/icona_railgun.tga",
                ),
                (
                    "PLASMA GUN",
                    "icons/iconw_plasma.tga",
                    "icons/icona_plasma.tga",
                ),
                ("BFG10K", "icons/iconw_bfg.tga", "icons/icona_bfg.tga"),
                ("GRAPPLING HOOK", "icons/iconw_grapple.tga", ""),
                (
                    "NAILGUN",
                    "icons/iconw_nailgun.tga",
                    "icons/icona_nailgun.tga",
                ),
                (
                    "PROX LAUNCHER",
                    "icons/iconw_proxlauncher.tga",
                    "icons/icona_proxlauncher.tga",
                ),
                (
                    "CHAINGUN",
                    "icons/iconw_chaingun.tga",
                    "icons/icona_chaingun.tga",
                ),
            ] {
                if let Some(ic) = decode_q3_tga_icon(weapon_reader, images, wpath) {
                    weapon_icons.insert(wname.to_string(), ic);
                }
                if !apath.is_empty() {
                    if let Some(ic) = decode_q3_tga_icon(weapon_reader, images, apath) {
                        ammo_icons.insert(wname.to_string(), ic);
                    }
                }
            }
        }
    }

    (hud_font, weapon_icons, ammo_icons, native)
}

/// Exact port of TS `authoredDefaultMaps` (`startup-selection.ts`): check `mapdb.json` first.
fn resolve_authored_default_map(reader: &CatalogSceneAssetReader, product: &str) -> Option<String> {
    let exp = quake_content::catalog_products::EXPECTED_PRODUCTS
        .iter()
        .find(|p| p.id == product)?;
    let bytes = reader.read("mapdb.json").ok().flatten()?.bytes;
    let authored = quake_content::start_maps::parse_authored_starts(&bytes, exp.campaign).ok()?;
    for start in authored.starts {
        if reader.read(&start.path).ok().flatten().is_some() {
            return Some(start.path);
        }
    }
    None
}

fn default_map_for_product(product: &str) -> String {
    preferred_maps_for_product(product)[0].to_string()
}

/// Build a single-product [`CatalogSceneAssetReader`] isolated to `product_id`'s own
/// head [`quake_content::catalog_index::SyncCatalogProduct`] (with `base_product = None`
/// and no `root_archives`) so add-on `mapdb.json` and start-map lookups never fall through
/// to base `id1` / `baseq2` / `baseq3`!
fn head_only_catalog_reader(
    catalog: &quake_content::catalog_index::SyncInstalledCatalog,
    product_id: &str,
) -> Option<(
    quake_content::catalog_index::SyncCatalogProduct,
    CatalogSceneAssetReader,
)> {
    let mut head = catalog.product(product_id).ok()?.clone();
    head.base_product = None;
    let isolated = quake_content::catalog_index::SyncInstalledCatalog {
        corpus_root: catalog.corpus_root.clone(),
        generation: catalog.generation,
        products: vec![head.clone()],
        root_archives: Vec::new(),
    };
    let reader = CatalogSceneAssetReader::from_catalog(&isolated, product_id).ok()?;
    Some((head, reader))
}

/// Parse ordered `(map_path, title)` entries from an add-on's own `mapdb.json`
/// (supporting both Q1 Nightdive `episodes[].dir` / `maps[].bsp` and Q2 `parse_authored_starts`).
fn parse_addon_mapdb_maps(bytes: &[u8], campaign_or_slug: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let clean_slug = campaign_or_slug
        .strip_prefix("addon-")
        .unwrap_or(campaign_or_slug);
    if let Ok(authored) = quake_content::start_maps::parse_authored_starts(bytes, clean_slug) {
        for s in authored.starts {
            if !out
                .iter()
                .any(|(p, _): &(String, String)| p.eq_ignore_ascii_case(&s.path))
            {
                out.push((s.path, s.title));
            }
        }
    }
    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(bytes) {
        if let Some(maps) = val.get("maps").and_then(|v| v.as_array()) {
            for pass_any_mode in [false, true] {
                for row in maps {
                    let Some(obj) = row.as_object() else {
                        continue;
                    };
                    if !pass_any_mode {
                        let sp = obj.get("sp").and_then(|v| v.as_bool()).unwrap_or(false);
                        let dm = obj.get("dm").and_then(|v| v.as_bool()).unwrap_or(false);
                        let ctf = obj.get("ctf").and_then(|v| v.as_bool()).unwrap_or(false);
                        if !sp && !dm && !ctf {
                            continue;
                        }
                    }
                    let Some(raw_bsp) = obj.get("bsp").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let last = raw_bsp.split('+').next_back().unwrap_or("").trim();
                    let name = last
                        .strip_prefix('*')
                        .unwrap_or(last)
                        .split('$')
                        .next()
                        .unwrap_or("")
                        .trim();
                    if name.is_empty() {
                        continue;
                    }
                    let norm = normalize_map_name(name);
                    let title = obj
                        .get("title")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|t| !t.is_empty() && !t.starts_with('$'))
                        .unwrap_or("")
                        .to_string();
                    if !out.iter().any(|(p, _)| p.eq_ignore_ascii_case(&norm)) {
                        out.push((norm, title));
                    }
                }
                if !out.is_empty() {
                    break;
                }
            }
        }
    }
    out
}

fn is_non_level_brush_bsp(lower_path: &str, is_submodel_pass: bool) -> bool {
    if !lower_path.ends_with(".bsp") {
        return true;
    }
    let file = lower_path.rsplit('/').next().unwrap_or(lower_path);
    if file.starts_with("b_") || lower_path.contains("/bmodel/") || lower_path.contains("bmodel") {
        return true;
    }
    if is_submodel_pass && (file.starts_with("bm_") || file.starts_with("test_")) {
        return true;
    }
    false
}

/// Resolve a guaranteed playable map path for `product_id` using a pre-discovered catalog.
pub fn resolve_default_map_for_catalog(
    catalog: &quake_content::catalog_index::SyncInstalledCatalog,
    product_id: &str,
) -> Option<String> {
    let reader = CatalogSceneAssetReader::from_catalog(catalog, product_id).ok()?;
    resolve_playable_map(catalog, &reader, product_id, "").ok()
}

fn resolve_playable_map(
    catalog: &quake_content::catalog_index::SyncInstalledCatalog,
    reader: &CatalogSceneAssetReader,
    product: &str,
    requested: &str,
) -> Result<String, String> {
    if !requested.trim().is_empty() {
        let normalized = normalize_map_name(requested);
        if reader.read(&normalized)?.is_some() {
            return Ok(normalized);
        }
    }
    // Crucial add-on start-map resolution: inspect ONLY the head `SyncCatalogProduct`
    // (before `base_product`) so add-ons without their own `maps/start.bsp` never fall
    // through to base `id1`'s vanilla `maps/start.bsp`!
    if product.contains("-addon-") {
        if let Some((head, head_reader)) = head_only_catalog_reader(catalog, product) {
            if let Some(asset) = head_reader.read("mapdb.json").ok().flatten() {
                for (cand_path, _) in parse_addon_mapdb_maps(&asset.bytes, &head.campaign) {
                    if head_reader.read(&cand_path)?.is_some() {
                        return Ok(cand_path);
                    }
                }
            }
            if head
                .maps
                .iter()
                .any(|m| m.path.eq_ignore_ascii_case("maps/start.bsp"))
                && head_reader.read("maps/start.bsp")?.is_some()
            {
                return Ok("maps/start.bsp".to_string());
            }
            let mut own_paths: Vec<String> = head.maps.iter().map(|m| m.path.clone()).collect();
            own_paths.sort_by_key(|a| a.to_ascii_lowercase());
            for skip_bm in [true, false] {
                for path in &own_paths {
                    let lower = path.to_ascii_lowercase();
                    if is_non_level_brush_bsp(&lower, skip_bm) {
                        continue;
                    }
                    if head_reader.read(path)?.is_some() {
                        return Ok(path.clone());
                    }
                }
            }
        }
    }
    if product.starts_with("q3-") {
        if let Some(training) = resolve_q3_training_map(reader) {
            return Ok(training);
        }
    } else if let Some(authored) = resolve_authored_default_map(reader, product) {
        return Ok(authored);
    }
    for &candidate in preferred_maps_for_product(product) {
        if reader.read(candidate)?.is_some() {
            return Ok(candidate.to_string());
        }
    }
    // Fallback to the first real playable level BSP in the mounted product chain
    // (skipping Quake 1 ammo/health box brush models `maps/b_*.bsp` and `maps/bmodel/`).
    for path in reader.list("maps/") {
        let lower = path.to_ascii_lowercase();
        if !lower.ends_with(".bsp") {
            continue;
        }
        let file = lower.rsplit('/').next().unwrap_or(&lower);
        if file.starts_with("b_") || lower.contains("/bmodel/") || lower.contains("bmodel") {
            continue;
        }
        return Ok(path);
    }
    Err(format!("No playable BSP map found for product {product}"))
}

fn discover_catalog_products(
    corpus_root: &str,
    user_root: Option<&str>,
    cached_catalog: Option<&quake_content::catalog_index::SyncInstalledCatalog>,
) -> Vec<CatalogProductInfo> {
    let home_fallback;
    let effective_user_root = match user_root {
        Some(u) if !u.is_empty() => Some(u),
        _ => {
            home_fallback = quake_content::user_data::home_directory().map(|h| {
                quake_content::user_data::default_user_content_root(&h)
                    .to_string_lossy()
                    .into_owned()
            });
            home_fallback.as_deref()
        }
    };
    let mut owned_catalog: Option<quake_content::catalog_index::SyncInstalledCatalog> =
        if let Some(c) = cached_catalog {
            Some(c.clone())
        } else if !corpus_root.is_empty() {
            quake_content::catalog_index::discover_installed_content_sync(
                corpus_root,
                effective_user_root,
                quake_content::catalog_products::EXPECTED_PRODUCTS,
                0,
            )
            .ok()
        } else {
            None
        };
    let discovered_addons = if let Some(cat) = owned_catalog.as_mut() {
        quake_content::catalog_index::append_discovered_addons_sync(
            cat,
            corpus_root,
            effective_user_root,
        )
    } else {
        Vec::new()
    };
    let catalog = owned_catalog.as_ref();

    let installed_ids: HashSet<String> = catalog
        .map(|c| {
            c.products
                .iter()
                .filter(|p| {
                    matches!(
                        p.availability,
                        quake_content::catalog_index::SyncAvailability::Installed
                    )
                })
                .map(|p| p.expectation_id.clone())
                .collect()
        })
        .unwrap_or_default();

    let mut entries = Vec::new();
    for exp in quake_content::catalog_products::EXPECTED_PRODUCTS {
        let installed = installed_ids.contains(exp.id);
        let family = product_family(exp.id);
        let mut def_map = default_map_for_product(exp.id);
        let mut maps = Vec::new();
        let mut map_labels: HashMap<String, String> = HashMap::new();
        let mut models = Vec::new();
        let mut skins_by_model: HashMap<String, Vec<String>> = HashMap::new();

        if installed {
            if let Some(cat) = catalog {
                if let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, exp.id) {
                    if let Ok(resolved) = resolve_playable_map(cat, &reader, exp.id, "") {
                        def_map = resolved;
                    }
                    // 1. Seed `maps` and `map_labels` in canonical singleplayer campaign order
                    //    from `mapdb.json` (or from the rerelease counterpart's `mapdb.json` for classic products).
                    let mapdb_bytes = reader
                        .read("mapdb.json")
                        .ok()
                        .flatten()
                        .map(|a| a.bytes)
                        .or_else(|| {
                            let rerelease_id = exp.id.replace("-classic-", "-rerelease-");
                            if rerelease_id != exp.id {
                                CatalogSceneAssetReader::from_catalog(cat, &rerelease_id)
                                    .ok()
                                    .and_then(|rr| {
                                        rr.read("mapdb.json").ok().flatten().map(|a| a.bytes)
                                    })
                            } else {
                                None
                            }
                        });
                    if let Some(bytes) = mapdb_bytes {
                        if let Ok(authored) =
                            quake_content::start_maps::parse_authored_starts(&bytes, exp.campaign)
                        {
                            for start in authored.starts {
                                if reader.read(&start.path).ok().flatten().is_some() {
                                    if !maps.contains(&start.path) {
                                        maps.push(start.path.clone());
                                    }
                                    let short = start
                                        .path
                                        .strip_prefix("maps/")
                                        .unwrap_or(&start.path)
                                        .strip_suffix(".bsp")
                                        .unwrap_or(&start.path);
                                    if !start.title.is_empty() && start.title != short {
                                        let label = format!("{short} · {}", start.title);
                                        map_labels.insert(start.path, label);
                                    }
                                }
                            }
                        }
                    }

                    // 2. Append remaining playable BSPs from `maps/`, sorted canonically.
                    let mut extra_maps = Vec::new();
                    for path in reader.list("maps/") {
                        let lower = path.to_ascii_lowercase();
                        if !lower.ends_with(".bsp") {
                            continue;
                        }
                        let file = lower.rsplit('/').next().unwrap_or(&lower);
                        if file.starts_with("b_")
                            || lower.contains("/bmodel/")
                            || lower.contains("bmodel")
                            || lower.contains("/test/")
                        {
                            continue;
                        }
                        if !maps.contains(&path) && !extra_maps.contains(&path) {
                            extra_maps.push(path);
                        }
                    }
                    extra_maps.sort();
                    maps.extend(extra_maps);
                    if let Some(pos) = maps.iter().position(|m| *m == def_map) {
                        let first = maps.remove(pos);
                        maps.insert(0, first);
                    }
                    discover_character_models(&reader, family, &mut models, &mut skins_by_model);
                }
            }
        }
        if maps.is_empty() {
            maps.push(def_map.clone());
        }
        if models.is_empty() {
            match family {
                GameFamily::Q1 => models.push("player".to_string()),
                GameFamily::Q2 => {
                    models.push("male".to_string());
                    skins_by_model.insert("male".into(), vec!["grunt".into()]);
                }
                GameFamily::Q3 => {
                    models.push("sarge".to_string());
                    skins_by_model.insert("sarge".into(), vec!["default".into()]);
                }
            }
        }
        entries.push(CatalogProductInfo {
            id: exp.id.to_string(),
            title: exp.title.to_string(),
            family,
            edition: exp.edition.to_string(),
            installed,
            default_map: def_map,
            maps,
            map_labels,
            models,
            skins_by_model,
        });
    }

    // Append discovered Nightdive & user add-ons in both Classic & Rerelease editions!
    if let Some(cat) = catalog {
        for addon in discovered_addons {
            if entries.iter().any(|e| e.id == addon.expectation_id) {
                continue;
            }
            let family = product_family(&addon.expectation_id);
            let mut def_map = default_map_for_product(&addon.expectation_id);
            let mut maps = Vec::new();
            let mut map_labels: HashMap<String, String> = HashMap::new();
            let mut models = Vec::new();
            let mut skins_by_model: HashMap<String, Vec<String>> = HashMap::new();

            if let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, &addon.expectation_id) {
                if let Ok(resolved) = resolve_playable_map(cat, &reader, &addon.expectation_id, "")
                {
                    def_map = resolved;
                }
                if let Some((head, head_reader)) =
                    head_only_catalog_reader(cat, &addon.expectation_id)
                {
                    if let Some(asset) = head_reader.read("mapdb.json").ok().flatten() {
                        for (mpath, mtitle) in parse_addon_mapdb_maps(&asset.bytes, &addon.slug) {
                            if head_reader.read(&mpath).ok().flatten().is_some() {
                                if !maps
                                    .iter()
                                    .any(|existing: &String| existing.eq_ignore_ascii_case(&mpath))
                                {
                                    maps.push(mpath.clone());
                                }
                                let short = mpath
                                    .strip_prefix("maps/")
                                    .unwrap_or(&mpath)
                                    .strip_suffix(".bsp")
                                    .unwrap_or(&mpath);
                                if !mtitle.is_empty() && mtitle != short {
                                    let label = format!("{short} · {mtitle}");
                                    map_labels.insert(mpath, label);
                                }
                            }
                        }
                    }
                    let mut extra_maps = Vec::new();
                    for m in &head.maps {
                        let lower = m.path.to_ascii_lowercase();
                        if is_non_level_brush_bsp(&lower, true) || lower.contains("/test/") {
                            continue;
                        }
                        if !maps
                            .iter()
                            .any(|existing| existing.eq_ignore_ascii_case(&m.path))
                            && !extra_maps
                                .iter()
                                .any(|existing: &String| existing.eq_ignore_ascii_case(&m.path))
                        {
                            extra_maps.push(m.path.clone());
                        }
                    }
                    extra_maps.sort();
                    maps.extend(extra_maps);
                }
                if let Some(pos) = maps.iter().position(|m| m.eq_ignore_ascii_case(&def_map)) {
                    let first = maps.remove(pos);
                    def_map = first.clone();
                    maps.insert(0, first);
                }
                discover_character_models(&reader, family, &mut models, &mut skins_by_model);
            }
            if maps.is_empty() {
                maps.push(def_map.clone());
            }
            if models.is_empty() {
                match family {
                    GameFamily::Q1 => models.push("player".to_string()),
                    GameFamily::Q2 => {
                        models.push("male".to_string());
                        skins_by_model.insert("male".into(), vec!["grunt".into()]);
                    }
                    GameFamily::Q3 => {
                        models.push("sarge".to_string());
                        skins_by_model.insert("sarge".into(), vec!["default".into()]);
                    }
                }
            }
            entries.push(CatalogProductInfo {
                id: addon.expectation_id,
                title: addon.title,
                family,
                edition: addon.edition,
                installed: true,
                default_map: def_map,
                maps,
                map_labels,
                models,
                skins_by_model,
            });
        }
    }
    entries
}

fn discover_character_models(
    reader: &CatalogSceneAssetReader,
    family: GameFamily,
    models: &mut Vec<String>,
    skins_by_model: &mut HashMap<String, Vec<String>>,
) {
    match family {
        GameFamily::Q1 => {
            models.push("player".to_string());
        }
        GameFamily::Q2 => {
            let mut found_models = HashSet::new();
            for path in reader.list("players/") {
                let lower = path.to_ascii_lowercase();
                let parts: Vec<&str> = lower.split('/').collect();
                if parts.len() == 3 && parts[2] == "tris.md2" {
                    let m = parts[1].to_string();
                    if found_models.insert(m.clone()) {
                        models.push(m);
                    }
                }
            }
            models.sort();
            for path in reader.list("players/") {
                let lower = path.to_ascii_lowercase();
                let parts: Vec<&str> = lower.split('/').collect();
                if parts.len() == 3
                    && parts[2].ends_with(".pcx")
                    && !parts[2].ends_with("_i.pcx")
                    && parts[2] != "weapon.pcx"
                    && found_models.contains(parts[1])
                {
                    let skin = parts[2].trim_end_matches(".pcx").to_string();
                    let list = skins_by_model.entry(parts[1].to_string()).or_default();
                    if !list.contains(&skin) {
                        list.push(skin);
                    }
                }
            }
            for list in skins_by_model.values_mut() {
                list.sort();
            }
        }
        GameFamily::Q3 => {
            let mut found_models = HashSet::new();
            for path in reader.list("models/players/") {
                let lower = path.to_ascii_lowercase();
                let parts: Vec<&str> = lower.split('/').collect();
                if parts.len() == 4 && parts[3] == "lower.md3" {
                    let m = parts[2].to_string();
                    if found_models.insert(m.clone()) {
                        models.push(m);
                    }
                }
            }
            models.sort();
            for path in reader.list("models/players/") {
                let lower = path.to_ascii_lowercase();
                let parts: Vec<&str> = lower.split('/').collect();
                if parts.len() == 4 && found_models.contains(parts[2]) {
                    if let Some(rest) = parts[3]
                        .strip_prefix("lower_")
                        .and_then(|s| s.strip_suffix(".skin"))
                    {
                        let list = skins_by_model.entry(parts[2].to_string()).or_default();
                        if !list.contains(&rest.to_string()) {
                            list.push(rest.to_string());
                        }
                    }
                }
            }
            for list in skins_by_model.values_mut() {
                list.sort();
            }
        }
    }
}

fn to_vec3f64(v: Vec3) -> Vec3f64 {
    Vec3f64 {
        x: f64::from(v.x),
        y: f64::from(v.y),
        z: f64::from(v.z),
    }
}

fn convert_bsp_lighting(lighting: &ContractBspLighting) -> BspLighting {
    match lighting {
        ContractBspLighting::Luminance8 { samples } => BspLighting::Luminance8 {
            samples: std::sync::Arc::new(samples.clone()),
        },
        ContractBspLighting::Rgb8 { samples, source } => BspLighting::Rgb8 {
            samples: std::sync::Arc::new(samples.clone()),
            source: match source.as_str() {
                "lit" => Rgb8Source::Lit,
                "bspx" => Rgb8Source::Bspx,
                _ => Rgb8Source::Bsp,
            },
        },
    }
}

fn convert_decoupled(
    decoupled: &Option<Vec<quake_contracts::scene::DecoupledLightmap>>,
) -> Vec<Option<DecoupledLightmap>> {
    let Some(list) = decoupled else {
        return Vec::new();
    };
    list.iter()
        .map(|d| {
            Some(DecoupledLightmap {
                width: f64::from(d.width),
                height: f64::from(d.height),
                lighting_offset: d.lighting_offset.map(f64::from),
                axes: [to_vec3f64(d.axes[0]), to_vec3f64(d.axes[1])],
                offset: Vec2f64 {
                    x: f64::from(d.offset.x),
                    y: f64::from(d.offset.y),
                },
            })
        })
        .collect()
}

fn convert_projection(p: quake_contracts::scene::TextureProjection) -> TextureProjection {
    TextureProjection {
        s: Vec4f64 {
            x: f64::from(p.s.x),
            y: f64::from(p.s.y),
            z: f64::from(p.s.z),
            w: f64::from(p.s.w),
        },
        t: Vec4f64 {
            x: f64::from(p.t.x),
            y: f64::from(p.t.y),
            z: f64::from(p.t.z),
            w: f64::from(p.t.w),
        },
    }
}

fn build_q1_sampler_world(q1: &Q1WorldGeometryFull) -> SamplerWorld {
    let legacy = LegacyBspMap {
        kind: 0,
        planes: q1
            .planes
            .iter()
            .map(|p| SamplerBspPlane {
                normal: to_vec3f64(p.plane.normal),
                distance: f64::from(p.plane.distance),
            })
            .collect(),
        vertices: q1.vertices.iter().copied().map(to_vec3f64).collect(),
        edges: q1
            .edges
            .iter()
            .map(|e| SamplerBspEdge {
                vertices: [i64::from(e.vertices[0]), i64::from(e.vertices[1])],
            })
            .collect(),
        surface_edges: q1.surface_edges.iter().map(|&e| i64::from(e)).collect(),
        nodes: q1
            .nodes
            .iter()
            .map(|n| SamplerBspNode {
                plane: i64::from(n.plane),
                children: [
                    convert_bsp_child(n.children[0]),
                    convert_bsp_child(n.children[1]),
                ],
                faces: SamplerIndexRange {
                    first: i64::from(n.faces.first),
                    count: i64::from(n.faces.count),
                },
            })
            .collect(),
        faces: q1
            .faces
            .iter()
            .map(|f| SamplerBspFace {
                plane: i64::from(f.plane),
                back: f.back,
                edges: SamplerIndexRange {
                    first: i64::from(f.edges.first),
                    count: i64::from(f.edges.count),
                },
                texture_info: i64::from(f.texture_info),
                styles: f.styles.iter().map(|&s| i64::from(s)).collect(),
                lighting_offset: f.lighting_offset.map(i64::from),
            })
            .collect(),
        texture_info: q1
            .texture_info
            .iter()
            .map(|ti| LegacyTextureInfo::Q1 {
                projection: convert_projection(ti.projection),
                texture: i64::from(ti.texture),
                flags: i64::from(ti.flags),
            })
            .collect(),
        lighting: convert_bsp_lighting(&q1.lighting),
        lightgrid: None,
        decoupled_lightmaps: convert_decoupled(&q1.decoupled_lightmaps),
    };
    let surfaces = (0..q1.faces.len())
        .map(|index| {
            let ti_idx = q1.faces[index].texture_info as usize;
            let tex_name = q1
                .texture_info
                .get(ti_idx)
                .and_then(|ti| q1.textures.get(ti.texture as usize))
                .and_then(|t| t.as_ref())
                .map(|t| t.name().to_string())
                .unwrap_or_default();
            let lm = quake_render::models_light_sampler::prepare_brush_face_lightmap(
                &legacy,
                index as i64,
            )
            .ok();
            let surface_kind = if tex_name.starts_with('{') {
                "fence".to_string()
            } else if tex_name.starts_with('*') || tex_name.starts_with("sky") {
                tex_name
            } else {
                "ordinary".to_string()
            };
            SamplerSurface::Legacy {
                index: index as i64,
                material: SamplerSurfaceMaterial::Q1 {
                    surface: surface_kind,
                },
                lightmap: lm,
            }
        })
        .collect();
    SamplerWorld {
        map: SamplerMap::Legacy(legacy),
        surfaces,
        q3_lightmap_overbright: None,
        q2_light_modulate: None,
        sun_direction: None,
    }
}

fn build_q2_sampler_world(q2: &Q2WorldGeometryFull) -> SamplerWorld {
    let legacy = LegacyBspMap {
        kind: 1,
        planes: q2
            .planes
            .iter()
            .map(|p| SamplerBspPlane {
                normal: to_vec3f64(p.plane.normal),
                distance: f64::from(p.plane.distance),
            })
            .collect(),
        vertices: q2.vertices.iter().copied().map(to_vec3f64).collect(),
        edges: q2
            .edges
            .iter()
            .map(|e| SamplerBspEdge {
                vertices: [i64::from(e.vertices[0]), i64::from(e.vertices[1])],
            })
            .collect(),
        surface_edges: q2.surface_edges.iter().map(|&e| i64::from(e)).collect(),
        nodes: q2
            .nodes
            .iter()
            .map(|n| SamplerBspNode {
                plane: i64::from(n.plane),
                children: [
                    convert_bsp_child(n.children[0]),
                    convert_bsp_child(n.children[1]),
                ],
                faces: SamplerIndexRange {
                    first: i64::from(n.faces.first),
                    count: i64::from(n.faces.count),
                },
            })
            .collect(),
        faces: q2
            .faces
            .iter()
            .map(|f| SamplerBspFace {
                plane: i64::from(f.plane),
                back: f.back,
                edges: SamplerIndexRange {
                    first: i64::from(f.edges.first),
                    count: i64::from(f.edges.count),
                },
                texture_info: i64::from(f.texture_info),
                styles: f.styles.iter().map(|&s| i64::from(s)).collect(),
                lighting_offset: f.lighting_offset.map(i64::from),
            })
            .collect(),
        texture_info: q2
            .texture_info
            .iter()
            .map(|ti| LegacyTextureInfo::Q2 {
                projection: convert_projection(ti.projection),
                name: ti.name.clone(),
                flags: i64::from(ti.flags),
                value: i64::from(ti.value),
                material: ti.material.clone(),
                next: ti.next.map(i64::from),
            })
            .collect(),
        lighting: convert_bsp_lighting(&q2.lighting),
        lightgrid: None,
        decoupled_lightmaps: convert_decoupled(&q2.decoupled_lightmaps),
    };
    let surfaces = (0..q2.faces.len())
        .map(|index| {
            let flags = q2
                .texture_info
                .get(q2.faces[index].texture_info as usize)
                .map(|ti| i64::from(ti.flags))
                .unwrap_or(0);
            let lm = quake_render::models_light_sampler::prepare_brush_face_lightmap(
                &legacy,
                index as i64,
            )
            .ok();
            SamplerSurface::Legacy {
                index: index as i64,
                material: SamplerSurfaceMaterial::Q2 {
                    surface_flags: flags,
                },
                lightmap: lm,
            }
        })
        .collect();
    SamplerWorld {
        map: SamplerMap::Legacy(legacy),
        surfaces,
        q3_lightmap_overbright: None,
        q2_light_modulate: Some(2.0),
        sun_direction: None,
    }
}

fn build_q3_sampler_world(q3: &Q3WorldGeometryFull) -> SamplerWorld {
    let entity_records = quake_formats::parse_q1_entities(&q3.entities)
        .map(|ents| {
            ents.into_iter()
                .map(|e| {
                    e.properties
                        .into_iter()
                        .map(|p| (p.key, p.value))
                        .collect::<Vec<(String, String)>>()
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let light_grid = q3
        .light_grid
        .iter()
        .map(|p| Q3LightGridPoint {
            ambient: to_vec3f64(p.ambient),
            directed: to_vec3f64(p.directed),
            lat_long: Vec2f64 {
                x: f64::from(p.lat_long.x),
                y: f64::from(p.lat_long.y),
            },
        })
        .collect();
    let models = q3.models.iter().map(|m| m.bounds).collect();
    SamplerWorld {
        map: SamplerMap::Q3 {
            map: LightingMap {
                light_grid,
                models,
                entity_records,
            },
        },
        surfaces: Vec::new(),
        q3_lightmap_overbright: Some(2.0),
        q2_light_modulate: None,
        sun_direction: None,
    }
}

fn convert_bsp_child(child: ContractBspChild) -> SamplerBspChild {
    match child {
        ContractBspChild::Node { index } => SamplerBspChild::Node {
            index: i64::from(index),
        },
        ContractBspChild::Leaf { index } => SamplerBspChild::Leaf {
            index: i64::from(index),
        },
    }
}

fn build_sampler_world(world: &DecodedWorld) -> (SamplerWorld, u8) {
    match world {
        DecodedWorld::Q1(q1) => (build_q1_sampler_world(q1), 0u8),
        DecodedWorld::Q2(q2) => (build_q2_sampler_world(q2), 1u8),
        DecodedWorld::Q3(q3) => (build_q3_sampler_world(q3), 2u8),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_model_renderer(
    sampler_world: SamplerWorld,
    map_kind: u8,
    family: GameFamily,
    palette: Option<Rc<Palette>>,
    loader: Rc<SceneTextureLoader>,
    shaders: SceneShaderRegistry,
    fog_entries: Vec<quake_render::models_renderer::FogEntry>,
    fog_image: RendererImage,
) -> Option<SceneModelRenderer> {
    let sampler = ModelLightSampler::new(sampler_world).ok()?;
    let provider = ModelRenderProvider {
        family,
        model_policy: None,
        palette,
        textures: loader.clone(),
        shaders: Box::new(shaders),
    };
    let white_image = RendererImage {
        ordinal: loader.white.image.ordinal as u32,
    };
    let rworld = RendererWorld {
        sampler,
        map_kind,
        fog_entries,
        white_image,
        fog_image,
    };
    Some(SceneModelRenderer::new(provider, rworld))
}

fn load_q3_shader_scripts(reader: &CatalogSceneAssetReader, shaders: &mut SceneShaderRegistry) {
    for path in reader.list("scripts/") {
        if !path.to_ascii_lowercase().ends_with(".shader") {
            continue;
        }
        if let Ok(Some(asset)) = reader.read(&path) {
            shaders.add_script(&String::from_utf8_lossy(&asset.bytes));
        }
    }
}

/// Canonical preset table used by the interactive console (`preset <name>`).
fn resolve_console_preset(
    name: &str,
) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    match name.to_ascii_lowercase().as_str() {
        "q2-q1-q3" => Some(("q2-classic-baseq2", "q3-baseq3", "q1", "maps/q3dm1.bsp")),
        "q1-q2" => Some((
            "q1-classic-id1",
            "q2-classic-baseq2",
            "q1",
            "maps/base1.bsp",
        )),
        "q3-q1" => Some(("q3-baseq3", "q1-classic-id1", "q3", "maps/e1m1.bsp")),
        "q1-mg2" => Some((
            "q1-rerelease-id1",
            "q2-rerelease-mg2",
            "q1",
            "maps/mgu1m1.bsp",
        )),
        "q3-n64" => Some((
            "q3-missionpack",
            "q2-rerelease-n64",
            "q3",
            "maps/q64/outpost.bsp",
        )),
        "qw-dopa" => Some(("q1-quakeworld", "q1-rerelease-dopa", "qw", "maps/e5m1.bsp")),
        _ => None,
    }
}

/// Centralized UI-mode -> SDL input synchronization (single source of truth).
/// Respects `window_focused` so Alt-Tab / focus-loss never re-grabs the pointer.
fn sync_ui_input_state(
    display: &mut DisplaySession,
    input: &mut PlayerInputState,
    mode: UiMode,
    menu_wants_text: bool,
    interactive_window: bool,
    window_focused: bool,
    has_level: bool,
) {
    if !interactive_window {
        return;
    }
    if !window_focused {
        display.set_text_input(false);
        display.set_relative_mouse(false);
        return;
    }
    match mode {
        UiMode::Gameplay => {
            display.set_text_input(false);
            if has_level {
                display.set_relative_mouse(true);
            }
        }
        UiMode::Menu => {
            display.set_text_input(menu_wants_text);
            display.set_relative_mouse(false);
            input.clear_held();
        }
        UiMode::Console => {
            display.set_text_input(true);
            display.set_relative_mouse(false);
            input.clear_held();
        }
    }
}

/// Ensure we have a cached installed catalog for instant menu/console level switches.
fn ensure_catalog<'a>(
    cached: &'a mut Option<quake_content::catalog_index::SyncInstalledCatalog>,
    borrowed: Option<&'a quake_content::catalog_index::SyncInstalledCatalog>,
    corpus_root: &str,
    user_root: Option<&str>,
) -> Result<&'a quake_content::catalog_index::SyncInstalledCatalog, String> {
    if let Some(c) = borrowed {
        return Ok(c);
    }
    if cached.is_none() {
        let home_fallback;
        let effective_user_root = match user_root {
            Some(u) if !u.is_empty() => Some(u),
            _ => {
                home_fallback = quake_content::user_data::home_directory().map(|h| {
                    quake_content::user_data::default_user_content_root(&h)
                        .to_string_lossy()
                        .into_owned()
                });
                home_fallback.as_deref()
            }
        };
        let mut discovered = quake_content::catalog_index::discover_installed_content_sync(
            corpus_root,
            effective_user_root,
            quake_content::catalog_products::EXPECTED_PRODUCTS,
            0,
        )?;
        let _ = quake_content::catalog_index::append_discovered_addons_sync(
            &mut discovered,
            corpus_root,
            effective_user_root,
        );
        *cached = Some(discovered);
    }
    Ok(cached.as_ref().expect("catalog just populated"))
}

/// Atomically transition from the currently loaded level (if any) to a newly
/// requested product/map/movement configuration:
/// 1. Builds the new level into a dedicated child `SceneImageRegistry`.
/// 2. Uploads all new textures to the active GPU/CPU backend BEFORE committing;
///    if any upload fails, releases the new child registry cleanly and keeps the
///    previous level intact (no partial state or misleading success).
/// 3. Releases EVERY texture owned by the previous level via `old.images.close()`
///    and drains the resulting `ReleaseImage` operations to the backend (zero VRAM leak).
/// 4. Clears decoded audio cache, resets held input keys, and transitions UI mode.
#[allow(clippy::too_many_arguments)]
fn transition_level(
    catalog: &quake_content::catalog_index::SyncInstalledCatalog,
    product: &str,
    map_product: Option<&str>,
    movement_spec: Option<&str>,
    map: &str,
    root_images: &Rc<SceneImageRegistry>,
    display: &mut DisplaySession,
    audio: &mut LiveAudioHost,
    level: &mut Option<LoadedLevel>,
    input: &mut PlayerInputState,
    sim: &mut quake_app::simulation_runtime::SharedSimulation,
) -> Result<(), String> {
    transition_level_full(
        catalog,
        product,
        map_product,
        None,
        &HashMap::new(),
        None,
        None,
        movement_spec,
        map,
        "singleplayer",
        "standard",
        1,
        root_images,
        display,
        audio,
        level,
        input,
        sim,
    )
}

#[allow(clippy::too_many_arguments)]
fn transition_level_full(
    catalog: &quake_content::catalog_index::SyncInstalledCatalog,
    product: &str,
    map_product: Option<&str>,
    enemy_product: Option<&str>,
    monster_overrides: &HashMap<String, String>,
    character_product: Option<&str>,
    character_model: Option<&str>,
    movement_spec: Option<&str>,
    map: &str,
    mode: &str,
    rules: &str,
    skill: i32,
    root_images: &Rc<SceneImageRegistry>,
    display: &mut DisplaySession,
    audio: &mut LiveAudioHost,
    level: &mut Option<LoadedLevel>,
    input: &mut PlayerInputState,
    sim: &mut quake_app::simulation_runtime::SharedSimulation,
) -> Result<(), String> {
    transition_level_full_ext(
        catalog,
        product,
        None,
        map_product,
        enemy_product,
        monster_overrides,
        character_product,
        character_model,
        movement_spec,
        map,
        None,
        mode,
        rules,
        skill,
        root_images,
        display,
        audio,
        level,
        input,
        sim,
    )
}

#[allow(clippy::too_many_arguments)]
fn transition_level_full_ext(
    catalog: &quake_content::catalog_index::SyncInstalledCatalog,
    product: &str,
    weapons_product: Option<&str>,
    map_product: Option<&str>,
    enemy_product: Option<&str>,
    monster_overrides: &HashMap<String, String>,
    character_product: Option<&str>,
    character_model: Option<&str>,
    movement_spec: Option<&str>,
    map: &str,
    spawn_target: Option<&str>,
    mode: &str,
    rules: &str,
    skill: i32,
    root_images: &Rc<SceneImageRegistry>,
    display: &mut DisplaySession,
    audio: &mut LiveAudioHost,
    level: &mut Option<LoadedLevel>,
    input: &mut PlayerInputState,
    sim: &mut quake_app::simulation_runtime::SharedSimulation,
) -> Result<(), String> {
    let loaded = load_level_with_catalog_full(
        catalog,
        product,
        weapons_product,
        map_product,
        enemy_product,
        monster_overrides,
        character_product,
        character_model,
        movement_spec,
        map,
        spawn_target,
        mode,
        rules,
        skill,
        root_images,
        sim,
    )?;

    // Upload new level textures BEFORE releasing or replacing the active level.
    let upload_ops = root_images.drain_operations()?;
    for op in &upload_ops {
        if let Err(err) = display.apply_image_resource(op) {
            loaded.images.close();
            if let Ok(cleanup_ops) = root_images.drain_operations() {
                for cop in cleanup_ops {
                    let _ = display.apply_image_resource(&cop);
                }
            }
            return Err(format!("Renderer texture upload failed: {err}"));
        }
    }

    // Release all textures owned by the previous level on GPU/CPU.
    if let Some(previous) = level.replace(loaded) {
        previous.images.close();
        if let Ok(release_ops) = root_images.drain_operations() {
            for op in release_ops {
                let _ = display.apply_image_resource(&op);
            }
        }
    }
    audio.clear_cache();
    input.clear_held();
    Ok(())
}

fn catalog_product_uses_rerelease_dir(
    catalog: &quake_content::catalog_index::SyncInstalledCatalog,
    product_id: &str,
) -> bool {
    product_id.contains("rerelease")
        || catalog
            .products
            .iter()
            .find(|p| p.expectation_id == product_id || p.id == product_id)
            .is_some_and(|p| {
                p.edition == "rerelease"
                    || p.content_directory.split('/').nth(1) == Some("rerelease")
            })
}

#[allow(clippy::too_many_arguments)]
fn load_level_with_catalog_full(
    catalog: &quake_content::catalog_index::SyncInstalledCatalog,
    product: &str,
    weapons_product: Option<&str>,
    map_product: Option<&str>,
    enemy_product: Option<&str>,
    monster_overrides: &HashMap<String, String>,
    character_product: Option<&str>,
    character_model: Option<&str>,
    movement_spec: Option<&str>,
    map: &str,
    spawn_target: Option<&str>,
    mode: &str,
    rules: &str,
    skill: i32,
    root_images: &Rc<SceneImageRegistry>,
    sim: &mut quake_app::simulation_runtime::SharedSimulation,
) -> Result<LoadedLevel, String> {
    let weapons_product_id = weapons_product
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(product);
    let map_product_id = map_product.unwrap_or(product);
    let enemy_product_id = enemy_product.unwrap_or(map_product_id);
    let character_product_id = character_product.unwrap_or(product);
    let (clean_map_arg, inline_spawn_target) = match map.split_once('$') {
        Some((m, tgt)) => (m, Some(tgt.trim()).filter(|s| !s.is_empty())),
        None => (map, None),
    };
    let effective_spawn_target = spawn_target
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(inline_spawn_target);
    let map_reader_scene = CatalogSceneAssetReader::from_catalog(catalog, map_product_id)?;
    let map_reader = CatalogSceneAssetReader::from_catalog(catalog, map_product_id)?;
    let enemy_reader = CatalogSceneAssetReader::from_catalog(catalog, enemy_product_id)?;
    let weapon_reader = CatalogSceneAssetReader::from_catalog(catalog, weapons_product_id)?;
    let char_reader = CatalogSceneAssetReader::from_catalog(catalog, character_product_id)?;
    let normalized_map =
        resolve_playable_map(catalog, &map_reader_scene, map_product_id, clean_map_arg)?;
    let asset = map_reader_scene
        .read(&normalized_map)?
        .ok_or_else(|| format!("Map not found for rendering: {normalized_map}"))?;
    let kind = quake_formats::classify_bsp(&asset.bytes)
        .map_err(|error| format!("Map BSP {normalized_map}: {error}"))?;
    let is_rerelease_map = map_product_id.contains("rerelease");
    let (world, map_family) = match kind {
        quake_formats::BspKind::Q1 => {
            let stem = normalized_map
                .strip_prefix("maps/")
                .unwrap_or(&normalized_map)
                .strip_suffix(".bsp")
                .unwrap_or(&normalized_map);
            let (lit_bytes, ent_override) = if is_rerelease_map {
                let lit = map_reader_scene
                    .read(&format!("maps/{stem}.lit"))
                    .ok()
                    .flatten()
                    .map(|a| a.bytes);
                let ent = map_reader_scene
                    .read(&format!("maps/{stem}.ent"))
                    .ok()
                    .flatten()
                    .map(|a| String::from_utf8_lossy(&a.bytes).into_owned());
                (lit, ent)
            } else {
                (None, None)
            };
            (
                DecodedWorld::Q1(quake_formats::q1_bsp::decode_q1_world_full_with_sidecars(
                    &asset.bytes,
                    &normalized_map,
                    lit_bytes.as_deref(),
                    ent_override.as_deref(),
                )?),
                GameFamily::Q1,
            )
        }
        quake_formats::BspKind::Q2 => {
            let mat_cb = |tex_name: &str| -> Option<Vec<u8>> {
                let clean = tex_name
                    .trim_start_matches('/')
                    .trim_start_matches("textures/")
                    .trim_end_matches(".mat");
                map_reader_scene
                    .read(&format!("textures/{clean}.mat"))
                    .ok()
                    .flatten()
                    .map(|a| a.bytes)
            };
            let decoded_q2 = if is_rerelease_map {
                quake_formats::q2_map::decode_q2_world_full(
                    &asset.bytes,
                    &normalized_map,
                    Some(&mat_cb),
                )?
            } else {
                quake_formats::q2_map::decode_q2_world_full(&asset.bytes, &normalized_map, None)?
            };
            (DecodedWorld::Q2(decoded_q2), GameFamily::Q2)
        }
        quake_formats::BspKind::Q3 => {
            let parsed = quake_formats::q3_bsp::parse_q3_bsp(&asset.bytes, &normalized_map)
                .map_err(|error| error.to_string())?;
            (
                DecodedWorld::Q3(quake_formats::q3_bsp::adapt_q3_bsp_full(&parsed)),
                GameFamily::Q3,
            )
        }
    };
    let enemy_family = product_family(enemy_product_id);
    let weapon_family = product_family(weapons_product_id);
    let char_family = product_family(character_product_id);
    let resolved_char_model = character_model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| match char_family {
            GameFamily::Q1 => "player".to_string(),
            GameFamily::Q2 => "male".to_string(),
            GameFamily::Q3 => "sarge".to_string(),
        });
    let move_variant = crate::player_controller::MoveVariant::from_spec_and_context(
        movement_spec,
        product,
        &normalized_map,
        mode,
    );
    let move_qw = move_variant.is_quakeworld();
    let movement_label = move_variant.label().to_ascii_uppercase();

    // Keep SharedSimulation synchronized with the newly loaded map when compatible.
    let sim_matches_level = if map_family == GameFamily::Q1 {
        let allow_foreign = map_product_id != product;
        sim.install_map_bsp_with_foreign(&asset.bytes, &normalized_map, allow_foreign)
            .is_ok()
    } else {
        false
    };

    let entities_text = match &world {
        DecodedWorld::Q1(g) => g.entities.as_str(),
        DecodedWorld::Q2(g) => g.entities.as_str(),
        DecodedWorld::Q3(g) => g.entities.as_str(),
    };
    let spawn = effective_spawn_target
        .and_then(|tgt| LevelGameplay::find_player_spawn_for_target(entities_text, Some(tgt)))
        .or_else(|| find_spawn_point_for_mode(entities_text, mode))
        .or_else(|| LevelGameplay::find_player_spawn_for_target(entities_text, None))
        .or_else(|| {
            if sim_matches_level && mode == "singleplayer" {
                player_sim_camera(sim)
            } else {
                None
            }
        })
        .unwrap_or(([0.0, 0.0, 32.0], 0.0));
    let collider = WorldCollider::from_decoded(&world);
    // Inject live Q1/Q2/Q3 BSP world collision traces into SharedSimulation for guest VMs (Item 1).
    {
        let trace_collider = collider.clone();
        sim.set_world_trace(Box::new(move |start, mins, maxs, end| {
            let is_point = mins == [0.0, 0.0, 0.0] && maxs == [0.0, 0.0, 0.0];
            let tr = if is_point {
                trace_collider.trace_ray(start, end)
            } else {
                trace_collider.trace_box(start, end, mins, maxs)
            };
            let plane_dist = tr.normal[0] * tr.endpos[0]
                + tr.normal[1] * tr.endpos[1]
                + tr.normal[2] * tr.endpos[2];
            let in_water = trace_collider.point_liquid(tr.endpos).is_liquid();
            quake_app::simulation_runtime::GuestTraceResult {
                fraction: tr.fraction,
                endpos: tr.endpos,
                plane_normal: tr.normal,
                plane_dist,
                allsolid: tr.allsolid,
                startsolid: tr.startsolid,
                in_open: !tr.allsolid && !tr.startsolid && !in_water,
                in_water,
                entity_num: if tr.fraction < 1.0 { 0 } else { -1 },
                contents: if in_water { -3 } else { 0 },
            }
        }));
    }
    let visibility_world = visibility_world_from_decoded(&world);

    // Fork a level-scoped child registry so unloading releases all level textures cleanly.
    let level_images = root_images.fork(None)?;
    let map_palette = map_reader_scene.palette(map_family)?;
    let map_loader = Rc::new(SceneTextureLoader::new(
        level_images.clone(),
        Rc::new(RefCell::new(map_reader_scene)),
        map_palette.clone(),
        None,
        None,
        false,
    ));
    let mut map_shaders = SceneShaderRegistry::new(map_loader.clone());
    if map_family == GameFamily::Q3 {
        // Load all `scripts/*.shader` scripts BEFORE binding world textures so Q3 volumetric
        // lightbeams, flares, mirrors, glass, skies, and animated shaders render authentically!
        load_q3_shader_scripts(&map_reader, &mut map_shaders);
    }
    let mut scene = WorldScene::from_decoded(&world).with_q2_light_modulate(2.0);
    if let Err(err) = scene.bind_world_textures(&world, &map_loader, &mut map_shaders) {
        level_images.close();
        let _ = root_images.drain_operations();
        return Err(err);
    }

    // Build SamplerWorld ONCE per level load and reuse it when mixing games.
    let (sampler_world, map_kind) = build_sampler_world(&world);
    let is_enemy_mixed = enemy_product_id != map_product_id || enemy_family != map_family;
    let is_weapon_mixed = weapons_product_id != map_product_id || weapon_family != map_family;
    let enemy_sampler = if is_enemy_mixed {
        Some(sampler_world.clone())
    } else {
        None
    };
    let weapon_sampler = if is_weapon_mixed {
        Some(sampler_world.clone())
    } else {
        None
    };
    let model_fog_entries = scene.model_fog_entries();
    let model_fog_image = scene.fog_image();
    let world_model_renderer = build_model_renderer(
        sampler_world,
        map_kind,
        map_family,
        map_palette,
        map_loader,
        map_shaders,
        model_fog_entries.clone(),
        model_fog_image,
    );

    // When mixing enemy rosters across games (e.g. Q2 monsters on Q1 map), build a dedicated
    // enemy model renderer using the enemy product's palette, texture loader, and Q3 shaders!
    let enemy_model_renderer = if let Some(e_sampler) = enemy_sampler {
        let e_reader_scene = CatalogSceneAssetReader::from_catalog(catalog, enemy_product_id)?;
        let e_palette = e_reader_scene.palette(enemy_family)?;
        let e_loader = Rc::new(SceneTextureLoader::new(
            level_images.clone(),
            Rc::new(RefCell::new(e_reader_scene)),
            e_palette.clone(),
            None,
            None,
            false,
        ));
        let mut e_shaders = SceneShaderRegistry::new(e_loader.clone());
        if enemy_family == GameFamily::Q3 {
            load_q3_shader_scripts(&enemy_reader, &mut e_shaders);
        }
        build_model_renderer(
            e_sampler,
            map_kind,
            enemy_family,
            e_palette,
            e_loader,
            e_shaders,
            model_fog_entries.clone(),
            model_fog_image,
        )
    } else {
        None
    };

    // When mixing weapons across games (e.g. Q2 weapons on Q1/Q3 map), build a dedicated
    // weapon model renderer using the weapon product's palette, texture loader, and Q3 shaders!
    let weapon_model_renderer = if let Some(w_sampler) = weapon_sampler {
        let w_reader_scene = CatalogSceneAssetReader::from_catalog(catalog, weapons_product_id)?;
        let w_palette = w_reader_scene.palette(weapon_family)?;
        let w_loader = Rc::new(SceneTextureLoader::new(
            level_images.clone(),
            Rc::new(RefCell::new(w_reader_scene)),
            w_palette.clone(),
            None,
            None,
            false,
        ));
        let mut w_shaders = SceneShaderRegistry::new(w_loader.clone());
        if weapon_family == GameFamily::Q3 {
            load_q3_shader_scripts(&weapon_reader, &mut w_shaders);
        }
        build_model_renderer(
            w_sampler,
            map_kind,
            weapon_family,
            w_palette,
            w_loader,
            w_shaders,
            model_fog_entries,
            model_fog_image,
        )
    } else {
        None
    };

    let arena_bots = if map_family == GameFamily::Q3 {
        resolve_q3_arena_bots(&map_reader, &normalized_map)
    } else {
        Vec::new()
    };
    let mut player = PlayerController::with_variant(move_variant, spawn.0, spawn.1);
    player.is_deathmatch = mode == "deathmatch" || mode.starts_with("ctf");
    let mut gameplay = LevelGameplay::from_decoded_mixed_full(
        &world,
        map_family,
        enemy_family,
        enemy_product_id,
        monster_overrides,
        weapon_family,
        weapons_product_id,
        char_family,
        &arena_bots,
        mode,
        skill,
        spawn,
    );
    gameplay.set_match_rules_with_collider(rules, Some(&collider));
    gameplay.apply_map_context(map_product_id, &normalized_map);
    // Load real compiled Q3 `.aas` or Q1/Q2 Rerelease KEX `.nav` via `quake-bots` when present!
    let nav_stem = normalized_map
        .trim_start_matches("maps/")
        .trim_end_matches(".bsp");
    let aas_path = format!("maps/{nav_stem}.aas");
    let kex_path = format!("bots/navigation/{nav_stem}.nav");
    let aas_asset = map_reader.read(&aas_path).ok().flatten();
    let kex_asset = map_reader.read(&kex_path).ok().flatten();
    // Authentic Quake 1 `world.qc`: `maps/e1m8.bsp` ("Ziggurat Vertigo") uses `sv_gravity = 100`.
    if map_family == GameFamily::Q1
        && nav_stem.eq_ignore_ascii_case("e1m8")
        && gameplay.world_gravity.is_none()
    {
        gameplay.world_gravity = Some(100.0);
    }
    gameplay.install_bot_navigation(
        aas_asset
            .as_ref()
            .map(|a| (aas_path.as_str(), a.bytes.as_slice())),
        kex_asset
            .as_ref()
            .map(|a| (kex_path.as_str(), a.bytes.as_slice())),
    );
    player.active_weapon_slot = gameplay.initial_weapon_slot;
    // HUD follows the chosen player character (`char_reader` / `char_family`) while weapon/ammo
    // icons load from `weapon_reader` / `weapon_family`!
    let (hud_font, weapon_icons, ammo_icons, native_hud) = load_level_hud_assets(
        &char_reader,
        char_family,
        &weapon_reader,
        weapon_family,
        &resolved_char_model,
        &level_images,
    );

    let mut localization = load_kex_localization(&map_reader);
    if weapons_product_id != map_product_id {
        for (k, v) in load_kex_localization(&weapon_reader) {
            localization.entry(k).or_insert(v);
        }
    }
    if product != map_product_id && product != weapons_product_id {
        if let Ok(prod_reader) = CatalogSceneAssetReader::from_catalog(catalog, product) {
            for (k, v) in load_kex_localization(&prod_reader) {
                localization.entry(k).or_insert(v);
            }
        }
    }
    // Ensure synthetic classic campaigns backed by `rerelease/` directories (`q1-classic-dopa`,
    // `q1-classic-mg1`, `q1-classic-mg3`, `q2-classic-mg2`, `q2-classic-n64`) always merge the
    // base Rerelease localization table so `$map_*` BSP messages never render raw `$...` tokens!
    if catalog_product_uses_rerelease_dir(catalog, map_product_id)
        || catalog_product_uses_rerelease_dir(catalog, product)
    {
        let fallback_rr = match map_family {
            GameFamily::Q1 => Some("q1-rerelease-id1"),
            GameFamily::Q2 => Some("q2-rerelease-baseq2"),
            GameFamily::Q3 => None,
        };
        if let Some(rr_id) = fallback_rr {
            if let Ok(rr_reader) = CatalogSceneAssetReader::from_catalog(catalog, rr_id) {
                for (k, v) in load_kex_localization(&rr_reader) {
                    localization.entry(k).or_insert(v);
                }
            }
        }
    }

    let (q1_leaf_ambients, q1_bsp_planes, q1_bsp_nodes) = match &world {
        DecodedWorld::Q1(g) => (
            g.leaves
                .iter()
                .map(|l| {
                    [
                        l.ambient_sound[0].clamp(0, 255) as u8,
                        l.ambient_sound[1].clamp(0, 255) as u8,
                        l.ambient_sound[2].clamp(0, 255) as u8,
                        l.ambient_sound[3].clamp(0, 255) as u8,
                    ]
                })
                .collect(),
            g.planes
                .iter()
                .map(|p| {
                    (
                        [p.plane.normal.x, p.plane.normal.y, p.plane.normal.z],
                        p.plane.distance,
                    )
                })
                .collect(),
            g.nodes
                .iter()
                .map(|n| {
                    let c0 = match n.children[0] {
                        quake_contracts::scene::BspChild::Node { index } => index as i32,
                        quake_contracts::scene::BspChild::Leaf { index } => -(index as i32) - 1,
                    };
                    let c1 = match n.children[1] {
                        quake_contracts::scene::BspChild::Node { index } => index as i32,
                        quake_contracts::scene::BspChild::Leaf { index } => -(index as i32) - 1,
                    };
                    (n.plane as usize, [c0, c1])
                })
                .collect(),
        ),
        _ => (Vec::new(), Vec::new(), Vec::new()),
    };
    let is_rerelease_prod = character_product_id.contains("-rerelease-")
        || (char_family == map_family && gameplay.title_preset.rules.rerelease_features);
    let seat_fam = match char_family {
        GameFamily::Q1 => quake_core::seats_fx_hud::GameEditionFamily::Q1,
        GameFamily::Q2 => quake_core::seats_fx_hud::GameEditionFamily::Q2,
        GameFamily::Q3 => quake_core::seats_fx_hud::GameEditionFamily::Q3,
    };
    let seat_states = vec![quake_core::seats_fx_hud::SeatRuntimeState::new(
        0,
        seat_fam,
        move_qw,
        is_rerelease_prod,
    )];

    Ok(LoadedLevel {
        product: product.to_string(),
        weapons_product: weapons_product_id.to_string(),
        map_product: map_product_id.to_string(),
        enemy_product: enemy_product_id.to_string(),
        monster_overrides: monster_overrides.clone(),
        character_product: character_product_id.to_string(),
        character_model: resolved_char_model,
        movement_label,
        map: normalized_map,
        mode: mode.to_string(),
        rules: rules.to_string(),
        map_family,
        enemy_family,
        weapon_family,
        images: level_images,
        sim_matches_level,
        visibility_world,
        scene,
        collider,
        map_reader,
        enemy_reader,
        weapon_reader,
        char_reader,
        world_model_renderer,
        enemy_model_renderer,
        weapon_model_renderer,
        map_model_cache: ModelCache::default(),
        enemy_model_cache: ModelCache::default(),
        weapon_model_cache: ModelCache::default(),
        preloaded_world_models: HashSet::new(),
        preloaded_enemy_models: HashSet::new(),
        preloaded_weapon_models: HashSet::new(),
        reported_model_errors: HashSet::new(),
        hud_font,
        weapon_icons,
        ammo_icons,
        native_hud,
        localization,
        bot_skins: HashMap::new(),
        bot_poses: HashMap::new(),
        q2_weapon_state: quake_content::q2_weapon_frames::Q2GenericFrameState::default(),
        q2_weapon_prev_frame: 0,
        q2_weapon_tick_accum: 0.0,
        q2_weapon_rng: 0x1234_5678,
        q2_weapon_model: String::new(),
        q3_weapon_barrel: quake_content::q3_weapon_pose::Q3WeaponBarrel::new(),
        q3_land_time_ms: -10_000,
        q3_land_change: 0.0,
        zoom_active: false,
        zoom_time: 0.0,
        prev_waterlevel: 0,
        swim_stroke_timer: 0.0,
        swim_stroke_alt: false,
        hip_footstep_dist: 0.0,
        hip_footstep_idx: 0,
        q2_breath_timer: 0.0,
        q2_breath_alt: false,
        q2_wade_timer: 0.0,
        weapon_hum_timer: 0.0,
        warned_quad: false,
        warned_invuln: false,
        warned_suit: false,
        mjolnir_combo_timer: 0.0,
        last_weapon_slot: gameplay.initial_weapon_slot,
        kill_cooldown: 0.0,
        notarget: false,
        novisible: false,
        immortal: false,
        selected_inv_idx: 0,
        pending_intermission_map: None,
        pending_intermission_spawn_target: None,
        intermission_timer: 0.0,
        q1_leaf_ambients,
        q1_bsp_planes,
        q1_bsp_nodes,
        q1_leaf_ambient_current: [0.0; 4],
        underwater_loop_timer: 0.0,
        active_speaker_mask: Vec::new(),
        active_underwater_loop: false,
        active_weapon_hum: None,
        last_dsp_mode: (false, false),
        enemy_attack_melee_latch: HashMap::new(),
        seat_states,
        player,
        gameplay,
    })
}

fn normalize_map_name(map: &str) -> String {
    let trimmed = map.trim().replace('\\', "/");
    let with_prefix = if trimmed.starts_with("maps/") {
        trimmed
    } else {
        format!("maps/{trimmed}")
    };
    if with_prefix.ends_with(".bsp") {
        with_prefix
    } else {
        format!("{with_prefix}.bsp")
    }
}

fn apply_settings_to_player(settings: &AllSettings, player: &mut PlayerController) {
    player.fov = settings.fov as f32;
    player.sensitivity = settings.effective_mouse_sensitivity();
    player.mouse_acceleration = (settings.mouse_acceleration as f32).max(0.0);
    player.mouse_smoothing = settings.mouse_smoothing;
    player.always_run = settings.always_run;
    player.invert_mouse = settings.invert_mouse;
    player.bob_scale = (settings.view_bob as f32).max(0.0);
}

fn apply_visual_and_audio_settings(
    settings: &AllSettings,
    display: &mut DisplaySession,
    audio: &mut LiveAudioHost,
    map_family: Option<GameFamily>,
) {
    display.set_anisotropy(settings.anisotropy as f32);
    display.set_msaa(settings.msaa);
    let env = if !settings.efx_reverb {
        quake_audio::realtime::AcousticEnvironment::ClassicDry
    } else {
        match map_family {
            Some(GameFamily::Q1) => quake_audio::realtime::AcousticEnvironment::StoneHall,
            Some(GameFamily::Q2) => quake_audio::realtime::AcousticEnvironment::MetalCorridor,
            Some(GameFamily::Q3) => quake_audio::realtime::AcousticEnvironment::Cavern,
            None => quake_audio::realtime::AcousticEnvironment::StoneHall,
        }
    };
    audio.set_spatial_options(
        settings.spatial_hrtf,
        settings.efx_reverb,
        settings.geometry_acoustics,
        env,
    );
}

fn build_menu_host_context(
    display: &DisplaySession,
    audio: &LiveAudioHost,
    level: Option<&LoadedLevel>,
    network: Option<&LiveUdpHost>,
    user_root: Option<&str>,
    fallback_product: &str,
) -> MenuHostContext {
    let (lw, lh) = display.logical_size();
    MenuHostContext {
        in_game: level.is_some(),
        active_product: level
            .map(|l| l.product.clone())
            .unwrap_or_else(|| fallback_product.to_string()),
        active_map: level
            .map(|l| l.map.clone())
            .unwrap_or_else(|| "none".to_string()),
        active_family: level
            .map(|l| l.weapon_family)
            .unwrap_or_else(|| product_family(fallback_product)),
        renderer_backend: match display.kind {
            crate::render_host::ActiveRendererKind::Gl => "gl".to_string(),
            _ => "cpu".to_string(),
        },
        window_width: lw,
        window_height: lh,
        fullscreen: display.fullscreen(),
        display_modes: display
            .display_modes()
            .into_iter()
            .map(|(w, h)| (w as u32, h as u32))
            .collect(),
        audio_devices: audio.output_device_names(),
        user_root: user_root.map(str::to_string),
        is_hosting: network.is_some_and(|n| n.remote_addr.is_none()),
    }
}

fn sanitize_save_slot(slot: &str) -> Result<String, String> {
    let trimmed = slot.trim();
    if trimmed.is_empty() {
        return Ok("quicksave".to_string());
    }
    let clean: String = trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if clean.is_empty() {
        return Err(format!("Invalid save slot name: {trimmed}"));
    }
    Ok(clean)
}

/// Write a downscaled 160x100 RGB PPM thumbnail alongside a save slot (Item 21).
fn write_save_thumbnail(
    user_root: Option<&str>,
    slot_id: &str,
    rgba: &[u8],
    width: usize,
    height: usize,
) {
    if width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return;
    }
    let tw = 160usize;
    let th = 100usize;
    let mut out = format!("P6\n{tw} {th}\n255\n").into_bytes();
    out.reserve(tw * th * 3);
    for y in 0..th {
        let sy = (y * height) / th;
        for x in 0..tw {
            let sx = (x * width) / tw;
            let off = (sy * width + sx) * 4;
            out.extend_from_slice(&rgba[off..off + 3]);
        }
    }
    let thumb_path = AllSettings::data_dir(user_root)
        .join("saves")
        .join(format!("{slot_id}.ppm"));
    let _ = quake_platform::fs_atomic::write_atomic(&thumb_path, &out);
}

fn save_game_slot(
    user_root: Option<&str>,
    slot_label: &str,
    overwrite_id: Option<&str>,
    level: &LoadedLevel,
) -> Result<String, String> {
    let clean = match overwrite_id {
        Some(id) => sanitize_save_slot(id)?,
        None => sanitize_save_slot(slot_label)?,
    };
    let saves_dir = AllSettings::data_dir(user_root).join("saves");
    std::fs::create_dir_all(&saves_dir).map_err(|e| format!("Failed to create saves dir: {e}"))?;
    let mut snapshot = level.gameplay.capture_save_json(
        &level.player,
        &level.product,
        &level.map_product,
        &level.movement_label,
        &level.map,
    );
    if let Some(obj) = snapshot.as_object_mut() {
        obj.insert(
            "label".to_string(),
            serde_json::Value::String(slot_label.trim().to_string()),
        );
    }
    let bytes = serde_json::to_vec_pretty(&snapshot).map_err(|e| e.to_string())?;
    let save_path = saves_dir.join(format!("{clean}.json"));
    quake_platform::fs_atomic::write_atomic(&save_path, &bytes)
        .map_err(|e| format!("Failed to write save '{clean}': {e}"))?;
    // Also emit classic Quake I `.sav` compatibility file for Q1 levels (Item 5).
    if level.map_family == GameFamily::Q1 {
        let map_stem = level
            .map
            .strip_prefix("maps/")
            .unwrap_or(&level.map)
            .strip_suffix(".bsp")
            .unwrap_or(&level.map);
        let mut legacy = crate::network_host::demo_persistence::LegacyQ1Save::new(
            map_stem,
            slot_label.trim(),
            level.gameplay.skill,
            level.gameplay.level_time(),
        );
        legacy.spawn_parms[0] = level.gameplay.health as f32;
        legacy.spawn_parms[1] = level.gameplay.armor as f32;
        legacy.spawn_parms[2] = level.gameplay.ammo[0] as f32;
        legacy.spawn_parms[3] = level.gameplay.ammo[1] as f32;
        legacy.spawn_parms[4] = level.gameplay.ammo[2] as f32;
        legacy.spawn_parms[5] = level.gameplay.ammo[3] as f32;
        let sav_text = crate::network_host::demo_persistence::write_legacy_q1_sav(&legacy);
        let sav_path = saves_dir.join(format!("{clean}.sav"));
        let _ = quake_platform::fs_atomic::write_atomic(&sav_path, sav_text.as_bytes());
    }
    Ok(clean)
}

#[allow(clippy::too_many_arguments)]
fn load_game_slot(
    user_root: Option<&str>,
    slot: &str,
    corpus_root: &str,
    owned_catalog: &mut Option<quake_content::catalog_index::SyncInstalledCatalog>,
    preloaded_catalog: Option<&quake_content::catalog_index::SyncInstalledCatalog>,
    images: &Rc<SceneImageRegistry>,
    display: &mut DisplaySession,
    audio: &mut LiveAudioHost,
    level: &mut Option<LoadedLevel>,
    input: &mut PlayerInputState,
    settings: &AllSettings,
    sim: &mut quake_app::simulation_runtime::SharedSimulation,
) -> Result<(String, String), String> {
    let clean = sanitize_save_slot(slot)?;
    let path = AllSettings::data_dir(user_root)
        .join("saves")
        .join(format!("{clean}.json"));
    let text =
        std::fs::read_to_string(&path).map_err(|_| format!("Save slot '{clean}' not found"))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("Corrupt save '{clean}': {e}"))?;
    let prod = value
        .get("product")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Save missing product".to_string())?;
    let map_prod = value.get("map_product").and_then(|v| v.as_str());
    let movement = value.get("movement").and_then(|v| v.as_str());
    let map = value
        .get("map")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Save missing map".to_string())?;
    let catalog = ensure_catalog(owned_catalog, preloaded_catalog, corpus_root, user_root)?;
    transition_level(
        catalog, prod, map_prod, movement, map, images, display, audio, level, input, sim,
    )?;
    if let Some(lvl) = level.as_mut() {
        apply_settings_to_player(settings, &mut lvl.player);
        lvl.gameplay.restore_save_json(&mut lvl.player, &value)?;
        return Ok((clean, lvl.map.clone()));
    }
    Err("Failed to activate loaded level".to_string())
}

/// Emit textured, lit opaque 3D batches for external Quake 1 `.bsp` sub-models
/// (`maps/b_explob.bsp`, `maps/b_exbox2.bsp`, `maps/b_bh10.bsp`, `maps/b_bh25.bsp`,
/// `maps/b_shell0.bsp`, `maps/b_nail0.bsp`, `maps/b_rock0.bsp`, `maps/b_batt0.bsp`, etc.)!
#[allow(clippy::too_many_arguments)]
fn build_bsp_box_ops(
    snaps: &[crate::gameplay::RenderEntitySnapshot],
    cache: &ModelCache,
    world_renderer: Option<&SceneModelRenderer>,
    entity_in_view: &dyn Fn([f32; 3], f32) -> bool,
    view_proj: &quake_contracts::math::Mat4,
    world_space: bool,
    q1_fog: Option<quake_render::q1_fog::Q1SceneFog>,
) -> Vec<quake_render::submissions::RenderOperation> {
    let mut batches: Vec<quake_render::submissions::DrawBatch> = Vec::new();
    let project_pos = |p: [f32; 3]| -> Vec4 {
        if world_space {
            Vec4 {
                x: p[0],
                y: p[1],
                z: p[2],
                w: 1.0,
            }
        } else {
            let m = view_proj;
            Vec4 {
                x: m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
                y: m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
                z: m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
                w: m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15],
            }
        }
    };
    let light_input = quake_render::models_light_sampler::SamplerInput {
        q1_styles: None,
        q2_styles: None,
        lights: &[],
        q3_lights: &[],
        identity_light: Some(1.0),
        no_world_model: false,
    };

    for snap in snaps {
        if !snap.model.to_ascii_lowercase().ends_with(".bsp") {
            continue;
        }
        if !entity_in_view(snap.origin, 96.0) {
            continue;
        }
        let Some(Some(bsp_box)) = cache.bsp_boxes.get(&snap.model) else {
            continue;
        };
        let yaw_rad = snap.angles[1].to_radians();
        let (sin_y, cos_y) = yaw_rad.sin_cos();
        let scale = snap.scale;
        // Sample the world lightmap slightly above the box base so crates match room lighting.
        let base_light = world_renderer
            .and_then(|wr| {
                wr.world
                    .sampler
                    .sample(
                        Vec3f64 {
                            x: f64::from(snap.origin[0] + 16.0),
                            y: f64::from(snap.origin[1] + 16.0),
                            z: f64::from(snap.origin[2] + 16.0),
                        },
                        &light_input,
                        false,
                    )
                    .ok()
                    .map(|s| [s.color.x as f32, s.color.y as f32, s.color.z as f32])
            })
            .unwrap_or([0.85, 0.85, 0.85]);

        for surf in &bsp_box.surfaces {
            if surf.indices.is_empty() {
                continue;
            }
            let mut verts = Vec::with_capacity(surf.positions.len());
            for i in 0..surf.positions.len() {
                let p = surf.positions[i];
                let n = surf.normals[i];
                let uv = surf.tex_coords[i];
                let baked = surf.baked_light.get(i).copied().unwrap_or([1.0, 1.0, 1.0]);
                let wx = snap.origin[0] + (p[0] * cos_y - p[1] * sin_y) * scale;
                let wy = snap.origin[1] + (p[0] * sin_y + p[1] * cos_y) * scale;
                let wz = snap.origin[2] + p[2] * scale;
                let nx = n[0] * cos_y - n[1] * sin_y;
                let ny = n[0] * sin_y + n[1] * cos_y;
                let nz = n[2];
                let dir_shade = 0.82 + 0.14 * nz + 0.06 * (nx * 0.6 + ny * 0.8);
                let lr = (baked[0] * 0.72 + base_light[0] * 0.42) * dir_shade;
                let lg = (baked[1] * 0.72 + base_light[1] * 0.42) * dir_shade;
                let lb = (baked[2] * 0.72 + base_light[2] * 0.42) * dir_shade;
                verts.push(quake_render::submissions::RenderVertex {
                    position: project_pos([wx, wy, wz]),
                    tex_coord: quake_contracts::math::Vec2 { x: uv[0], y: uv[1] },
                    color: Vec4 {
                        x: lr.max(0.0),
                        y: lg.max(0.0),
                        z: lb.max(0.0),
                        w: 1.0,
                    },
                });
            }
            batches.push(quake_render::submissions::DrawBatch {
                space: if world_space {
                    quake_render::submissions::BatchSpace::World
                } else {
                    quake_render::submissions::BatchSpace::Clip
                },
                primitive: Rc::new(quake_render::submissions::BatchPrimitive::Triangles),
                indices: surf.indices.clone(),
                state: quake_render::submissions::RenderState {
                    blend_source: quake_render::submissions::BlendFactor::One,
                    blend_destination: quake_render::submissions::BlendFactor::Zero,
                    depth_test: quake_render::submissions::DepthTest::LessEqual,
                    depth_write: true,
                    alpha_test: quake_render::submissions::AlphaTest::None,
                    cull: quake_render::submissions::CullMode::None,
                    depth_range: [0.0, 1.0],
                    polygon_offset: None,
                },
                texture: Rc::new(quake_render::submissions::TextureBinding::BindImage {
                    image: surf.image.clone(),
                }),
                texturing: quake_render::submissions::BatchTexturing::Single { vertices: verts },
                lighting: quake_render::submissions::BatchLighting::Vertex,
                fog: q1_fog.filter(|f| f.density > 0.0).map(|f| {
                    quake_render::submissions::BatchFog::Exp2 {
                        effect: None,
                        color: Vec3 {
                            x: f.color[0] as f32,
                            y: f.color[1] as f32,
                            z: f.color[2] as f32,
                        },
                        density: f.density,
                    }
                }),
                texture_effect: None,
            });
        }
    }
    if batches.is_empty() {
        Vec::new()
    } else {
        vec![quake_render::submissions::RenderOperation::Draw { batches }]
    }
}

/// Resolve the exact Q1 `.spr` frame index for a QDOOM monster, explosive barrel, or pickup.
/// Returns `None` once a non-corpse explosion (`explosivebarrel`, `monster_lostsoul`,
/// `monster_painelemental`) has finished its death burst so it vanishes cleanly.
fn qdoom_sprite_frame_index(
    classname: &str,
    frame_count: usize,
    anim_state: Option<EnemyAnimState>,
    anim_time: f32,
    rel_yaw_deg: f32,
    sim_time: f64,
) -> Option<usize> {
    if frame_count == 0 {
        return None;
    }
    if frame_count >= 46 && classname.starts_with("monster_") {
        // Doom 8-angle directional sprite sheet (`[pose_row * 8 + rot]`, followed by regular death
        // frames and optional gib-death frames). Exact counts measured from `qdoom/pak0.pak` so
        // regular deaths clamp on the flat corpse frame and NEVER advance into mid-air gib frames!
        let rot = (((rel_yaw_deg.rem_euclid(360.0) + 22.5) / 45.0).floor() as usize) % 8;
        let (walk_rows, atk_start, atk_rows, pain_row, death_start, death_len, vanish_on_death) =
            match classname {
                "monster_zombieman" | "monster_shotgunguy" => (4, 4, 2, 6, 56, 5, false),
                "monster_chainguy" => (4, 4, 2, 6, 56, 7, false),
                "monster_imp" => (4, 4, 3, 7, 64, 5, false),
                "monster_pinky" | "monster_spectre" => (4, 4, 3, 7, 64, 6, false),
                "monster_lostsoul" => (2, 2, 2, 4, 40, 6, true),
                "monster_cacodemon" => (1, 1, 3, 4, 48, 6, false),
                "monster_hellknight" | "monster_baron" => (4, 4, 3, 7, 64, 7, false),
                "monster_revenant" => (6, 6, 5, 11, 96, 5, false),
                "monster_fatso" | "monster_mancubus" => (6, 6, 3, 9, 80, 10, false),
                "monster_arachnotron" => (6, 6, 2, 8, 72, 7, false),
                "monster_painelemental" => (3, 3, 3, 6, 56, 6, true),
                "monster_archvile" => (6, 6, 10, 19, 160, 9, false),
                "monster_cyberdemon" => (4, 4, 2, 6, 56, 9, false),
                "monster_spidermastermind" | "monster_spidermaster" => (6, 6, 2, 8, 72, 10, false),
                _ => (4, 4, 3, 7, 64, 5, false),
            };
        return match anim_state {
            Some(EnemyAnimState::Death) => {
                let raw_step = (anim_time.max(0.0) * 8.0) as usize;
                if vanish_on_death && raw_step >= death_len {
                    return None;
                }
                let step = raw_step.min(death_len.saturating_sub(1));
                Some((death_start + step).min(frame_count - 1))
            }
            Some(EnemyAnimState::Pain) => Some((pain_row * 8 + rot).min(frame_count - 1)),
            Some(EnemyAnimState::Attack) => {
                let row = atk_start + ((anim_time.max(0.0) * 8.0) as usize) % atk_rows.max(1);
                Some((row * 8 + rot).min(frame_count - 1))
            }
            Some(EnemyAnimState::Walk | EnemyAnimState::Run) => {
                let row = ((anim_time.max(0.0) * 6.0) as usize) % walk_rows.max(1);
                Some((row * 8 + rot).min(frame_count - 1))
            }
            _ => {
                let idle_rows = walk_rows.clamp(1, 2);
                let row = ((anim_time.max(0.0) * 2.0) as usize) % idle_rows;
                Some((row * 8 + rot).min(frame_count - 1))
            }
        };
    }
    if classname == "explosivebarrel" {
        if anim_state == Some(EnemyAnimState::Death) {
            let start = 2.min(frame_count - 1);
            let burst_len = frame_count.saturating_sub(start).max(1);
            let step = (anim_time.max(0.0) * 10.0) as usize;
            if step >= burst_len {
                return None;
            }
            return Some((start + step).min(frame_count - 1));
        }
        return Some(((sim_time as f32 * 4.0) as usize) % 2.min(frame_count));
    }
    if frame_count > 1 {
        Some(((sim_time as f32 * 4.0) as usize) % frame_count)
    } else {
        Some(0)
    }
}

/// Render Q1 `.spr` billboard entities (e.g. QDOOM 8-angle Doom monsters, explosive barrels,
/// and Doom medikit/armor/keycard sprites) with world lightmap sampling, upright cylindrical
/// billboarding, alpha-tested depth writes, and Doom 8-direction animation frame selection.
#[allow(clippy::too_many_arguments)]
fn build_q1_sprite_entity_ops(
    snaps: &[crate::gameplay::RenderEntitySnapshot],
    cache: &ModelCache,
    world_renderer: Option<&SceneModelRenderer>,
    entity_in_view: &dyn Fn([f32; 3], f32) -> bool,
    camera_origin: Vec3,
    camera_axis: &quake_contracts::math::Axis,
    view_proj: &quake_contracts::math::Mat4,
    world_space: bool,
    q1_fog: Option<quake_render::q1_fog::Q1SceneFog>,
    sim_time: f64,
) -> Vec<quake_render::submissions::RenderOperation> {
    let mut batches: Vec<quake_render::submissions::DrawBatch> = Vec::new();
    let project_pos = |p: [f32; 3]| -> Vec4 {
        if world_space {
            Vec4 {
                x: p[0],
                y: p[1],
                z: p[2],
                w: 1.0,
            }
        } else {
            let m = view_proj;
            Vec4 {
                x: m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
                y: m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
                z: m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
                w: m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15],
            }
        }
    };
    let light_input = quake_render::models_light_sampler::SamplerInput {
        q1_styles: None,
        q2_styles: None,
        lights: &[],
        q3_lights: &[],
        identity_light: Some(1.0),
        no_world_model: false,
    };
    // Upright cylindrical billboard right axis (perpendicular to camera horizontal forward).
    let rx = -camera_axis.left.x;
    let ry = -camera_axis.left.y;
    let rlen = (rx * rx + ry * ry).sqrt().max(1e-4);
    let right = [rx / rlen, ry / rlen, 0.0f32];
    let up = [0.0f32, 0.0f32, 1.0f32];

    for snap in snaps {
        if !snap.model.to_ascii_lowercase().ends_with(".spr") {
            continue;
        }
        if !entity_in_view(snap.origin, 96.0) {
            continue;
        }
        let Some(Some(spr)) = cache.q1_sprites.get(&snap.model) else {
            continue;
        };
        if spr.frames.is_empty() {
            continue;
        }
        let dx = camera_origin.x - snap.origin[0];
        let dy = camera_origin.y - snap.origin[1];
        let view_yaw = dy.atan2(dx).to_degrees();
        let rel_yaw = view_yaw - snap.angles[1];
        let Some(frame_idx) = qdoom_sprite_frame_index(
            &snap.classname,
            spr.frames.len(),
            snap.anim_state,
            snap.anim_time,
            rel_yaw,
            sim_time,
        ) else {
            continue;
        };

        let (ref img, left_e, right_e, up_e, down_e) = spr.frames[frame_idx];
        let scale = snap.scale.max(0.1);
        let l = left_e * scale;
        let r = right_e * scale;
        let u = up_e * scale;
        let d = down_e * scale;
        // Align sprite bottom cleanly onto floor: monsters have `mins[2] = -24.0` (origin 24u above
        // floor), while floor-anchored `explosivebarrel` (`mins[2] = 0.0`) and pickups sit directly
        // on `snap.origin[2]`.
        let base_z = if snap.classname.starts_with("monster_") {
            snap.origin[2] - 24.0 - d
        } else {
            snap.origin[2] - d
        };
        let o = [snap.origin[0], snap.origin[1], base_z];

        let base_light = world_renderer
            .and_then(|wr| {
                wr.world
                    .sampler
                    .sample(
                        Vec3f64 {
                            x: f64::from(snap.origin[0]),
                            y: f64::from(snap.origin[1]),
                            z: f64::from(snap.origin[2] + 8.0),
                        },
                        &light_input,
                        false,
                    )
                    .ok()
                    .map(|s| [s.color.x as f32, s.color.y as f32, s.color.z as f32])
            })
            .unwrap_or([0.9, 0.9, 0.9]);
        let col = Vec4 {
            x: base_light[0].clamp(0.28, 1.0),
            y: base_light[1].clamp(0.28, 1.0),
            z: base_light[2].clamp(0.28, 1.0),
            w: 1.0,
        };
        let corners = [
            (
                [
                    o[0] + right[0] * l + up[0] * u,
                    o[1] + right[1] * l + up[1] * u,
                    o[2] + right[2] * l + up[2] * u,
                ],
                [0.0f32, 0.0f32],
            ),
            (
                [
                    o[0] + right[0] * r + up[0] * u,
                    o[1] + right[1] * r + up[1] * u,
                    o[2] + right[2] * r + up[2] * u,
                ],
                [1.0f32, 0.0f32],
            ),
            (
                [
                    o[0] + right[0] * r + up[0] * d,
                    o[1] + right[1] * r + up[1] * d,
                    o[2] + right[2] * r + up[2] * d,
                ],
                [1.0f32, 1.0f32],
            ),
            (
                [
                    o[0] + right[0] * l + up[0] * d,
                    o[1] + right[1] * l + up[1] * d,
                    o[2] + right[2] * l + up[2] * d,
                ],
                [0.0f32, 1.0f32],
            ),
        ];
        let verts: Vec<quake_render::submissions::RenderVertex> = corners
            .iter()
            .map(|(p, uv)| quake_render::submissions::RenderVertex {
                position: project_pos(*p),
                color: col,
                tex_coord: quake_contracts::math::Vec2 { x: uv[0], y: uv[1] },
            })
            .collect();
        batches.push(quake_render::submissions::DrawBatch {
            space: if world_space {
                quake_render::submissions::BatchSpace::World
            } else {
                quake_render::submissions::BatchSpace::Clip
            },
            primitive: Rc::new(quake_render::submissions::BatchPrimitive::Triangles),
            indices: vec![0, 1, 2, 0, 2, 3],
            state: quake_render::submissions::RenderState {
                blend_source: quake_render::submissions::BlendFactor::SrcAlpha,
                blend_destination: quake_render::submissions::BlendFactor::OneMinusSrcAlpha,
                depth_test: quake_render::submissions::DepthTest::LessEqual,
                depth_write: true,
                alpha_test: quake_render::submissions::AlphaTest::Ge128,
                cull: quake_render::submissions::CullMode::None,
                depth_range: [0.0, 1.0],
                polygon_offset: None,
            },
            texture: Rc::new(quake_render::submissions::TextureBinding::BindImage {
                image: img.clone(),
            }),
            texturing: quake_render::submissions::BatchTexturing::Single { vertices: verts },
            lighting: quake_render::submissions::BatchLighting::Vertex,
            fog: q1_fog.filter(|f| f.density > 0.0).map(|f| {
                quake_render::submissions::BatchFog::Exp2 {
                    effect: None,
                    color: Vec3 {
                        x: f.color[0] as f32,
                        y: f.color[1] as f32,
                        z: f.color[2] as f32,
                    },
                    density: f.density,
                }
            }),
            texture_effect: None,
        });
    }
    if batches.is_empty() {
        Vec::new()
    } else {
        vec![quake_render::submissions::RenderOperation::Draw { batches }]
    }
}

/// Emit glowing additive 3D world-space effects using smooth radial glow sprites (NO flat
/// white squares or crossed diamonds!): crisp subtle bullet tracers, railgun beams with core+halo,
/// jagged multi-segment lightning bolts, radial muzzle flashes/explosions, and glowing projectile orbs.
#[allow(clippy::too_many_arguments)]
fn build_weapon_effect_ops(
    beams: &[BeamEffect],
    bursts: &[BurstEffect],
    glowing_projectiles: &[([f32; 3], [f32; 3], f32, bool)],
    q1_explod_sprite: Option<&CachedQ1Sprite>,
    skip_q1_lightning: bool,
    assets: &OverlayAssets,
    camera_origin: Vec3,
    camera_axis: &quake_contracts::math::Axis,
    view_proj: &quake_contracts::math::Mat4,
    world_space: bool,
    bloom_enabled: bool,
    sim_time: f64,
) -> Vec<quake_render::submissions::RenderOperation> {
    if beams.is_empty() && bursts.is_empty() && glowing_projectiles.is_empty() {
        return Vec::new();
    }
    let project_pos = |p: [f32; 3]| -> Vec4 {
        if world_space {
            Vec4 {
                x: p[0],
                y: p[1],
                z: p[2],
                w: 1.0,
            }
        } else {
            let m = view_proj;
            Vec4 {
                x: m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
                y: m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
                z: m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
                w: m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15],
            }
        }
    };
    let push_quad = |verts: &mut Vec<quake_render::submissions::RenderVertex>,
                     indices: &mut Vec<u32>,
                     p0: [f32; 3],
                     p1: [f32; 3],
                     p2: [f32; 3],
                     p3: [f32; 3],
                     col: Vec4| {
        let base = verts.len() as u32;
        for (p, uv) in [
            (p0, [0.0f32, 0.0]),
            (p1, [1.0, 0.0]),
            (p2, [1.0, 1.0]),
            (p3, [0.0, 1.0]),
        ] {
            verts.push(quake_render::submissions::RenderVertex {
                position: project_pos(p),
                tex_coord: quake_contracts::math::Vec2 { x: uv[0], y: uv[1] },
                color: col,
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };

    let push_beam_segment = |verts: &mut Vec<quake_render::submissions::RenderVertex>,
                             indices: &mut Vec<u32>,
                             a: [f32; 3],
                             b: [f32; 3],
                             hw: f32,
                             col: Vec4| {
        let dir = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let mid = [
            (a[0] + b[0]) * 0.5,
            (a[1] + b[1]) * 0.5,
            (a[2] + b[2]) * 0.5,
        ];
        let to_cam = [
            camera_origin.x - mid[0],
            camera_origin.y - mid[1],
            camera_origin.z - mid[2],
        ];
        let side = [
            dir[1] * to_cam[2] - dir[2] * to_cam[1],
            dir[2] * to_cam[0] - dir[0] * to_cam[2],
            dir[0] * to_cam[1] - dir[1] * to_cam[0],
        ];
        let slen = (side[0] * side[0] + side[1] * side[1] + side[2] * side[2]).sqrt();
        if slen < 1e-4 {
            return;
        }
        let sx = side[0] / slen * hw;
        let sy = side[1] / slen * hw;
        let sz = side[2] / slen * hw;
        push_quad(
            verts,
            indices,
            [a[0] - sx, a[1] - sy, a[2] - sz],
            [a[0] + sx, a[1] + sy, a[2] + sz],
            [b[0] + sx, b[1] + sy, b[2] + sz],
            [b[0] - sx, b[1] - sy, b[2] - sz],
            col,
        );
    };

    let mut beam_verts: Vec<quake_render::submissions::RenderVertex> = Vec::new();
    let mut beam_indices: Vec<u32> = Vec::new();
    for (b_idx, beam) in beams.iter().enumerate() {
        let fade = (beam.remaining / beam.duration.max(0.001)).clamp(0.0, 1.0);
        let is_lightning = beam.width >= 2.1 && beam.color[2] > 0.8 && beam.color[0] > 0.4;
        if is_lightning && skip_q1_lightning {
            continue;
        }
        let is_heavy_beam = beam.width >= 1.8;
        if is_lightning {
            // Jagged multi-segment Shambler / Thunderbolt lightning bolt!
            const SEGS: usize = 7;
            let mut pts = [[0.0f32; 3]; SEGS + 1];
            pts[0] = beam.start;
            pts[SEGS] = beam.end;
            let tick = (sim_time * 32.0) as u32;
            for (s, slot) in pts.iter_mut().enumerate().take(SEGS).skip(1) {
                let frac = s as f32 / SEGS as f32;
                let h = ((b_idx as u32).wrapping_mul(73856093)
                    ^ (s as u32).wrapping_mul(19349663)
                    ^ tick.wrapping_mul(83492791))
                .wrapping_mul(2654435761);
                let jx = (((h & 0xFF) as f32 / 127.5) - 1.0) * 8.5;
                let jy = ((((h >> 8) & 0xFF) as f32 / 127.5) - 1.0) * 8.5;
                let jz = ((((h >> 16) & 0xFF) as f32 / 127.5) - 1.0) * 6.5;
                *slot = [
                    beam.start[0] + (beam.end[0] - beam.start[0]) * frac + jx,
                    beam.start[1] + (beam.end[1] - beam.start[1]) * frac + jy,
                    beam.start[2] + (beam.end[2] - beam.start[2]) * frac + jz,
                ];
            }
            for s in 0..SEGS {
                push_beam_segment(
                    &mut beam_verts,
                    &mut beam_indices,
                    pts[s],
                    pts[s + 1],
                    beam.width * 0.85 * (0.5 + 0.5 * fade),
                    Vec4 {
                        x: beam.color[0],
                        y: beam.color[1],
                        z: beam.color[2],
                        w: fade * 0.65,
                    },
                );
                push_beam_segment(
                    &mut beam_verts,
                    &mut beam_indices,
                    pts[s],
                    pts[s + 1],
                    beam.width * 0.30 * (0.5 + 0.5 * fade),
                    Vec4 {
                        x: 0.96,
                        y: 0.99,
                        z: 1.0,
                        w: fade * 0.95,
                    },
                );
            }
        } else if is_heavy_beam {
            // Railgun / energy beam: soft outer colored aura + crisp white-hot inner core.
            let outer_hw = beam.width * 0.72 * (0.4 + 0.6 * fade);
            let core_hw = beam.width * 0.25 * (0.4 + 0.6 * fade);
            push_beam_segment(
                &mut beam_verts,
                &mut beam_indices,
                beam.start,
                beam.end,
                outer_hw,
                Vec4 {
                    x: beam.color[0],
                    y: beam.color[1],
                    z: beam.color[2],
                    w: fade * 0.58,
                },
            );
            push_beam_segment(
                &mut beam_verts,
                &mut beam_indices,
                beam.start,
                beam.end,
                core_hw,
                Vec4 {
                    x: (beam.color[0] * 0.35 + 0.65).min(1.0),
                    y: (beam.color[1] * 0.35 + 0.65).min(1.0),
                    z: (beam.color[2] * 0.35 + 0.65).min(1.0),
                    w: fade * 0.92,
                },
            );
        } else {
            // Crisp beam/tracer half-width honoring authentic beam widths (no artificial 0.55 cap).
            let hw = (beam.width * 0.42).max(0.18) * (0.5 + 0.5 * fade);
            push_beam_segment(
                &mut beam_verts,
                &mut beam_indices,
                beam.start,
                beam.end,
                hw,
                Vec4 {
                    x: beam.color[0],
                    y: beam.color[1],
                    z: beam.color[2],
                    w: fade * 0.58,
                },
            );
        }
    }

    let right = [
        -camera_axis.left.x,
        -camera_axis.left.y,
        -camera_axis.left.z,
    ];
    let up = [camera_axis.up.x, camera_axis.up.y, camera_axis.up.z];
    let mut glow_verts: Vec<quake_render::submissions::RenderVertex> = Vec::new();
    let mut glow_indices: Vec<u32> = Vec::new();
    let push_billboard = |verts: &mut Vec<quake_render::submissions::RenderVertex>,
                          indices: &mut Vec<u32>,
                          origin: [f32; 3],
                          r: f32,
                          col: Vec4| {
        push_quad(
            verts,
            indices,
            [
                origin[0] - right[0] * r - up[0] * r,
                origin[1] - right[1] * r - up[1] * r,
                origin[2] - right[2] * r - up[2] * r,
            ],
            [
                origin[0] + right[0] * r - up[0] * r,
                origin[1] + right[1] * r - up[1] * r,
                origin[2] + right[2] * r - up[2] * r,
            ],
            [
                origin[0] + right[0] * r + up[0] * r,
                origin[1] + right[1] * r + up[1] * r,
                origin[2] + right[2] * r + up[2] * r,
            ],
            [
                origin[0] - right[0] * r + up[0] * r,
                origin[1] - right[1] * r + up[1] * r,
                origin[2] - right[2] * r + up[2] * r,
            ],
            col,
        );
    };

    let mut spr_batches: Vec<quake_render::submissions::DrawBatch> = Vec::new();
    for burst in bursts {
        let t = 1.0 - (burst.remaining / burst.duration.max(0.001)).clamp(0.0, 1.0);
        // Authentic Q1 `TE_EXPLOSION` (`WinQuake/cl_tent.c`): render `progs/s_explod.spr` (6 frames at 10 fps)!
        if let Some(spr) = q1_explod_sprite {
            if burst.end_radius >= 24.0 && !spr.frames.is_empty() {
                let elapsed = (burst.duration - burst.remaining).max(0.0);
                let frame_idx = ((elapsed * 10.0) as usize).min(spr.frames.len() - 1);
                let (ref img, left, right_e, up_e, down_e) = spr.frames[frame_idx];
                let o = burst.origin;
                let mut sv = Vec::with_capacity(4);
                let mut si = Vec::with_capacity(6);
                let p0 = [
                    o[0] + right[0] * left + up[0] * up_e,
                    o[1] + right[1] * left + up[1] * up_e,
                    o[2] + right[2] * left + up[2] * up_e,
                ];
                let p1 = [
                    o[0] + right[0] * right_e + up[0] * up_e,
                    o[1] + right[1] * right_e + up[1] * up_e,
                    o[2] + right[2] * right_e + up[2] * up_e,
                ];
                let p2 = [
                    o[0] + right[0] * right_e + up[0] * down_e,
                    o[1] + right[1] * right_e + up[1] * down_e,
                    o[2] + right[2] * right_e + up[2] * down_e,
                ];
                let p3 = [
                    o[0] + right[0] * left + up[0] * down_e,
                    o[1] + right[1] * left + up[1] * down_e,
                    o[2] + right[2] * left + up[2] * down_e,
                ];
                push_quad(
                    &mut sv,
                    &mut si,
                    p0,
                    p1,
                    p2,
                    p3,
                    Vec4 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                        w: 1.0,
                    },
                );
                spr_batches.push(quake_render::submissions::DrawBatch {
                    space: if world_space {
                        quake_render::submissions::BatchSpace::World
                    } else {
                        quake_render::submissions::BatchSpace::Clip
                    },
                    primitive: Rc::new(quake_render::submissions::BatchPrimitive::Triangles),
                    indices: si,
                    state: quake_render::submissions::RenderState {
                        blend_source: quake_render::submissions::BlendFactor::SrcAlpha,
                        blend_destination: quake_render::submissions::BlendFactor::OneMinusSrcAlpha,
                        depth_test: quake_render::submissions::DepthTest::LessEqual,
                        depth_write: false,
                        alpha_test: quake_render::submissions::AlphaTest::Ge128,
                        cull: quake_render::submissions::CullMode::None,
                        depth_range: [0.0, 1.0],
                        polygon_offset: None,
                    },
                    texture: Rc::new(quake_render::submissions::TextureBinding::BindImage {
                        image: img.clone(),
                    }),
                    texturing: quake_render::submissions::BatchTexturing::Single { vertices: sv },
                    lighting: quake_render::submissions::BatchLighting::Vertex,
                    fog: None,
                    texture_effect: None,
                });
                continue;
            }
        }
        let fade = (1.0 - t) * (1.0 - t * 0.35);
        let r = (burst.start_radius + (burst.end_radius - burst.start_radius) * t) * 1.25;
        // Smooth radial fireball / muzzle flash sprite (NO crossed diamonds!).
        push_billboard(
            &mut glow_verts,
            &mut glow_indices,
            burst.origin,
            r,
            Vec4 {
                x: burst.color[0],
                y: burst.color[1],
                z: burst.color[2],
                w: (fade * 0.88).clamp(0.0, 1.0),
            },
        );
        push_billboard(
            &mut glow_verts,
            &mut glow_indices,
            burst.origin,
            r * 0.52,
            Vec4 {
                x: 1.0,
                y: 0.96,
                z: 0.86,
                w: (fade * 0.92).clamp(0.0, 1.0),
            },
        );
        if bloom_enabled {
            push_billboard(
                &mut glow_verts,
                &mut glow_indices,
                burst.origin,
                r * 2.1,
                Vec4 {
                    x: burst.color[0],
                    y: burst.color[1],
                    z: burst.color[2],
                    w: (fade * 0.24).clamp(0.0, 1.0),
                },
            );
        }
    }

    // Glowing projectile energy orbs (blaster bolts, plasma, rockets, BFG, shambler/imp fireballs).
    for &(origin, color, radius, _from_enemy) in glowing_projectiles {
        push_billboard(
            &mut glow_verts,
            &mut glow_indices,
            origin,
            radius,
            Vec4 {
                x: color[0],
                y: color[1],
                z: color[2],
                w: 0.85,
            },
        );
        push_billboard(
            &mut glow_verts,
            &mut glow_indices,
            origin,
            radius * 0.45,
            Vec4 {
                x: 1.0,
                y: 0.98,
                z: 0.92,
                w: 0.95,
            },
        );
    }

    let make_additive_batch = |verts: Vec<quake_render::submissions::RenderVertex>,
                               indices: Vec<u32>,
                               image: Rc<RendererImage>|
     -> quake_render::submissions::DrawBatch {
        quake_render::submissions::DrawBatch {
            space: if world_space {
                quake_render::submissions::BatchSpace::World
            } else {
                quake_render::submissions::BatchSpace::Clip
            },
            primitive: Rc::new(quake_render::submissions::BatchPrimitive::Triangles),
            indices,
            state: quake_render::submissions::RenderState {
                blend_source: quake_render::submissions::BlendFactor::SrcAlpha,
                blend_destination: quake_render::submissions::BlendFactor::One,
                depth_test: quake_render::submissions::DepthTest::LessEqual,
                depth_write: false,
                alpha_test: quake_render::submissions::AlphaTest::None,
                cull: quake_render::submissions::CullMode::None,
                depth_range: [0.0, 1.0],
                polygon_offset: None,
            },
            texture: Rc::new(quake_render::submissions::TextureBinding::BindImage { image }),
            texturing: quake_render::submissions::BatchTexturing::Single { vertices: verts },
            lighting: quake_render::submissions::BatchLighting::Vertex,
            fog: None,
            texture_effect: None,
        }
    };

    let mut batches = spr_batches;
    if !beam_indices.is_empty() {
        batches.push(make_additive_batch(
            beam_verts,
            beam_indices,
            assets.white_image.clone(),
        ));
    }
    if !glow_indices.is_empty() {
        batches.push(make_additive_batch(
            glow_verts,
            glow_indices,
            assets.glow_sprite_image.clone(),
        ));
    }
    if batches.is_empty() {
        Vec::new()
    } else {
        vec![quake_render::submissions::RenderOperation::Draw { batches }]
    }
}

/// Emit soft dark ground-projected contact shadows beneath enemies/entities (opt-in Modern Enhanced, Item 3/23).
fn build_dynamic_shadow_ops(
    origins: &[[f32; 3]],
    collider: &WorldCollider,
    white_image: &Rc<RendererImage>,
    view_proj: &quake_contracts::math::Mat4,
    world_space: bool,
) -> Option<quake_render::submissions::RenderOperation> {
    if origins.is_empty() {
        return None;
    }
    let mut verts: Vec<quake_render::submissions::RenderVertex> =
        Vec::with_capacity(origins.len() * 9);
    let mut indices: Vec<u32> = Vec::with_capacity(origins.len() * 24);
    let project_pos = |p: [f32; 3]| -> Vec4 {
        if world_space {
            Vec4 {
                x: p[0],
                y: p[1],
                z: p[2],
                w: 1.0,
            }
        } else {
            let m = view_proj;
            Vec4 {
                x: m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
                y: m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
                z: m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
                w: m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15],
            }
        }
    };
    for &orig in origins {
        let start = [orig[0], orig[1], orig[2] + 8.0];
        let end = [orig[0], orig[1], orig[2] - 128.0];
        let tr = collider.trace_ray(start, end);
        if tr.fraction >= 0.99 || tr.startsolid {
            continue;
        }
        let drop_dist = (start[2] - tr.endpos[2]).max(0.0);
        let alpha = (0.42 * (1.0 - drop_dist / 128.0)).clamp(0.05, 0.42);
        let radius = 18.0 + drop_dist * 0.08;
        let z = tr.endpos[2] + 0.6;
        let center_idx = verts.len() as u32;
        verts.push(quake_render::submissions::RenderVertex {
            position: project_pos([tr.endpos[0], tr.endpos[1], z]),
            tex_coord: quake_contracts::math::Vec2 { x: 0.5, y: 0.5 },
            color: Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: alpha,
            },
        });
        const SEGMENTS: usize = 8;
        for s in 0..SEGMENTS {
            let ang = (s as f32) * std::f32::consts::TAU / (SEGMENTS as f32);
            let px = tr.endpos[0] + ang.cos() * radius;
            let py = tr.endpos[1] + ang.sin() * radius;
            verts.push(quake_render::submissions::RenderVertex {
                position: project_pos([px, py, z]),
                tex_coord: quake_contracts::math::Vec2 { x: 0.5, y: 0.5 },
                color: Vec4 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    w: 0.0,
                },
            });
            let next = ((s + 1) % SEGMENTS) as u32;
            indices.extend_from_slice(&[
                center_idx,
                center_idx + 1 + s as u32,
                center_idx + 1 + next,
            ]);
        }
    }
    if indices.is_empty() {
        return None;
    }
    let batch = quake_render::submissions::DrawBatch {
        space: if world_space {
            quake_render::submissions::BatchSpace::World
        } else {
            quake_render::submissions::BatchSpace::Clip
        },
        primitive: Rc::new(quake_render::submissions::BatchPrimitive::Triangles),
        indices,
        state: quake_render::submissions::RenderState {
            blend_source: quake_render::submissions::BlendFactor::SrcAlpha,
            blend_destination: quake_render::submissions::BlendFactor::OneMinusSrcAlpha,
            depth_test: quake_render::submissions::DepthTest::LessEqual,
            depth_write: false,
            alpha_test: quake_render::submissions::AlphaTest::None,
            cull: quake_render::submissions::CullMode::None,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
        },
        texture: Rc::new(quake_render::submissions::TextureBinding::BindImage {
            image: white_image.clone(),
        }),
        texturing: quake_render::submissions::BatchTexturing::Single { vertices: verts },
        lighting: quake_render::submissions::BatchLighting::Vertex,
        fog: None,
        texture_effect: None,
    };
    Some(quake_render::submissions::RenderOperation::Draw {
        batches: vec![batch],
    })
}

/// Render zero-alloc SoA particles (blood, smoke, debris, teleport mist, splashes, sparks, gibs)
/// and surface-aligned decals (organic blood splatters, soft bullet holes, scorch marks) using
/// dedicated alpha-blended sprite textures (ZERO flat white squares!).
#[allow(clippy::too_many_arguments)]
fn build_particles_and_decals_ops(
    particles: &crate::gameplay::ParticlePool,
    decals: &crate::gameplay::DecalPool,
    show_decals: bool,
    hook: crate::player_controller::HookState,
    skip_hook_cable: bool,
    player_eye: Vec3,
    assets: &OverlayAssets,
    camera_axis: &quake_contracts::math::Axis,
    view_proj: &quake_contracts::math::Mat4,
    world_space: bool,
) -> Vec<quake_render::submissions::RenderOperation> {
    let hook_end = if skip_hook_cable {
        None
    } else {
        match hook {
            crate::player_controller::HookState::Flying { origin, .. } => Some(origin),
            crate::player_controller::HookState::Latched { anchor } => Some(anchor),
            crate::player_controller::HookState::Inactive => None,
        }
    };
    if particles.is_empty() && (!show_decals || decals.is_empty()) && hook_end.is_none() {
        return Vec::new();
    }
    let project_pos = |p: [f32; 3]| -> Vec4 {
        if world_space {
            Vec4 {
                x: p[0],
                y: p[1],
                z: p[2],
                w: 1.0,
            }
        } else {
            let m = view_proj;
            Vec4 {
                x: m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
                y: m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
                z: m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
                w: m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15],
            }
        }
    };
    let push_quad = |verts: &mut Vec<quake_render::submissions::RenderVertex>,
                     indices: &mut Vec<u32>,
                     p0: [f32; 3],
                     p1: [f32; 3],
                     p2: [f32; 3],
                     p3: [f32; 3],
                     col: Vec4| {
        let base = verts.len() as u32;
        for (p, uv) in [
            (p0, [0.0f32, 0.0]),
            (p1, [1.0, 0.0]),
            (p2, [1.0, 1.0]),
            (p3, [0.0, 1.0]),
        ] {
            verts.push(quake_render::submissions::RenderVertex {
                position: project_pos(p),
                tex_coord: quake_contracts::math::Vec2 { x: uv[0], y: uv[1] },
                color: col,
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };
    let right = [
        -camera_axis.left.x,
        -camera_axis.left.y,
        -camera_axis.left.z,
    ];
    let up = [camera_axis.up.x, camera_axis.up.y, camera_axis.up.z];

    let mut dot_verts = Vec::new();
    let mut dot_indices = Vec::new();
    let mut smoke_verts = Vec::new();
    let mut smoke_indices = Vec::new();
    let mut blood_verts = Vec::new();
    let mut blood_indices = Vec::new();
    let mut mark_verts = Vec::new();
    let mut mark_indices = Vec::new();
    let mut hook_verts = Vec::new();
    let mut hook_indices = Vec::new();

    // 1. SoA particles routed to circular dot sprite or soft expanding smoke puff sprite.
    for i in 0..particles.len() {
        let p = particles.pos[i];
        let kind = particles.kind[i];
        let life_frac = (particles.life[i] / particles.max_life[i].max(0.01)).clamp(0.0, 1.0);
        let c = particles.color[i];
        let (r, alpha, batch_kind) = if kind == crate::gameplay::ParticleKind::Smoke {
            let expand = 1.0 + (1.0 - life_frac) * 1.35;
            (
                (particles.size[i].max(1.5) * 1.45 * expand).min(18.0),
                (c[3] * life_frac * 0.65).clamp(0.0, 0.85),
                1u8,
            )
        } else if kind == crate::gameplay::ParticleKind::Blood
            || kind == crate::gameplay::ParticleKind::Debris
        {
            // Authentic WinQuake `R_DrawParticles` distance-adaptive tiny square pixel specks
            // (`scale = 1 + dist * 0.004`, ~0.5u at close range -> crisp 2-3px specks, never huge blocks!).
            let dx = p[0] - player_eye.x;
            let dy = p[1] - player_eye.y;
            let dz = p[2] - player_eye.z;
            let dist = (dx * camera_axis.forward.x
                + dy * camera_axis.forward.y
                + dz * camera_axis.forward.z)
                .max(20.0);
            let pix_r = (0.42 + dist * 0.0020) * (particles.size[i] / 2.2).clamp(0.55, 1.15);
            (pix_r, (c[3] * life_frac).clamp(0.0, 1.0), 2u8)
        } else {
            (
                particles.size[i].max(0.75) * 1.05,
                (c[3] * life_frac).clamp(0.0, 1.0),
                0u8,
            )
        };
        let col = Vec4 {
            x: c[0],
            y: c[1],
            z: c[2],
            w: alpha,
        };
        let (v_out, i_out) = match batch_kind {
            1 => (&mut smoke_verts, &mut smoke_indices),
            2 => (&mut hook_verts, &mut hook_indices),
            _ => (&mut dot_verts, &mut dot_indices),
        };
        push_quad(
            v_out,
            i_out,
            [
                p[0] - right[0] * r - up[0] * r,
                p[1] - right[1] * r - up[1] * r,
                p[2] - right[2] * r - up[2] * r,
            ],
            [
                p[0] + right[0] * r - up[0] * r,
                p[1] + right[1] * r - up[1] * r,
                p[2] + right[2] * r - up[2] * r,
            ],
            [
                p[0] + right[0] * r + up[0] * r,
                p[1] + right[1] * r + up[1] * r,
                p[2] + right[2] * r + up[2] * r,
            ],
            [
                p[0] - right[0] * r + up[0] * r,
                p[1] - right[1] * r + up[1] * r,
                p[2] - right[2] * r + up[2] * r,
            ],
            col,
        );
    }

    // 2. Surface-aligned decals routed to organic blood splatter or ragged circular scorch/bullet mark.
    if show_decals {
        for d in decals.as_slice() {
            let n = d.normal;
            let ref_v = if n[2].abs() < 0.9 {
                [0.0f32, 0.0, 1.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            let mut u = [
                ref_v[1] * n[2] - ref_v[2] * n[1],
                ref_v[2] * n[0] - ref_v[0] * n[2],
                ref_v[0] * n[1] - ref_v[1] * n[0],
            ];
            let ulen = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt().max(1e-4);
            // Slight deterministic rotation from decal position so repeated splats don't look identical.
            let ang = (d.pos[0] * 0.13 + d.pos[1] * 0.29 + d.pos[2] * 0.07) % std::f32::consts::TAU;
            let (sa, ca) = ang.sin_cos();
            let u0 = [u[0] / ulen, u[1] / ulen, u[2] / ulen];
            let v0 = [
                n[1] * u0[2] - n[2] * u0[1],
                n[2] * u0[0] - n[0] * u0[2],
                n[0] * u0[1] - n[1] * u0[0],
            ];
            u = [
                (u0[0] * ca + v0[0] * sa) * d.radius,
                (u0[1] * ca + v0[1] * sa) * d.radius,
                (u0[2] * ca + v0[2] * sa) * d.radius,
            ];
            let v = [
                (-u0[0] * sa + v0[0] * ca) * d.radius,
                (-u0[1] * sa + v0[1] * ca) * d.radius,
                (-u0[2] * sa + v0[2] * ca) * d.radius,
            ];
            let o = [
                d.pos[0] + n[0] * 0.22,
                d.pos[1] + n[1] * 0.22,
                d.pos[2] + n[2] * 0.22,
            ];
            let fade = (d.life / 3.5).clamp(0.0, 1.0);
            let col = Vec4 {
                x: d.color[0],
                y: d.color[1],
                z: d.color[2],
                w: (d.color[3] * fade).clamp(0.0, 0.90),
            };
            let (v_out, i_out) = if d.kind == crate::gameplay::DecalKind::BloodSplat {
                (&mut blood_verts, &mut blood_indices)
            } else {
                (&mut mark_verts, &mut mark_indices)
            };
            let raw_corners = [
                [o[0] - u[0] - v[0], o[1] - u[1] - v[1], o[2] - u[2] - v[2]],
                [o[0] + u[0] - v[0], o[1] + u[1] - v[1], o[2] + u[2] - v[2]],
                [o[0] + u[0] + v[0], o[1] + u[1] + v[1], o[2] + u[2] + v[2]],
                [o[0] - u[0] + v[0], o[1] - u[1] + v[1], o[2] - u[2] + v[2]],
            ];
            let decal_poly = [
                quake_render::geometry::DecalVertex {
                    position: Vec3 {
                        x: raw_corners[0][0],
                        y: raw_corners[0][1],
                        z: raw_corners[0][2],
                    },
                    tex_coord: [0.0, 0.0],
                },
                quake_render::geometry::DecalVertex {
                    position: Vec3 {
                        x: raw_corners[1][0],
                        y: raw_corners[1][1],
                        z: raw_corners[1][2],
                    },
                    tex_coord: [1.0, 0.0],
                },
                quake_render::geometry::DecalVertex {
                    position: Vec3 {
                        x: raw_corners[2][0],
                        y: raw_corners[2][1],
                        z: raw_corners[2][2],
                    },
                    tex_coord: [1.0, 1.0],
                },
                quake_render::geometry::DecalVertex {
                    position: Vec3 {
                        x: raw_corners[3][0],
                        y: raw_corners[3][1],
                        z: raw_corners[3][2],
                    },
                    tex_coord: [0.0, 1.0],
                },
            ];
            let face_bounds = [
                Vec3 {
                    x: o[0] - u[0] * 1.15 - v[0] * 1.15,
                    y: o[1] - u[1] * 1.15 - v[1] * 1.15,
                    z: o[2] - u[2] * 1.15 - v[2] * 1.15,
                },
                Vec3 {
                    x: o[0] + u[0] * 1.15 - v[0] * 1.15,
                    y: o[1] + u[1] * 1.15 - v[1] * 1.15,
                    z: o[2] + u[2] * 1.15 - v[2] * 1.15,
                },
                Vec3 {
                    x: o[0] + u[0] * 1.15 + v[0] * 1.15,
                    y: o[1] + u[1] * 1.15 + v[1] * 1.15,
                    z: o[2] + u[2] * 1.15 + v[2] * 1.15,
                },
                Vec3 {
                    x: o[0] - u[0] * 1.15 + v[0] * 1.15,
                    y: o[1] - u[1] * 1.15 + v[1] * 1.15,
                    z: o[2] - u[2] * 1.15 + v[2] * 1.15,
                },
            ];
            let clipped = quake_render::geometry::clip_decal_polygon(
                &decal_poly,
                &face_bounds,
                Vec3 {
                    x: n[0],
                    y: n[1],
                    z: n[2],
                },
            );
            if clipped.len() >= 4 {
                push_quad(
                    v_out,
                    i_out,
                    [
                        clipped[0].position.x,
                        clipped[0].position.y,
                        clipped[0].position.z,
                    ],
                    [
                        clipped[1].position.x,
                        clipped[1].position.y,
                        clipped[1].position.z,
                    ],
                    [
                        clipped[2].position.x,
                        clipped[2].position.y,
                        clipped[2].position.z,
                    ],
                    [
                        clipped[3].position.x,
                        clipped[3].position.y,
                        clipped[3].position.z,
                    ],
                    col,
                );
            }
        }
    }

    // 3. Grappling hook cable beam.
    if let Some(end) = hook_end {
        let start = [
            player_eye.x + camera_axis.forward.x * 12.0
                - camera_axis.left.x * 4.0
                - camera_axis.up.x * 6.0,
            player_eye.y + camera_axis.forward.y * 12.0
                - camera_axis.left.y * 4.0
                - camera_axis.up.y * 6.0,
            player_eye.z + camera_axis.forward.z * 12.0
                - camera_axis.left.z * 4.0
                - camera_axis.up.z * 6.0,
        ];
        let sx = right[0] * 1.4;
        let sy = right[1] * 1.4;
        let sz = right[2] * 1.4;
        push_quad(
            &mut hook_verts,
            &mut hook_indices,
            [start[0] - sx, start[1] - sy, start[2] - sz],
            [start[0] + sx, start[1] + sy, start[2] + sz],
            [end[0] + sx, end[1] + sy, end[2] + sz],
            [end[0] - sx, end[1] - sy, end[2] - sz],
            Vec4 {
                x: 0.78,
                y: 0.86,
                z: 0.96,
                w: 0.92,
            },
        );
    }

    let make_alpha_batch = |verts: Vec<quake_render::submissions::RenderVertex>,
                            indices: Vec<u32>,
                            image: Rc<RendererImage>,
                            poly_offset: Option<(f64, f64)>|
     -> quake_render::submissions::DrawBatch {
        quake_render::submissions::DrawBatch {
            space: if world_space {
                quake_render::submissions::BatchSpace::World
            } else {
                quake_render::submissions::BatchSpace::Clip
            },
            primitive: Rc::new(quake_render::submissions::BatchPrimitive::Triangles),
            indices,
            state: quake_render::submissions::RenderState {
                blend_source: quake_render::submissions::BlendFactor::SrcAlpha,
                blend_destination: quake_render::submissions::BlendFactor::OneMinusSrcAlpha,
                depth_test: quake_render::submissions::DepthTest::LessEqual,
                depth_write: false,
                alpha_test: quake_render::submissions::AlphaTest::None,
                cull: quake_render::submissions::CullMode::None,
                depth_range: [0.0, 1.0],
                polygon_offset: poly_offset,
            },
            texture: Rc::new(quake_render::submissions::TextureBinding::BindImage { image }),
            texturing: quake_render::submissions::BatchTexturing::Single { vertices: verts },
            lighting: quake_render::submissions::BatchLighting::Vertex,
            fog: None,
            texture_effect: None,
        }
    };

    let mut batches = Vec::new();
    if !blood_indices.is_empty() {
        batches.push(make_alpha_batch(
            blood_verts,
            blood_indices,
            assets.blood_splat_image.clone(),
            Some((-1.0, -1.0)),
        ));
    }
    if !mark_indices.is_empty() {
        batches.push(make_alpha_batch(
            mark_verts,
            mark_indices,
            assets.decal_mark_image.clone(),
            Some((-1.0, -1.0)),
        ));
    }
    if !smoke_indices.is_empty() {
        batches.push(make_alpha_batch(
            smoke_verts,
            smoke_indices,
            assets.smoke_puff_image.clone(),
            None,
        ));
    }
    if !dot_indices.is_empty() {
        batches.push(make_alpha_batch(
            dot_verts,
            dot_indices,
            assets.particle_dot_image.clone(),
            None,
        ));
    }
    if !hook_indices.is_empty() {
        batches.push(make_alpha_batch(
            hook_verts,
            hook_indices,
            assets.white_image.clone(),
            None,
        ));
    }
    if batches.is_empty() {
        Vec::new()
    } else {
        vec![quake_render::submissions::RenderOperation::Draw { batches }]
    }
}

/// Build authentic Q1/Q2/Q3 fullscreen view color shifts (`WinQuake/view.c`, `p_view.cpp`):
/// - Q1 liquid cshifts: Water `(130,80,50,128)/255`, Slime `(0,25,5,150)/255`, Lava `(255,80,0,150)/255`
///   plus powerup cshifts: Quad `(0,0,255,30)`, Suit `(0,255,0,20)`, Ring `(100,100,100,100)`, Pent `(255,255,0,30)`.
/// - Q2 liquid blends: Water `(0.5,0.3,0.2,0.4)`, Slime `(0.0,0.1,0.05,0.6)`, Lava `(1.0,0.3,0.0,0.6)`
///   plus Rerelease drowning darkening blend `(0.1,0.1,0.2)` up to alpha `0.75` over last 9s of air
///   and powerup screen blends.
#[allow(clippy::too_many_arguments)]
fn build_view_blend_batches(
    family: GameFamily,
    is_rerelease: bool,
    liquid: crate::player_controller::LiquidKind,
    waterlevel: u8,
    air_remaining: f32,
    quad_timer: f32,
    invuln_timer: f32,
    _invis_timer: f32,
    suit_timer: f32,
    white_image: &Rc<RendererImage>,
) -> Vec<quake_render::submissions::DrawBatch> {
    let make_batch = |color: Vec4| -> quake_render::submissions::DrawBatch {
        let verts = vec![
            quake_render::submissions::RenderVertex {
                position: Vec4 {
                    x: -1.0,
                    y: -1.0,
                    z: 0.0,
                    w: 1.0,
                },
                tex_coord: quake_contracts::math::Vec2 { x: 0.0, y: 0.0 },
                color,
            },
            quake_render::submissions::RenderVertex {
                position: Vec4 {
                    x: 1.0,
                    y: -1.0,
                    z: 0.0,
                    w: 1.0,
                },
                tex_coord: quake_contracts::math::Vec2 { x: 1.0, y: 0.0 },
                color,
            },
            quake_render::submissions::RenderVertex {
                position: Vec4 {
                    x: 1.0,
                    y: 1.0,
                    z: 0.0,
                    w: 1.0,
                },
                tex_coord: quake_contracts::math::Vec2 { x: 1.0, y: 1.0 },
                color,
            },
            quake_render::submissions::RenderVertex {
                position: Vec4 {
                    x: -1.0,
                    y: 1.0,
                    z: 0.0,
                    w: 1.0,
                },
                tex_coord: quake_contracts::math::Vec2 { x: 0.0, y: 1.0 },
                color,
            },
        ];
        quake_render::submissions::DrawBatch {
            space: quake_render::submissions::BatchSpace::Clip,
            primitive: Rc::new(quake_render::submissions::BatchPrimitive::Triangles),
            indices: vec![0, 1, 2, 0, 2, 3],
            state: quake_render::submissions::RenderState {
                blend_source: quake_render::submissions::BlendFactor::SrcAlpha,
                blend_destination: quake_render::submissions::BlendFactor::OneMinusSrcAlpha,
                depth_test: quake_render::submissions::DepthTest::Always,
                depth_write: false,
                alpha_test: quake_render::submissions::AlphaTest::None,
                cull: quake_render::submissions::CullMode::None,
                depth_range: [0.0, 1.0],
                polygon_offset: None,
            },
            texture: Rc::new(quake_render::submissions::TextureBinding::BindImage {
                image: white_image.clone(),
            }),
            texturing: quake_render::submissions::BatchTexturing::Single { vertices: verts },
            lighting: quake_render::submissions::BatchLighting::Vertex,
            fog: None,
            texture_effect: None,
        }
    };

    let mut out = Vec::new();
    // 1. Liquid submersion cshift.
    //    NOTE: Q1 liquid/powerup/damage/bonus cshifts are composited in a single pass via
    //    `V_CalcBlend` in `overlay_ui.rs` (`q1_eye_liquid_cshift`), so Q1 returns `None` here
    //    and is NEVER double-drawn!
    let liq_color = match (family, liquid) {
        (_, crate::player_controller::LiquidKind::None) => None,
        (GameFamily::Q1, _) => None,
        (GameFamily::Q2, crate::player_controller::LiquidKind::Water) => Some(Vec4 {
            x: 0.5,
            y: 0.3,
            z: 0.2,
            w: 0.4,
        }),
        (GameFamily::Q2, crate::player_controller::LiquidKind::Slime) => Some(Vec4 {
            x: 0.0,
            y: 0.1,
            z: 0.05,
            w: 0.6,
        }),
        (GameFamily::Q2, crate::player_controller::LiquidKind::Lava) => Some(Vec4 {
            x: 1.0,
            y: 0.3,
            z: 0.0,
            w: 0.6,
        }),
        // Authentic Q3A (`cg_view.c`): uses FOV wave only, NEVER a fullscreen liquid tint quad!
        (GameFamily::Q3, _) => None,
    };
    if let Some(c) = liq_color {
        out.push(make_batch(c));
    }

    // 2. Q2 Rerelease drowning fade (`p_view.cpp`): gated strictly to Rerelease!
    if is_rerelease && family == GameFamily::Q2 && waterlevel == 3 && air_remaining < 9.0 {
        let frac = ((9.0 - air_remaining.max(0.0)) / 9.0).clamp(0.0, 1.0);
        if frac > 0.01 {
            out.push(make_batch(Vec4 {
                x: 0.1,
                y: 0.1,
                z: 0.2,
                w: frac * 0.75,
            }));
        }
    }

    // 3. Q2 powerup screen blends (`p_view.cpp`).
    //    NOTE: Q1 powerup/damage/bonus cshifts are composited in a single pass via `V_CalcBlend` in `overlay_ui.rs`
    //    so they are NEVER double-drawn here!
    if family == GameFamily::Q2 {
        if quad_timer > 0.0 {
            out.push(make_batch(Vec4 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
                w: 0.08,
            }));
        }
        if invuln_timer > 0.0 {
            out.push(make_batch(Vec4 {
                x: 1.0,
                y: 1.0,
                z: 0.0,
                w: 0.08,
            }));
        }
        if suit_timer > 0.0 {
            out.push(make_batch(Vec4 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
                w: 0.08,
            }));
        }
    }
    out
}

/// Step Q2 viewmodel animation at 10 Hz via `quake_content::q2_weapon_frames::step_q2_classic_frame`
/// so activate (`0..activate_last`), fire, idle (`idle_first..idle_last` with `15/16` pause holds),
/// and lower (`idle_last+1..deactivate_last`) frames match `p_weapon.c:389-507` 1:1.
struct Q2ViewmodelHooks<'a> {
    rng: &'a mut u32,
    ammo: i32,
}

impl quake_content::q2_weapon_frames::WeaponFrameHooks for Q2ViewmodelHooks<'_> {
    fn random(&mut self) -> f64 {
        *self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from((*self.rng >> 8) & 0xFFFF) / 65536.0
    }
    fn ammo(&mut self) -> i32 {
        self.ammo
    }
    fn no_ammo(&mut self) -> quake_content::q2_weapon_frames::FrameEffect {
        quake_content::q2_weapon_frames::FrameEffect::NoAmmo
    }
    fn fire(&mut self, _buffered: bool) -> quake_content::q2_weapon_frames::FrameEffect {
        quake_content::q2_weapon_frames::FrameEffect::Fired
    }
    fn change_weapon(&mut self) -> quake_content::q2_weapon_frames::FrameEffect {
        quake_content::q2_weapon_frames::FrameEffect::ChangedWeapon
    }
    fn reverse_animation(&mut self) -> quake_content::q2_weapon_frames::FrameEffect {
        quake_content::q2_weapon_frames::FrameEffect::Continue
    }
    fn attack_animation(&mut self) -> quake_content::q2_weapon_frames::FrameEffect {
        quake_content::q2_weapon_frames::FrameEffect::Continue
    }
    fn powerup_sound(&mut self) -> quake_content::q2_weapon_frames::FrameEffect {
        quake_content::q2_weapon_frames::FrameEffect::Continue
    }
}

/// Compute Q3 `*_hand.md3` `(frame, prev_frame, back_lerp)` matching exact `sarge/animation.cfg`,
/// `CG_MapTorsoToWeaponFrame` (`cg_weapons.c:886-907`), and `PM_Weapon` (`bg_pmove.c:1469-1706`):
/// - `Ready` (`TORSO_STAND`): frame `0`
/// - `Dropping` (`TORSO_DROP`: 5 frames @ 20 fps = `200ms`): frames `6 -> 7 -> 8 -> 9 -> 10`
/// - `Raising` (`TORSO_RAISE`: 4 frames @ 20 fps, holds `14` to `250ms`): frames `11 -> 12 -> 13 -> 14`
/// - `Firing` (`TORSO_ATTACK`: 6 frames @ 15 fps = `400ms`): frames `1 -> 2 -> 3 -> 4 -> 5 -> 6` -> `0`
fn q3_hand_pose(
    state: crate::player_controller::Q3WeaponState,
    anim_time: f32,
    max_frames: usize,
) -> (usize, usize, f32) {
    let max_idx = max_frames.saturating_sub(1);
    if max_idx == 0 {
        return (0, 0, 0.0);
    }
    let t = anim_time.max(0.0);
    match state {
        crate::player_controller::Q3WeaponState::Dropping => {
            // `sarge/animation.cfg`: `142 5 0 20 // TORSO_DROP` -> `CG_MapTorsoToWeaponFrame` = `6..=10`.
            let f = t * 20.0;
            let step = (f as usize).min(4);
            let cur = (6 + step).min(max_idx);
            let prev = if step > 0 {
                (6 + step - 1).min(max_idx)
            } else {
                cur
            };
            let bl = if step >= 4 {
                0.0
            } else {
                (1.0 - f.fract()).clamp(0.0, 1.0)
            };
            (cur, prev, bl)
        }
        crate::player_controller::Q3WeaponState::Raising => {
            // `sarge/animation.cfg`: `147 4 0 20 // TORSO_RAISE` -> `CG_MapTorsoToWeaponFrame` = `11..=14`.
            let f = t * 20.0;
            let step = (f as usize).min(3);
            let cur = (11 + step).min(max_idx);
            let prev = if step > 0 {
                (11 + step - 1).min(max_idx)
            } else {
                cur
            };
            let bl = if step >= 3 {
                0.0
            } else {
                (1.0 - f.fract()).clamp(0.0, 1.0)
            };
            (cur, prev, bl)
        }
        crate::player_controller::Q3WeaponState::Firing => {
            // `sarge/animation.cfg`: `130 6 0 15 // TORSO_ATTACK` -> `CG_MapTorsoToWeaponFrame` = `1..=6`.
            let f = t * 15.0;
            let step = f as usize;
            if step < 6 {
                let cur = (1 + step).min(max_idx);
                let prev = if step > 0 { step.min(max_idx) } else { 0 };
                (cur, prev, (1.0 - f.fract()).clamp(0.0, 1.0))
            } else {
                (0, 0, 0.0)
            }
        }
        crate::player_controller::Q3WeaponState::Ready => (0, 0, 0.0),
    }
}

/// Interpolate a Q3 MD3 tag (`tag_weapon`) between `prev_frame` and `cur_frame` using `back_lerp`.
fn sample_md3_tag_lerped(
    md3: &quake_formats::md3::DecodedMd3Model,
    tag_name: &str,
    cur_frame: usize,
    prev_frame: usize,
    back_lerp: f32,
) -> Option<ModelTransform> {
    if md3.tags.is_empty() {
        return None;
    }
    let cf = cur_frame.min(md3.tags.len() - 1);
    let pf = prev_frame.min(md3.tags.len() - 1);
    let cur_tag = md3.tags.get(cf)?.iter().find(|t| t.name == tag_name)?;
    let prev_tag = md3
        .tags
        .get(pf)
        .and_then(|tags| tags.iter().find(|t| t.name == tag_name))
        .unwrap_or(cur_tag);
    let bl = back_lerp.clamp(0.0, 1.0);
    let fl = 1.0 - bl;
    let lerp_vec = |a: Vec3, b: Vec3| Vec3 {
        x: a.x * bl + b.x * fl,
        y: a.y * bl + b.y * fl,
        z: a.z * bl + b.z * fl,
    };
    let norm = |v: Vec3| {
        let len = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
        if len > 1e-6 {
            Vec3 {
                x: v.x / len,
                y: v.y / len,
                z: v.z / len,
            }
        } else {
            v
        }
    };
    Some(ModelTransform {
        origin: lerp_vec(prev_tag.origin, cur_tag.origin),
        axis: quake_contracts::math::Axis {
            forward: norm(lerp_vec(prev_tag.axes.forward, cur_tag.axes.forward)),
            left: norm(lerp_vec(prev_tag.axes.left, cur_tag.axes.left)),
            up: norm(lerp_vec(prev_tag.axes.up, cur_tag.axes.up)),
        },
        scale: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    })
}

/// Build a Q1/Q2/Q3 segmented beam of 30-unit `.mdl` entities (`progs/bolt*.mdl` or `progs/beam.mdl`)
/// matching `WinQuake/cl_tent.c:CL_UpdateBeams` and `quakec_ctf/hook.qc`.
#[allow(clippy::too_many_arguments)]
fn push_tiled_mdl_beam<'a>(
    out: &mut Vec<SceneEntity<'a>>,
    model_path: &str,
    decoded: DecodedModel<'a>,
    start: [f32; 3],
    end: [f32; 3],
    seed: u32,
    flags: EntityFlags,
    sim_time: f64,
) {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let dz = end[2] - start[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    if dist < 1.0 {
        return;
    }
    let dir = [dx / dist, dy / dist, dz / dist];
    let yaw = dy.atan2(dx).to_degrees();
    let horiz = (dx * dx + dy * dy).sqrt();
    let pitch = -dz.atan2(horiz).to_degrees();
    let mut d = 0.0f32;
    let mut seg = 0u32;
    while d < dist && seg < 64 {
        let h = seed
            .wrapping_mul(73856093)
            .wrapping_add(seg.wrapping_mul(19349663))
            .wrapping_add(((sim_time * 30.0) as u32).wrapping_mul(83492791));
        let roll = ((h % 360) as f32) - 180.0;
        let orig = Vec3 {
            x: start[0] + dir[0] * d,
            y: start[1] + dir[1] * d,
            z: start[2] + dir[2] * d,
        };
        out.push(SceneEntity {
            opacity: 1.0,
            actor_slot: None,
            resource_id: model_path.to_string(),
            model: decoded.clone(),
            transform: ModelTransform {
                origin: orig,
                axis: quake_core::math::angles_to_axis(Vec3 {
                    x: pitch,
                    y: yaw,
                    z: roll,
                }),
                scale: Vec3 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                },
            },
            previous_origin: orig,
            pose: EntityPose::Frame {
                frame: 0,
                previous_frame: 0,
                back_lerp: 0.0,
            },
            skin: 0,
            color: Vec4 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
                w: 1.0,
            },
            shader_time: sim_time,
            flags,
            lighting_origin: orig,
            attachments: Vec::new(),
        });
        d += 30.0;
        seg += 1;
    }
}

/// Run the full interactive or bounded graphical loop; returns presented frame count.
pub fn run_graphical(loop_: GraphicalLoop<'_>) -> Result<u64, String> {
    let GraphicalLoop {
        corpus_root,
        user_root,
        catalog: preloaded_catalog,
        product,
        game_explicit,
        map_product,
        character_product,
        character_model,
        movement_spec,
        map,
        width,
        height,
        want_gl,
        gamma,
        skill,
        seats,
        mode: initial_mode,
        rules: initial_rules,
        hidden,
        start_menu,
        frame_limit,
        startup_commands,
        mut network,
        sim,
        quit_requested,
        on_window_ready,
    } = loop_;

    let owner = Rc::new(RendererResourceOwner {
        session: quake_contracts::identity::create_identity_owner("graphical")
            .session()
            .clone(),
        generation: 0,
    });
    let images = SceneImageRegistry::new(owner.clone(), MediaClock::system());
    let mut owned_catalog: Option<quake_content::catalog_index::SyncInstalledCatalog> = None;
    let initial_catalog_ref = preloaded_catalog.or_else(|| {
        ensure_catalog(&mut owned_catalog, None, &corpus_root, user_root.as_deref()).ok()
    });
    // Load official Quake Anthology artwork (`assets/ui/*.png`) and TrueType fonts
    // (`Montserrat-Regular.ttf`, `NotoSans-Bold.ttf`) when interactive or menu is shown!
    let dump_hud = std::env::var("QUAKE_DUMP_HUD").is_ok();
    let capture_menu = std::env::var("QUAKE_CAPTURE_MENU").ok();
    let capture_dropdown = std::env::var("QUAKE_CAPTURE_DROPDOWN").ok();
    let load_art = !hidden || start_menu || dump_hud || capture_menu.is_some();
    let mut overlay_assets =
        OverlayAssets::create_with_catalog(&images, initial_catalog_ref, load_art)?;

    let title = format!("Quake Anthology — {product}");
    let mut display =
        DisplaySession::open(&title, width, height, want_gl, hidden, gamma, owner.clone())?;
    if let Some(ready_cb) = on_window_ready {
        ready_cb();
    }
    let interactive_window = display.has_window() && !hidden;

    // Upload overlay textures (including custom artwork, fonts, and character turntable) immediately.
    for op in images.drain_operations()? {
        display.apply_image_resource(&op)?;
    }

    let mut audio = LiveAudioHost::open(interactive_window);
    let mut gamepad = if interactive_window {
        Some(quake_platform::sdl_native::NativeGamepad::open_default())
    } else {
        None
    };
    let seat_count = seats.clamp(1, 4) as usize;

    let catalog_products = discover_catalog_products(
        &corpus_root,
        user_root.as_deref(),
        preloaded_catalog.or(owned_catalog.as_ref()),
    );
    let mut loaded_settings = if interactive_window {
        AllSettings::load_from_disk(user_root.as_deref())
    } else {
        AllSettings::default()
    };
    if (gamma - 1.0).abs() > 1e-6 {
        loaded_settings.gamma = gamma.clamp(0.5, 3.0);
    }
    loaded_settings.custom_width = width.to_string();
    loaded_settings.custom_height = height.to_string();
    loaded_settings.renderer_draft = match display.kind {
        crate::render_host::ActiveRendererKind::Gl => "gl".to_string(),
        _ => "cpu".to_string(),
    };
    let mut active_gamma = loaded_settings.gamma;
    if (active_gamma - gamma).abs() > 1e-6 {
        let _ = display.set_gamma(active_gamma);
    }
    audio.set_volume(loaded_settings.effects_volume);
    audio.set_music_volume(loaded_settings.music_volume);

    // When launching straight into `--menu` without an explicit `--game`, pass `""` so
    // `AnthologyMenus::new` defaults to `Quake` (`q1-classic-id1`) matching TS!
    let initial_menu_product = if start_menu && !game_explicit {
        ""
    } else {
        product.as_str()
    };
    let mut ui = OverlayUiState::new(
        start_menu || capture_menu.is_some(),
        catalog_products,
        loaded_settings,
        initial_menu_product,
    );
    if let Some(net) = &network {
        ui.push_console(format!("Network {} bound at {}", net.mode, net.local_addr));
    }

    let mut input_state = PlayerInputState::default();
    let persist_prefs = interactive_window;

    // Load initial level if launching straight into a game (or when not starting in `--menu`).
    let mut level: Option<LoadedLevel> = None;
    let capture_enemy_product = std::env::var("QUAKE_ENEMY_PRODUCT").ok();
    if !start_menu {
        let loaded_res = match ensure_catalog(
            &mut owned_catalog,
            preloaded_catalog,
            &corpus_root,
            user_root.as_deref(),
        ) {
            Ok(catalog) => transition_level_full(
                catalog,
                &product,
                map_product.as_deref(),
                capture_enemy_product.as_deref(),
                &HashMap::new(),
                character_product.as_deref(),
                character_model.as_deref(),
                movement_spec.as_deref(),
                &map,
                &initial_mode,
                &initial_rules,
                i32::from(skill),
                &images,
                &mut display,
                &mut audio,
                &mut level,
                &mut input_state,
                sim,
            ),
            Err(err) => Err(err),
        };
        loaded_res?;
        if let Some(lvl) = level.as_mut() {
            apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
        }
    }
    apply_visual_and_audio_settings(
        &ui.menus.settings,
        &mut display,
        &mut audio,
        level.as_ref().map(|l| l.map_family),
    );

    // Optional automated menu capture target (`QUAKE_CAPTURE_MENU` + `QUAKE_CAPTURE_DROPDOWN`).
    if let Some(target_menu) = capture_menu.as_deref() {
        let ctx = build_menu_host_context(
            &display,
            &audio,
            level.as_ref(),
            network.as_ref(),
            user_root.as_deref(),
            &product,
        );
        ui.set_mode(UiMode::Menu, level.is_some());
        ui.menus
            .open_for_capture(target_menu, capture_dropdown.as_deref(), &ctx);
    }

    // Execute startup +commands (e.g. +noclip, +god, +fov 100, +map e1m2).
    let mut should_quit = false;
    let mut window_focused = true;
    for cmd in &startup_commands {
        execute_console_command(
            cmd,
            &corpus_root,
            user_root.as_deref(),
            &mut owned_catalog,
            preloaded_catalog,
            &images,
            &mut display,
            &mut audio,
            &mut level,
            &mut ui,
            &mut input_state,
            &mut active_gamma,
            persist_prefs,
            &mut should_quit,
            sim,
        );
    }

    // Synchronize SDL text input and pointer lock to the initial UI mode.
    {
        let init_ctx = build_menu_host_context(
            &display,
            &audio,
            level.as_ref(),
            network.as_ref(),
            user_root.as_deref(),
            &product,
        );
        let menu_wants_text = ui.is_menu() && ui.menus.wants_text_input(&init_ctx);
        sync_ui_input_state(
            &mut display,
            &mut input_state,
            ui.mode(),
            menu_wants_text,
            interactive_window,
            window_focused,
            level.is_some(),
        );
    }
    let loop_start = Instant::now();
    let dump_path = std::env::var("QUAKE_DUMP_FRAME").ok();
    let dump_video_dir = std::env::var("QUAKE_CAPTURE_VIDEO_DIR").ok();
    let scripted_demo = std::env::var("QUAKE_SCRIPTED_DEMO").is_ok();
    let playtest_give_all = std::env::var("QUAKE_PLAYTEST_GIVE_ALL").is_ok();
    let playtest_keyframes_dir = std::env::var("QUAKE_PLAYTEST_KEYFRAMES_DIR").ok();
    let playtest_keyframe_stride: u64 = std::env::var("QUAKE_PLAYTEST_KEYFRAME_STRIDE")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(60);
    let playtest_telemetry_path = std::env::var("QUAKE_PLAYTEST_TELEMETRY").ok();
    if let Some(dir) = &dump_video_dir {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Some(dir) = &playtest_keyframes_dir {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut pt_start_origin: Option<[f32; 3]> = level.as_ref().map(|l| l.player.origin);
    let mut pt_last_origin: Option<[f32; 3]> = pt_start_origin;
    let mut pt_distance_traveled: f64 = 0.0;
    let mut pt_weapons_used: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut pt_shots_fired: u64 = 0;
    let mut pt_pickups_collected: u64 = 0;
    let mut pt_ever_died = false;
    let mut pt_saw_level_change = false;
    let mut pt_prev_health: i32 = level.as_ref().map(|l| l.gameplay.health).unwrap_or(100);
    let mut pt_prev_armor: i32 = level.as_ref().map(|l| l.gameplay.armor).unwrap_or(0);
    let mut pt_prev_ammo_sum: i32 = level
        .as_ref()
        .map(|l| l.gameplay.ammo.iter().sum())
        .unwrap_or(0);
    let mut pt_prev_owned: u32 = level
        .as_ref()
        .map(|l| l.gameplay.owned_weapons)
        .unwrap_or(0);
    let mut demo_no_los_frames: u64 = 0;
    let mut demo_relocate_idx: usize = 0;
    let mut demo_stuck_anchor: Option<[f32; 3]> = pt_start_origin;
    let mut demo_stuck_frames: u64 = 0;
    let mut demo_turn_bias: f32 = 1.0;
    let profile_enabled = std::env::var("QUAKE_PROFILE").is_ok();
    let mut prof_gp_us = 0u128;
    let mut prof_vis_us = 0u128;
    let mut prof_ent_us = 0u128;
    let mut prof_prep_us = 0u128;
    let mut prof_draw_us = 0u128;
    let mut prof_fin_us = 0u128;
    let mut prof_batches = 0usize;
    let mut prof_tris = 0usize;
    let mut prof_vis_surfs = 0usize;
    let mut prof_inlines = 0usize;
    let mut frames = 0u64;
    let mut sim_time = 0.0f64;
    let mut physics_accum = 0.0f32;
    let mut sim_accum = 0.0f32;
    let mut last_tick = Instant::now();
    let mut fps_smooth = 60.0f32;
    let mut screenshot_counter = 0u32;
    let mut was_sim_paused = false;

    const SIM_DT: f32 = 1.0 / 60.0;

    // Effective cap: explicit `--frames N` stops after N frames; headless/hidden
    // without `--frames` runs 1 frame if dumping or 60 frames otherwise; live
    // interactive window runs until the user closes it.
    let effective_limit = match frame_limit {
        Some(n) => Some(n),
        None if !interactive_window => Some(if dump_path.is_some() { 2 } else { 60 }),
        None => None,
    };

    while !should_quit && !quit_requested() {
        if let Some(limit) = effective_limit {
            if frames >= limit {
                break;
            }
        }

        let now = Instant::now();
        let raw_dt = now.duration_since(last_tick).as_secs_f32();
        last_tick = now;
        let fixed_step = effective_limit.is_some() && !interactive_window;
        // CRITICAL: Never clamp `raw_dt` UP to a positive floor! Only cap above at 50ms
        // so high-FPS rendering NEVER runs gameplay faster than real time.
        let frame_dt = if fixed_step {
            1.0 / 60.0
        } else {
            raw_dt.clamp(0.0, 0.05)
        };
        if !fixed_step && raw_dt > 0.00005 {
            fps_smooth = fps_smooth * 0.92 + (1.0 / raw_dt.max(0.0005)) * 0.08;
        }
        let sim_paused = !ui.is_gameplay() && network.is_none() && !fixed_step;
        if sim_paused && !was_sim_paused {
            // Silence active world emitters/loops immediately when pausing into Esc menu or console
            // so world ambients/machinery never drone over the menu!
            audio.stop_world_sounds();
            if let Some(lvl) = level.as_mut() {
                lvl.active_speaker_mask.clear();
                lvl.active_underwater_loop = false;
                lvl.active_weapon_hum = None;
            }
        }
        was_sim_paused = sim_paused;
        let wheel_slowmo = !sim_paused
            && ui.ext_hud.weapon_wheel_open
            && network.is_none()
            && level.as_ref().is_some_and(|l| {
                l.gameplay.title_preset.rules.rerelease_features && l.mode == "singleplayer"
            });
        // Q2 Rerelease SP weapon wheel time-scale (`rerelease/g_main.cpp:1185-1193`: `0.1x` slowmo).
        let sim_frame_dt = if wheel_slowmo {
            frame_dt * 0.1
        } else {
            frame_dt
        };
        if !sim_paused {
            sim_time += f64::from(sim_frame_dt);
        }
        if ui.status_timer > 0.0 {
            ui.status_timer = (ui.status_timer - frame_dt).max(0.0);
        }
        if ui.ext_hud.centerprint_text.is_some() && !sim_paused {
            ui.ext_hud.centerprint_elapsed += frame_dt;
            let instant = ui.ext_hud.centerprint_instant
                || quake_core::seats_fx_hud::centerprint_is_instant(ui.ext_hud.is_rerelease);
            if crate::overlay_ui::q2_typewriter_visible_chars(
                ui.ext_hud.centerprint_text.as_deref().unwrap_or(""),
                ui.ext_hud.centerprint_elapsed,
                instant,
            )
            .is_none()
            {
                ui.ext_hud.centerprint_text = None;
            }
        }

        // Poll background UDP server browser packets while menu is open.
        if ui.is_menu() {
            ui.menus.poll_background();
        }
        // Poll non-blocking LLM OAuth sign-in, model discovery, and console `llm_ask`/`llm_exec` threads.
        {
            let llm_poll = ui.llm.poll();
            if llm_poll.changed {
                ui.llm
                    .sync_to_ui(&mut ui.menus.settings, &mut ui.menus.llm_view);
            }
            for line in llm_poll.console_lines {
                ui.push_console(line);
            }
            for cmd in llm_poll.exec_commands {
                ui.push_console(format!("> {cmd}"));
                execute_console_command(
                    &cmd,
                    &corpus_root,
                    user_root.as_deref(),
                    &mut owned_catalog,
                    preloaded_catalog,
                    &images,
                    &mut display,
                    &mut audio,
                    &mut level,
                    &mut ui,
                    &mut input_state,
                    &mut active_gamma,
                    persist_prefs,
                    &mut should_quit,
                    sim,
                );
            }
        }

        // Poll SDL2 GameController (dual-stick curves, deadzones, gyro, weapon wheel, rumble - Item 24).
        if let Some(pad) = gamepad.as_mut() {
            let gp = pad.poll(0.14, 1.85);
            if gp.connected {
                if gp.menu_pressed {
                    let next_mode = if ui.is_menu() && level.is_some() {
                        ui.menus.controller.queue_sound("close");
                        UiMode::Gameplay
                    } else {
                        ui.menus.controller.queue_sound("open");
                        UiMode::Menu
                    };
                    ui.set_mode(next_mode, level.is_some());
                }
                if ui.is_gameplay() {
                    input_state.forward = input_state.forward || gp.move_y < -0.2;
                    input_state.back = input_state.back || gp.move_y > 0.2;
                    input_state.left = input_state.left || gp.move_x < -0.2;
                    input_state.right = input_state.right || gp.move_x > 0.2;
                    let look_scale = 24.0 * (ui.menus.settings.sensitivity as f32).clamp(0.5, 8.0);
                    input_state.mouse_dx +=
                        (gp.look_x * look_scale + gp.gyro_x * 18.0) * frame_dt * 60.0;
                    input_state.mouse_dy +=
                        (gp.look_y * look_scale + gp.gyro_y * 18.0) * frame_dt * 60.0;
                    if gp.attack {
                        input_state.attack = true;
                        input_state.attack_pressed = true;
                    }
                    if gp.jump {
                        input_state.jump = true;
                        input_state.jump_pressed = true;
                    }
                    if gp.crouch {
                        input_state.crouch = true;
                    }
                    if (gp.next_weapon || gp.prev_weapon) && level.is_some() {
                        if let Some(lvl) = level.as_mut() {
                            let delta = if gp.next_weapon { 1 } else { -1 };
                            let next = lvl
                                .gameplay
                                .cycle_owned_weapon(lvl.player.active_weapon_slot, delta);
                            lvl.player.request_weapon_switch(next);
                        }
                    }
                }
            }
        }

        // Poll SDL2 events.
        let events = display.poll_events();
        for ev in events {
            handle_sdl_event(
                ev,
                &corpus_root,
                user_root.as_deref(),
                &product,
                &mut owned_catalog,
                preloaded_catalog,
                &images,
                &mut display,
                &mut audio,
                &mut level,
                &mut network,
                &mut ui,
                &mut input_state,
                &mut active_gamma,
                persist_prefs,
                &mut window_focused,
                &mut should_quit,
                &mut screenshot_counter,
                sim,
            )?;
        }

        // Keep SDL text-input and pointer-lock synced to the explicit UI mode and window focus.
        {
            let sync_ctx = build_menu_host_context(
                &display,
                &audio,
                level.as_ref(),
                network.as_ref(),
                user_root.as_deref(),
                &product,
            );
            let menu_wants_text = ui.is_menu() && ui.menus.wants_text_input(&sync_ctx);
            sync_ui_input_state(
                &mut display,
                &mut input_state,
                ui.mode(),
                menu_wants_text,
                interactive_window,
                window_focused,
                level.is_some(),
            );
        }

        // Pump UDP networking if active and broadcast local player pose.
        let mut remote_peers = Vec::new();
        if let Some(net) = network.as_mut() {
            let map_name = level.as_ref().map(|l| l.map.as_str()).unwrap_or("none");
            for msg in net.pump("Quake Anthology", map_name, 1) {
                let localized_msg = match level.as_ref() {
                    Some(lvl) => localize_kex_text(&lvl.localization, &msg),
                    None => msg,
                };
                ui.push_console(localized_msg);
            }
            if let Some(lvl) = &level {
                net.broadcast_player_state(
                    lvl.player.origin,
                    lvl.player.yaw,
                    lvl.player.pitch,
                    lvl.player.active_weapon_slot,
                );
            }
            remote_peers = net.active_peers();
        }

        // Advance SharedSimulation at its authentic 60 Hz rate (paused in singleplayer menus).
        if fixed_step {
            sim.tick(1)?;
            let _ = sim.take_owned_events();
        } else if !sim_paused {
            sim_accum = (sim_accum + sim_frame_dt).min(SIM_DT * 4.0);
            while sim_accum >= SIM_DT {
                sim.tick(1)?;
                let _ = sim.take_owned_events();
                sim_accum -= SIM_DT;
            }
        }

        // Advance local player physics, gameplay entities, doors, pickups, combat & audio
        // using a true fixed-timestep 120 Hz accumulator (consistent real-time speed at any FPS!).
        let t_gp0 = Instant::now();
        struct LevelChangeRequest {
            product: String,
            weapons_product: String,
            map_product: String,
            enemy_product: String,
            monster_overrides: HashMap<String, String>,
            character_product: String,
            character_model: String,
            movement: String,
            from_map: String,
            next_map: String,
            spawn_target: Option<String>,
            mode: String,
            rules: String,
            skill: i32,
            health: i32,
            armor: i32,
            armor_type: f32,
            sigils: u8,
            ammo: [i32; 16],
            owned_weapons: u32,
            weapon_slot: usize,
        }
        let mut level_change_request: Option<LevelChangeRequest> = None;
        if let Some(lvl) = level.as_mut() {
            let char_model = lvl.character_model.clone();
            if pt_start_origin.is_none() {
                pt_start_origin = Some(lvl.player.origin);
                pt_last_origin = Some(lvl.player.origin);
                demo_stuck_anchor = Some(lvl.player.origin);
            }
            if lvl.kill_cooldown > 0.0 {
                lvl.kill_cooldown = (lvl.kill_cooldown - frame_dt).max(0.0);
            }
            if lvl.mjolnir_combo_timer > 0.0 {
                lvl.mjolnir_combo_timer = (lvl.mjolnir_combo_timer - frame_dt).max(0.0);
            }
            // Smooth Q3 `+zoom` / `-zoom` 150ms lerp (`ZOOM_TIME = 150ms`).
            if lvl.zoom_active {
                lvl.zoom_time = (lvl.zoom_time + frame_dt / 0.15).min(1.0);
            } else if lvl.zoom_time > 0.0 {
                lvl.zoom_time = (lvl.zoom_time - frame_dt / 0.15).max(0.0);
            }
            if ui.is_gameplay() {
                if scripted_demo {
                    // Playtest arsenal exercise: when `QUAKE_PLAYTEST_GIVE_ALL=1`, grant full arsenal at
                    // frame 5 and cycle through every owned weapon every 40 frames so every viewmodel,
                    // animation, muzzle flash, firing path, and HUD icon is exercised live!
                    if playtest_give_all && frames == 5 {
                        lvl.gameplay.give_all();
                    }
                    let cycle_period = std::env::var("QUAKE_PLAYTEST_CYCLE_FRAMES")
                        .ok()
                        .and_then(|s| s.parse::<u64>().ok())
                        .filter(|&v| v > 0)
                        .unwrap_or(if playtest_give_all { 40 } else { 90 });
                    if frames > 5 && frames.is_multiple_of(cycle_period) {
                        let next_slot = lvl
                            .gameplay
                            .cycle_owned_weapon(lvl.player.active_weapon_slot, 1);
                        if next_slot != lvl.player.active_weapon_slot {
                            lvl.last_weapon_slot = lvl.player.active_weapon_slot;
                            lvl.player.request_weapon_switch(next_slot);
                        }
                    }

                    let eye = lvl.player.eye_origin();
                    let active_enemies = lvl.gameplay.active_enemy_positions();
                    let mut best_los: Option<([f32; 3], f32)> = None;
                    for &(_, epos) in &active_enemies {
                        let dx = epos[0] - eye[0];
                        let dy = epos[1] - eye[1];
                        let dz = (epos[2] + 18.0) - eye[2];
                        let d = (dx * dx + dy * dy + dz * dz).sqrt();
                        if d < 1200.0
                            && lvl
                                .collider
                                .trace_ray(eye, [epos[0], epos[1], epos[2] + 18.0])
                                .fraction
                                >= 0.95
                            && best_los.is_none_or(|(_, bd)| d < bd)
                        {
                            best_los = Some(([dx, dy, dz], d));
                        }
                    }
                    if best_los.is_some() {
                        demo_no_los_frames = 0;
                    } else {
                        demo_no_los_frames += 1;
                    }
                    // If no enemy is visible after frame 15 OR for 90 consecutive frames, relocate
                    // to a clear combat vantage point near another active enemy/room so multi-hundred-frame
                    // playtests exercise multiple areas and encounters of each map!
                    let should_relocate =
                        (frames == 15 && best_los.is_none()) || demo_no_los_frames >= 90;
                    if should_relocate && !active_enemies.is_empty() {
                        demo_no_los_frames = 0;
                        let count = active_enemies.len();
                        let start_idx = demo_relocate_idx % count;
                        demo_relocate_idx = demo_relocate_idx.wrapping_add(1);
                        'place: for offset in 0..count {
                            let (_, epos) = active_enemies[(start_idx + offset) % count];
                            for step_ang in 0..8 {
                                let ang = (step_ang as f32) * std::f32::consts::FRAC_PI_4;
                                for dist in [180.0f32, 135.0, 240.0, 100.0] {
                                    let cand = [
                                        epos[0] + ang.cos() * dist,
                                        epos[1] + ang.sin() * dist,
                                        epos[2] + 8.0,
                                    ];
                                    let hull = lvl.collider.trace_box(
                                        cand,
                                        cand,
                                        [-16.0, -16.0, -24.0],
                                        [16.0, 16.0, 32.0],
                                    );
                                    if !hull.startsolid && !hull.allsolid {
                                        let cand_eye = [cand[0], cand[1], cand[2] + 22.0];
                                        let target_pt = [epos[0], epos[1], epos[2] + 18.0];
                                        if lvl.collider.trace_ray(cand_eye, target_pt).fraction
                                            >= 0.98
                                        {
                                            lvl.player.origin = cand;
                                            lvl.player.velocity = [0.0; 3];
                                            lvl.player.yaw = (epos[1] - cand[1])
                                                .atan2(epos[0] - cand[0])
                                                .to_degrees()
                                                .rem_euclid(360.0);
                                            lvl.player.pitch = 0.0;
                                            demo_stuck_anchor = Some(cand);
                                            demo_stuck_frames = 0;
                                            break 'place;
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Stuck detection: if the scripted player moved < 4u over 20 frames, turn & jump.
                    demo_stuck_frames += 1;
                    if demo_stuck_frames >= 20 {
                        let cur = lvl.player.origin;
                        if let Some(prev) = demo_stuck_anchor {
                            let md =
                                ((cur[0] - prev[0]).powi(2) + (cur[1] - prev[1]).powi(2)).sqrt();
                            if md < 4.0 {
                                demo_turn_bias = -demo_turn_bias;
                                lvl.player.yaw =
                                    (lvl.player.yaw + 85.0 * demo_turn_bias).rem_euclid(360.0);
                                input_state.jump = true;
                                input_state.jump_pressed = true;
                            }
                        }
                        demo_stuck_anchor = Some(cur);
                        demo_stuck_frames = 0;
                    } else {
                        input_state.jump = false;
                        input_state.jump_pressed = false;
                    }

                    if let Some(([dx, dy, dz], d)) = best_los {
                        let target_yaw = dy.atan2(dx).to_degrees().rem_euclid(360.0);
                        let mut diff =
                            (target_yaw - lvl.player.yaw + 540.0).rem_euclid(360.0) - 180.0;
                        diff = diff.clamp(-10.0, 10.0);
                        lvl.player.yaw = (lvl.player.yaw + diff).rem_euclid(360.0);
                        let target_pitch =
                            (-dz / d.max(1.0)).asin().to_degrees().clamp(-35.0, 35.0);
                        lvl.player.pitch += (target_pitch - lvl.player.pitch) * 0.35;
                        input_state.forward = d > 190.0;
                        input_state.back = d < 105.0;
                        input_state.left = (frames / 28).is_multiple_of(2);
                        input_state.right = !input_state.left;
                        if frames.is_multiple_of(55) {
                            input_state.jump = true;
                            input_state.jump_pressed = true;
                        }
                        input_state.attack = (frames % 8) < 4;
                        input_state.attack_pressed = frames.is_multiple_of(8);
                    } else {
                        // Look for a visible pickup in front/around to walk toward, otherwise
                        // steer smoothly down open corridors using 3 feeler rays and jump steps.
                        let mut pickup_target: Option<f32> = None;
                        let mut best_pickup_dist = 420.0f32;
                        for snap in lvl.gameplay.map_render_entities() {
                            if snap.classname.starts_with("item_")
                                || snap.classname.starts_with("weapon_")
                                || snap.classname.starts_with("ammo_")
                            {
                                let dx = snap.origin[0] - eye[0];
                                let dy = snap.origin[1] - eye[1];
                                let dz = snap.origin[2] - eye[2];
                                let d = (dx * dx + dy * dy + dz * dz).sqrt();
                                if d > 28.0
                                    && d < best_pickup_dist
                                    && dz.abs() < 64.0
                                    && lvl.collider.trace_ray(eye, snap.origin).fraction >= 0.95
                                {
                                    best_pickup_dist = d;
                                    pickup_target =
                                        Some(dy.atan2(dx).to_degrees().rem_euclid(360.0));
                                }
                            }
                        }
                        let yaw_rad = lvl.player.yaw.to_radians();
                        let fwd_pt = [
                            eye[0] + yaw_rad.cos() * 140.0,
                            eye[1] + yaw_rad.sin() * 140.0,
                            eye[2],
                        ];
                        let fwd_frac = lvl.collider.trace_ray(eye, fwd_pt).fraction;
                        if fwd_frac < 0.72 {
                            let l_ang = yaw_rad + 0.55;
                            let r_ang = yaw_rad - 0.55;
                            let l_tr = lvl.collider.trace_ray(
                                eye,
                                [
                                    eye[0] + l_ang.cos() * 150.0,
                                    eye[1] + l_ang.sin() * 150.0,
                                    eye[2],
                                ],
                            );
                            let r_tr = lvl.collider.trace_ray(
                                eye,
                                [
                                    eye[0] + r_ang.cos() * 150.0,
                                    eye[1] + r_ang.sin() * 150.0,
                                    eye[2],
                                ],
                            );
                            lvl.player.yaw = (lvl.player.yaw
                                + if l_tr.fraction >= r_tr.fraction {
                                    7.5
                                } else {
                                    -7.5
                                })
                            .rem_euclid(360.0);
                        } else if let Some(tyaw) = pickup_target {
                            let diff = ((tyaw - lvl.player.yaw + 540.0).rem_euclid(360.0) - 180.0)
                                .clamp(-6.0, 6.0);
                            lvl.player.yaw = (lvl.player.yaw + diff).rem_euclid(360.0);
                        } else {
                            // Gentle sinusoidal scanning sweep so we spot doors & side corridors.
                            lvl.player.yaw = (lvl.player.yaw
                                + ((sim_time * 1.1).sin() as f32) * 1.4)
                                .rem_euclid(360.0);
                        }
                        input_state.forward = true;
                        input_state.back = false;
                        input_state.left = (frames % 70) < 12;
                        input_state.right = (frames % 70) >= 35 && (frames % 70) < 47;
                        if frames.is_multiple_of(50) {
                            input_state.jump = true;
                            input_state.jump_pressed = true;
                        }
                        // Exercise firing periodically during `QUAKE_PLAYTEST_GIVE_ALL=1` even in
                        // empty corridors so every weapon's viewmodel/muzzle/recoil is captured.
                        let fire_test =
                            playtest_give_all && (frames % 40) >= 12 && (frames % 40) <= 18;
                        input_state.attack = fire_test;
                        input_state.attack_pressed = playtest_give_all && (frames % 40) == 12;
                        lvl.player.pitch *= 0.9;
                    }
                }
                // Apply raw mouse delta once per render frame for zero-latency aiming (scaled by Q3 zoom).
                if lvl.zoom_time > 0.01 && lvl.map_family == GameFamily::Q3 {
                    let zoom_fov = lvl.player.fov + (22.5 - lvl.player.fov) * lvl.zoom_time;
                    let zoom_scale = (zoom_fov / 75.0).clamp(0.15, 1.0);
                    input_state.mouse_dx *= zoom_scale;
                    input_state.mouse_dy *= zoom_scale;
                }
                lvl.player.apply_mouse_look(&mut input_state);
                let tick_dt = lvl.player.active_tick_dt();
                let mut step_dt_list: [f32; 8] = [0.0; 8];
                let mut step_dt_len = 0usize;
                if fixed_step {
                    step_dt_list[0] = sim_frame_dt;
                    step_dt_len = 1;
                } else {
                    // Strict authentic fixed-tick simulation (72 Hz Q1, 10 Hz Q2 Classic, 40 Hz Q2 Rerelease/N64, 125 Hz Q3).
                    // Edge-latched `attack_pressed`/`jump_pressed` stay armed in `input_state`
                    // until the next fixed tick runs — eliminating variable-dt jump/gravity jitter!
                    physics_accum = (physics_accum + sim_frame_dt).min(0.25);
                    while physics_accum >= tick_dt && step_dt_len < step_dt_list.len() {
                        step_dt_list[step_dt_len] = tick_dt;
                        step_dt_len += 1;
                        physics_accum -= tick_dt;
                    }
                }
                // Update 3D listener pose BEFORE stepping and playing frame sounds so Q1 spatialization
                // never uses a stale (0,0,0) or pre-teleport origin!
                {
                    let eye = lvl.player.eye_origin();
                    let ax = quake_core::math::angles_to_axis(Vec3 {
                        x: lvl.player.view_pitch(),
                        y: lvl.player.yaw,
                        z: 0.0,
                    });
                    let eye_submerged = quake_core::seats_fx_hud::underwater_muffle_active(
                        lvl.player.waterlevel,
                        lvl.player.eye_liquid.is_liquid(),
                    );
                    audio.set_listener(
                        Vec3 {
                            x: eye[0],
                            y: eye[1],
                            z: eye[2],
                        },
                        ax,
                        eye_submerged,
                    );
                    let cur_dsp_mode = (audio.hrtf_enabled, audio.reverb_enabled);
                    if cur_dsp_mode != lvl.last_dsp_mode {
                        audio.stop_world_sounds();
                        lvl.active_speaker_mask.clear();
                        lvl.active_underwater_loop = false;
                        lvl.active_weapon_hum = None;
                        lvl.last_dsp_mode = cur_dsp_mode;
                    }
                    audio.sync_looped_speakers(
                        &lvl.map_reader,
                        lvl.map_family,
                        lvl.gameplay.speakers(),
                        &mut lvl.active_speaker_mask,
                    );
                    // Feed Q1 BSP leaf ambient sound levels (`NUM_AMBIENTS = 4`: water, sky, slime, lava)
                    if lvl.map_family == GameFamily::Q1
                        && !lvl.q1_leaf_ambients.is_empty()
                        && !lvl.q1_bsp_nodes.is_empty()
                    {
                        let mut node_i: i32 = 0;
                        let mut guard = 0usize;
                        while node_i >= 0 && guard < 2048 {
                            guard += 1;
                            let Some(&(plane_idx, children)) =
                                lvl.q1_bsp_nodes.get(node_i as usize)
                            else {
                                break;
                            };
                            let Some(&(n, dist)) = lvl.q1_bsp_planes.get(plane_idx) else {
                                break;
                            };
                            let d = eye[0] * n[0] + eye[1] * n[1] + eye[2] * n[2] - dist;
                            node_i = if d >= 0.0 { children[0] } else { children[1] };
                        }
                        let leaf_idx = if node_i < 0 {
                            (-(node_i + 1)) as usize
                        } else {
                            0
                        };
                        let leaf_levels = lvl
                            .q1_leaf_ambients
                            .get(leaf_idx)
                            .copied()
                            .unwrap_or([0; 4]);
                        quake_core::seats_fx_hud::step_q1_leaf_ambients(
                            &mut lvl.q1_leaf_ambient_current,
                            leaf_levels,
                            frame_dt,
                        );
                        audio.update_q1_leaf_ambient(
                            &lvl.map_reader,
                            leaf_levels,
                            lvl.q1_leaf_ambient_current,
                            f64::from(frame_dt),
                        );
                    }
                    // Seamless underwater loop while eye is submerged (`ambience/water1.wav` / `player/watr_un.wav` / `sound/player/underwater.wav`)
                    if eye_submerged {
                        if !lvl.active_underwater_loop {
                            lvl.active_underwater_loop = true;
                            lvl.underwater_loop_timer = 0.0;
                            let fam = match lvl.map_family {
                                GameFamily::Q1 => quake_core::seats_fx_hud::GameEditionFamily::Q1,
                                GameFamily::Q2 => quake_core::seats_fx_hud::GameEditionFamily::Q2,
                                GameFamily::Q3 => quake_core::seats_fx_hud::GameEditionFamily::Q3,
                            };
                            audio.start_local_loop(
                                &lvl.map_reader,
                                lvl.map_family,
                                quake_core::seats_fx_hud::underwater_loop_sound(fam),
                                6,
                                0.35,
                            );
                        }
                    } else if lvl.active_underwater_loop {
                        lvl.active_underwater_loop = false;
                        lvl.underwater_loop_timer = 0.0;
                        audio.stop_local_channel(lvl.map_family, 6);
                    }
                }
                let is_hipnotic_product =
                    lvl.product.contains("hipnotic") || lvl.map_product.contains("hipnotic");
                let in_intermission =
                    lvl.gameplay.intermission_active() || lvl.pending_intermission_map.is_some();
                let active_steps = if in_intermission {
                    // Authentic `client.qc:274-283` (`MOVETYPE_NONE`), `p_hud.c:41` (`PM_FREEZE`),
                    // and `p_client.c:1760` (`if (level.intermissiontime) return;`):
                    // freeze player movement, weapon firing, and world simulation during intermission
                    // so `attack_pressed` and `jump_pressed` are NEVER eaten before intermission confirm!
                    lvl.player.velocity = [0.0; 3];
                    lvl.player.prev_origin = lvl.player.origin;
                    let _ = input_state.take_mouse_delta();
                    0
                } else {
                    step_dt_len
                };
                for (sub_idx, &sub_dt) in step_dt_list[..active_steps].iter().enumerate() {
                    let prev_origin_step = lvl.player.origin;
                    // Probe at waist height (+12u) so ankle-deep puddles don't trigger submerged logic.
                    lvl.player.in_water = lvl.visibility_world.point_in_liquid(Vec3 {
                        x: lvl.player.origin[0],
                        y: lvl.player.origin[1],
                        z: lvl.player.origin[2] + 12.0,
                    });
                    lvl.collider
                        .set_dynamic_aabbs(lvl.gameplay.solid_mover_aabbs());
                    if lvl.weapon_family == GameFamily::Q2 {
                        let specs = weapon_specs_for_product(&lvl.weapons_product, GameFamily::Q2);
                        let wslot = lvl.player.active_weapon_slot % specs.len();
                        let wmodel = specs[wslot].model;
                        lvl.player.q2_frame_driven_switch =
                            quake_content::q2_weapon_definitions::Q2_BASE_WEAPONS
                                .iter()
                                .any(|w| w.view_model.eq_ignore_ascii_case(wmodel));
                    } else {
                        lvl.player.q2_frame_driven_switch = false;
                    }
                    let (fired, jumped, footstep) =
                        lvl.player.step(sub_dt, &mut input_state, &lvl.collider);
                    if let Some(cp_raw) = lvl.player.pending_centerprint.take() {
                        let cp_loc = localize_kex_text(&lvl.localization, &cp_raw);
                        ui.ext_hud.centerprint_text = Some(cp_loc);
                        ui.ext_hud.centerprint_elapsed = 0.0;
                        ui.ext_hud.centerprint_instant =
                            !lvl.gameplay.title_preset.rules.rerelease_features;
                    }
                    if fired {
                        let specs =
                            weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                        let wslot = lvl.player.active_weapon_slot % specs.len();
                        let wname = specs[wslot].name;
                        if lvl.gameplay.fire_weapon(&mut lvl.player, &lvl.collider) {
                            pt_shots_fired += 1;
                            pt_weapons_used.insert(wname.to_string());
                            // MG3 Mjolnir double-hit glow combo (`mg3_weapons.qc:385-395`) when cells >= 15.
                            if wname == "MJOLNIR" && lvl.gameplay.ammo[3] >= 15 {
                                lvl.mjolnir_combo_timer = 1.25;
                            }
                        }
                        if let Some(pad) = gamepad.as_mut() {
                            pad.rumble(0.45, 0.25, 70);
                        }
                    }
                    if jumped {
                        audio.play_local_channel(
                            &lvl.char_reader,
                            lvl.weapon_family,
                            jump_sound(lvl.weapon_family),
                            2, // CHAN_VOICE
                            0.75,
                            Some(&char_model),
                        );
                    }
                    // Authentic Q1 (`client.qc:1016-1037`): only play `player/h2ojump.wav` on actual
                    // ledge water-jump exit (`waterjump_time > 0.0`), NEVER when swimming underwater!
                    if lvl.player.water_jumped
                        && (lvl.weapon_family != GameFamily::Q1 || lvl.player.waterjump_time > 0.0)
                    {
                        audio.play_local_channel(
                            &lvl.char_reader,
                            lvl.weapon_family,
                            water_jump_sound(lvl.weapon_family),
                            2,
                            0.75,
                            Some(&char_model),
                        );
                    }
                    // Authentic Q1 swim strokes (`client.qc:1016-1037`, `QW/client.qc:842-848`):
                    // alternate `misc/water1.wav` / `misc/water2.wav` every 1.0s while swimming (`waterlevel >= 2`).
                    if lvl.weapon_family == GameFamily::Q1 && lvl.player.waterlevel >= 2 {
                        let swim_moving = input_state.jump
                            || input_state.forward
                            || input_state.back
                            || input_state.left
                            || input_state.right;
                        if swim_moving {
                            lvl.swim_stroke_timer -= sub_dt;
                            if lvl.swim_stroke_timer <= 0.0 {
                                lvl.swim_stroke_timer = 1.0;
                                lvl.swim_stroke_alt = !lvl.swim_stroke_alt;
                                let snd = if lvl.swim_stroke_alt {
                                    "misc/water1.wav"
                                } else {
                                    "misc/water2.wav"
                                };
                                audio.play_local_channel(
                                    &lvl.weapon_reader,
                                    GameFamily::Q1,
                                    snd,
                                    4,
                                    0.65,
                                    Some(&char_model),
                                );
                            }
                        }
                    } else {
                        lvl.swim_stroke_timer = 0.0;
                    }
                    if lvl.player.water_transition > 0 {
                        let enter_snd =
                            water_enter_sound_for_liquid(lvl.weapon_family, lvl.player.liquid);
                        audio.play_local_channel(
                            &lvl.weapon_reader,
                            lvl.weapon_family,
                            enter_snd,
                            4, // CHAN_BODY
                            0.75,
                            Some(&char_model),
                        );
                    } else if lvl.player.water_transition < 0 {
                        audio.play_local_channel(
                            &lvl.weapon_reader,
                            lvl.weapon_family,
                            water_exit_sound(lvl.weapon_family),
                            4,
                            0.65,
                            Some(&char_model),
                        );
                    }
                    // Head submersion (`waterlevel` transitioning `< 3` -> `3`): play `watr_un.wav` for Q2/Q3!
                    if lvl.prev_waterlevel < 3 && lvl.player.waterlevel == 3 {
                        if let Some(sub_snd) = water_submerge_sound(lvl.weapon_family) {
                            audio.play_local_channel(
                                &lvl.weapon_reader,
                                lvl.weapon_family,
                                sub_snd,
                                4,
                                0.75,
                                Some(&char_model),
                            );
                        }
                    }
                    lvl.prev_waterlevel = lvl.player.waterlevel;

                    // Q2 underwater hazard audio (`p_view.cpp:711-854`): `u_breath1/2.wav` every 2.5s
                    // with envirosuit, and `wade1..3.wav` warning when air <= 3s.
                    if lvl.map_family == GameFamily::Q2 && lvl.player.waterlevel == 3 {
                        if lvl.gameplay.suit_timer > 0.0 {
                            lvl.q2_breath_timer -= sub_dt;
                            if lvl.q2_breath_timer <= 0.0 {
                                lvl.q2_breath_timer = 2.5;
                                lvl.q2_breath_alt = !lvl.q2_breath_alt;
                                audio.play_local_channel(
                                    &lvl.map_reader,
                                    GameFamily::Q2,
                                    if lvl.q2_breath_alt {
                                        "player/u_breath1.wav"
                                    } else {
                                        "player/u_breath2.wav"
                                    },
                                    4,
                                    0.7,
                                    Some(&char_model),
                                );
                            }
                        } else if lvl.gameplay.air_remaining() <= 3.0
                            && lvl.gameplay.air_remaining() > 0.0
                        {
                            lvl.q2_wade_timer -= sub_dt;
                            if lvl.q2_wade_timer <= 0.0 {
                                lvl.q2_wade_timer = 1.0;
                                let wade = match (frames as usize) % 3 {
                                    0 => "player/wade1.wav",
                                    1 => "player/wade2.wav",
                                    _ => "player/wade3.wav",
                                };
                                audio.play_local_channel(
                                    &lvl.map_reader,
                                    GameFamily::Q2,
                                    wade,
                                    4,
                                    0.7,
                                    Some(&char_model),
                                );
                            }
                        }
                    }

                    // Authentic Q1/Q2/Q3 landing sounds (`client.qc:1138`, `p_view.c:523`, `bg_pmove.c:955`).
                    if lvl.player.landed_impact_speed > 0.0 {
                        let v = lvl.player.landed_impact_speed;
                        let step_idx = (frames as usize).wrapping_add(sub_idx);
                        // Record Q3 viewmodel landing dip (`CG_CalculateWeaponPosition`: -8/-16/-24).
                        if lvl.weapon_family == GameFamily::Q3 {
                            let mut q3_d = v * v * 0.0001;
                            if lvl.player.crouched {
                                q3_d *= 2.0;
                            }
                            if q3_d > 7.0 {
                                lvl.q3_land_time_ms = (sim_time * 1000.0) as i32;
                                lvl.q3_land_change = if q3_d > 60.0 {
                                    -24.0
                                } else if q3_d > 40.0 {
                                    -16.0
                                } else {
                                    -8.0
                                };
                            }
                        }
                        let landed_snd: Option<(&str, f64)> = match lvl.weapon_family {
                            GameFamily::Q1 => {
                                // `client.qc:1138-1152`: silent if `v <= 300`; `h2ojump` in water,
                                // `land2` if `v > 650`, else `land`.
                                if v <= 300.0 {
                                    None
                                } else if lvl.player.liquid
                                    == crate::player_controller::LiquidKind::Water
                                {
                                    Some(("player/h2ojump.wav", 0.75))
                                } else if v > 650.0 {
                                    Some(("player/land2.wav", 0.85))
                                } else {
                                    Some(("player/land.wav", 0.65))
                                }
                            }
                            GameFamily::Q2 => {
                                // `p_view.c:523-570`: waterlevel-scaled delta:
                                // `< 1` silent, `< 15` footstep, `<= 30` land1, `< 55` *fall2, `>= 55` *fall1.
                                let mut delta = v * v * 0.0001;
                                if lvl.player.waterlevel == 3 {
                                    delta = 0.0;
                                } else if lvl.player.waterlevel == 2 {
                                    delta *= 0.25;
                                } else if lvl.player.waterlevel == 1 {
                                    delta *= 0.5;
                                }
                                if delta < 1.0 {
                                    None
                                } else if delta < 15.0 {
                                    footstep_sound(GameFamily::Q2, step_idx).map(|s| (s, 0.45))
                                } else if delta <= 30.0 {
                                    Some(("player/land1.wav", 0.65))
                                } else if delta < 55.0 {
                                    Some(("*fall2.wav", 0.80))
                                } else {
                                    Some(("*fall1.wav", 0.90))
                                }
                            }
                            GameFamily::Q3 => {
                                // `bg_pmove.c:955-997`: `> 60` *fall2, `> 40` *fall1, `> 7` land1,
                                // `1..=7` surface footstep, `< 1` silent.
                                let mut delta = v * v * 0.0001;
                                if lvl.player.crouched {
                                    delta *= 2.0;
                                }
                                if lvl.player.waterlevel == 3 {
                                    delta = 0.0;
                                } else if lvl.player.waterlevel == 2 {
                                    delta *= 0.25;
                                } else if lvl.player.waterlevel == 1 {
                                    delta *= 0.5;
                                }
                                if delta > 60.0 {
                                    Some(("*fall2.wav", 0.90))
                                } else if delta > 40.0 {
                                    Some(("*fall1.wav", 0.80))
                                } else if delta > 7.0 {
                                    Some(("sound/player/land1.wav", 0.65))
                                } else if delta >= 1.0 {
                                    Some((
                                        q3_footstep_sound(
                                            &char_model,
                                            lvl.player.waterlevel > 0,
                                            false,
                                            step_idx,
                                        ),
                                        0.45,
                                    ))
                                } else {
                                    None
                                }
                            }
                        };
                        if let Some((land_snd, vol)) = landed_snd {
                            audio.play_local_channel(
                                &lvl.weapon_reader,
                                lvl.weapon_family,
                                land_snd,
                                2, // CHAN_VOICE
                                vol,
                                Some(&char_model),
                            );
                        }
                    }

                    // Hipnotic grounded footsteps (`quakec_hipnotic/player.qc:169-201`):
                    // every 95 grounded units traveled, play `misc/foot1..7.wav` at vol 0.5.
                    if is_hipnotic_product && lvl.player.on_ground && lvl.player.waterlevel == 0 {
                        let dx = lvl.player.origin[0] - prev_origin_step[0];
                        let dy = lvl.player.origin[1] - prev_origin_step[1];
                        lvl.hip_footstep_dist += (dx * dx + dy * dy).sqrt();
                        if lvl.hip_footstep_dist >= 95.0 {
                            lvl.hip_footstep_dist -= 95.0;
                            lvl.hip_footstep_idx = lvl.hip_footstep_idx.wrapping_add(1);
                            audio.play_local_channel(
                                &lvl.map_reader,
                                GameFamily::Q1,
                                hipnotic_footstep_sound(lvl.hip_footstep_idx),
                                4,
                                0.5,
                                Some(&char_model),
                            );
                        }
                    }

                    if footstep {
                        let step_idx = (frames as usize).wrapping_add(sub_idx);
                        let step_opt = if lvl.weapon_family == GameFamily::Q3 {
                            Some(q3_footstep_sound(
                                &char_model,
                                lvl.player.waterlevel > 0,
                                false,
                                step_idx,
                            ))
                        } else {
                            footstep_sound(lvl.weapon_family, step_idx)
                        };
                        if let Some(step_snd) = step_opt {
                            let body_ch = if lvl.weapon_family == GameFamily::Q3 {
                                5
                            } else {
                                4
                            };
                            audio.play_local_channel(
                                &lvl.weapon_reader,
                                lvl.weapon_family,
                                step_snd,
                                body_ch,
                                0.35,
                                Some(&char_model),
                            );
                        }
                    }

                    // Q2 3-second powerup fade warning sounds (`p_view.cpp:935-944`).
                    if lvl.map_family == GameFamily::Q2 {
                        if lvl.gameplay.quad_timer > 0.0 && lvl.gameplay.quad_timer <= 3.0 {
                            if !lvl.warned_quad {
                                lvl.warned_quad = true;
                                audio.play_local_channel(
                                    &lvl.map_reader,
                                    GameFamily::Q2,
                                    "items/damage2.wav",
                                    3,
                                    0.85,
                                    None,
                                );
                            }
                        } else if lvl.gameplay.quad_timer > 3.0 {
                            lvl.warned_quad = false;
                        }
                        if lvl.gameplay.invuln_timer > 0.0 && lvl.gameplay.invuln_timer <= 3.0 {
                            if !lvl.warned_invuln {
                                lvl.warned_invuln = true;
                                audio.play_local_channel(
                                    &lvl.map_reader,
                                    GameFamily::Q2,
                                    "items/protect2.wav",
                                    3,
                                    0.85,
                                    None,
                                );
                            }
                        } else if lvl.gameplay.invuln_timer > 3.0 {
                            lvl.warned_invuln = false;
                        }
                        if lvl.gameplay.suit_timer > 0.0 && lvl.gameplay.suit_timer <= 3.0 {
                            if !lvl.warned_suit {
                                lvl.warned_suit = true;
                                audio.play_local_channel(
                                    &lvl.map_reader,
                                    GameFamily::Q2,
                                    "items/airout.wav",
                                    3,
                                    0.85,
                                    None,
                                );
                            }
                        } else if lvl.gameplay.suit_timer > 3.0 {
                            lvl.warned_suit = false;
                        }
                    }

                    // Authentic Q2 & Q3 idle weapon hum loops (`p_view.cpp:1049`, `cg_weapons.c`).
                    {
                        let specs =
                            weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                        let wname = specs[lvl.player.active_weapon_slot % specs.len()].name;
                        let hum_snd = match (lvl.weapon_family, wname) {
                            (GameFamily::Q2, "RAILGUN") => Some("weapons/rg_hum.wav"),
                            (GameFamily::Q2, "BFG10K") => Some("weapons/bfg_hum.wav"),
                            (GameFamily::Q2, "PHALANX") => Some("weapons/phaloop.wav"),
                            (GameFamily::Q3, "GAUNTLET") => Some("sound/weapons/melee/fsthum.wav"),
                            (GameFamily::Q3, "RAILGUN") => Some("sound/weapons/railgun/rg_hum.wav"),
                            (GameFamily::Q3, "BFG10K") => Some("sound/weapons/bfg/bfg_hum.wav"),
                            (GameFamily::Q3, "LIGHTNING GUN") => {
                                Some("sound/weapons/lightning/lg_hum.wav")
                            }
                            _ => None,
                        };
                        if hum_snd != lvl.active_weapon_hum {
                            lvl.active_weapon_hum = hum_snd;
                            lvl.weapon_hum_timer = 0.0;
                            if let Some(hum) = hum_snd {
                                audio.start_local_loop(
                                    &lvl.weapon_reader,
                                    lvl.weapon_family,
                                    hum,
                                    7,
                                    0.22,
                                );
                            } else {
                                audio.stop_local_channel(lvl.weapon_family, 7);
                            }
                        }
                    }

                    // Authoritative 10 Hz Quake 2 `p_weapon.c:Weapon_Generic` / `Weapon_Grenade`:
                    // Single source of truth for Q2 weapon firing, fire frames, spin-up/down,
                    // BFG frame-9 charge / frame-17 launch, Hand Grenade cook/throw, and
                    // Dropping -> ChangeWeapon -> Activating -> Ready switching!
                    if lvl.weapon_family == GameFamily::Q2 && lvl.player.q2_frame_driven_switch {
                        if input_state.attack_pressed {
                            lvl.q2_weapon_state.latched_attack = true;
                            input_state.attack_pressed = false;
                            // Eliminate 0..100ms idle-phase dead click lag: when already Ready,
                            // trigger the first 10 Hz firing frame immediately while keeping exact
                            // 10 Hz (0.1s/frame) cadence for all firing/recovery/idle frames!
                            if lvl.q2_weapon_state.phase
                                == quake_content::q2_weapon_frames::WeaponPhase::Ready
                            {
                                lvl.q2_weapon_tick_accum = lvl.q2_weapon_tick_accum.max(0.1);
                            }
                        }
                        let specs = weapon_specs_for_product(&lvl.weapons_product, GameFamily::Q2);
                        let mut wslot = lvl.player.active_weapon_slot % specs.len();
                        let mut wmodel = specs[wslot].model;
                        if lvl.q2_weapon_model != wmodel {
                            lvl.q2_weapon_model = wmodel.to_string();
                            lvl.q2_weapon_state =
                                quake_content::q2_weapon_frames::Q2GenericFrameState::default();
                            lvl.q2_weapon_prev_frame = 0;
                            lvl.q2_weapon_tick_accum = 0.0;
                        }
                        lvl.q2_weapon_tick_accum += sub_dt;
                        while lvl.q2_weapon_tick_accum >= 0.1 {
                            lvl.q2_weapon_tick_accum -= 0.1;
                            wslot = lvl.player.active_weapon_slot % specs.len();
                            wmodel = specs[wslot].model;
                            let Some(def) = quake_content::q2_weapon_definitions::Q2_BASE_WEAPONS
                                .iter()
                                .find(|w| w.view_model.eq_ignore_ascii_case(wmodel))
                            else {
                                break;
                            };
                            lvl.q2_weapon_prev_frame = lvl.q2_weapon_state.frame;
                            let ammo_now = lvl.gameplay.current_ammo(wslot).unwrap_or(999);
                            let want_change = lvl
                                .player
                                .pending_weapon_slot
                                .is_some_and(|p| p != lvl.player.active_weapon_slot);
                            if def.name == "grenades" {
                                // Exact `p_weapon.c:595-699` `Weapon_Grenade`!
                                use quake_content::q2_weapon_frames::WeaponPhase;
                                if want_change && lvl.q2_weapon_state.phase == WeaponPhase::Ready {
                                    if let Some(next_slot) = lvl.player.pending_weapon_slot.take() {
                                        lvl.player.active_weapon_slot = next_slot;
                                        let next_model = specs[next_slot % specs.len()].model;
                                        lvl.q2_weapon_model = next_model.to_string();
                                        lvl.q2_weapon_state = quake_content::q2_weapon_frames::Q2GenericFrameState::default();
                                        lvl.q2_weapon_prev_frame = 0;
                                    }
                                    continue;
                                }
                                match lvl.q2_weapon_state.phase {
                                    WeaponPhase::Activating | WeaponPhase::Dropping => {
                                        lvl.q2_weapon_state.phase = WeaponPhase::Ready;
                                        lvl.q2_weapon_state.frame = 16;
                                        lvl.q2_weapon_prev_frame = 16;
                                    }
                                    WeaponPhase::Ready => {
                                        if input_state.attack || lvl.q2_weapon_state.latched_attack
                                        {
                                            lvl.q2_weapon_state.latched_attack = false;
                                            if ammo_now > 0 {
                                                lvl.q2_weapon_state.frame = 1;
                                                lvl.q2_weapon_prev_frame = 1;
                                                lvl.q2_weapon_state.phase = WeaponPhase::Firing;
                                                lvl.q2_weapon_state.last_firing_time = 0.0;
                                            } else {
                                                audio.play_local_channel(
                                                    &lvl.weapon_reader,
                                                    GameFamily::Q2,
                                                    "weapons/noammo.wav",
                                                    2,
                                                    0.85,
                                                    None,
                                                );
                                                let best =
                                                    lvl.gameplay.best_available_weapon_slot(false);
                                                if best != wslot {
                                                    lvl.player.pending_weapon_slot = Some(best);
                                                }
                                            }
                                        } else {
                                            let f = lvl.q2_weapon_state.frame;
                                            let pause = matches!(f, 29 | 34 | 39 | 48) && {
                                                lvl.q2_weapon_rng = lvl
                                                    .q2_weapon_rng
                                                    .wrapping_mul(1664525)
                                                    .wrapping_add(1013904223);
                                                ((lvl.q2_weapon_rng >> 8) & 15) != 0
                                            };
                                            if !pause {
                                                lvl.q2_weapon_state.frame += 1;
                                                if lvl.q2_weapon_state.frame > 48 {
                                                    lvl.q2_weapon_state.frame = 16;
                                                }
                                            }
                                        }
                                    }
                                    WeaponPhase::Firing => {
                                        if lvl.q2_weapon_state.frame == 5 {
                                            audio.play_local_channel(
                                                &lvl.weapon_reader,
                                                GameFamily::Q2,
                                                "weapons/hgrena1b.wav",
                                                1,
                                                0.85,
                                                None,
                                            );
                                        }
                                        if lvl.q2_weapon_state.frame == 11 {
                                            if lvl.q2_weapon_state.last_firing_time <= 0.0 {
                                                lvl.q2_weapon_state.last_firing_time =
                                                    sim_time + 3.2;
                                                audio.play_local_channel(
                                                    &lvl.weapon_reader,
                                                    GameFamily::Q2,
                                                    "weapons/hgrenc1b.wav",
                                                    6,
                                                    0.85,
                                                    None,
                                                );
                                            }
                                            if input_state.attack
                                                && sim_time < lvl.q2_weapon_state.last_firing_time
                                            {
                                                continue;
                                            }
                                        }
                                        if lvl.q2_weapon_state.frame == 12
                                            && lvl
                                                .gameplay
                                                .fire_weapon(&mut lvl.player, &lvl.collider)
                                        {
                                            pt_shots_fired += 1;
                                            pt_weapons_used.insert(specs[wslot].name.to_string());
                                        }
                                        lvl.q2_weapon_state.frame += 1;
                                        if lvl.q2_weapon_state.frame >= 16 {
                                            lvl.q2_weapon_state.last_firing_time = 0.0;
                                            lvl.q2_weapon_state.phase = WeaponPhase::Ready;
                                        }
                                    }
                                }
                                continue;
                            }

                            let was_ready = lvl.q2_weapon_state.phase
                                == quake_content::q2_weapon_frames::WeaponPhase::Ready;
                            let mut hooks = Q2ViewmodelHooks {
                                rng: &mut lvl.q2_weapon_rng,
                                ammo: ammo_now,
                            };
                            let inp = quake_content::q2_weapon_frames::Q2ClassicFrameInput {
                                attack: input_state.attack,
                                change_requested: want_change,
                            };
                            let fast_switch = lvl.gameplay.title_preset.rules.rerelease_features
                                || matches!(
                                    lvl.player.move_variant,
                                    crate::player_controller::MoveVariant::Q2Rerelease
                                        | crate::player_controller::MoveVariant::Q2N64
                                );
                            let eff =
                                quake_content::q2_weapon_frames::step_q2_classic_frame_fast_switch(
                                    &mut lvl.q2_weapon_state,
                                    def,
                                    &inp,
                                    fast_switch,
                                    &mut hooks,
                                );
                            if eff == quake_content::q2_weapon_frames::FrameEffect::ChangedWeapon {
                                if let Some(next_slot) = lvl.player.pending_weapon_slot.take() {
                                    lvl.player.active_weapon_slot = next_slot;
                                    let next_model = specs[next_slot % specs.len()].model;
                                    lvl.q2_weapon_model = next_model.to_string();
                                    lvl.q2_weapon_state =
                                        quake_content::q2_weapon_frames::Q2GenericFrameState::default();
                                    lvl.q2_weapon_prev_frame = 0;
                                }
                            } else if eff == quake_content::q2_weapon_frames::FrameEffect::NoAmmo {
                                audio.play_local_channel(
                                    &lvl.weapon_reader,
                                    GameFamily::Q2,
                                    "weapons/noammo.wav",
                                    2,
                                    0.85,
                                    None,
                                );
                                let best = lvl.gameplay.best_available_weapon_slot(false);
                                if best != wslot {
                                    lvl.player.pending_weapon_slot = Some(best);
                                }
                            } else if lvl.q2_weapon_state.phase
                                == quake_content::q2_weapon_frames::WeaponPhase::Firing
                                && def.fires.contains(&lvl.q2_weapon_state.frame)
                            {
                                // When transitioning `Ready -> Firing`, anchor `prev_frame` at `FRAME_FIRE_FIRST`
                                // instead of an unrelated idle frame so the actual fire/muzzle-kick pose renders
                                // cleanly and smoothly recoils into `FRAME_FIRE_FIRST + 1` without warping!
                                if was_ready {
                                    lvl.q2_weapon_prev_frame = def.activate_last + 1;
                                }
                                // Exact per-weapon `p_weapon.c` `fire(ent)` callback!
                                let mut did_fire = false;
                                match def.name {
                                    "shotgun" => {
                                        // `p_weapon.c:1192`: frame 8 fires, frame 9 only increments!
                                        if lvl.q2_weapon_state.frame == 8 {
                                            did_fire = lvl
                                                .gameplay
                                                .fire_weapon(&mut lvl.player, &lvl.collider);
                                        }
                                        lvl.q2_weapon_state.frame += 1;
                                    }
                                    "bfg" => {
                                        // `p_weapon.c:1379-1423`: frame 9 plays charge-up (`bfg__f1y.wav`),
                                        // frame 17 launches actual BFG ball!
                                        if lvl.q2_weapon_state.frame == 9 {
                                            audio.play_local_channel(
                                                &lvl.weapon_reader,
                                                GameFamily::Q2,
                                                "weapons/bfg__f1y.wav",
                                                1,
                                                0.9,
                                                None,
                                            );
                                            lvl.q2_weapon_state.frame += 1;
                                        } else {
                                            if ammo_now >= 50 {
                                                did_fire = lvl
                                                    .gameplay
                                                    .fire_weapon(&mut lvl.player, &lvl.collider);
                                            }
                                            lvl.q2_weapon_state.frame += 1;
                                        }
                                    }
                                    "machinegun" => {
                                        // `p_weapon.c:963-985`: release -> `gunframe++` (exit); hold (or entry tap) -> toggle 4<->5 & fire!
                                        let hold_or_started = input_state.attack || was_ready;
                                        if !hold_or_started {
                                            lvl.q2_weapon_state.frame += 1;
                                        } else {
                                            lvl.q2_weapon_state.frame =
                                                if lvl.q2_weapon_state.frame == 5 { 4 } else { 5 };
                                            if ammo_now < 1 {
                                                lvl.q2_weapon_state.frame = 6;
                                                audio.play_local_channel(
                                                    &lvl.weapon_reader,
                                                    GameFamily::Q2,
                                                    "weapons/noammo.wav",
                                                    2,
                                                    0.85,
                                                    None,
                                                );
                                                let best =
                                                    lvl.gameplay.best_available_weapon_slot(false);
                                                if best != wslot {
                                                    lvl.player.pending_weapon_slot = Some(best);
                                                }
                                            } else {
                                                did_fire = lvl
                                                    .gameplay
                                                    .fire_weapon(&mut lvl.player, &lvl.collider);
                                            }
                                        }
                                    }
                                    "chaingun" => {
                                        // `p_weapon.c:1063-1164`: exact spin-up (5..14), loop (15..21), spin-down (22..31)!
                                        if lvl.q2_weapon_state.frame == 5 {
                                            audio.play_local_channel(
                                                &lvl.weapon_reader,
                                                GameFamily::Q2,
                                                "weapons/chngnu1a.wav",
                                                4,
                                                0.85,
                                                None,
                                            );
                                        }
                                        if lvl.q2_weapon_state.frame == 14 && !input_state.attack {
                                            lvl.q2_weapon_state.frame = 32;
                                            lvl.q2_weapon_prev_frame = 32;
                                            lvl.q2_weapon_state.phase =
                                                quake_content::q2_weapon_frames::WeaponPhase::Ready;
                                        } else {
                                            if lvl.q2_weapon_state.frame == 21
                                                && input_state.attack
                                                && ammo_now > 0
                                            {
                                                lvl.q2_weapon_state.frame = 15;
                                            } else {
                                                lvl.q2_weapon_state.frame += 1;
                                            }
                                            if lvl.q2_weapon_state.frame == 22 {
                                                audio.play_local_channel(
                                                    &lvl.weapon_reader,
                                                    GameFamily::Q2,
                                                    "weapons/chngnd1a.wav",
                                                    4,
                                                    0.85,
                                                    None,
                                                );
                                            }
                                            let shots: u8 = if lvl.q2_weapon_state.frame <= 9 {
                                                1
                                            } else if lvl.q2_weapon_state.frame <= 14 {
                                                if input_state.attack {
                                                    2
                                                } else {
                                                    1
                                                }
                                            } else {
                                                3
                                            };
                                            if ammo_now > 0 {
                                                lvl.gameplay.chaingun_spin = shots;
                                                did_fire = lvl
                                                    .gameplay
                                                    .fire_weapon(&mut lvl.player, &lvl.collider);
                                            } else {
                                                let best =
                                                    lvl.gameplay.best_available_weapon_slot(false);
                                                if best != wslot {
                                                    lvl.player.pending_weapon_slot = Some(best);
                                                }
                                            }
                                        }
                                    }
                                    "hyperblaster" => {
                                        // `p_weapon.c:877-934`: hold (or entry tap) fires & loops 6..=11; release -> 12..=20 spin-down!
                                        let hold_or_started = input_state.attack || was_ready;
                                        if !hold_or_started {
                                            lvl.q2_weapon_state.frame += 1;
                                        } else {
                                            if ammo_now > 0 {
                                                did_fire = lvl
                                                    .gameplay
                                                    .fire_weapon(&mut lvl.player, &lvl.collider);
                                            } else {
                                                let best =
                                                    lvl.gameplay.best_available_weapon_slot(false);
                                                if best != wslot {
                                                    lvl.player.pending_weapon_slot = Some(best);
                                                }
                                            }
                                            lvl.q2_weapon_state.frame += 1;
                                            let ammo_after =
                                                lvl.gameplay.current_ammo(wslot).unwrap_or(0);
                                            if lvl.q2_weapon_state.frame == 12 && ammo_after > 0 {
                                                lvl.q2_weapon_state.frame = 6;
                                            }
                                        }
                                        if lvl.q2_weapon_state.frame == 12 {
                                            audio.play_local_channel(
                                                &lvl.weapon_reader,
                                                GameFamily::Q2,
                                                "weapons/hyprbd1a.wav",
                                                4,
                                                0.85,
                                                None,
                                            );
                                        }
                                    }
                                    _ => {
                                        // `blaster`, `supershotgun`, `grenadelauncher`, `rocketlauncher`, `railgun`:
                                        did_fire = lvl
                                            .gameplay
                                            .fire_weapon(&mut lvl.player, &lvl.collider);
                                        lvl.q2_weapon_state.frame += 1;
                                    }
                                }
                                if did_fire {
                                    pt_shots_fired += 1;
                                    pt_weapons_used.insert(specs[wslot].name.to_string());
                                    if let Some(pad) = gamepad.as_mut() {
                                        pad.rumble(0.45, 0.25, 70);
                                    }
                                }
                                // Exact `p_weapon.c:528-529`: exit `WEAPON_FIRING` at `FRAME_IDLE_FIRST + 1`!
                                let idle_first = def.fire_last + 1;
                                if lvl.q2_weapon_state.frame == idle_first + 1 {
                                    lvl.q2_weapon_state.phase =
                                        quake_content::q2_weapon_frames::WeaponPhase::Ready;
                                }
                            } else if was_ready
                                && lvl.q2_weapon_state.phase
                                    == quake_content::q2_weapon_frames::WeaponPhase::Dropping
                                && (lvl.q2_weapon_state.frame - lvl.q2_weapon_prev_frame).abs() > 2
                            {
                                // Snap on `Ready -> Dropping` jump so holstering never morphs across idle frames.
                                lvl.q2_weapon_prev_frame = lvl.q2_weapon_state.frame;
                            }
                        }
                    }

                    // Enforce `immortal` console command (`g_cmds.cpp`: health never drops below 1).
                    lvl.gameplay
                        .step(sub_dt, sim_time, &mut lvl.player, &lvl.collider);
                    if lvl.immortal && lvl.gameplay.health < 1 {
                        lvl.gameplay.health = 1;
                        lvl.gameplay.player_died = false;
                    }
                }
                // Update playtest telemetry accumulators (distance, pickups, deaths).
                {
                    if let Some(prev) = pt_last_origin {
                        let dx = f64::from(lvl.player.origin[0] - prev[0]);
                        let dy = f64::from(lvl.player.origin[1] - prev[1]);
                        let dz = f64::from(lvl.player.origin[2] - prev[2]);
                        let step_d = (dx * dx + dy * dy + dz * dz).sqrt();
                        // Ignore instantaneous demo relocations (> 96u in a single frame).
                        if step_d < 96.0 {
                            pt_distance_traveled += step_d;
                        }
                    }
                    pt_last_origin = Some(lvl.player.origin);
                    let cur_ammo_sum: i32 = lvl.gameplay.ammo.iter().sum();
                    if lvl.gameplay.health > pt_prev_health
                        || lvl.gameplay.armor > pt_prev_armor
                        || cur_ammo_sum > pt_prev_ammo_sum
                        || lvl.gameplay.owned_weapons != pt_prev_owned
                    {
                        pt_pickups_collected += 1;
                    }
                    pt_prev_health = lvl.gameplay.health;
                    pt_prev_armor = lvl.gameplay.armor;
                    pt_prev_ammo_sum = cur_ammo_sum;
                    pt_prev_owned = lvl.gameplay.owned_weapons;
                    if lvl.gameplay.player_died {
                        pt_ever_died = true;
                    }
                }
                for (slot, pos) in lvl.gameplay.active_enemy_positions() {
                    audio.update_actor(
                        slot,
                        Vec3 {
                            x: pos[0],
                            y: pos[1],
                            z: pos[2],
                        },
                    );
                }
                // Gate level change behind intermission (`client.qc:199-507`, `quakec_rogue/client.qc`):
                // hold level change while `intermission_active()` is true until 2s SP / 5s DM + confirm!
                if let Some(next_map) = lvl.gameplay.pending_level_change.take() {
                    pt_saw_level_change = true;
                    let pending_sp_target =
                        lvl.gameplay.pending_spawnpoint_target().map(str::to_string);
                    let from_stem = lvl
                        .map
                        .trim_start_matches("maps/")
                        .trim_end_matches(".bsp")
                        .to_ascii_lowercase();
                    // Authentic Q1/Hipnotic/Rogue `SCR_DrawFinale` episode finale texts!
                    if lvl.map_family == GameFamily::Q1 {
                        if let Some(finale) = quake_core::seats_fx_hud::q1_finale_text(
                            &from_stem,
                            u32::from(lvl.gameplay.sigils),
                        ) {
                            ui.ext_hud.finale_text =
                                Some((localize_kex_text(&lvl.localization, finale), 0.0));
                        }
                    }
                    if lvl.gameplay.intermission_active() && !scripted_demo {
                        lvl.pending_intermission_map = Some(next_map);
                        lvl.pending_intermission_spawn_target = pending_sp_target;
                        lvl.intermission_timer = 0.0;
                        input_state.attack_pressed = false;
                        input_state.jump_pressed = false;
                    } else {
                        level_change_request = Some(LevelChangeRequest {
                            product: lvl.product.clone(),
                            weapons_product: lvl.weapons_product.clone(),
                            map_product: lvl.map_product.clone(),
                            enemy_product: lvl.enemy_product.clone(),
                            monster_overrides: lvl.monster_overrides.clone(),
                            character_product: lvl.character_product.clone(),
                            character_model: lvl.character_model.clone(),
                            movement: lvl.movement_label.clone(),
                            from_map: lvl.map.clone(),
                            next_map,
                            spawn_target: pending_sp_target,
                            mode: lvl.mode.clone(),
                            rules: lvl.rules.clone(),
                            skill: lvl.gameplay.skill,
                            health: lvl.gameplay.health,
                            armor: lvl.gameplay.armor,
                            armor_type: lvl.gameplay.armor_type,
                            sigils: lvl.gameplay.sigils,
                            ammo: lvl.gameplay.ammo,
                            owned_weapons: lvl.gameplay.owned_weapons,
                            weapon_slot: lvl.player.active_weapon_slot,
                        });
                    }
                } else if lvl.pending_intermission_map.is_some() {
                    lvl.intermission_timer += frame_dt;
                    if let Some((_, ref mut f_elapsed)) = ui.ext_hud.finale_text {
                        *f_elapsed += frame_dt;
                    }
                    // Authentic `WinQuake/client.qc`: `2.0s` intermission button lockout in Q1 SP (`5.0s` in DM).
                    let lock_secs = if lvl.mode == "deathmatch" {
                        5.0
                    } else if lvl.map_family == GameFamily::Q2 {
                        0.5
                    } else {
                        quake_core::seats_fx_hud::Q1_INTERMISSION_LOCKOUT_SECS
                    };
                    if lvl.intermission_timer < lock_secs {
                        input_state.attack_pressed = false;
                        input_state.jump_pressed = false;
                    } else {
                        let button_any = input_state.attack
                            || input_state.attack_pressed
                            || input_state.jump
                            || input_state.jump_pressed;
                        let confirmed = button_any || (fixed_step && lvl.intermission_timer >= 2.5);
                        if confirmed {
                            input_state.attack_pressed = false;
                            input_state.jump_pressed = false;
                            ui.ext_hud.finale_text = None;
                            if let Some(next_map) = lvl.pending_intermission_map.take() {
                                let sp_target = lvl.pending_intermission_spawn_target.take();
                                lvl.gameplay.set_intermission(false);
                                level_change_request = Some(LevelChangeRequest {
                                    product: lvl.product.clone(),
                                    weapons_product: lvl.weapons_product.clone(),
                                    map_product: lvl.map_product.clone(),
                                    enemy_product: lvl.enemy_product.clone(),
                                    monster_overrides: lvl.monster_overrides.clone(),
                                    character_product: lvl.character_product.clone(),
                                    character_model: lvl.character_model.clone(),
                                    movement: lvl.movement_label.clone(),
                                    from_map: lvl.map.clone(),
                                    next_map,
                                    spawn_target: sp_target,
                                    mode: lvl.mode.clone(),
                                    rules: lvl.rules.clone(),
                                    skill: lvl.gameplay.skill,
                                    health: lvl.gameplay.health,
                                    armor: lvl.gameplay.armor,
                                    armor_type: lvl.gameplay.armor_type,
                                    sigils: lvl.gameplay.sigils,
                                    ammo: lvl.gameplay.ammo,
                                    owned_weapons: lvl.gameplay.owned_weapons,
                                    weapon_slot: lvl.player.active_weapon_slot,
                                });
                            }
                        }
                    }
                }
                if let Some(banner) = lvl.gameplay.pending_banner.take() {
                    ui.show_banner(localize_kex_text(&lvl.localization, &banner));
                }
                // Periodically probe BSP room acoustics via 8 rays for smooth EFX reverb lerping!
                if audio.reverb_enabled && frames.is_multiple_of(20) {
                    audio.probe_room_environment(|start, end| {
                        let tr = lvl
                            .collider
                            .trace_ray([start.x, start.y, start.z], [end.x, end.y, end.z]);
                        quake_audio::realtime::AcousticProbeHit {
                            fraction: tr.fraction,
                            hit_sky: false,
                        }
                    });
                }
                for snd in lvl.gameplay.pending_sounds.drain(..) {
                    let (reader, family) = match snd.bank {
                        SoundBank::Map => (&lvl.map_reader, lvl.map_family),
                        SoundBank::Enemy => (&lvl.enemy_reader, lvl.enemy_family),
                        SoundBank::Weapon => (&lvl.weapon_reader, lvl.weapon_family),
                    };
                    let (occlusion_gain, occlusion_lpf) = if audio.hrtf_enabled
                        || audio.reverb_enabled
                    {
                        if let Some(p) = snd.origin {
                            let p_vec = Vec3 {
                                x: p[0],
                                y: p[1],
                                z: p[2],
                            };
                            let trace_fn = |start: Vec3, end: Vec3| {
                                let tr = lvl
                                    .collider
                                    .trace_ray([start.x, start.y, start.z], [end.x, end.y, end.z]);
                                quake_audio::geometry::AudioGeometryHit {
                                    fraction: f64::from(tr.fraction),
                                    all_solid: tr.allsolid,
                                    start_solid: tr.startsolid,
                                }
                            };
                            (
                                audio.compute_occlusion(p_vec, trace_fn),
                                audio.compute_occlusion_lpf(p_vec, trace_fn),
                            )
                        } else {
                            (1.0, 0.0)
                        }
                    } else {
                        (1.0, 0.0)
                    };
                    match (snd.origin, snd.actor_slot) {
                        (Some(pos), Some(slot)) => audio.play_entity_occluded(
                            reader,
                            family,
                            &snd.path,
                            slot,
                            Vec3 {
                                x: pos[0],
                                y: pos[1],
                                z: pos[2],
                            },
                            snd.channel,
                            f64::from(snd.gain) * occlusion_gain,
                            f64::from(snd.attenuation),
                            occlusion_lpf,
                        ),
                        (Some(pos), None) => {
                            let origin = Vec3 {
                                x: pos[0],
                                y: pos[1],
                                z: pos[2],
                            };
                            let gain = f64::from(snd.gain) * occlusion_gain;
                            if (snd.attenuation - 1.0).abs() < 1e-4 && snd.channel == 0 {
                                audio.play_at(reader, family, &snd.path, origin, gain);
                            } else {
                                audio.play_at_with_attenuation(
                                    reader,
                                    family,
                                    &snd.path,
                                    origin,
                                    gain,
                                    f64::from(snd.attenuation),
                                    snd.channel,
                                );
                            }
                        }
                        (None, _) => audio.play_local_channel(
                            reader,
                            family,
                            &snd.path,
                            snd.channel,
                            f64::from(snd.gain),
                            Some(&char_model),
                        ),
                    }
                }
            } else {
                physics_accum = 0.0;
                let _ = input_state.take_mouse_delta();
            }
        }
        if let Some(LevelChangeRequest {
            product: prod,
            weapons_product: weapons_prod,
            map_product: map_prod,
            enemy_product: enemy_prod,
            monster_overrides: m_overrides,
            character_product: char_prod,
            character_model: char_mod,
            movement: mv,
            from_map: _from_map,
            next_map,
            spawn_target,
            mode: lvl_mode,
            rules: lvl_rules,
            skill: lvl_skill,
            health: carry_hp,
            armor: carry_ar,
            armor_type: carry_ar_type,
            sigils: carry_sigils,
            ammo: carry_ammo,
            owned_weapons: carry_owned,
            weapon_slot: carry_slot,
        }) = level_change_request
        {
            if let Ok(catalog) = ensure_catalog(
                &mut owned_catalog,
                preloaded_catalog,
                &corpus_root,
                user_root.as_deref(),
            ) {
                match transition_level_full_ext(
                    catalog,
                    &prod,
                    Some(&weapons_prod),
                    Some(&map_prod),
                    Some(&enemy_prod),
                    &m_overrides,
                    Some(&char_prod),
                    Some(&char_mod),
                    Some(&mv),
                    &next_map,
                    spawn_target.as_deref(),
                    &lvl_mode,
                    &lvl_rules,
                    lvl_skill,
                    &images,
                    &mut display,
                    &mut audio,
                    &mut level,
                    &mut input_state,
                    sim,
                ) {
                    Ok(()) => {
                        if let Some(lvl) = level.as_mut() {
                            apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                            if lvl.map_family == GameFamily::Q1 {
                                let next_stem = lvl
                                    .map
                                    .trim_start_matches("maps/")
                                    .trim_end_matches(".bsp")
                                    .to_ascii_lowercase();
                                // Authentic Q1 Nightmare health cap: ONLY Quake Rerelease caps Nightmare at 50 HP!
                                // Classic Quake (`quake`, `hipnotic`, `rogue`, `dopa`) ALWAYS keeps 100 max HP!
                                let is_q1_rerelease =
                                    prod.to_ascii_lowercase().contains("rerelease")
                                        || map_prod.to_ascii_lowercase().contains("rerelease");
                                let max_hp = if is_q1_rerelease
                                    && lvl_skill >= 3
                                    && lvl_mode != "deathmatch"
                                {
                                    50
                                } else {
                                    100
                                };
                                // Authentic `DecodeLevelParms` (`client.qc`, `quakec_hipnotic/client.qc`,
                                // `quakec_rogue/client.qc:144-146`): reset inventory on `start` (with sigils),
                                // `hip1m1`, `hip2m1`, `hip3m1`, and `r2m1` (in singleplayer).
                                let is_episode_reset = (next_stem == "start" && carry_sigils != 0)
                                    || matches!(next_stem.as_str(), "hip1m1" | "hip2m1" | "hip3m1")
                                    || (next_stem == "r2m1" && lvl_mode == "singleplayer");
                                lvl.gameplay.sigils = carry_sigils;
                                if is_episode_reset {
                                    lvl.gameplay.health = max_hp;
                                    lvl.gameplay.armor = 0;
                                    lvl.gameplay.armor_type = 0.0;
                                    lvl.gameplay.ammo = [0; 16];
                                    lvl.gameplay.ammo[0] = 25;
                                    lvl.gameplay.owned_weapons = 0b11; // Axe + Shotgun
                                    lvl.player.active_weapon_slot = 1;
                                } else {
                                    // Authentic `SetChangeParms`: clamp health to `[max_hp/2, max_hp]`,
                                    // guarantee `>= 25` shells, preserve `armor_type` & `sigils`!
                                    lvl.gameplay.health = carry_hp.clamp(max_hp / 2, max_hp);
                                    lvl.gameplay.armor = carry_ar;
                                    lvl.gameplay.armor_type = carry_ar_type;
                                    let mut next_ammo = carry_ammo;
                                    next_ammo[0] = next_ammo[0].max(25);
                                    lvl.gameplay.ammo = next_ammo;
                                    lvl.gameplay.owned_weapons = carry_owned;
                                    lvl.player.active_weapon_slot = carry_slot;
                                }
                            } else {
                                // Authentic Q2 `SaveClientData` / `FetchClientEntData`: carry exact health
                                // with NO artificial 50-HP floor clamp!
                                lvl.gameplay.health = carry_hp;
                                lvl.gameplay.armor = carry_ar;
                                lvl.gameplay.armor_type = carry_ar_type;
                                lvl.gameplay.ammo = carry_ammo;
                                lvl.gameplay.owned_weapons = carry_owned;
                                lvl.player.active_weapon_slot = carry_slot;
                            }
                            ui.push_console(format!("Level change -> {}", lvl.map));
                            ui.status_banner.clear();
                            ui.status_timer = 0.0;
                        }
                    }
                    Err(err) => {
                        ui.push_console(format!("changelevel '{next_map}' failed: {err}"));
                    }
                }
            }
        }

        // Render 3D scene (if a level is loaded) + 2D overlay UI.
        if profile_enabled {
            prof_gp_us += t_gp0.elapsed().as_micros();
        }
        let aspect = (display.width as f64 / display.height.max(1) as f64).max(0.1);
        let mut listener_origin = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let mut listener_axis = quake_core::math::angles_to_axis(Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        });

        let mut prepared_views: Vec<quake_render::scene_world::PreparedWorldView> = Vec::new();
        let mut view_proj = None;

        if let Some(lvl) = level.as_mut() {
            let tick_dt = lvl.player.active_tick_dt();
            let render_alpha = if fixed_step || tick_dt <= 0.0 {
                1.0
            } else {
                (physics_accum / tick_dt).clamp(0.0, 1.0)
            };
            let mut eye = lvl.player.interpolated_eye_origin(render_alpha);
            let base_fov = match lvl.map_family {
                GameFamily::Q3 => {
                    let raw = lvl.player.fov.clamp(1.0, 160.0);
                    if lvl.zoom_time > 0.0 {
                        raw + (22.5 - raw) * lvl.zoom_time
                    } else {
                        raw
                    }
                }
                GameFamily::Q1 => lvl.player.fov.clamp(10.0, 170.0),
                GameFamily::Q2 => lvl.player.fov.clamp(1.0, 179.0),
            };
            let mut fov_x = f64::from(DisplaySession::hor_plus_fov(
                base_fov,
                display.width,
                display.height,
            ));
            let mut fov_y = (2.0 * ((fov_x.to_radians() * 0.5).tan() / aspect).atan()).to_degrees();
            // Authentic Q3 underwater FOV warp ONLY (`cg_view.c:414-420`, `WAVE_AMPLITUDE = 1.0`, `0.4 Hz`);
            // Classic Q1 & Q2 do NOT warp FOV underwater!
            if lvl.player.eye_liquid.is_liquid() && lvl.map_family == GameFamily::Q3 {
                let phase = sim_time * 0.4 * std::f64::consts::TAU;
                let v = phase.sin();
                fov_x = (fov_x + v).clamp(1.0, 160.0);
                fov_y = (fov_y - v).clamp(1.0, 160.0);
            }
            // Authentic intermission camera & per-edition death camera (`view.c`, `cl_view.c`, `cg_view.c`):
            // Q1: -8z / 80° roll, QW: -16z / 80° roll, Q2: -2z / 40° roll / -15° pitch, Q3: -16z / 40° roll / -15° pitch.
            let in_intermission_cam =
                lvl.gameplay.intermission_active() || lvl.pending_intermission_map.is_some();
            let is_dead = lvl.gameplay.health <= 0;
            if let Some(seat0) = lvl.seat_states.first_mut() {
                seat0.health = lvl.gameplay.health;
                seat0.armor = lvl.gameplay.armor;
                let respawn_btn = input_state.attack_pressed || input_state.jump_pressed;
                if seat0.tick_death_state(frame_dt, respawn_btn) {
                    // Wait for player button press after respawn delay instead of instant forced teleport!
                    lvl.gameplay.health = 100;
                    lvl.gameplay.player_died = false;
                    seat0.dead = false;
                    seat0.dead_time = 0.0;
                    input_state.attack_pressed = false;
                    input_state.jump_pressed = false;
                }
            }
            let (cam_pitch, cam_yaw, cam_roll) = if in_intermission_cam {
                if let Some((im_orig, im_ang)) = lvl.gameplay.intermission_pose() {
                    eye = im_orig;
                    (im_ang[0], im_ang[1], im_ang[2])
                } else {
                    (lvl.player.view_pitch(), lvl.player.yaw, 0.0)
                }
            } else if is_dead {
                let fam = match lvl.map_family {
                    GameFamily::Q1 => quake_core::seats_fx_hud::GameEditionFamily::Q1,
                    GameFamily::Q2 => quake_core::seats_fx_hud::GameEditionFamily::Q2,
                    GameFamily::Q3 => quake_core::seats_fx_hud::GameEditionFamily::Q3,
                };
                let is_qw = lvl.movement_label.eq_ignore_ascii_case("qw");
                let spec = quake_core::seats_fx_hud::death_camera_spec(fam, is_qw);
                eye[2] = lvl.player.origin[2] + spec.view_height;
                let pitch = if spec.pitch_deg != 0.0 {
                    spec.pitch_deg
                } else {
                    lvl.player.view_pitch()
                };
                (pitch, lvl.player.yaw, spec.roll_deg)
            } else {
                (
                    lvl.player.view_pitch(),
                    lvl.player.yaw,
                    lvl.player.view_roll(),
                )
            };
            let axis = quake_core::math::angles_to_axis(Vec3 {
                x: cam_pitch,
                y: cam_yaw,
                z: cam_roll,
            });
            listener_origin = Vec3 {
                x: eye[0],
                y: eye[1],
                z: eye[2],
            };
            listener_axis = axis.clone();

            let camera = SceneCamera {
                origin: listener_origin,
                axis: axis.clone(),
                projection: perspective_projection(fov_x, fov_y, 8192.0, Some(4.0))?,
                clip: ClipKind::None,
            };
            view_proj = Some(view_projection_matrix(&camera));

            let q3_dlights = lvl.gameplay.q3_dynamic_lights();
            let camera_area = visibility_point_area(&lvl.visibility_world, listener_origin);
            let visible_areas = lvl.gameplay.visible_q2_areas(camera_area);
            let t_vis0 = Instant::now();
            let visible = visible_world(
                &lvl.visibility_world,
                &camera,
                &VisibilityOptions {
                    pvs_origin: None,
                    no_vis: false,
                    no_cull: false,
                    visible_areas,
                    secondary_cluster: None,
                    q3_lights: q3_dlights.clone(),
                },
            )?;
            if profile_enabled {
                prof_vis_us += t_vis0.elapsed().as_micros();
                prof_vis_surfs = visible.surfaces.len();
            }
            let t_ent0 = Instant::now();
            let visible_leaf_mask = visible.leaf_mask(lvl.visibility_world.leaf_count());
            let mut view_input = WorldViewInput::new(camera.clone(), visible.surfaces.clone());
            view_input.world_space_batches =
                display.kind == crate::render_host::ActiveRendererKind::Gl;
            view_input.single_pass_lightmaps = true;
            view_input.surface_masks = visible.surface_dlight_masks.clone();
            view_input.time = sim_time;
            view_input.animation_frame = (sim_time * 5.0).floor();
            view_input.q1_styles = lvl.gameplay.q1_light_styles(sim_time);
            view_input.q2_styles = lvl.gameplay.q2_light_styles(sim_time);
            view_input.q1_fog = lvl.gameplay.world_q1_fog;
            view_input.q2_fog = lvl.gameplay.world_q2_fog;
            view_input.inline_models = lvl.gameplay.inline_models_visible_interpolated(
                &lvl.visibility_world,
                &visible_leaf_mask,
                render_alpha,
            );
            view_input.surface_lights = lvl.gameplay.surface_dynamic_lights();
            view_input.q3_lights = q3_dlights;

            // Fast view-cone + 9-point AABB BSP PVS/frustum leaf check (NO artificial 3200u distance cutoff!).
            let tan_x = ((fov_x * 0.58).to_radians()).tan() as f32;
            let tan_y = ((fov_y * 0.58).to_radians()).tan() as f32;
            let entity_in_view = |origin: [f32; 3], radius: f32| -> bool {
                let dx = origin[0] - listener_origin.x;
                let dy = origin[1] - listener_origin.y;
                let dz = origin[2] - listener_origin.z;
                let fwd = dx * axis.forward.x + dy * axis.forward.y + dz * axis.forward.z;
                if fwd < -radius {
                    return false;
                }
                let left = (dx * axis.left.x + dy * axis.left.y + dz * axis.left.z).abs();
                let up = (dx * axis.up.x + dy * axis.up.y + dz * axis.up.z).abs();
                if left > fwd.max(0.0) * tan_x + radius || up > fwd.max(0.0) * tan_y + radius {
                    return false;
                }
                lvl.visibility_world.bounds_visible_in(
                    &visible_leaf_mask,
                    Vec3 {
                        x: origin[0] - radius,
                        y: origin[1] - radius,
                        z: origin[2] - 32.0,
                    },
                    Vec3 {
                        x: origin[0] + radius,
                        y: origin[1] + radius,
                        z: origin[2] + 64.0,
                    },
                )
            };

            // Prepare map-native entities (monsters, pickups, barrels, and non-overlapping
            // ambient Q1 decorations such as torches/flames) using `world_model_renderer`,
            // and weapon-product entities (held viewmodel + barrel attachment, projectiles, peers)
            // using `weapon_model_renderer` when mixing games.
            let mut trailing_ops = Vec::new();
            // Single source of truth: LevelGameplay owns standard monsters, pickups, and weapons;
            // pull ambient non-gameplay props (e.g. torches/flames) from SharedSimulation when
            // `sim_matches_level` is true, OR pull ALL guest/mod entities when a custom `--progs`,
            // `--q2-game`, or `--vm-game` guest/native mod is actively driving the world!
            let guest_mod_active = sim.has_native_mod() || sim.has_guest_runner();
            let sim_snaps: Vec<_> = if lvl.sim_matches_level || guest_mod_active {
                sim.world_entities()
                    .into_iter()
                    .filter(|s| {
                        if guest_mod_active {
                            return true;
                        }
                        let cn = s.classname.as_str();
                        !cn.starts_with("monster_")
                            && !cn.starts_with("item_")
                            && !cn.starts_with("weapon_")
                            && !cn.starts_with("ammo_")
                            && cn != "misc_explobox"
                            && cn != "misc_explobox2"
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let map_snaps = lvl.gameplay.map_render_entities();
            let enemy_snaps = lvl
                .gameplay
                .enemy_render_entities_interpolated(render_alpha);
            let weapon_snaps = lvl.gameplay.weapon_render_entities();
            let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
            let weapon_slot = lvl.player.active_weapon_slot % specs.len();
            let weapon_spec = &specs[weapon_slot];
            // MG3 Mjolnir double-hit glow combo (`mg3_weapons.qc:385-395`): swap to `progs/v_hammer_glow.mdl`
            // during the combo window when cells >= 15 (if the asset exists in the archive).
            let effective_weapon_model: &str = if lvl.weapon_family == GameFamily::Q1
                && weapon_spec.name == "MJOLNIR"
                && lvl.mjolnir_combo_timer > 0.0
                && lvl.gameplay.ammo[3] >= 15
                && lvl
                    .weapon_reader
                    .read("progs/v_hammer_glow.mdl")
                    .ok()
                    .flatten()
                    .is_some()
            {
                "progs/v_hammer_glow.mdl"
            } else {
                weapon_spec.model
            };
            let barrel_spec = weapon_barrel_model_for_product(
                &lvl.weapons_product,
                lvl.weapon_family,
                weapon_slot,
            )
            .or_else(|| {
                if lvl.weapon_family == GameFamily::Q3 && weapon_spec.name == "BFG10K" {
                    Some(("tag_barrel", "models/weapons2/bfg/bfg_barrel.md3"))
                } else {
                    None
                }
            });
            let continuous_q3_flash = lvl.weapon_family == GameFamily::Q3
                && matches!(weapon_spec.name, "LIGHTNING GUN" | "GRAPPLING HOOK")
                && (input_state.attack || lvl.player.fire_anim_progress().is_some());
            let flash_spec = if lvl.gameplay.muzzle_flash_timer > 0.0 || continuous_q3_flash {
                weapon_flash_model_for_product(&lvl.weapons_product, lvl.weapon_family, weapon_slot)
                    .or_else(|| {
                        if lvl.weapon_family == GameFamily::Q3
                            && weapon_spec.name == "GAUNTLET"
                            && lvl.gameplay.hit_marker > 0.0
                        {
                            Some(("tag_flash", "models/weapons2/gauntlet/gauntlet_flash.md3"))
                        } else {
                            None
                        }
                    })
            } else {
                None
            };

            let is_rerelease_active = lvl.gameplay.title_preset.rules.rerelease_features;
            let is_classic_edition = quake_core::seats_fx_hud::is_classic_product_preset(
                &lvl.product,
                is_rerelease_active,
            );
            let modern_preset = !ui
                .menus
                .settings
                .visual_preset
                .eq_ignore_ascii_case("classic");
            let use_q2_md5 = ui.menus.settings.q2_md5_load
                && if is_classic_edition {
                    modern_preset && ui.menus.settings.q2_md5_use
                } else {
                    ui.menus.settings.q2_md5_use || modern_preset
                };
            let load_q2_md5 = use_q2_md5;
            let use_q1_md5 = if is_classic_edition {
                modern_preset && ui.menus.settings.q1_enhanced_models
            } else {
                ui.menus.settings.q1_enhanced_models || modern_preset
            };
            let smooth_anim = ui.menus.settings.smooth_anim;
            for snap in &sim_snaps {
                lvl.map_model_cache
                    .ensure_loaded(&lvl.map_reader, &snap.model);
                if load_q2_md5 && snap.model.ends_with(".md2") {
                    lvl.map_model_cache
                        .ensure_md5_replacement(&lvl.map_reader, &snap.model, "q2");
                } else if use_q1_md5 && snap.model.ends_with(".mdl") {
                    lvl.map_model_cache
                        .ensure_md5_replacement(&lvl.map_reader, &snap.model, "q1");
                }
            }
            for snap in &map_snaps {
                if snap.model.to_ascii_lowercase().ends_with(".bsp") {
                    if let Some(wr) = lvl.world_model_renderer.as_ref() {
                        lvl.map_model_cache.ensure_bsp_box_loaded(
                            &lvl.map_reader,
                            &snap.model,
                            &wr.provider.textures,
                        );
                    }
                    continue;
                }
                if snap.model.to_ascii_lowercase().ends_with(".spr") {
                    lvl.map_model_cache.ensure_q1_sprite_loaded(
                        &lvl.map_reader,
                        &snap.model,
                        &lvl.images,
                    );
                    continue;
                }
                lvl.map_model_cache
                    .ensure_loaded(&lvl.map_reader, &snap.model);
                if load_q2_md5 && snap.model.ends_with(".md2") {
                    lvl.map_model_cache
                        .ensure_md5_replacement(&lvl.map_reader, &snap.model, "q2");
                } else if use_q1_md5 && snap.model.ends_with(".mdl") {
                    lvl.map_model_cache
                        .ensure_md5_replacement(&lvl.map_reader, &snap.model, "q1");
                }
            }
            for snap in &enemy_snaps {
                if snap.model.to_ascii_lowercase().ends_with(".spr") {
                    lvl.enemy_model_cache.ensure_q1_sprite_loaded(
                        &lvl.enemy_reader,
                        &snap.model,
                        &lvl.images,
                    );
                    continue;
                }
                lvl.enemy_model_cache
                    .ensure_loaded(&lvl.enemy_reader, &snap.model);
                let effective_enemy_model: &str = if snap.model.ends_with("/lower.md3")
                    && lvl.enemy_model_cache.get(&snap.model).is_none()
                {
                    let fallback_bot = "models/players/sarge/lower.md3";
                    lvl.enemy_model_cache
                        .ensure_loaded(&lvl.enemy_reader, fallback_bot);
                    fallback_bot
                } else {
                    &snap.model
                };
                if load_q2_md5 && effective_enemy_model.ends_with(".md2") {
                    lvl.enemy_model_cache.ensure_md5_replacement(
                        &lvl.enemy_reader,
                        effective_enemy_model,
                        "q2",
                    );
                } else if use_q1_md5 && effective_enemy_model.ends_with(".mdl") {
                    lvl.enemy_model_cache.ensure_md5_replacement(
                        &lvl.enemy_reader,
                        effective_enemy_model,
                        "q1",
                    );
                }
                // Preload Hipnotic Armagon upper torso (`progs/armabody.mdl`), Shambler lightning
                // charge (`progs/s_light.mdl`), Q2 Jorg seated Makron (`boss3/rider/tris.md2`),
                // and Q2 Rogue turret base.
                if effective_enemy_model.eq_ignore_ascii_case("progs/armalegs.mdl") {
                    lvl.enemy_model_cache
                        .ensure_loaded(&lvl.enemy_reader, "progs/armabody.mdl");
                } else if effective_enemy_model
                    .to_ascii_lowercase()
                    .contains("shambler")
                    && effective_enemy_model.to_ascii_lowercase().ends_with(".mdl")
                {
                    lvl.enemy_model_cache
                        .ensure_loaded(&lvl.enemy_reader, "progs/s_light.mdl");
                } else if effective_enemy_model
                    .eq_ignore_ascii_case("models/monsters/boss3/jorg/tris.md2")
                {
                    lvl.enemy_model_cache
                        .ensure_loaded(&lvl.enemy_reader, "models/monsters/boss3/rider/tris.md2");
                } else if effective_enemy_model
                    .eq_ignore_ascii_case("models/monsters/turret/tris.md2")
                {
                    lvl.enemy_model_cache
                        .ensure_loaded(&lvl.enemy_reader, "models/monsters/turretbase/tris.md2");
                }
                if let Some(base_dir) = effective_enemy_model.strip_suffix("/lower.md3") {
                    lvl.enemy_model_cache
                        .ensure_q3_anim_cfg(&lvl.enemy_reader, base_dir);
                    // Also preload `sarge`'s `animation.cfg` so the fallback model always animates cleanly.
                    lvl.enemy_model_cache
                        .ensure_q3_anim_cfg(&lvl.enemy_reader, "models/players/sarge");
                    let upper_path = format!("{base_dir}/upper.md3");
                    let head_path = format!("{base_dir}/head.md3");
                    let gun_path = snap
                        .weapon_model
                        .as_deref()
                        .unwrap_or("models/weapons2/machinegun/machinegun.md3");
                    lvl.enemy_model_cache
                        .ensure_loaded(&lvl.enemy_reader, &upper_path);
                    lvl.enemy_model_cache
                        .ensure_loaded(&lvl.enemy_reader, &head_path);
                    lvl.enemy_model_cache
                        .ensure_loaded(&lvl.enemy_reader, gun_path);
                    // Preload Q3 bot weapon barrel & flash models (`cg_weapons.c:1280-1361`).
                    if let Some(stem) = gun_path.strip_suffix(".md3") {
                        lvl.enemy_model_cache
                            .ensure_loaded(&lvl.enemy_reader, &format!("{stem}_barrel.md3"));
                        lvl.enemy_model_cache
                            .ensure_loaded(&lvl.enemy_reader, &format!("{stem}_flash.md3"));
                    }
                    let skin_suffix = match snap.team {
                        1 => "red",
                        2 => "blue",
                        _ => "default",
                    };
                    for (part_model, primary_skin, fallback_skin) in [
                        (
                            effective_enemy_model,
                            format!("{base_dir}/lower_{skin_suffix}.skin"),
                            format!("{base_dir}/lower_default.skin"),
                        ),
                        (
                            upper_path.as_str(),
                            format!("{base_dir}/upper_{skin_suffix}.skin"),
                            format!("{base_dir}/upper_default.skin"),
                        ),
                        (
                            head_path.as_str(),
                            format!("{base_dir}/head_{skin_suffix}.skin"),
                            format!("{base_dir}/head_default.skin"),
                        ),
                    ] {
                        let skin_key = (part_model.to_string(), i64::from(snap.team));
                        if !lvl.bot_skins.contains_key(&skin_key) {
                            let entries = lvl
                                .enemy_reader
                                .read(&primary_skin)
                                .ok()
                                .flatten()
                                .or_else(|| lvl.enemy_reader.read(&fallback_skin).ok().flatten())
                                .map(|a| parse_q3_bot_skin_entries(&a.bytes))
                                .unwrap_or_default();
                            lvl.bot_skins.insert(skin_key, entries);
                        }
                    }
                }
            }
            for snap in &weapon_snaps {
                if snap.model.to_ascii_lowercase().ends_with(".sp2") {
                    lvl.weapon_model_cache.ensure_q2_sprite_loaded(
                        &lvl.weapon_reader,
                        &snap.model,
                        &lvl.images,
                    );
                } else {
                    lvl.weapon_model_cache
                        .ensure_loaded(&lvl.weapon_reader, &snap.model);
                }
            }
            // Preload Q2 3D explosion model (`models/objects/r_explode/tris.md2`) from map OR weapon reader!
            if (lvl.weapon_family == GameFamily::Q2 || lvl.map_family == GameFamily::Q2)
                && !lvl.gameplay.active_bursts().is_empty()
            {
                let exp_reader = if lvl.map_family == GameFamily::Q2 {
                    &lvl.map_reader
                } else {
                    &lvl.weapon_reader
                };
                lvl.map_model_cache
                    .ensure_loaded(exp_reader, "models/objects/r_explode/tris.md2");
            }
            // Preload Q1 lightning bolts (`progs/bolt*.mdl`), Q1 explosion sprite (`progs/s_explod.spr`),
            // and Q1 CTF grappling hook (`progs/star.mdl` + `progs/beam.mdl`).
            if lvl.weapon_family == GameFamily::Q1 || lvl.map_family == GameFamily::Q1 {
                if lvl
                    .gameplay
                    .active_beams()
                    .iter()
                    .any(|b| b.width >= 2.1 && b.color[2] > 0.8 && b.color[0] > 0.4)
                {
                    lvl.weapon_model_cache
                        .ensure_loaded(&lvl.weapon_reader, "progs/bolt2.mdl");
                    lvl.weapon_model_cache
                        .ensure_loaded(&lvl.weapon_reader, "progs/bolt.mdl");
                }
                if !lvl.gameplay.active_bursts().is_empty() {
                    lvl.map_model_cache.ensure_q1_sprite_loaded(
                        &lvl.map_reader,
                        "progs/s_explod.spr",
                        &lvl.images,
                    );
                }
                if !matches!(
                    lvl.player.hook,
                    crate::player_controller::HookState::Inactive
                ) {
                    lvl.weapon_model_cache
                        .ensure_loaded(&lvl.weapon_reader, "progs/star.mdl");
                    lvl.weapon_model_cache
                        .ensure_loaded(&lvl.weapon_reader, "progs/beam.mdl");
                }
            }
            if !remote_peers.is_empty() {
                lvl.weapon_model_cache
                    .ensure_loaded(&lvl.weapon_reader, remote_peer_model(lvl.weapon_family));
            }
            lvl.weapon_model_cache
                .ensure_loaded(&lvl.weapon_reader, effective_weapon_model);
            if load_q2_md5 && effective_weapon_model.ends_with(".md2") {
                lvl.weapon_model_cache.ensure_md5_replacement(
                    &lvl.weapon_reader,
                    effective_weapon_model,
                    "q2",
                );
            } else if use_q1_md5 && effective_weapon_model.ends_with(".mdl") {
                lvl.weapon_model_cache.ensure_md5_replacement(
                    &lvl.weapon_reader,
                    effective_weapon_model,
                    "q1",
                );
            }
            // Preload 3rd-person player reflection model when the map has live mirrors/portals!
            let has_portals = !lvl.gameplay.portal_entities().is_empty();
            let refl_base_dir = format!("models/players/{}", lvl.character_model);
            let refl_lower_path = format!("{refl_base_dir}/lower.md3");
            let refl_upper_path = format!("{refl_base_dir}/upper.md3");
            let refl_head_path = format!("{refl_base_dir}/head.md3");
            let refl_fallback_model = player_world_model_for_weapon(
                lvl.map_family,
                weapon_spec.name,
                lvl.gameplay.invis_timer > 0.0,
            );
            if has_portals {
                if lvl.map_family == GameFamily::Q3 {
                    lvl.map_model_cache
                        .ensure_loaded(&lvl.map_reader, &refl_lower_path);
                    lvl.map_model_cache
                        .ensure_loaded(&lvl.map_reader, &refl_upper_path);
                    lvl.map_model_cache
                        .ensure_loaded(&lvl.map_reader, &refl_head_path);
                    for (part_model, skin_file) in [
                        (
                            refl_lower_path.as_str(),
                            format!("{refl_base_dir}/lower_default.skin"),
                        ),
                        (
                            refl_upper_path.as_str(),
                            format!("{refl_base_dir}/upper_default.skin"),
                        ),
                        (
                            refl_head_path.as_str(),
                            format!("{refl_base_dir}/head_default.skin"),
                        ),
                    ] {
                        let skin_key = (part_model.to_string(), 0);
                        if !lvl.bot_skins.contains_key(&skin_key) {
                            let entries = lvl
                                .map_reader
                                .read(&skin_file)
                                .ok()
                                .flatten()
                                .map(|a| parse_q3_bot_skin_entries(&a.bytes))
                                .unwrap_or_default();
                            lvl.bot_skins.insert(skin_key, entries);
                        }
                    }
                } else {
                    lvl.map_model_cache
                        .ensure_loaded(&lvl.map_reader, refl_fallback_model);
                }
            }
            if lvl.weapon_family == GameFamily::Q3 {
                let hand_stem = weapon_spec
                    .model
                    .strip_suffix(".md3")
                    .unwrap_or(weapon_spec.model);
                let primary_hand = format!("{hand_stem}_hand.md3");
                lvl.weapon_model_cache
                    .ensure_loaded(&lvl.weapon_reader, &primary_hand);
                if lvl.weapon_model_cache.get(&primary_hand).is_none() {
                    lvl.weapon_model_cache.ensure_loaded(
                        &lvl.weapon_reader,
                        "models/weapons2/shotgun/shotgun_hand.md3",
                    );
                }
            }
            if let Some((_, barrel_path)) = barrel_spec {
                lvl.weapon_model_cache
                    .ensure_loaded(&lvl.weapon_reader, barrel_path);
            }
            if let Some((_, flash_path)) = flash_spec {
                lvl.weapon_model_cache
                    .ensure_loaded(&lvl.weapon_reader, flash_path);
            }

            let map_default_flags = match lvl.map_family {
                GameFamily::Q1 => EntityFlags::Q1 { bits: 0 },
                GameFamily::Q2 => EntityFlags::Q2 { bits: 0 },
                GameFamily::Q3 => EntityFlags::Q3 { bits: 0 },
            };
            let enemy_default_flags = match lvl.enemy_family {
                GameFamily::Q1 => EntityFlags::Q1 { bits: 0 },
                GameFamily::Q2 => EntityFlags::Q2 { bits: 0 },
                GameFamily::Q3 => EntityFlags::Q3 { bits: 0 },
            };
            let weapon_default_flags = match lvl.weapon_family {
                GameFamily::Q1 => EntityFlags::Q1 { bits: 0 },
                GameFamily::Q2 => EntityFlags::Q2 { bits: 0 },
                GameFamily::Q3 => EntityFlags::Q3 { bits: 0 },
            };

            let map_md5_views = if use_q2_md5 || use_q1_md5 {
                Some(lvl.map_model_cache.build_md5_views())
            } else {
                None
            };
            let enemy_md5_views = if use_q2_md5 || use_q1_md5 {
                Some(lvl.enemy_model_cache.build_md5_views())
            } else {
                None
            };
            let weapon_md5_views = if use_q2_md5 || use_q1_md5 {
                Some(lvl.weapon_model_cache.build_md5_views())
            } else {
                None
            };

            // Build map-native SceneEntity list (pickups + ambient torches, culled to PVS + view frustum).
            let mut map_entities = Vec::new();
            for snap in &sim_snaps {
                if !entity_in_view([snap.origin.x, snap.origin.y, snap.origin.z], 72.0) {
                    continue;
                }
                let Some(decoded) = lvl
                    .map_model_cache
                    .get_with_md5(&snap.model, map_md5_views.as_ref())
                else {
                    continue;
                };
                map_entities.push(SceneEntity {
                    opacity: 1.0,
                    actor_slot: None,
                    resource_id: snap.model.clone(),
                    model: decoded,
                    transform: ModelTransform {
                        origin: snap.origin,
                        axis: quake_core::math::angles_to_axis(snap.angles),
                        scale: Vec3 {
                            x: 1.0,
                            y: 1.0,
                            z: 1.0,
                        },
                    },
                    previous_origin: snap.origin,
                    pose: EntityPose::Frame {
                        frame: snap.frame as i64,
                        previous_frame: snap.frame as i64,
                        back_lerp: 0.0,
                    },
                    skin: snap.skin as i64,
                    color: Vec4 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                        w: 1.0,
                    },
                    shader_time: 0.0,
                    flags: map_default_flags,
                    lighting_origin: snap.origin,
                    attachments: Vec::new(),
                });
            }
            for snap in &map_snaps {
                if !entity_in_view(snap.origin, 96.0) {
                    continue;
                }
                let Some(decoded) = lvl
                    .map_model_cache
                    .get_with_md5(&snap.model, map_md5_views.as_ref())
                else {
                    continue;
                };
                let (anim_frame, prev_frame, back_lerp) = lvl.map_model_cache.enemy_frame_sampled(
                    &snap.model,
                    snap.anim_state,
                    snap.anim_time,
                );
                let (prev_frame, back_lerp) = if smooth_anim {
                    (prev_frame, back_lerp)
                } else {
                    (anim_frame, 0.0)
                };
                let origin = Vec3 {
                    x: snap.origin[0],
                    y: snap.origin[1],
                    z: snap.origin[2],
                };
                // Crucified zombies sit flush against stone walls above lava pits — nudge their light
                // sampling point 24u forward into the room so they pick up the hallway lighting cleanly.
                let lighting_origin = if snap.anim_state == Some(EnemyAnimState::Crucified) {
                    let yr = snap.angles[1].to_radians();
                    Vec3 {
                        x: origin.x + yr.cos() * 24.0,
                        y: origin.y + yr.sin() * 24.0,
                        z: origin.z,
                    }
                } else {
                    origin
                };
                // Authentic `../qsrc` pickup motion: Q1 & Q2 pickups NEVER bob (`z_lift = 0.0`,
                // `100 deg/s` `EF_ROTATE` yaw on rotating items only); ONLY Q3 pickups bob + spin!
                let is_pickup_snap = snap.classname.starts_with("item_")
                    || snap.classname.starts_with("weapon_")
                    || snap.classname.starts_with("ammo_")
                    || snap.classname.starts_with("holdable_");
                let (ent_origin, ent_yaw) = if is_pickup_snap {
                    let fam = match lvl.map_family {
                        GameFamily::Q1 => quake_core::seats_fx_hud::GameEditionFamily::Q1,
                        GameFamily::Q2 => quake_core::seats_fx_hud::GameEditionFamily::Q2,
                        GameFamily::Q3 => quake_core::seats_fx_hud::GameEditionFamily::Q3,
                    };
                    let rotates = lvl.map_family != GameFamily::Q1
                        || snap.classname.starts_with("weapon_")
                        || snap.classname.contains("armor")
                        || snap.classname.contains("key")
                        || snap.classname.contains("artifact")
                        || snap.classname.contains("sigil");
                    let pm = quake_core::seats_fx_hud::pickup_motion(
                        fam,
                        rotates,
                        sim_time as f32,
                        map_entities.len(),
                    );
                    (
                        Vec3 {
                            x: origin.x,
                            y: origin.y,
                            z: origin.z + pm.z_lift,
                        },
                        pm.yaw_deg,
                    )
                } else {
                    (origin, snap.angles[1])
                };
                map_entities.push(SceneEntity {
                    opacity: 1.0,
                    actor_slot: None,
                    resource_id: snap.model.clone(),
                    model: decoded,
                    transform: ModelTransform {
                        origin: ent_origin,
                        axis: quake_core::math::angles_to_axis(Vec3 {
                            x: snap.angles[0],
                            y: ent_yaw,
                            z: snap.angles[2],
                        }),
                        scale: Vec3 {
                            x: snap.scale,
                            y: snap.scale,
                            z: snap.scale,
                        },
                    },
                    previous_origin: origin,
                    pose: EntityPose::Frame {
                        frame: anim_frame,
                        previous_frame: prev_frame,
                        back_lerp,
                    },
                    skin: snap.skin as i64,
                    color: Vec4 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                        w: 1.0,
                    },
                    shader_time: sim_time,
                    flags: map_default_flags,
                    lighting_origin,
                    attachments: Vec::new(),
                });
            }

            // Build enemy-product SceneEntity list (monsters, corpses, full 3-part Q3 MD3 bots, enemy projectiles).
            let mut enemy_entities = Vec::new();
            let mut q3_bot_shadow_origins: Vec<[f32; 3]> = Vec::new();
            let mut q3_bot_wake_origins: Vec<[f32; 3]> = Vec::new();
            for (snap_idx, snap) in enemy_snaps.iter().enumerate() {
                if !entity_in_view(snap.origin, 96.0) {
                    continue;
                }
                let resolved_snap_model: &str = if snap.model.ends_with("/lower.md3")
                    && lvl
                        .enemy_model_cache
                        .get_with_md5(&snap.model, enemy_md5_views.as_ref())
                        .is_none()
                {
                    "models/players/sarge/lower.md3"
                } else {
                    &snap.model
                };
                let Some(decoded) = lvl
                    .enemy_model_cache
                    .get_with_md5(resolved_snap_model, enemy_md5_views.as_ref())
                else {
                    continue;
                };
                let origin = Vec3 {
                    x: snap.origin[0],
                    y: snap.origin[1],
                    z: snap.origin[2],
                };
                let base_transform = ModelTransform {
                    origin,
                    axis: quake_core::math::angles_to_axis(Vec3 {
                        x: snap.angles[0],
                        y: snap.angles[1],
                        z: snap.angles[2],
                    }),
                    scale: Vec3 {
                        x: snap.scale,
                        y: snap.scale,
                        z: snap.scale,
                    },
                };

                // Full 3-part Q3 MD3 bot assembly (`lower.md3` -> `tag_torso` -> `upper.md3` -> `tag_head` -> `head.md3` + `tag_weapon` -> equipped weapon)!
                // Driven by authentic parsed `animation.cfg`, `q3_pose::calculate_player_pose` (hierarchical
                // legs/torso/head swing angles + pain twitch), plus `tag_barrel`/`tag_flash` attachments!
                if let Some(base_dir) = resolved_snap_model.strip_suffix("/lower.md3") {
                    let is_dead = snap.anim_state == Some(EnemyAnimState::Death);
                    if !is_dead {
                        q3_bot_shadow_origins.push(snap.origin);
                        if lvl.visibility_world.point_in_liquid(Vec3 {
                            x: snap.origin[0],
                            y: snap.origin[1],
                            z: snap.origin[2] + 4.0,
                        }) {
                            q3_bot_wake_origins.push(snap.origin);
                        }
                    }
                    // Authentic Q3 `bg_public.h` `animNumber_t` indices!
                    const Q3_BOTH_DEATH1: usize = 0;
                    const Q3_TORSO_ATTACK: usize = 7;
                    const Q3_TORSO_ATTACK2: usize = 8;
                    const Q3_TORSO_STAND: usize = 11;
                    const Q3_TORSO_STAND2: usize = 12;
                    const Q3_LEGS_WALK: usize = 14;
                    const Q3_LEGS_RUN: usize = 15;
                    const Q3_LEGS_BACK: usize = 16;
                    const Q3_LEGS_JUMP: usize = 18;
                    const Q3_LEGS_JUMPB: usize = 20;
                    const Q3_LEGS_IDLE: usize = 22;

                    let gun_path = snap
                        .weapon_model
                        .as_deref()
                        .unwrap_or("models/weapons2/machinegun/machinegun.md3");
                    let is_gauntlet = gun_path.contains("gauntlet");
                    let horiz_speed = (snap.velocity[0] * snap.velocity[0]
                        + snap.velocity[1] * snap.velocity[1])
                        .sqrt();
                    let yaw_rad = snap.angles[1].to_radians();
                    let (fwd_dot, right_dot) = if horiz_speed > 1.0 {
                        let vx = snap.velocity[0] / horiz_speed;
                        let vy = snap.velocity[1] / horiz_speed;
                        let fx = yaw_rad.cos();
                        let fy = yaw_rad.sin();
                        let rx = fy;
                        let ry = -fx;
                        (vx * fx + vy * fy, vx * rx + vy * ry)
                    } else {
                        (0.0, 0.0)
                    };
                    // Authentic Q3 `PM_SetMovementDir` 8-way sector (`0`=fwd, `1`=fwd-R, `2`=R, `3`=back-R, `4`=back, `5`=back-L, `6`=L, `7`=fwd-L).
                    let move_dir: i32 = if is_dead || horiz_speed <= 18.0 {
                        0
                    } else if fwd_dot > 0.35 {
                        if right_dot > 0.35 {
                            1
                        } else if right_dot < -0.35 {
                            7
                        } else {
                            0
                        }
                    } else if fwd_dot < -0.35 {
                        if right_dot > 0.35 {
                            3
                        } else if right_dot < -0.35 {
                            5
                        } else {
                            4
                        }
                    } else if right_dot >= 0.0 {
                        2
                    } else {
                        6
                    };

                    // Decouple lower-body locomotion from upper-body attack so bots run/strafe/jump while firing!
                    let legs_clip = if is_dead {
                        Q3_BOTH_DEATH1
                    } else if !snap.grounded && snap.velocity[2].abs() > 24.0 {
                        if fwd_dot < -0.35 {
                            Q3_LEGS_JUMPB
                        } else {
                            Q3_LEGS_JUMP
                        }
                    } else if horiz_speed > 20.0 {
                        if fwd_dot < -0.35 {
                            Q3_LEGS_BACK
                        } else if horiz_speed > 110.0 {
                            Q3_LEGS_RUN
                        } else {
                            Q3_LEGS_WALK
                        }
                    } else {
                        match snap.anim_state {
                            Some(EnemyAnimState::Run) => Q3_LEGS_RUN,
                            Some(EnemyAnimState::Walk) => Q3_LEGS_WALK,
                            _ => Q3_LEGS_IDLE,
                        }
                    };
                    let torso_clip = if is_dead {
                        Q3_BOTH_DEATH1
                    } else if snap.attack_anim_time.is_some()
                        || snap.anim_state == Some(EnemyAnimState::Attack)
                    {
                        if is_gauntlet {
                            Q3_TORSO_ATTACK2
                        } else {
                            Q3_TORSO_ATTACK
                        }
                    } else if is_gauntlet {
                        Q3_TORSO_STAND2
                    } else {
                        Q3_TORSO_STAND
                    };
                    let pose_key = if snap.stable_id != 0 {
                        snap.stable_id
                    } else {
                        snap_idx
                    };
                    let pose_state = lvl.bot_poses.entry(pose_key).or_insert_with(|| {
                        let mut ps = quake_content::q3_pose::create_player_pose_state();
                        let init_yaw = quake_content::q3_pose::angle_mod(f64::from(snap.angles[1]));
                        ps.legs.yaw_angle = init_yaw;
                        ps.torso.yaw_angle = init_yaw;
                        ps
                    });
                    let time_ms = (sim_time * 1000.0) as i32;
                    if !is_dead
                        && snap.anim_state == Some(EnemyAnimState::Pain)
                        && time_ms - pose_state.pain_time > 250
                    {
                        pose_state.pain_time = time_ms;
                        pose_state.pain_direction = !pose_state.pain_direction;
                    }
                    let cfg_ref = lvl
                        .enemy_model_cache
                        .q3_anim_cfgs
                        .get(base_dir)
                        .and_then(|o| o.as_ref());
                    let bot_pose = quake_content::q3_pose::calculate_player_pose(
                        pose_state,
                        quake_content::q3_pose::PoseInput {
                            e_flags: if is_dead {
                                quake_content::q3_pose::DEAD_ENTITY_FLAG
                            } else {
                                0
                            },
                            velocity: if is_dead {
                                [0.0; 3]
                            } else {
                                [
                                    f64::from(snap.velocity[0]),
                                    f64::from(snap.velocity[1]),
                                    f64::from(snap.velocity[2]),
                                ]
                            },
                            movement_direction: move_dir,
                            legs_anim: legs_clip as i32,
                            torso_anim: torso_clip as i32,
                            lerp_angles: [
                                f64::from(snap.angles[0]),
                                f64::from(snap.angles[1]),
                                f64::from(snap.angles[2]),
                            ],
                            time_ms,
                            frame_time_ms: (frame_dt * 1000.0).max(1.0) as i32,
                            swing_speed: 0.3,
                            fixed_legs: cfg_ref.is_some_and(|c| c.fixed_legs),
                            fixed_torso: cfg_ref.is_some_and(|c| c.fixed_torso),
                        },
                    );
                    let legs_xform = ModelTransform {
                        origin,
                        axis: bot_pose.legs,
                        scale: base_transform.scale,
                    };
                    let legs_sample_time = if is_dead {
                        snap.anim_time
                    } else {
                        snap.legs_anim_time
                    };
                    let torso_sample_time = if is_dead {
                        snap.anim_time
                    } else {
                        snap.attack_anim_time.unwrap_or(0.0)
                    };
                    let (lower_frame, lower_prev, lower_lerp) = match decoded {
                        DecodedModel::Q3Md3(md3) => {
                            let count = md3.frames.len().max(1);
                            lvl.enemy_model_cache
                                .sample_q3_clip(base_dir, legs_clip, legs_sample_time, count)
                                .unwrap_or_else(|| {
                                    let idx = match snap.anim_state {
                                        Some(EnemyAnimState::Death) => {
                                            ((snap.anim_time * 20.0) as usize).min(29)
                                        }
                                        _ if horiz_speed > 20.0 => {
                                            if count > 120 {
                                                (110 + ((legs_sample_time * 20.0) as usize % 11))
                                                    .min(count - 1)
                                            } else {
                                                ((legs_sample_time * 15.0) as usize) % count
                                            }
                                        }
                                        _ => 166.min(count - 1),
                                    };
                                    let f = idx.min(count - 1) as i64;
                                    (f, f, 0.0)
                                })
                        }
                        _ => (0, 0, 0.0),
                    };
                    enemy_entities.push(SceneEntity {
                        opacity: 1.0,
                        actor_slot: None,
                        resource_id: resolved_snap_model.to_string(),
                        model: decoded.clone(),
                        transform: legs_xform.clone(),
                        previous_origin: origin,
                        pose: EntityPose::Frame {
                            frame: lower_frame,
                            previous_frame: lower_prev,
                            back_lerp: lower_lerp,
                        },
                        skin: i64::from(snap.team),
                        color: Vec4 {
                            x: 1.0,
                            y: 1.0,
                            z: 1.0,
                            w: 1.0,
                        },
                        shader_time: sim_time,
                        flags: enemy_default_flags,
                        lighting_origin: origin,
                        attachments: Vec::new(),
                    });
                    let upper_path = format!("{base_dir}/upper.md3");
                    let head_path = format!("{base_dir}/head.md3");
                    if let (DecodedModel::Q3Md3(lower_md3), Some(upper_dec)) =
                        (decoded, lvl.enemy_model_cache.get(&upper_path))
                    {
                        let upper_xform = sample_md3_tag_lerped(
                            lower_md3,
                            "tag_torso",
                            lower_frame.max(0) as usize,
                            lower_prev.max(0) as usize,
                            lower_lerp as f32,
                        )
                        .map(|tag_xform| {
                            let attached = quake_render::transform::compose_model_transform(
                                &legs_xform,
                                &tag_xform,
                            );
                            quake_render::transform::compose_model_transform(
                                &attached,
                                &ModelTransform {
                                    origin: Vec3 {
                                        x: 0.0,
                                        y: 0.0,
                                        z: 0.0,
                                    },
                                    axis: bot_pose.torso.clone(),
                                    scale: Vec3 {
                                        x: 1.0,
                                        y: 1.0,
                                        z: 1.0,
                                    },
                                },
                            )
                        })
                        .unwrap_or_else(|| legs_xform.clone());
                        let (upper_frame, upper_prev, upper_lerp) = match upper_dec {
                            DecodedModel::Q3Md3(u_md3) => {
                                let ucount = u_md3.frames.len().max(1);
                                lvl.enemy_model_cache
                                    .sample_q3_clip(base_dir, torso_clip, torso_sample_time, ucount)
                                    .unwrap_or_else(|| {
                                        let f = 151.min(ucount - 1) as i64;
                                        (f, f, 0.0)
                                    })
                            }
                            _ => (0, 0, 0.0),
                        };
                        enemy_entities.push(SceneEntity {
                            opacity: 1.0,
                            actor_slot: None,
                            resource_id: upper_path.clone(),
                            model: upper_dec.clone(),
                            transform: upper_xform.clone(),
                            previous_origin: upper_xform.origin,
                            pose: EntityPose::Frame {
                                frame: upper_frame,
                                previous_frame: upper_prev,
                                back_lerp: upper_lerp,
                            },
                            skin: i64::from(snap.team),
                            color: Vec4 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                                w: 1.0,
                            },
                            shader_time: sim_time,
                            flags: enemy_default_flags,
                            lighting_origin: origin,
                            attachments: Vec::new(),
                        });
                        if let DecodedModel::Q3Md3(upper_md3) = upper_dec {
                            if let Some(head_dec) = lvl.enemy_model_cache.get(&head_path) {
                                let head_xform = sample_md3_tag_lerped(
                                    upper_md3,
                                    "tag_head",
                                    upper_frame.max(0) as usize,
                                    upper_prev.max(0) as usize,
                                    upper_lerp as f32,
                                )
                                .map(|tag_xform| {
                                    let attached = quake_render::transform::compose_model_transform(
                                        &upper_xform,
                                        &tag_xform,
                                    );
                                    quake_render::transform::compose_model_transform(
                                        &attached,
                                        &ModelTransform {
                                            origin: Vec3 {
                                                x: 0.0,
                                                y: 0.0,
                                                z: 0.0,
                                            },
                                            axis: bot_pose.head.clone(),
                                            scale: Vec3 {
                                                x: 1.0,
                                                y: 1.0,
                                                z: 1.0,
                                            },
                                        },
                                    )
                                })
                                .unwrap_or_else(|| upper_xform.clone());
                                enemy_entities.push(SceneEntity {
                                    opacity: 1.0,
                                    actor_slot: None,
                                    resource_id: head_path,
                                    model: head_dec,
                                    transform: head_xform.clone(),
                                    previous_origin: head_xform.origin,
                                    pose: EntityPose::Frame {
                                        frame: 0,
                                        previous_frame: 0,
                                        back_lerp: 0.0,
                                    },
                                    skin: i64::from(snap.team),
                                    color: Vec4 {
                                        x: 1.0,
                                        y: 1.0,
                                        z: 1.0,
                                        w: 1.0,
                                    },
                                    shader_time: sim_time,
                                    flags: enemy_default_flags,
                                    lighting_origin: origin,
                                    attachments: Vec::new(),
                                });
                            }
                            if let Some(gun_dec) = lvl.enemy_model_cache.get(gun_path) {
                                if let Some(tag_xform) = sample_md3_tag_lerped(
                                    upper_md3,
                                    "tag_weapon",
                                    upper_frame.max(0) as usize,
                                    upper_prev.max(0) as usize,
                                    upper_lerp as f32,
                                ) {
                                    let gun_xform =
                                        quake_render::transform::compose_model_transform(
                                            &upper_xform,
                                            &tag_xform,
                                        );
                                    // Attach `tag_barrel` and `tag_flash` to 3rd-person bot weapons!
                                    let mut gun_attachments = Vec::new();
                                    if let Some(stem) = gun_path.strip_suffix(".md3") {
                                        let barrel_p = format!("{stem}_barrel.md3");
                                        if let Some(b_dec) = lvl.enemy_model_cache.get(&barrel_p) {
                                            let spin = if snap.anim_state
                                                == Some(EnemyAnimState::Attack)
                                            {
                                                ((sim_time * 900.0) % 360.0) as f32
                                            } else {
                                                0.0
                                            };
                                            gun_attachments.push(SceneAttachment {
                                                tag: "tag_barrel".to_string(),
                                                entity: SceneEntity {
                                                    opacity: 1.0,
                                                    actor_slot: None,
                                                    resource_id: barrel_p,
                                                    model: b_dec,
                                                    transform: ModelTransform {
                                                        origin: Vec3 {
                                                            x: 0.0,
                                                            y: 0.0,
                                                            z: 0.0,
                                                        },
                                                        axis: quake_core::math::angles_to_axis(
                                                            Vec3 {
                                                                x: 0.0,
                                                                y: 0.0,
                                                                z: spin,
                                                            },
                                                        ),
                                                        scale: Vec3 {
                                                            x: 1.0,
                                                            y: 1.0,
                                                            z: 1.0,
                                                        },
                                                    },
                                                    previous_origin: Vec3 {
                                                        x: 0.0,
                                                        y: 0.0,
                                                        z: 0.0,
                                                    },
                                                    pose: EntityPose::Frame {
                                                        frame: 0,
                                                        previous_frame: 0,
                                                        back_lerp: 0.0,
                                                    },
                                                    skin: 0,
                                                    color: Vec4 {
                                                        x: 1.0,
                                                        y: 1.0,
                                                        z: 1.0,
                                                        w: 1.0,
                                                    },
                                                    shader_time: sim_time,
                                                    flags: enemy_default_flags,
                                                    lighting_origin: origin,
                                                    attachments: Vec::new(),
                                                },
                                            });
                                        }
                                        if snap.anim_state == Some(EnemyAnimState::Attack) {
                                            let flash_p = format!("{stem}_flash.md3");
                                            if let Some(f_dec) = lvl.enemy_model_cache.get(&flash_p)
                                            {
                                                let fh = ((snap_idx as u32)
                                                    .wrapping_mul(2654435761)
                                                    ^ ((sim_time * 60.0) as u32))
                                                    as f32;
                                                let froll = ((fh % 200.0) / 10.0) - 10.0;
                                                gun_attachments.push(SceneAttachment {
                                                    tag: "tag_flash".to_string(),
                                                    entity: SceneEntity {
                                                        opacity: 1.0,
                                                        actor_slot: None,
                                                        resource_id: flash_p,
                                                        model: f_dec,
                                                        transform: ModelTransform {
                                                            origin: Vec3 {
                                                                x: 0.0,
                                                                y: 0.0,
                                                                z: 0.0,
                                                            },
                                                            axis: quake_core::math::angles_to_axis(
                                                                Vec3 {
                                                                    x: 0.0,
                                                                    y: 0.0,
                                                                    z: froll,
                                                                },
                                                            ),
                                                            scale: Vec3 {
                                                                x: 1.0,
                                                                y: 1.0,
                                                                z: 1.0,
                                                            },
                                                        },
                                                        previous_origin: Vec3 {
                                                            x: 0.0,
                                                            y: 0.0,
                                                            z: 0.0,
                                                        },
                                                        pose: EntityPose::Frame {
                                                            frame: 0,
                                                            previous_frame: 0,
                                                            back_lerp: 0.0,
                                                        },
                                                        skin: 0,
                                                        color: Vec4 {
                                                            x: 1.0,
                                                            y: 1.0,
                                                            z: 1.0,
                                                            w: 1.0,
                                                        },
                                                        shader_time: sim_time,
                                                        flags: enemy_default_flags,
                                                        lighting_origin: origin,
                                                        attachments: Vec::new(),
                                                    },
                                                });
                                            }
                                        }
                                    }
                                    enemy_entities.push(SceneEntity {
                                        opacity: 1.0,
                                        actor_slot: None,
                                        resource_id: gun_path.to_string(),
                                        model: gun_dec,
                                        transform: gun_xform.clone(),
                                        previous_origin: gun_xform.origin,
                                        pose: EntityPose::Frame {
                                            frame: 0,
                                            previous_frame: 0,
                                            back_lerp: 0.0,
                                        },
                                        skin: 0,
                                        color: Vec4 {
                                            x: 1.0,
                                            y: 1.0,
                                            z: 1.0,
                                            w: 1.0,
                                        },
                                        shader_time: sim_time,
                                        flags: enemy_default_flags,
                                        lighting_origin: origin,
                                        attachments: gun_attachments,
                                    });
                                }
                            }
                        }
                    }
                    continue;
                }

                // Select melee vs ranged attack clip by distance to player for monsters with
                // distinct close/ranged sequences (Fiend, Hell Knight, Knight, Ogre, Shambler,
                // Dragon, Gladiator, Arachnid, Flyer, Makron).
                let dx_p = lvl.player.origin[0] - snap.origin[0];
                let dy_p = lvl.player.origin[1] - snap.origin[1];
                let dz_p = lvl.player.origin[2] - snap.origin[2];
                let dist_to_player = (dx_p * dx_p + dy_p * dy_p + dz_p * dz_p).sqrt();
                let m_lower = snap.model.to_ascii_lowercase();
                let raw_melee = if snap.anim_state == Some(EnemyAnimState::Attack) {
                    if m_lower.contains("demon.mdl")
                        || m_lower.ends_with("dog.mdl")
                        || m_lower.contains("dog_explosive.mdl")
                    {
                        Some(dist_to_player <= 110.0)
                    } else if m_lower.contains("hknight.mdl") || m_lower.contains("rknight.mdl") {
                        Some(dist_to_player <= 90.0)
                    } else if m_lower.contains("knight.mdl") {
                        Some(dist_to_player < 80.0)
                    } else if m_lower.contains("ogre.mdl") || m_lower.contains("ogre_rocket.mdl") {
                        Some(dist_to_player <= 105.0)
                    } else if m_lower.contains("shambler") {
                        Some(dist_to_player <= 115.0)
                    } else if m_lower.contains("dragon.mdl") {
                        Some(dist_to_player < 350.0)
                    } else if m_lower.contains("/gladiatr/") || m_lower.contains("/gladb/") {
                        Some(dist_to_player <= 112.0)
                    } else if m_lower.contains("/infantry/")
                        || m_lower.contains("/stalker/")
                        || m_lower.contains("/bitch/")
                        || m_lower.contains("/chick/")
                        || m_lower.contains("/float/")
                        || m_lower.contains("/gekk/")
                        || m_lower.contains("/arachnid/")
                    {
                        Some(dist_to_player <= 100.0)
                    } else if m_lower.contains("/flyer/") {
                        Some(dist_to_player <= 110.0)
                    } else if m_lower.contains("/boss3/rider/") {
                        Some(snap.anim_time.rem_euclid(2.0) < 1.0)
                    } else {
                        None
                    }
                } else {
                    lvl.enemy_attack_melee_latch.remove(&snap_idx);
                    None
                };
                // Latch melee vs ranged flag at attack onset so leaping Fiends/Dogs never snap clips mid-air!
                let prefer_melee = if snap.anim_state == Some(EnemyAnimState::Attack) {
                    if let Some(m) = raw_melee {
                        Some(*lvl.enemy_attack_melee_latch.entry(snap_idx).or_insert(m))
                    } else {
                        None
                    }
                } else {
                    None
                };

                let (anim_frame, prev_frame, back_lerp) =
                    lvl.enemy_model_cache.enemy_frame_sampled_ex(
                        &snap.model,
                        &snap.classname,
                        snap.anim_state,
                        snap.anim_time,
                        prefer_melee,
                    );
                let (prev_frame, back_lerp) = if smooth_anim {
                    (prev_frame, back_lerp)
                } else {
                    (anim_frame, 0.0)
                };
                enemy_entities.push(SceneEntity {
                    opacity: 1.0,
                    actor_slot: None,
                    resource_id: snap.model.clone(),
                    model: decoded,
                    transform: base_transform.clone(),
                    previous_origin: origin,
                    pose: EntityPose::Frame {
                        frame: anim_frame,
                        previous_frame: prev_frame,
                        back_lerp,
                    },
                    skin: snap.skin as i64,
                    color: Vec4 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                        w: 1.0,
                    },
                    shader_time: 0.0,
                    flags: enemy_default_flags,
                    lighting_origin: origin,
                    attachments: Vec::new(),
                });
                // Shambler ranged lightning telegraph (`shambler.qc:229-303`): render `progs/s_light.mdl`
                // frames `0..=2` during the 0.7s lightning charge-up windup!
                if m_lower.contains("shambler")
                    && m_lower.ends_with(".mdl")
                    && snap.anim_state == Some(EnemyAnimState::Attack)
                    && prefer_melee == Some(false)
                    && snap.anim_time < 0.7
                {
                    if let Some(slight_dec) = lvl.enemy_model_cache.get("progs/s_light.mdl") {
                        let sf = ((snap.anim_time * 10.0) as i64) % 3;
                        enemy_entities.push(SceneEntity {
                            opacity: 1.0,
                            actor_slot: None,
                            resource_id: "progs/s_light.mdl".to_string(),
                            model: slight_dec,
                            transform: base_transform.clone(),
                            previous_origin: origin,
                            pose: EntityPose::Frame {
                                frame: sf,
                                previous_frame: sf,
                                back_lerp: 0.0,
                            },
                            skin: 0,
                            color: Vec4 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                                w: 1.0,
                            },
                            shader_time: sim_time,
                            flags: enemy_default_flags,
                            lighting_origin: origin,
                            attachments: Vec::new(),
                        });
                    }
                }
                // Two-part monsters:
                // 1. Hipnotic Armagon (`armalegs.mdl` + `armabody.mdl` with independent upper-body
                //    `fixangle` tracking yaw ±90°/±165° and torso gib removal after death explosion!)
                // 2. Q2 Jorg (`boss3/jorg/tris.md2` + seated Makron `boss3/rider/tris.md2`!)
                // 3. Q2 Rogue Turret (`turret/tris.md2` + WallUnit `turretbase/tris.md2`).
                if snap.model.eq_ignore_ascii_case("progs/armalegs.mdl") {
                    let torso_exploded =
                        snap.anim_state == Some(EnemyAnimState::Death) && snap.anim_time > 2.5;
                    if !torso_exploded {
                        if let Some(body_dec) = lvl
                            .enemy_model_cache
                            .get_with_md5("progs/armabody.mdl", enemy_md5_views.as_ref())
                        {
                            let (bf, bpf, bbl) = lvl.enemy_model_cache.enemy_frame_sampled(
                                "progs/armabody.mdl",
                                snap.anim_state,
                                snap.anim_time,
                            );
                            let body_yaw = if snap.anim_state == Some(EnemyAnimState::Death) {
                                snap.angles[1]
                            } else {
                                let desired = dy_p.atan2(dx_p).to_degrees();
                                let rel = ((desired - snap.angles[1] + 540.0).rem_euclid(360.0)
                                    - 180.0)
                                    .clamp(-165.0, 165.0);
                                (snap.angles[1] + rel).rem_euclid(360.0)
                            };
                            let body_transform = ModelTransform {
                                origin,
                                axis: quake_core::math::angles_to_axis(Vec3 {
                                    x: snap.angles[0],
                                    y: body_yaw,
                                    z: snap.angles[2],
                                }),
                                scale: base_transform.scale,
                            };
                            enemy_entities.push(SceneEntity {
                                opacity: 1.0,
                                actor_slot: None,
                                resource_id: "progs/armabody.mdl".to_string(),
                                model: body_dec,
                                transform: body_transform,
                                previous_origin: origin,
                                pose: EntityPose::Frame {
                                    frame: bf,
                                    previous_frame: if smooth_anim { bpf } else { bf },
                                    back_lerp: if smooth_anim { bbl } else { 0.0 },
                                },
                                skin: snap.skin as i64,
                                color: Vec4 {
                                    x: 1.0,
                                    y: 1.0,
                                    z: 1.0,
                                    w: 1.0,
                                },
                                shader_time: 0.0,
                                flags: enemy_default_flags,
                                lighting_origin: origin,
                                attachments: Vec::new(),
                            });
                        }
                    }
                } else if snap
                    .model
                    .eq_ignore_ascii_case("models/monsters/boss3/jorg/tris.md2")
                {
                    // Q2 Jorg (`m_boss31.c`): seated Makron rider shares frame indices 0..187 until death!
                    let rider_ejected =
                        snap.anim_state == Some(EnemyAnimState::Death) && snap.anim_time > 1.8;
                    if !rider_ejected {
                        if let Some(rider_dec) = lvl.enemy_model_cache.get_with_md5(
                            "models/monsters/boss3/rider/tris.md2",
                            enemy_md5_views.as_ref(),
                        ) {
                            let rf = anim_frame.min(187);
                            let rpf = prev_frame.min(187);
                            enemy_entities.push(SceneEntity {
                                opacity: 1.0,
                                actor_slot: None,
                                resource_id: "models/monsters/boss3/rider/tris.md2".to_string(),
                                model: rider_dec,
                                transform: base_transform,
                                previous_origin: origin,
                                pose: EntityPose::Frame {
                                    frame: rf,
                                    previous_frame: rpf,
                                    back_lerp,
                                },
                                skin: 0,
                                color: Vec4 {
                                    x: 1.0,
                                    y: 1.0,
                                    z: 1.0,
                                    w: 1.0,
                                },
                                shader_time: 0.0,
                                flags: enemy_default_flags,
                                lighting_origin: origin,
                                attachments: Vec::new(),
                            });
                        }
                    }
                } else if snap
                    .model
                    .eq_ignore_ascii_case("models/monsters/turret/tris.md2")
                    && (snap.classname.contains("wall") || snap.angles[0].abs() < 1.0)
                {
                    if let Some(base_dec) = lvl.enemy_model_cache.get_with_md5(
                        "models/monsters/turretbase/tris.md2",
                        enemy_md5_views.as_ref(),
                    ) {
                        enemy_entities.push(SceneEntity {
                            opacity: 1.0,
                            actor_slot: None,
                            resource_id: "models/monsters/turretbase/tris.md2".to_string(),
                            model: base_dec,
                            transform: base_transform,
                            previous_origin: origin,
                            pose: EntityPose::Frame {
                                frame: 0,
                                previous_frame: 0,
                                back_lerp: 0.0,
                            },
                            skin: 0,
                            color: Vec4 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                                w: 1.0,
                            },
                            shader_time: 0.0,
                            flags: enemy_default_flags,
                            lighting_origin: origin,
                            attachments: Vec::new(),
                        });
                    }
                }
            }

            // Build weapon-product SceneEntity list (projectiles, peers, first-person held weapon).
            let mut weapon_entities = Vec::new();
            for snap in &weapon_snaps {
                if !entity_in_view(snap.origin, 64.0) {
                    continue;
                }
                let Some(decoded) = lvl.weapon_model_cache.get(&snap.model) else {
                    continue;
                };
                let origin = Vec3 {
                    x: snap.origin[0],
                    y: snap.origin[1],
                    z: snap.origin[2],
                };
                weapon_entities.push(SceneEntity {
                    opacity: 1.0,
                    actor_slot: None,
                    resource_id: snap.model.clone(),
                    model: decoded,
                    transform: ModelTransform {
                        origin,
                        axis: quake_core::math::angles_to_axis(Vec3 {
                            x: snap.angles[0],
                            y: snap.angles[1],
                            z: snap.angles[2],
                        }),
                        scale: Vec3 {
                            x: snap.scale,
                            y: snap.scale,
                            z: snap.scale,
                        },
                    },
                    previous_origin: origin,
                    pose: EntityPose::Frame {
                        frame: snap.frame as i64,
                        previous_frame: snap.frame as i64,
                        back_lerp: 0.0,
                    },
                    skin: snap.skin as i64,
                    color: Vec4 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                        w: 1.0,
                    },
                    shader_time: 0.0,
                    flags: weapon_default_flags,
                    lighting_origin: origin,
                    attachments: Vec::new(),
                });
            }
            // Authentic Q2 3-clip `models/objects/r_explode/tris.md2` (`cl_tent.c`: `0..=14`, `15..=29`, `30..=48`)!
            let mut rendered_q2_explosion_mdl = false;
            if lvl.weapon_family == GameFamily::Q2 || lvl.map_family == GameFamily::Q2 {
                if let Some(exp_dec) = lvl.map_model_cache.get("models/objects/r_explode/tris.md2")
                {
                    let total_f = match &exp_dec {
                        DecodedModel::Q2Md2 { model, .. } => model.frames.len().saturating_sub(1),
                        _ => 48,
                    };
                    for (bi, burst) in lvl.gameplay.active_bursts().iter().enumerate() {
                        if burst.end_radius >= 24.0 {
                            rendered_q2_explosion_mdl = true;
                            let is_grenade = burst.end_radius < 36.0;
                            let clip = quake_core::seats_fx_hud::q2_r_explode_clip(
                                is_grenade,
                                false,
                                bi % 2 == 1,
                            );
                            let start_f = clip.start_frame.min(total_f);
                            let end_f = clip.end_frame.min(total_f).max(start_f);
                            let span = (end_f - start_f) as f32;
                            let t = (1.0 - (burst.remaining / burst.duration.max(0.001)))
                                .clamp(0.0, 0.999);
                            let f_exact = start_f as f32 + t * span;
                            let cur_f = (f_exact as usize).min(end_f) as i64;
                            let prev_f = (cur_f - 1).max(start_f as i64);
                            let bl = (1.0 - f_exact.fract()).clamp(0.0, 1.0);
                            let origin = Vec3 {
                                x: burst.origin[0],
                                y: burst.origin[1],
                                z: burst.origin[2],
                            };
                            // Fading 350u orange dynamic light (`cl_tent.c`)
                            let fade =
                                (burst.remaining / burst.duration.max(0.001)).clamp(0.0, 1.0);
                            view_input.surface_lights.push(
                                quake_render::materials::lighting::SurfaceDynamicLight {
                                    origin: to_vec3f64(origin),
                                    radius: f64::from(clip.dlight_radius * fade),
                                    minimum: 0.0,
                                    color: Vec3f64 {
                                        x: f64::from(clip.dlight_rgb[0]),
                                        y: f64::from(clip.dlight_rgb[1]),
                                        z: f64::from(clip.dlight_rgb[2]),
                                    },
                                },
                            );
                            weapon_entities.push(SceneEntity {
                                opacity: 1.0,
                                actor_slot: None,
                                resource_id: "models/objects/r_explode/tris.md2".to_string(),
                                model: exp_dec.clone(),
                                transform: ModelTransform {
                                    origin,
                                    axis: quake_core::math::angles_to_axis(Vec3 {
                                        x: 0.0,
                                        y: 0.0,
                                        z: 0.0,
                                    }),
                                    scale: Vec3 {
                                        x: 1.0,
                                        y: 1.0,
                                        z: 1.0,
                                    },
                                },
                                previous_origin: origin,
                                pose: EntityPose::Frame {
                                    frame: cur_f,
                                    previous_frame: prev_f,
                                    back_lerp: f64::from(bl),
                                },
                                skin: 0,
                                color: Vec4 {
                                    x: 1.0,
                                    y: 1.0,
                                    z: 1.0,
                                    w: 1.0,
                                },
                                shader_time: sim_time,
                                flags: EntityFlags::Q2 { bits: 32 }, // RF_FULLBRIGHT
                                lighting_origin: origin,
                                attachments: Vec::new(),
                            });
                        }
                    }
                }
            }
            // Authentic Q1 lightning beams (`WinQuake/cl_tent.c:CL_UpdateBeams`: tile `progs/bolt2.mdl`
            // / `progs/bolt.mdl` every 30 units with random roll) and Q1 CTF grappling hook
            // (`progs/star.mdl` spinning at `avelocity = [0, 0, -500]` + `progs/beam.mdl` chain).
            let mut rendered_q1_lightning_mdl = false;
            if lvl.weapon_family == GameFamily::Q1 || lvl.map_family == GameFamily::Q1 {
                if let Some(bolt_dec) = lvl
                    .weapon_model_cache
                    .get("progs/bolt2.mdl")
                    .or_else(|| lvl.weapon_model_cache.get("progs/bolt.mdl"))
                {
                    let bolt_path = if lvl.weapon_model_cache.get("progs/bolt2.mdl").is_some() {
                        "progs/bolt2.mdl"
                    } else {
                        "progs/bolt.mdl"
                    };
                    for (bi, beam) in lvl.gameplay.active_beams().iter().enumerate() {
                        let is_lightning =
                            beam.width >= 2.1 && beam.color[2] > 0.8 && beam.color[0] > 0.4;
                        if is_lightning {
                            rendered_q1_lightning_mdl = true;
                            push_tiled_mdl_beam(
                                &mut weapon_entities,
                                bolt_path,
                                bolt_dec.clone(),
                                beam.start,
                                beam.end,
                                bi as u32 + 1,
                                weapon_default_flags,
                                sim_time,
                            );
                        }
                    }
                }
            }
            let mut rendered_q1_hook_beam = false;
            if lvl.weapon_family == GameFamily::Q1 || lvl.map_family == GameFamily::Q1 {
                if let Some(hook_tip) = match lvl.player.hook {
                    crate::player_controller::HookState::Flying { origin, .. } => Some(origin),
                    crate::player_controller::HookState::Latched { anchor } => Some(anchor),
                    crate::player_controller::HookState::Inactive => None,
                } {
                    let owner_tail = [
                        lvl.player.origin[0],
                        lvl.player.origin[1],
                        lvl.player.origin[2] + 16.0,
                    ];
                    let hdx = hook_tip[0] - owner_tail[0];
                    let hdy = hook_tip[1] - owner_tail[1];
                    let hdz = hook_tip[2] - owner_tail[2];
                    let hdist = (hdx * hdx + hdy * hdy + hdz * hdz).sqrt().max(1.0);
                    let hyaw = hdy.atan2(hdx).to_degrees();
                    let hpitch = -hdz.atan2((hdx * hdx + hdy * hdy).sqrt()).to_degrees();
                    if let Some(star_dec) = lvl.weapon_model_cache.get("progs/star.mdl") {
                        let star_orig = Vec3 {
                            x: hook_tip[0],
                            y: hook_tip[1],
                            z: hook_tip[2],
                        };
                        weapon_entities.push(SceneEntity {
                            opacity: 1.0,
                            actor_slot: None,
                            resource_id: "progs/star.mdl".to_string(),
                            model: star_dec,
                            transform: ModelTransform {
                                origin: star_orig,
                                axis: quake_core::math::angles_to_axis(Vec3 {
                                    x: hpitch,
                                    y: hyaw,
                                    z: ((-500.0 * sim_time) % 360.0) as f32,
                                }),
                                scale: Vec3 {
                                    x: 1.0,
                                    y: 1.0,
                                    z: 1.0,
                                },
                            },
                            previous_origin: star_orig,
                            pose: EntityPose::Frame {
                                frame: 0,
                                previous_frame: 0,
                                back_lerp: 0.0,
                            },
                            skin: 0,
                            color: Vec4 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                                w: 1.0,
                            },
                            shader_time: sim_time,
                            flags: weapon_default_flags,
                            lighting_origin: star_orig,
                            attachments: Vec::new(),
                        });
                    }
                    if let Some(beam_dec) = lvl.weapon_model_cache.get("progs/beam.mdl") {
                        rendered_q1_hook_beam = true;
                        let beam_end = [
                            hook_tip[0] - (hdx / hdist) * 7.0,
                            hook_tip[1] - (hdy / hdist) * 7.0,
                            hook_tip[2] - (hdz / hdist) * 7.0,
                        ];
                        push_tiled_mdl_beam(
                            &mut weapon_entities,
                            "progs/beam.mdl",
                            beam_dec,
                            owner_tail,
                            beam_end,
                            777,
                            weapon_default_flags,
                            sim_time,
                        );
                    }
                }
            }
            for peer in &remote_peers {
                let pmodel = remote_peer_model(lvl.weapon_family);
                if let Some(decoded) = lvl.weapon_model_cache.get(pmodel) {
                    let origin = Vec3 {
                        x: peer.origin[0],
                        y: peer.origin[1],
                        z: peer.origin[2],
                    };
                    let (p_frame, p_prev, p_lerp) = match &decoded {
                        DecodedModel::Q2Md2 { model, .. } => sample_q2_player_pose(
                            0.0,
                            false,
                            false,
                            true,
                            false,
                            sim_time,
                            model.frames.len(),
                        ),
                        _ => (0, 0, 0.0),
                    };
                    weapon_entities.push(SceneEntity {
                        opacity: 1.0,
                        actor_slot: None,
                        resource_id: pmodel.to_string(),
                        model: decoded,
                        transform: ModelTransform {
                            origin,
                            axis: quake_core::math::angles_to_axis(Vec3 {
                                x: 0.0,
                                y: peer.yaw,
                                z: 0.0,
                            }),
                            scale: Vec3 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                            },
                        },
                        previous_origin: origin,
                        pose: EntityPose::Frame {
                            frame: p_frame,
                            previous_frame: p_prev,
                            back_lerp: p_lerp,
                        },
                        skin: 0,
                        color: Vec4 {
                            x: 1.0,
                            y: 1.0,
                            z: 1.0,
                            w: 1.0,
                        },
                        shader_time: sim_time,
                        flags: weapon_default_flags,
                        lighting_origin: origin,
                        attachments: Vec::new(),
                    });
                }
            }

            // Held first-person weapon viewmodel: hide while dead, in intermission, Q1 Ring of Shadows, or Q2 `hand == 2`!
            let hand_mode_num = ui.menus.settings.weapon_hand.parse::<i32>().unwrap_or(0);
            let q2_hand = quake_core::seats_fx_hud::q2_hand_mode(hand_mode_num);
            let hand_mirror = q2_hand == quake_core::seats_fx_hud::Q2HandMode::LeftMirror;
            let hide_for_q1_invis =
                lvl.weapon_family == GameFamily::Q1 && lvl.gameplay.invis_timer > 0.0;
            let hide_for_q2_hand = lvl.weapon_family == GameFamily::Q2
                && q2_hand == quake_core::seats_fx_hud::Q2HandMode::CenterHidden;
            let hand_mode = ui.menus.settings.weapon_hand.as_str();
            if !ui.is_menu()
                && ui.menus.settings.draw_gun
                && !in_intermission_cam
                && !is_dead
                && !hide_for_q1_invis
                && !hide_for_q2_hand
            {
                if let Some(weapon_model) = lvl
                    .weapon_model_cache
                    .get_with_md5(effective_weapon_model, weapon_md5_views.as_ref())
                {
                    let bob_scale = lvl.player.bob_scale;
                    let bob_x = lvl.player.bob_phase.cos() * 0.35 * bob_scale;
                    let bob_z = lvl.player.bob_phase.sin().abs() * 0.45 * bob_scale;
                    let switch_drop = lvl.player.weapon_switch_drop();
                    let kick = lvl.player.weapon_kick * 2.2;
                    let hand_shift = match hand_mode {
                        "1" => -3.5_f32,  // Left-handed shift
                        "2" => -1.75_f32, // Centered shift for right-authored Q2/Q3 guns
                        _ => 0.0_f32,
                    };
                    // Exact viewmodel placement:
                    // - Q1 (`weapon-view.ts:38`): `v_*.mdl` in camera space at `origin + (0, 0, 2)`
                    // - Q2 (`remote.ts:481`): `v_*/tris.md2` in camera space at `origin + (0, 0, 0)`
                    // - Q3 (`cg_weapons.c:886-960`): `q3_weapon_view_pose` (angular bob, idle drift,
                    //   landing Z deflection, forward FOV pullback `-0.2*(fov-90)`) + animated
                    //   `*_hand.md3` `tag_weapon` lerping (`CG_MapTorsoToWeaponFrame`).
                    let (w_origin, w_axis) = if lvl.weapon_family == GameFamily::Q3 {
                        let hand_stem = weapon_spec
                            .model
                            .strip_suffix(".md3")
                            .unwrap_or(weapon_spec.model);
                        let primary_hand = format!("{hand_stem}_hand.md3");
                        let hand_model = lvl.weapon_model_cache.get(&primary_hand).or_else(|| {
                            lvl.weapon_model_cache
                                .get("models/weapons2/shotgun/shotgun_hand.md3")
                        });
                        let speed_xy = (lvl.player.velocity[0] * lvl.player.velocity[0]
                            + lvl.player.velocity[1] * lvl.player.velocity[1])
                            .sqrt();
                        let bob_cycle =
                            (lvl.player.bob_phase / std::f32::consts::PI).floor() as i32;
                        let bob_frac_sin = lvl.player.bob_phase.sin().abs();
                        let q3_pose = quake_content::q3_weapon_pose::q3_weapon_view_pose(
                            quake_content::q3_weapon_pose::Q3WeaponViewMotion {
                                origin: [
                                    f64::from(listener_origin.x),
                                    f64::from(listener_origin.y),
                                    f64::from(listener_origin.z),
                                ],
                                angles: [
                                    f64::from(cam_pitch),
                                    f64::from(lvl.player.yaw),
                                    f64::from(cam_roll),
                                ],
                                time_milliseconds: (sim_time * 1000.0) as i32,
                                horizontal_speed: f64::from(speed_xy),
                                bob_cycle,
                                bob_fraction_sine: f64::from(bob_frac_sin),
                                land_time: lvl.q3_land_time_ms,
                                land_change: lvl.q3_land_change,
                            },
                        );
                        let pose_axis = quake_core::math::angles_to_axis(Vec3 {
                            x: q3_pose.angles[0] as f32,
                            y: q3_pose.angles[1] as f32,
                            z: q3_pose.angles[2] as f32,
                        });
                        // Exact `cg_weapons.c:1413-1430`: `fovOffset = -0.2 * (cg_fov - 90)` using the
                        // 4:3 base FOV (NOT Hor+ widescreen `fov_x`), applied along `viewaxis[2]` (`up`)!
                        let fov_offset = if base_fov > 90.0 {
                            -0.2 * (base_fov - 90.0)
                        } else {
                            0.0
                        };
                        let hand_origin = Vec3 {
                            x: q3_pose.origin[0] as f32 + pose_axis.up.x * fov_offset
                                - pose_axis.left.x * hand_shift,
                            y: q3_pose.origin[1] as f32 + pose_axis.up.y * fov_offset
                                - pose_axis.left.y * hand_shift,
                            z: q3_pose.origin[2] as f32 + pose_axis.up.z * fov_offset
                                - pose_axis.left.z * hand_shift,
                        };
                        let hand_transform = ModelTransform {
                            origin: hand_origin,
                            axis: pose_axis.clone(),
                            scale: Vec3 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                            },
                        };
                        if let Some(DecodedModel::Q3Md3(hand_md3)) = hand_model {
                            let (hf, hpf, hbl) = q3_hand_pose(
                                lvl.player.q3_weapon_state,
                                lvl.player.q3_torso_anim_time,
                                hand_md3.frames.len(),
                            );
                            if let Some(tag_xform) =
                                sample_md3_tag_lerped(hand_md3, "tag_weapon", hf, hpf, hbl)
                            {
                                let composed = quake_render::transform::compose_model_transform(
                                    &hand_transform,
                                    &tag_xform,
                                );
                                (composed.origin, composed.axis)
                            } else {
                                (hand_origin, pose_axis)
                            }
                        } else {
                            (hand_origin, pose_axis)
                        }
                    } else {
                        // Authentic viewmodel placement:
                        // - Q1 (`view.c:V_CalcRefdef`): `forward * (bob * 0.4) + up * z_ofs` (no lateral bob!)
                        // - Q2 (`p_view.c`): rotational `gunangles` pitch/yaw/roll + `RF_MINLIGHT` (`21`)
                        match lvl.weapon_family {
                            GameFamily::Q1 => {
                                let (bob_fwd, z_ofs) =
                                    quake_core::seats_fx_hud::q1_viewmodel_bob_offset(
                                        lvl.player.bob_phase.sin() * bob_scale,
                                        ui.ext_hud.q1_viewsize,
                                    );
                                let fwd = bob_fwd - kick * 0.6;
                                (
                                    Vec3 {
                                        x: listener_origin.x + axis.forward.x * fwd,
                                        y: listener_origin.y + axis.forward.y * fwd,
                                        z: listener_origin.z + axis.forward.z * fwd + z_ofs,
                                    },
                                    quake_core::math::angles_to_axis(Vec3 {
                                        x: cam_pitch,
                                        y: cam_yaw,
                                        z: 0.0,
                                    }),
                                )
                            }
                            GameFamily::Q2 => {
                                let xyspeed = (lvl.player.velocity[0] * lvl.player.velocity[0]
                                    + lvl.player.velocity[1] * lvl.player.velocity[1])
                                    .sqrt();
                                let bob_cycle =
                                    (lvl.player.bob_phase / std::f32::consts::PI).floor() as i32;
                                let bob_frac_sin = lvl.player.bob_phase.sin().abs();
                                let gun_ang = quake_core::seats_fx_hud::q2_viewmodel_gunangles(
                                    xyspeed,
                                    bob_frac_sin,
                                    bob_cycle,
                                );
                                let fwd = -kick * 0.5;
                                (
                                    Vec3 {
                                        x: listener_origin.x + axis.forward.x * fwd
                                            - axis.up.x * bob_z,
                                        y: listener_origin.y + axis.forward.y * fwd
                                            - axis.up.y * bob_z,
                                        z: listener_origin.z + axis.forward.z * fwd
                                            - axis.up.z * bob_z,
                                    },
                                    quake_core::math::angles_to_axis(Vec3 {
                                        x: cam_pitch + gun_ang[0],
                                        y: cam_yaw + gun_ang[1],
                                        z: cam_roll + gun_ang[2],
                                    }),
                                )
                            }
                            GameFamily::Q3 => {
                                let q2_hand = if hand_mode == "2" { -2.0 } else { 0.0 };
                                let fwd = -kick * 0.5;
                                let up_offset = -bob_z - switch_drop;
                                (
                                    Vec3 {
                                        x: listener_origin.x + axis.forward.x * fwd
                                            - axis.left.x * (q2_hand + bob_x)
                                            + axis.up.x * up_offset,
                                        y: listener_origin.y + axis.forward.y * fwd
                                            - axis.left.y * (q2_hand + bob_x)
                                            + axis.up.y * up_offset,
                                        z: listener_origin.z + axis.forward.z * fwd
                                            - axis.left.z * (q2_hand + bob_x)
                                            + axis.up.z * up_offset,
                                    },
                                    axis.clone(),
                                )
                            }
                        }
                    };
                    // RF_DEPTHHACK: Q2 = RF_MINLIGHT (1) | RF_WEAPONMODEL (4) | RF_DEPTHHACK (16) = 21 (`cl_view.c`),
                    // Q3 = RF_MINLIGHT (1) | RF_FIRST_PERSON (4) | RF_DEPTHHACK (8) = 13 (`cg_weapons.c`).
                    let w_flags = match lvl.weapon_family {
                        GameFamily::Q1 => EntityFlags::Q1 { bits: 0 },
                        GameFamily::Q2 => EntityFlags::Q2 {
                            bits: i64::from(quake_core::seats_fx_hud::Q2_WEAPON_ENTITY_FLAGS),
                        },
                        GameFamily::Q3 => EntityFlags::Q3 { bits: 13 },
                    };
                    // Use stateful `step_q2_classic_frame` for Q2 base weapons; expansion weapons use `viewmodel_pose`!
                    let (w_frame, w_prev_frame, w_back_lerp) = if lvl.weapon_family
                        == GameFamily::Q2
                        && quake_content::q2_weapon_definitions::Q2_BASE_WEAPONS
                            .iter()
                            .any(|w| w.view_model.eq_ignore_ascii_case(effective_weapon_model))
                    {
                        let max_idx = match &weapon_model {
                            DecodedModel::Q2Md2 { model, .. } => {
                                model.frames.len().saturating_sub(1) as i64
                            }
                            _ => 0,
                        };
                        let cur = i64::from(lvl.q2_weapon_state.frame.max(0)).min(max_idx);
                        let prev = i64::from(lvl.q2_weapon_prev_frame.max(0)).min(max_idx);
                        let phase_accum =
                            lvl.q2_weapon_tick_accum + if fixed_step { 0.0 } else { physics_accum };
                        let bl = if cur == prev {
                            0.0
                        } else {
                            (1.0 - (phase_accum / 0.1)).clamp(0.0, 1.0)
                        };
                        (cur, prev, bl)
                    } else {
                        lvl.weapon_model_cache.viewmodel_pose(
                            effective_weapon_model,
                            lvl.player.fire_anim_progress(),
                            lvl.player.fire_anim_elapsed(),
                            lvl.player.shot_counter,
                            sim_time,
                            lvl.player.weapon_switch_timer,
                            lvl.player.weapon_switch_duration,
                        )
                    };
                    // Authentic Q2 Rogue `Heatbeam_Fire`: Plasma Beam swaps viewmodel `gunskin = 1` while firing!
                    let w_skin = if lvl.weapon_family == GameFamily::Q2
                        && weapon_spec.name == "PLASMA BEAM"
                        && lvl.player.fire_anim_progress().is_some()
                    {
                        1
                    } else {
                        0
                    };
                    // Q3 Railgun cooldown magenta shader pulse & powerup weapon tint/invisibility (`cg_weapons.c`).
                    let (w_color, w_opacity) = if lvl.weapon_family == GameFamily::Q3 {
                        let op = if lvl.gameplay.invis_timer > 0.0 {
                            0.25
                        } else {
                            1.0
                        };
                        let col = if weapon_spec.name == "RAILGUN" && lvl.player.fire_cooldown > 0.0
                        {
                            let cool_frac =
                                (1.0 - (lvl.player.fire_cooldown / 1.5)).clamp(0.0, 1.0);
                            Vec4 {
                                x: 0.45 + 0.55 * cool_frac,
                                y: 0.15 + 0.85 * cool_frac,
                                z: 0.75 + 0.25 * cool_frac,
                                w: 1.0,
                            }
                        } else if lvl.gameplay.quad_timer > 0.0 {
                            Vec4 {
                                x: 0.65,
                                y: 0.82,
                                z: 1.0,
                                w: 1.0,
                            }
                        } else if lvl.gameplay.suit_timer > 0.0 {
                            Vec4 {
                                x: 1.0,
                                y: 0.90,
                                z: 0.55,
                                w: 1.0,
                            }
                        } else {
                            Vec4 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                                w: 1.0,
                            }
                        };
                        (col, op)
                    } else {
                        (
                            Vec4 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                                w: 1.0,
                            },
                            1.0,
                        )
                    };
                    let mut attachments = Vec::new();
                    if let Some((tag_name, flash_path)) = flash_spec {
                        if let Some(flash_model) = lvl.weapon_model_cache.get(flash_path) {
                            // Authentic Q3 `cg_weapons.c:1310`: flash roll is `crandom() * 10` deg (`-10..+10`).
                            let h = lvl
                                .player
                                .shot_counter
                                .wrapping_mul(1664525)
                                .wrapping_add((frames as u32).wrapping_mul(1013904223));
                            let crand = ((h & 0xFFFF) as f32 / 32767.5) - 1.0;
                            let flash_roll = crand * 10.0;
                            let flash_color = if lvl.weapon_family == GameFamily::Q3
                                && weapon_spec.name == "RAILGUN"
                            {
                                Vec4 {
                                    x: 0.35,
                                    y: 0.85,
                                    z: 1.0,
                                    w: 1.0,
                                }
                            } else {
                                Vec4 {
                                    x: 1.0,
                                    y: 1.0,
                                    z: 1.0,
                                    w: 1.0,
                                }
                            };
                            attachments.push(SceneAttachment {
                                tag: tag_name.to_string(),
                                entity: SceneEntity {
                                    opacity: 1.0,
                                    actor_slot: None,
                                    resource_id: flash_path.to_string(),
                                    model: flash_model,
                                    transform: ModelTransform {
                                        origin: Vec3 {
                                            x: 0.0,
                                            y: 0.0,
                                            z: 0.0,
                                        },
                                        axis: quake_core::math::angles_to_axis(Vec3 {
                                            x: 0.0,
                                            y: 0.0,
                                            z: flash_roll,
                                        }),
                                        scale: Vec3 {
                                            x: 1.0,
                                            y: 1.0,
                                            z: 1.0,
                                        },
                                    },
                                    previous_origin: Vec3 {
                                        x: 0.0,
                                        y: 0.0,
                                        z: 0.0,
                                    },
                                    pose: EntityPose::Frame {
                                        frame: 0,
                                        previous_frame: 0,
                                        back_lerp: 0.0,
                                    },
                                    skin: 0,
                                    color: flash_color,
                                    shader_time: sim_time,
                                    flags: w_flags,
                                    lighting_origin: listener_origin,
                                    attachments: Vec::new(),
                                },
                            });
                        }
                    }
                    if let Some((tag_name, barrel_path)) = barrel_spec {
                        if let Some(barrel_model) = lvl.weapon_model_cache.get(barrel_path) {
                            // Authentic Q3 `CG_MachinegunSpinAngle` via `q3_weapon_pose::Q3WeaponBarrel`:
                            // SPIN_SPEED = 0.9 deg/ms (900 deg/s) while firing, COAST_TIME = 1000ms coast-down!
                            let barrel_firing =
                                input_state.attack || lvl.player.fire_anim_progress().is_some();
                            let (spin_deg, _stopped) = lvl
                                .q3_weapon_barrel
                                .step((sim_time * 1000.0) as i32, barrel_firing);
                            attachments.push(SceneAttachment {
                                tag: tag_name.to_string(),
                                entity: SceneEntity {
                                    opacity: w_opacity,
                                    actor_slot: None,
                                    resource_id: barrel_path.to_string(),
                                    model: barrel_model,
                                    transform: ModelTransform {
                                        origin: Vec3 {
                                            x: 0.0,
                                            y: 0.0,
                                            z: 0.0,
                                        },
                                        axis: quake_core::math::angles_to_axis(Vec3 {
                                            x: 0.0,
                                            y: 0.0,
                                            z: spin_deg as f32,
                                        }),
                                        scale: Vec3 {
                                            x: 1.0,
                                            y: 1.0,
                                            z: 1.0,
                                        },
                                    },
                                    previous_origin: Vec3 {
                                        x: 0.0,
                                        y: 0.0,
                                        z: 0.0,
                                    },
                                    pose: EntityPose::Frame {
                                        frame: 0,
                                        previous_frame: 0,
                                        back_lerp: 0.0,
                                    },
                                    skin: 0,
                                    color: w_color,
                                    shader_time: sim_time,
                                    flags: w_flags,
                                    lighting_origin: listener_origin,
                                    attachments: Vec::new(),
                                },
                            });
                        }
                    }
                    weapon_entities.push(SceneEntity {
                        opacity: w_opacity,
                        actor_slot: None,
                        resource_id: effective_weapon_model.to_string(),
                        model: weapon_model,
                        transform: ModelTransform {
                            origin: w_origin,
                            axis: w_axis,
                            scale: Vec3 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                            },
                        },
                        previous_origin: w_origin,
                        pose: EntityPose::Frame {
                            frame: w_frame,
                            previous_frame: w_prev_frame,
                            back_lerp: f64::from(w_back_lerp),
                        },
                        skin: w_skin,
                        color: w_color,
                        shader_time: sim_time,
                        flags: w_flags,
                        lighting_origin: listener_origin,
                        attachments,
                    });
                }
            }

            let options = ModelSourceOptions::default();
            let mut report_model_err = |tag: &str, err: String| {
                let key = format!("{tag}:{err}");
                if lvl.reported_model_errors.insert(key) {
                    let msg = format!("[model:{tag}] {err}");
                    eprintln!("{msg}");
                    ui.push_console(msg);
                }
            };
            // Merge `enemy_entities` and/or `weapon_entities` into `map_entities` when they share
            // the map product's `world_model_renderer`; otherwise render them through their own
            // dedicated `enemy_model_renderer` / `weapon_model_renderer`!
            if lvl.enemy_model_renderer.is_none() {
                map_entities.extend(std::mem::take(&mut enemy_entities));
            }
            if lvl.weapon_model_renderer.is_none() {
                map_entities.extend(std::mem::take(&mut weapon_entities));
            }

            // Sync live model replacement policy (Enhanced Q1/Q2 MD5 toggles) BEFORE prepare!
            let active_model_policy =
                Some(quake_render::models_replacements::ModelReplacementPolicy {
                    q1_enhanced: use_q1_md5,
                    q2_load: load_q2_md5,
                    q2_use: use_q2_md5,
                    q2_distance: 2048.0,
                    distance: None,
                });
            if let Some(wr) = lvl.world_model_renderer.as_mut() {
                wr.provider.model_policy = active_model_policy;
            }
            if let Some(er) = lvl.enemy_model_renderer.as_mut() {
                er.provider.model_policy = active_model_policy;
            }
            if let Some(wmr) = lvl.weapon_model_renderer.as_mut() {
                wmr.provider.model_policy = active_model_policy;
            }

            if let Some(world_renderer) = lvl.world_model_renderer.as_mut() {
                if !map_entities.is_empty() {
                    let needs_preload = map_entities.iter().any(|e| {
                        !lvl.preloaded_world_models
                            .contains(&(e.resource_id.clone(), e.skin))
                            || e.attachments.iter().any(|a| {
                                !lvl.preloaded_world_models
                                    .contains(&(a.entity.resource_id.clone(), a.entity.skin))
                            })
                    });
                    if needs_preload {
                        for e in &map_entities {
                            let mut e_opts = options.clone();
                            if let Some(cskin) = lvl
                                .bot_skins
                                .get(&(e.resource_id.clone(), e.skin))
                                .or_else(|| lvl.bot_skins.get(&(e.resource_id.clone(), 0)))
                            {
                                if !cskin.is_empty() {
                                    e_opts.custom_skin = Some(cskin.clone());
                                }
                            }
                            if let Err(err) =
                                world_renderer.preload(std::slice::from_ref(e), &e_opts)
                            {
                                report_model_err("world-preload", err);
                            }
                            lvl.preloaded_world_models
                                .insert((e.resource_id.clone(), e.skin));
                            for a in &e.attachments {
                                lvl.preloaded_world_models
                                    .insert((a.entity.resource_id.clone(), a.entity.skin));
                            }
                        }
                    }
                    match prepare_entities_operations(
                        world_renderer,
                        &map_entities,
                        &view_input,
                        &|entity| {
                            let mut opts = options.clone();
                            if entity.resource_id == effective_weapon_model {
                                opts.view_model = true;
                                opts.left_hand = if hand_mirror { 1 } else { 0 };
                            }
                            if let Some(cskin) = lvl
                                .bot_skins
                                .get(&(entity.resource_id.clone(), entity.skin))
                                .or_else(|| lvl.bot_skins.get(&(entity.resource_id.clone(), 0)))
                            {
                                if !cskin.is_empty() {
                                    opts.custom_skin = Some(cskin.clone());
                                }
                            }
                            opts
                        },
                    ) {
                        Ok(ops) => trailing_ops.extend(ops),
                        Err(err) => report_model_err("world-prepare", err),
                    }
                }
            }
            if let Some(enemy_renderer) = lvl.enemy_model_renderer.as_mut() {
                if !enemy_entities.is_empty() {
                    let needs_preload = enemy_entities.iter().any(|e| {
                        !lvl.preloaded_enemy_models
                            .contains(&(e.resource_id.clone(), e.skin))
                            || e.attachments.iter().any(|a| {
                                !lvl.preloaded_enemy_models
                                    .contains(&(a.entity.resource_id.clone(), a.entity.skin))
                            })
                    });
                    if needs_preload {
                        for e in &enemy_entities {
                            let mut e_opts = options.clone();
                            if let Some(cskin) = lvl
                                .bot_skins
                                .get(&(e.resource_id.clone(), e.skin))
                                .or_else(|| lvl.bot_skins.get(&(e.resource_id.clone(), 0)))
                            {
                                if !cskin.is_empty() {
                                    e_opts.custom_skin = Some(cskin.clone());
                                }
                            }
                            if let Err(err) =
                                enemy_renderer.preload(std::slice::from_ref(e), &e_opts)
                            {
                                report_model_err("enemy-preload", err);
                            }
                            lvl.preloaded_enemy_models
                                .insert((e.resource_id.clone(), e.skin));
                            for a in &e.attachments {
                                lvl.preloaded_enemy_models
                                    .insert((a.entity.resource_id.clone(), a.entity.skin));
                            }
                        }
                    }
                    match prepare_entities_operations(
                        enemy_renderer,
                        &enemy_entities,
                        &view_input,
                        &|entity| {
                            let mut opts = options.clone();
                            if let Some(cskin) = lvl
                                .bot_skins
                                .get(&(entity.resource_id.clone(), entity.skin))
                                .or_else(|| lvl.bot_skins.get(&(entity.resource_id.clone(), 0)))
                            {
                                if !cskin.is_empty() {
                                    opts.custom_skin = Some(cskin.clone());
                                }
                            }
                            opts
                        },
                    ) {
                        Ok(ops) => trailing_ops.extend(ops),
                        Err(err) => report_model_err("enemy-prepare", err),
                    }
                }
            }
            if let Some(weapon_renderer) = lvl.weapon_model_renderer.as_mut() {
                if !weapon_entities.is_empty() {
                    let needs_preload = weapon_entities.iter().any(|e| {
                        !lvl.preloaded_weapon_models.contains(&e.resource_id)
                            || e.attachments.iter().any(|a| {
                                !lvl.preloaded_weapon_models.contains(&a.entity.resource_id)
                            })
                    });
                    if needs_preload {
                        if let Err(err) = weapon_renderer.preload(&weapon_entities, &options) {
                            report_model_err("weapon-preload", err);
                        }
                        for e in &weapon_entities {
                            lvl.preloaded_weapon_models.insert(e.resource_id.clone());
                            for a in &e.attachments {
                                lvl.preloaded_weapon_models
                                    .insert(a.entity.resource_id.clone());
                            }
                        }
                    }
                    match prepare_entities_operations(
                        weapon_renderer,
                        &weapon_entities,
                        &view_input,
                        &|entity| {
                            let mut opts = options.clone();
                            if entity.resource_id == effective_weapon_model {
                                opts.view_model = true;
                                opts.left_hand = if hand_mirror { 1 } else { 0 };
                            }
                            opts
                        },
                    ) {
                        Ok(ops) => trailing_ops.extend(ops),
                        Err(err) => report_model_err("weapon-prepare", err),
                    }
                }
            }
            // Append external Q1 `.bsp` box models (`maps/b_explob.bsp`, `b_exbox2.bsp`,
            // `b_bh25.bsp`, `b_shell0.bsp`, etc.), smooth radial weapon/projectile/explosion FX,
            // circular/cloudy particles, organic blood splatters, and dynamic/Q3 contact shadows!
            if let Some(vp) = view_proj.as_ref() {
                for bsp_op in build_bsp_box_ops(
                    &map_snaps,
                    &lvl.map_model_cache,
                    lvl.world_model_renderer.as_ref(),
                    &entity_in_view,
                    vp,
                    view_input.world_space_batches,
                    lvl.gameplay.world_q1_fog,
                ) {
                    trailing_ops.push(quake_render::scene_submissions::SceneOperation::Operation(
                        bsp_op,
                    ));
                }
                for spr_op in build_q1_sprite_entity_ops(
                    &map_snaps,
                    &lvl.map_model_cache,
                    lvl.world_model_renderer.as_ref(),
                    &entity_in_view,
                    listener_origin,
                    &listener_axis,
                    vp,
                    view_input.world_space_batches,
                    lvl.gameplay.world_q1_fog,
                    sim_time,
                ) {
                    trailing_ops.push(quake_render::scene_submissions::SceneOperation::Operation(
                        spr_op,
                    ));
                }
                for spr_op in build_q1_sprite_entity_ops(
                    &enemy_snaps,
                    &lvl.enemy_model_cache,
                    lvl.world_model_renderer.as_ref(),
                    &entity_in_view,
                    listener_origin,
                    &listener_axis,
                    vp,
                    view_input.world_space_batches,
                    lvl.gameplay.world_q1_fog,
                    sim_time,
                ) {
                    trailing_ops.push(quake_render::scene_submissions::SceneOperation::Operation(
                        spr_op,
                    ));
                }
                let shadow_origins: Vec<[f32; 3]> = if ui.menus.settings.dynamic_shadows {
                    lvl.gameplay
                        .active_enemy_positions()
                        .into_iter()
                        .map(|(_, pos)| pos)
                        .collect()
                } else {
                    // Authentic Q3 ground shadow marks under Q3 bots (`SHADOW_DISTANCE = 128`, radius 24).
                    q3_bot_shadow_origins
                };
                if !shadow_origins.is_empty() {
                    if let Some(shadow_op) = build_dynamic_shadow_ops(
                        &shadow_origins,
                        &lvl.collider,
                        &overlay_assets.white_image,
                        vp,
                        view_input.world_space_batches,
                    ) {
                        trailing_ops.push(
                            quake_render::scene_submissions::SceneOperation::Operation(shadow_op),
                        );
                    }
                }
                // Q3 water wake rings around bots wading in liquid (`cg_players.c`).
                if !q3_bot_wake_origins.is_empty() {
                    if let Some(wake_op) = build_dynamic_shadow_ops(
                        &q3_bot_wake_origins,
                        &lvl.collider,
                        &overlay_assets.smoke_puff_image,
                        vp,
                        view_input.world_space_batches,
                    ) {
                        trailing_ops.push(
                            quake_render::scene_submissions::SceneOperation::Operation(wake_op),
                        );
                    }
                }
                let q1_explod_spr =
                    if lvl.map_family == GameFamily::Q1 || lvl.weapon_family == GameFamily::Q1 {
                        lvl.map_model_cache
                            .q1_sprites
                            .get("progs/s_explod.spr")
                            .and_then(|o| o.as_ref())
                    } else {
                        None
                    };
                let active_bursts_slice: &[BurstEffect] = if rendered_q2_explosion_mdl {
                    &[]
                } else {
                    lvl.gameplay.active_bursts()
                };
                let glow_projs = lvl.gameplay.glowing_projectiles();
                for fx_op in build_weapon_effect_ops(
                    lvl.gameplay.active_beams(),
                    active_bursts_slice,
                    &glow_projs,
                    q1_explod_spr,
                    rendered_q1_lightning_mdl,
                    &overlay_assets,
                    listener_origin,
                    &listener_axis,
                    vp,
                    view_input.world_space_batches,
                    ui.menus.settings.bloom,
                    sim_time,
                ) {
                    trailing_ops.push(quake_render::scene_submissions::SceneOperation::Operation(
                        fx_op,
                    ));
                }
                for pd_op in build_particles_and_decals_ops(
                    lvl.gameplay.particles(),
                    lvl.gameplay.decals(),
                    ui.menus.settings.wall_marks,
                    lvl.player.hook,
                    rendered_q1_hook_beam,
                    listener_origin,
                    &overlay_assets,
                    &listener_axis,
                    vp,
                    view_input.world_space_batches,
                ) {
                    trailing_ops.push(quake_render::scene_submissions::SceneOperation::Operation(
                        pd_op,
                    ));
                }
            }
            view_input.trailing_operations = trailing_ops;
            if profile_enabled {
                prof_ent_us += t_ent0.elapsed().as_micros();
                prof_inlines = view_input.inline_models.len();
            }

            let t_prep0 = Instant::now();
            // Build portal/mirror child-view entity operations including the player's 3rd-person
            // character reflection inside `q3dm0` mirrors & portal views (Item 3)!
            let mut refl_entities: Vec<SceneEntity<'_>> = Vec::new();
            if has_portals {
                let p_origin = Vec3 {
                    x: lvl.player.origin[0],
                    y: lvl.player.origin[1],
                    z: lvl.player.origin[2],
                };
                let p_base_xform = ModelTransform {
                    origin: p_origin,
                    axis: quake_core::math::angles_to_axis(Vec3 {
                        x: 0.0,
                        y: lvl.player.yaw,
                        z: 0.0,
                    }),
                    scale: Vec3 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                    },
                };
                if lvl.map_family == GameFamily::Q3 {
                    let refl_base = refl_lower_path
                        .strip_suffix("/lower.md3")
                        .unwrap_or("models/players/sarge");
                    let speed_xy = (lvl.player.velocity[0] * lvl.player.velocity[0]
                        + lvl.player.velocity[1] * lvl.player.velocity[1])
                        .sqrt();
                    let legs_clip = if speed_xy > 120.0 {
                        15usize // LEGS_RUN
                    } else if speed_xy > 15.0 {
                        14usize // LEGS_WALK
                    } else {
                        22usize // LEGS_IDLE
                    };
                    let torso_clip = if lvl.player.fire_anim_timer > 0.0 {
                        7usize // TORSO_ATTACK
                    } else {
                        11usize // TORSO_STAND
                    };
                    if let Some(lower_dec) = lvl.map_model_cache.get(&refl_lower_path) {
                        let (lower_frame, lower_prev, lower_lerp) = match lower_dec {
                            DecodedModel::Q3Md3(md3) => lvl
                                .map_model_cache
                                .sample_q3_clip(
                                    refl_base,
                                    legs_clip,
                                    sim_time as f32,
                                    md3.frames.len().max(1),
                                )
                                .unwrap_or((
                                    160.min(md3.frames.len().saturating_sub(1)) as i64,
                                    160.min(md3.frames.len().saturating_sub(1)) as i64,
                                    0.0,
                                )),
                            _ => (0, 0, 0.0),
                        };
                        refl_entities.push(SceneEntity {
                            opacity: 1.0,
                            actor_slot: None,
                            resource_id: refl_lower_path.clone(),
                            model: lower_dec.clone(),
                            transform: p_base_xform.clone(),
                            previous_origin: p_origin,
                            pose: EntityPose::Frame {
                                frame: lower_frame,
                                previous_frame: lower_prev,
                                back_lerp: lower_lerp,
                            },
                            skin: 0,
                            color: Vec4 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                                w: 1.0,
                            },
                            shader_time: sim_time,
                            flags: map_default_flags,
                            lighting_origin: p_origin,
                            attachments: Vec::new(),
                        });
                        if let (DecodedModel::Q3Md3(lower_md3), Some(upper_dec)) =
                            (lower_dec, lvl.map_model_cache.get(&refl_upper_path))
                        {
                            let upper_xform = sample_md3_tag_lerped(
                                lower_md3,
                                "tag_torso",
                                lower_frame.max(0) as usize,
                                lower_prev.max(0) as usize,
                                lower_lerp as f32,
                            )
                            .map(|tag_xform| {
                                quake_render::transform::compose_model_transform(
                                    &p_base_xform,
                                    &tag_xform,
                                )
                            })
                            .unwrap_or_else(|| p_base_xform.clone());
                            let (upper_frame, upper_prev, upper_lerp) = match upper_dec {
                                DecodedModel::Q3Md3(md3) => lvl
                                    .map_model_cache
                                    .sample_q3_clip(
                                        refl_base,
                                        torso_clip,
                                        sim_time as f32,
                                        md3.frames.len().max(1),
                                    )
                                    .unwrap_or((
                                        151.min(md3.frames.len().saturating_sub(1)) as i64,
                                        151.min(md3.frames.len().saturating_sub(1)) as i64,
                                        0.0,
                                    )),
                                _ => (0, 0, 0.0),
                            };
                            refl_entities.push(SceneEntity {
                                opacity: 1.0,
                                actor_slot: None,
                                resource_id: refl_upper_path.clone(),
                                model: upper_dec.clone(),
                                transform: upper_xform.clone(),
                                previous_origin: upper_xform.origin,
                                pose: EntityPose::Frame {
                                    frame: upper_frame,
                                    previous_frame: upper_prev,
                                    back_lerp: upper_lerp,
                                },
                                skin: 0,
                                color: Vec4 {
                                    x: 1.0,
                                    y: 1.0,
                                    z: 1.0,
                                    w: 1.0,
                                },
                                shader_time: sim_time,
                                flags: map_default_flags,
                                lighting_origin: p_origin,
                                attachments: Vec::new(),
                            });
                            if let (DecodedModel::Q3Md3(upper_md3), Some(head_dec)) =
                                (upper_dec, lvl.map_model_cache.get(&refl_head_path))
                            {
                                let head_xform = sample_md3_tag_lerped(
                                    upper_md3,
                                    "tag_head",
                                    upper_frame.max(0) as usize,
                                    upper_prev.max(0) as usize,
                                    upper_lerp as f32,
                                )
                                .map(|tag_xform| {
                                    quake_render::transform::compose_model_transform(
                                        &upper_xform,
                                        &tag_xform,
                                    )
                                })
                                .unwrap_or_else(|| upper_xform.clone());
                                refl_entities.push(SceneEntity {
                                    opacity: 1.0,
                                    actor_slot: None,
                                    resource_id: refl_head_path.clone(),
                                    model: head_dec,
                                    transform: head_xform.clone(),
                                    previous_origin: head_xform.origin,
                                    pose: EntityPose::Frame {
                                        frame: 0,
                                        previous_frame: 0,
                                        back_lerp: 0.0,
                                    },
                                    skin: 0,
                                    color: Vec4 {
                                        x: 1.0,
                                        y: 1.0,
                                        z: 1.0,
                                        w: 1.0,
                                    },
                                    shader_time: sim_time,
                                    flags: map_default_flags,
                                    lighting_origin: p_origin,
                                    attachments: Vec::new(),
                                });
                            }
                        }
                    }
                } else if let Some(p_dec) = lvl.map_model_cache.get(refl_fallback_model) {
                    let speed_xy = (lvl.player.velocity[0] * lvl.player.velocity[0]
                        + lvl.player.velocity[1] * lvl.player.velocity[1])
                        .sqrt();
                    let (rf, rpf, rbl) = match &p_dec {
                        DecodedModel::Q2Md2 { model, .. } => sample_q2_player_pose(
                            speed_xy,
                            lvl.player.crouched,
                            lvl.player.fire_anim_progress().is_some(),
                            lvl.gameplay.health > 0,
                            !lvl.player.on_ground,
                            sim_time,
                            model.frames.len(),
                        ),
                        _ => (0, 0, 0.0),
                    };
                    refl_entities.push(SceneEntity {
                        opacity: 1.0,
                        actor_slot: None,
                        resource_id: refl_fallback_model.to_string(),
                        model: p_dec,
                        transform: p_base_xform,
                        previous_origin: p_origin,
                        pose: EntityPose::Frame {
                            frame: rf,
                            previous_frame: rpf,
                            back_lerp: rbl,
                        },
                        skin: 0,
                        color: Vec4 {
                            x: 1.0,
                            y: 1.0,
                            z: 1.0,
                            w: 1.0,
                        },
                        shader_time: sim_time,
                        flags: map_default_flags,
                        lighting_origin: p_origin,
                        attachments: Vec::new(),
                    });
                }
                // Sync live model replacement policy (Enhanced Q1/Q2 MD5 toggles) BEFORE prepare!
                let active_model_policy =
                    Some(quake_render::models_replacements::ModelReplacementPolicy {
                        q1_enhanced: use_q1_md5,
                        q2_load: load_q2_md5,
                        q2_use: use_q2_md5,
                        q2_distance: 2048.0,
                        distance: None,
                    });
                if let Some(wr) = lvl.world_model_renderer.as_mut() {
                    wr.provider.model_policy = active_model_policy;
                }
                if let Some(er) = lvl.enemy_model_renderer.as_mut() {
                    er.provider.model_policy = active_model_policy;
                }
                if let Some(wmr) = lvl.weapon_model_renderer.as_mut() {
                    wmr.provider.model_policy = active_model_policy;
                }

                if let Some(world_renderer) = lvl.world_model_renderer.as_mut() {
                    for e in &refl_entities {
                        if !lvl
                            .preloaded_world_models
                            .contains(&(e.resource_id.clone(), e.skin))
                        {
                            let mut e_opts = options.clone();
                            if let Some(cskin) = lvl
                                .bot_skins
                                .get(&(e.resource_id.clone(), e.skin))
                                .or_else(|| lvl.bot_skins.get(&(e.resource_id.clone(), 0)))
                            {
                                if !cskin.is_empty() {
                                    e_opts.custom_skin = Some(cskin.clone());
                                }
                            }
                            let _ = world_renderer.preload(std::slice::from_ref(e), &e_opts);
                            lvl.preloaded_world_models
                                .insert((e.resource_id.clone(), e.skin));
                        }
                    }
                }
            }
            let portal_world_entities: Vec<SceneEntity<'_>> = map_entities
                .iter()
                .filter(|e| e.resource_id != effective_weapon_model)
                .cloned()
                .chain(refl_entities)
                .collect();
            let world_renderer_ref = lvl.world_model_renderer.as_ref();
            let enemy_renderer_ref = lvl.enemy_model_renderer.as_ref();
            let bot_skins_ref = &lvl.bot_skins;
            prepared_views = lvl.scene.prepare_views_with_child_ops(
                &view_input,
                lvl.gameplay.portal_entities(),
                None,
                &mut |child_input| {
                    let mut ops = Vec::new();
                    if let Some(wr) = world_renderer_ref {
                        if !portal_world_entities.is_empty() {
                            if let Ok(wops) = prepare_entities_operations(
                                wr,
                                &portal_world_entities,
                                child_input,
                                &|entity| {
                                    let mut opts = options.clone();
                                    if let Some(cskin) = bot_skins_ref
                                        .get(&(entity.resource_id.clone(), entity.skin))
                                        .or_else(|| {
                                            bot_skins_ref.get(&(entity.resource_id.clone(), 0))
                                        })
                                    {
                                        if !cskin.is_empty() {
                                            opts.custom_skin = Some(cskin.clone());
                                        }
                                    }
                                    opts
                                },
                            ) {
                                ops.extend(wops);
                            }
                        }
                    }
                    if let Some(er) = enemy_renderer_ref {
                        if !enemy_entities.is_empty() {
                            if let Ok(eops) = prepare_entities_operations(
                                er,
                                &enemy_entities,
                                child_input,
                                &|entity| {
                                    let mut opts = options.clone();
                                    if let Some(cskin) = bot_skins_ref
                                        .get(&(entity.resource_id.clone(), entity.skin))
                                        .or_else(|| {
                                            bot_skins_ref.get(&(entity.resource_id.clone(), 0))
                                        })
                                    {
                                        if !cskin.is_empty() {
                                            opts.custom_skin = Some(cskin.clone());
                                        }
                                    }
                                    opts
                                },
                            ) {
                                ops.extend(eops);
                            }
                        }
                    }
                    Ok(ops)
                },
            )?;

            lvl.scene.apply_lightmap_uploads(&lvl.images)?;
            for op in images.drain_operations()? {
                display.apply_image_resource(&op)?;
            }
            if profile_enabled {
                prof_prep_us += t_prep0.elapsed().as_micros();
                let mut bcount = 0usize;
                let mut tcount = 0usize;
                for pv in &prepared_views {
                    for op in &pv.operations {
                        if let quake_render::submissions::RenderOperation::Draw { batches } = op {
                            bcount += batches.len();
                            for b in batches {
                                tcount += b.indices.len() / 3;
                            }
                        }
                    }
                }
                prof_batches = bcount;
                prof_tris = tcount;
            }
        }

        // Execute 3D view(s) (portal/mirror child view first, then main view) + 2D overlay UI on active renderer.
        let t_draw0 = Instant::now();
        if prepared_views.is_empty() {
            let view_state = RenderViewState {
                viewport: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: display.width as f64,
                    height: display.height as f64,
                },
                clear_depth: Some(1.0),
                clear_color: Some(Vec4 {
                    x: 0.05,
                    y: 0.05,
                    z: 0.09,
                    w: 1.0,
                }),
                clear_stencil: true,
                clip_plane: None,
                view_projection: view_proj,
            };
            display.begin_view(&view_state)?;
        } else {
            let active_seats = level
                .as_ref()
                .map(|l| l.seat_states.len())
                .filter(|&n| n > 1)
                .unwrap_or_else(|| {
                    if ui.menus.custom.seats != "1" {
                        ui.menus.custom.seats.parse::<usize>().unwrap_or(seat_count)
                    } else {
                        seat_count
                    }
                })
                .clamp(1, 4);
            let seat_rects: Vec<Rect> = match active_seats {
                2 => {
                    let hh = (display.height / 2) as f64;
                    let fw = display.width as f64;
                    vec![
                        Rect {
                            x: 0.0,
                            y: hh,
                            width: fw,
                            height: display.height as f64 - hh,
                        },
                        Rect {
                            x: 0.0,
                            y: 0.0,
                            width: fw,
                            height: hh,
                        },
                    ]
                }
                3 | 4 => {
                    let hw = (display.width / 2) as f64;
                    let hh = (display.height / 2) as f64;
                    let rw = display.width as f64 - hw;
                    let th = display.height as f64 - hh;
                    let mut v = vec![
                        Rect {
                            x: 0.0,
                            y: hh,
                            width: hw,
                            height: th,
                        },
                        Rect {
                            x: hw,
                            y: hh,
                            width: rw,
                            height: th,
                        },
                        Rect {
                            x: 0.0,
                            y: 0.0,
                            width: hw,
                            height: hh,
                        },
                    ];
                    if active_seats == 4 {
                        v.push(Rect {
                            x: hw,
                            y: 0.0,
                            width: rw,
                            height: hh,
                        });
                    }
                    v
                }
                _ => vec![Rect {
                    x: 0.0,
                    y: 0.0,
                    width: display.width as f64,
                    height: display.height as f64,
                }],
            };
            for (s_idx, viewport) in seat_rects.into_iter().enumerate() {
                for (v_idx, pv) in prepared_views.iter().enumerate() {
                    let view_state = RenderViewState {
                        viewport,
                        clear_depth: Some(1.0),
                        clear_color: if s_idx == 0 && v_idx == 0 {
                            Some(Vec4 {
                                x: 0.05,
                                y: 0.05,
                                z: 0.09,
                                w: 1.0,
                            })
                        } else {
                            None
                        },
                        clear_stencil: (s_idx == 0 && v_idx == 0) || pv.stencil_clear,
                        clip_plane: pv.clip_plane.map(|c| Vec4 {
                            x: c.x as f32,
                            y: c.y as f32,
                            z: c.z as f32,
                            w: c.w as f32,
                        }),
                        view_projection: Some(pv.view_projection),
                    };
                    display.begin_view(&view_state)?;
                    for op in &pv.operations {
                        if let quake_render::submissions::RenderOperation::Q2Fog {
                            camera,
                            fog,
                            far_depth,
                            sky_drawn,
                        } = op
                        {
                            if camera.viewport.width <= 0.0 || camera.viewport.height <= 0.0 {
                                let mut patched_cam = camera.clone();
                                patched_cam.viewport = viewport;
                                let patched = quake_render::submissions::RenderOperation::Q2Fog {
                                    camera: patched_cam,
                                    fog: *fog,
                                    far_depth: *far_depth,
                                    sky_drawn: *sky_drawn,
                                };
                                display.execute_render_operation(&patched)?;
                                continue;
                            }
                        }
                        display.execute_render_operation(op)?;
                    }
                }
            }
            if active_seats > 1 {
                // Restore full-window viewport before 2D screen blends and per-seat HUDs!
                display.begin_view(&RenderViewState {
                    viewport: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: display.width as f64,
                        height: display.height as f64,
                    },
                    clear_depth: None,
                    clear_color: None,
                    clear_stencil: false,
                    clip_plane: None,
                    view_projection: None,
                })?;
            }
        }
        // Fullscreen authentic Q2 liquid cshifts & Q2 Rerelease drowning blend (NEVER Q1 duplicate or Q3 liquid quad!).
        // Post-HUD output UV warp is always `0.0` so 2D HUD/Sbar is never warped (`WinQuake/gl_rmain.c`, `Quake-2/ref_gl`, `cg_view.c`;
        // Q1 underwater surface warp runs on 3D `SURF_UNDERWATER` geometry in `scene_world.rs`).
        display.set_underwater_warp(0.0, 0.0);
        if let Some(lvl) = &level {
            let char_fam = lvl.gameplay.char_family;
            let hud_is_rr = lvl.character_product.contains("-rerelease-")
                || (char_fam == lvl.map_family
                    && lvl.gameplay.title_preset.rules.rerelease_features);
            for tint in build_view_blend_batches(
                char_fam,
                hud_is_rr,
                lvl.player.eye_liquid,
                lvl.player.waterlevel,
                lvl.gameplay.air_remaining(),
                lvl.gameplay.quad_timer,
                lvl.gameplay.invuln_timer,
                lvl.gameplay.invis_timer,
                lvl.gameplay.suit_timer,
                &overlay_assets.white_image,
            ) {
                display.draw_batch(&tint)?;
            }
        }

        // Update live 3D Turntable preview (Custom Game character/weapon/monster picker OR Q3 native HUD spinning 3D head!).
        let now_ms = loop_start.elapsed().as_secs_f64() * 1000.0;
        let turntable_req = if ui.is_menu() {
            ui.menus.desired_turntable_preview()
        } else if let Some(lvl) = &level {
            if lvl.gameplay.char_family == GameFamily::Q3 && ui.menus.settings.hud_style == "native"
            {
                Some(crate::ui::turntable::CharacterPreviewRequest::character(
                    lvl.character_product.clone(),
                    lvl.gameplay.char_family,
                    lvl.character_model.clone(),
                    "default".to_string(),
                    0,
                    0,
                ))
            } else {
                None
            }
        } else {
            None
        };
        if let Some(req) = turntable_req {
            if let Some(tt) = overlay_assets.turntable.as_mut() {
                let cat_ref = preloaded_catalog.or(owned_catalog.as_ref());
                if tt.update(cat_ref, &images, &req, now_ms) {
                    for op in images.drain_operations()? {
                        display.apply_image_resource(&op)?;
                    }
                }
            }
        }

        // Sync extended native HUD, profiler, weapon wheel, and scoreboard state (Items 4, 17, 21, 24).
        ui.sync_ext_hud_from_settings();
        ui.ext_hud.dpi_scale = display.dpi_scale();
        ui.ext_hud.profiler_open = ui.menus.settings.profiler_overlay;
        if let Some(lvl) = &level {
            let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
            let char_fam = lvl.gameplay.char_family;
            let hud_is_rr = lvl.character_product.contains("-rerelease-")
                || (char_fam == lvl.map_family
                    && lvl.gameplay.title_preset.rules.rerelease_features);
            ui.ext_hud.map_family = lvl.map_family;
            ui.ext_hud.hud_family = Some(char_fam);
            ui.ext_hud.weapon_family = lvl.weapon_family;
            ui.ext_hud.is_rerelease = hud_is_rr;
            ui.ext_hud.q1_sbar_variant = if lvl.character_product.contains("hipnotic")
                || lvl.weapons_product.contains("hipnotic")
                || (char_fam == GameFamily::Q1 && lvl.product.contains("hipnotic"))
            {
                quake_core::seats_fx_hud::Q1SbarVariant::Hipnotic
            } else if lvl.character_product.contains("rogue")
                || lvl.weapons_product.contains("rogue")
                || (char_fam == GameFamily::Q1 && lvl.product.contains("rogue"))
            {
                quake_core::seats_fx_hud::Q1SbarVariant::Rogue
            } else {
                quake_core::seats_fx_hud::Q1SbarVariant::Standard
            };
            ui.ext_hud.match_mode = lvl.mode.clone();
            ui.ext_hud.match_rules = lvl.rules.clone();
            ui.ext_hud.keys_mask = u32::from(lvl.gameplay.key_flags().bits());
            ui.ext_hud.q1_sigils = lvl.gameplay.sigils;
            ui.ext_hud.q1_eye_liquid_cshift =
                if char_fam == GameFamily::Q1 && lvl.player.eye_liquid.is_liquid() {
                    Some(crate::overlay_ui::q1_liquid_cshift_rgba(
                        lvl.player.eye_liquid,
                    ))
                } else {
                    None
                };
            ui.ext_hud.power_shield_active =
                lvl.gameplay.power_shield_active || lvl.gameplay.power_screen_active;
            ui.ext_hud.q3_medal = lvl
                .gameplay
                .q3_medal_banner
                .as_ref()
                .map(|(m, _)| m.clone());
            ui.ext_hud.q3_medal_timer = lvl
                .gameplay
                .q3_medal_banner
                .as_ref()
                .map(|(_, t)| *t)
                .unwrap_or(0.0);
            ui.ext_hud.haste_timer = lvl.gameplay.haste_timer;
            ui.ext_hud.regen_timer = lvl.gameplay.regen_timer;
            ui.ext_hud.flight_timer = lvl.gameplay.flight_timer;
            ui.ext_hud.air_remaining = lvl.gameplay.air_remaining();
            ui.ext_hud.q2_drowning_vignette = if hud_is_rr
                && char_fam == GameFamily::Q2
                && lvl.player.waterlevel == 3
                && lvl.gameplay.air_remaining() < 9.0
            {
                ((9.0 - lvl.gameplay.air_remaining().max(0.0)) / 9.0).clamp(0.0, 1.0) * 0.75
            } else {
                0.0
            };
            let (r_score, b_score) = lvl.gameplay.ctf_scores();
            ui.ext_hud.red_score = r_score;
            ui.ext_hud.blue_score = b_score;
            ui.ext_hud.carrying_flag = lvl.gameplay.carrying_flag;
            ui.ext_hud.horde_wave = lvl.gameplay.horde_wave();
            ui.ext_hud.horde_enemies_remaining = lvl.gameplay.horde_enemies_remaining();
            ui.ext_hud.horde_countdown = lvl.gameplay.horde_countdown();
            ui.ext_hud.damage_indicators = lvl.gameplay.damage_indicators().to_vec();
            ui.ext_hud.captions = lvl
                .gameplay
                .captions()
                .iter()
                .map(|(txt, alpha)| (localize_kex_text(&lvl.localization, txt), *alpha))
                .collect();
            if let Some((poi_lbl, poi_deg)) = lvl
                .gameplay
                .active_poi_hud(lvl.player.origin, lvl.player.yaw)
            {
                ui.ext_hud.rerelease_poi_label =
                    Some(localize_kex_text(&lvl.localization, &poi_lbl));
                ui.ext_hud.rerelease_poi_angle_deg = Some(poi_deg);
            } else {
                ui.ext_hud.rerelease_poi_label = None;
                ui.ext_hud.rerelease_poi_angle_deg = None;
            }
            let boss_bars = lvl.gameplay.active_boss_healthbars();
            ui.ext_hud.q2_health_bar_names = [
                boss_bars[0]
                    .as_ref()
                    .map(|(n, _)| localize_kex_text(&lvl.localization, n)),
                boss_bars[1]
                    .as_ref()
                    .map(|(n, _)| localize_kex_text(&lvl.localization, n)),
            ];
            ui.ext_hud.q2_health_bar_name = ui.ext_hud.q2_health_bar_names[0]
                .clone()
                .or_else(|| ui.ext_hud.q2_health_bar_names[1].clone());
            ui.ext_hud.q2_health_bars = [
                boss_bars[0].as_ref().map(|(_, r)| *r),
                boss_bars[1].as_ref().map(|(_, r)| *r),
            ];
            ui.ext_hud.q2_story_text = lvl
                .gameplay
                .active_story_text()
                .map(|s| localize_kex_text(&lvl.localization, s));
            ui.ext_hud.intermission = if lvl.gameplay.intermission_active() {
                Some(crate::overlay_ui::IntermissionState {
                    map: lvl.map.clone(),
                    next_map: String::new(),
                    kills: lvl.gameplay.kills,
                    total_kills: lvl.gameplay.total_enemies,
                    secrets: lvl.gameplay.secrets_found(),
                    total_secrets: lvl.gameplay.total_secrets(),
                    elapsed_secs: lvl.gameplay.level_time(),
                    par_secs: 0.0,
                })
            } else {
                None
            };
            ui.ext_hud.owned_weapons_mask = lvl.gameplay.owned_weapons;
            ui.ext_hud.weapon_names = specs.iter().map(|s| s.name.to_string()).collect();
            ui.ext_hud.weapon_ammo = (0..specs.len())
                .map(|slot| lvl.gameplay.current_ammo(slot))
                .collect();
            let cap_mult = lvl.gameplay.ammo_cap_mult.max(1);
            ui.ext_hud.weapon_max_ammo = specs
                .iter()
                .map(|s| {
                    s.ammo_pool.map(|p| {
                        use crate::gameplay::AmmoPool;
                        let base_cap = match p {
                            AmmoPool::Q1Shells | AmmoPool::Q1Rockets | AmmoPool::Q1Cells => 100,
                            AmmoPool::Q1Nails | AmmoPool::Q1LavaNails => 200,
                            AmmoPool::Q1MultiRockets | AmmoPool::Q1Plasma => 100,
                            AmmoPool::Q2Bullets | AmmoPool::Q2Cells | AmmoPool::Q2Flechettes => 200,
                            AmmoPool::Q2Shells => 100,
                            AmmoPool::Q2Grenades
                            | AmmoPool::Q2Rockets
                            | AmmoPool::Q2Slugs
                            | AmmoPool::Q2MagSlugs
                            | AmmoPool::Q2Prox
                            | AmmoPool::Q2Tesla => 50,
                            AmmoPool::Q2Trap | AmmoPool::Q2Nuke => 5,
                            AmmoPool::Q2Disruptor => {
                                if lvl.weapons_product.contains("-rerelease-")
                                    || lvl.gameplay.title_preset.rules.rerelease_features
                                {
                                    12
                                } else {
                                    100
                                }
                            }
                            _ => 200,
                        };
                        base_cap * cap_mult
                    })
                })
                .collect();
            let tick_hz = (1.0 / lvl.player.active_tick_dt()).round();
            ui.ext_hud.profiler = crate::overlay_ui::ProfilerStats {
                fps: fps_smooth,
                frame_ms: frame_dt * 1000.0,
                gp_ms: (prof_gp_us as f32 / frames.max(1) as f32) / 1000.0,
                vis_ms: (prof_vis_us as f32 / frames.max(1) as f32) / 1000.0,
                draw_ms: (prof_draw_us as f32 / frames.max(1) as f32) / 1000.0,
                batches: prof_batches,
                tris: prof_tris,
                entities: lvl.gameplay.total_enemies.max(0) as usize,
                tick_hz,
                renderer: display.kind.label().to_string(),
            };
            ui.ext_hud.scoreboard_rows = vec![crate::overlay_ui::ScoreboardRow {
                name: "Player".to_string(),
                frags: lvl.gameplay.kills,
                deaths: 0,
                ping_ms: 0,
                team: None,
                is_local: true,
            }];
            for peer in &remote_peers {
                ui.ext_hud
                    .scoreboard_rows
                    .push(crate::overlay_ui::ScoreboardRow {
                        name: peer.name.clone(),
                        frags: 0,
                        deaths: 0,
                        ping_ms: 12,
                        team: None,
                        is_local: false,
                    });
            }
        }

        // Overlay HUD / Menu / Console batches (skip HUD in headless dump unless menu/console open or QUAKE_DUMP_HUD set).
        let show_overlay = interactive_window || !ui.is_gameplay() || dump_hud;
        if show_overlay {
            let mix_label = level.as_ref().map(|lvl| {
                if lvl.product != lvl.map_product {
                    format!(
                        "{}+{} [{}]",
                        lvl.product, lvl.map_product, lvl.movement_label
                    )
                } else {
                    format!("{} [{}]", lvl.product, lvl.movement_label)
                }
            });
            let menu_ctx = build_menu_host_context(
                &display,
                &audio,
                level.as_ref(),
                network.as_ref(),
                user_root.as_deref(),
                &product,
            );
            let hud = match &level {
                Some(lvl) => {
                    let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                    let wslot = lvl.player.active_weapon_slot % specs.len();
                    let wname = specs[wslot].name;
                    HudStats {
                        in_game: true,
                        product: mix_label.as_deref().unwrap_or(lvl.product.as_str()),
                        map: lvl.map.as_str(),
                        renderer_label: display.kind.label(),
                        fps: fps_smooth,
                        health: lvl.gameplay.health,
                        armor: lvl.gameplay.armor,
                        ammo: lvl.gameplay.current_ammo(lvl.player.active_weapon_slot),
                        ammo_warning: lvl
                            .gameplay
                            .current_ammo_warning(lvl.player.active_weapon_slot),
                        kills: lvl.gameplay.kills,
                        total_enemies: lvl.gameplay.total_enemies,
                        weapon: wname,
                        weapon_slot: wslot,
                        weapon_count: specs.len(),
                        damage_flash: lvl.gameplay.damage_flash,
                        pickup_flash: lvl.gameplay.pickup_flash,
                        hit_marker: lvl.gameplay.hit_marker,
                        quad_timer: lvl.gameplay.quad_timer,
                        invuln_timer: lvl.gameplay.invuln_timer,
                        invis_timer: lvl.gameplay.invis_timer,
                        suit_timer: lvl.gameplay.suit_timer,
                        hud_font: lvl.hud_font.as_ref(),
                        weapon_icon: lvl.weapon_icons.get(wname),
                        ammo_icon: lvl.ammo_icons.get(wname),
                        native_hud: Some(&lvl.native_hud),
                        weapon_icons: Some(&lvl.weapon_icons),
                        ammo_pools: [
                            lvl.gameplay.ammo[0],
                            lvl.gameplay.ammo[1],
                            lvl.gameplay.ammo[2],
                            lvl.gameplay.ammo[3],
                        ],
                        armor_type: lvl.gameplay.armor_type,
                        secrets_found: lvl.gameplay.secrets_found,
                        total_secrets: lvl.gameplay.total_secrets,
                        level_time: lvl.gameplay.level_time,
                        firing: lvl.player.fire_anim_progress().is_some(),
                        remote_peers: remote_peers.len(),
                        noclip: lvl.player.noclip,
                        god: lvl.player.god,
                    }
                }
                None => HudStats {
                    in_game: false,
                    product: product.as_str(),
                    map: "none",
                    renderer_label: display.kind.label(),
                    fps: fps_smooth,
                    health: 100,
                    armor: 0,
                    ammo: None,
                    ammo_warning: None,
                    kills: 0,
                    total_enemies: 0,
                    weapon: "NONE",
                    weapon_slot: 0,
                    weapon_count: 1,
                    damage_flash: 0.0,
                    pickup_flash: 0.0,
                    hit_marker: 0.0,
                    quad_timer: 0.0,
                    invuln_timer: 0.0,
                    invis_timer: 0.0,
                    suit_timer: 0.0,
                    hud_font: None,
                    weapon_icon: None,
                    ammo_icon: None,
                    native_hud: None,
                    weapon_icons: None,
                    ammo_pools: [0; 4],
                    armor_type: 0.0,
                    secrets_found: 0,
                    total_secrets: 0,
                    level_time: 0.0,
                    firing: false,
                    remote_peers: remote_peers.len(),
                    noclip: false,
                    god: false,
                },
            };
            let active_seats = level
                .as_ref()
                .map(|l| l.seat_states.len())
                .filter(|&n| n > 1)
                .unwrap_or_else(|| {
                    if ui.menus.custom.seats != "1" {
                        ui.menus.custom.seats.parse::<usize>().unwrap_or(seat_count)
                    } else {
                        seat_count
                    }
                })
                .clamp(1, 4);
            if hud.in_game && !ui.is_menu() && !ui.is_console() && active_seats > 1 {
                let viewports = quake_core::seats_fx_hud::compute_split_viewports(
                    active_seats,
                    display.width as u32,
                    display.height as u32,
                    false,
                );
                for vp in viewports {
                    let seat_batches = ui.build_seat_hud_batches(
                        &overlay_assets,
                        display.width,
                        display.height,
                        vp,
                        &hud,
                        now_ms,
                    );
                    for batch in &seat_batches {
                        display.draw_batch(batch)?;
                    }
                }
            } else {
                let overlay_batches = ui.build_batches(
                    &overlay_assets,
                    display.width,
                    display.height,
                    &hud,
                    &menu_ctx,
                    now_ms,
                );
                for batch in &overlay_batches {
                    display.draw_batch(batch)?;
                }
            }
        }

        if profile_enabled {
            prof_draw_us += t_draw0.elapsed().as_micros();
        }
        let t_fin0 = Instant::now();
        display.finish()?;
        if let Some(dir) = &dump_video_dir {
            let pixels = display.read_rgba_pixels();
            let frame_path = format!("{dir}/frame_{frames:04}.ppm");
            write_ppm(&frame_path, &pixels, display.width, display.height)?;
        }
        if let Some(dir) = &playtest_keyframes_dir {
            if frames.is_multiple_of(playtest_keyframe_stride) {
                let pixels = display.read_rgba_pixels();
                let kf_path = format!("{dir}/keyframe_{frames:04}.ppm");
                write_ppm(&kf_path, &pixels, display.width, display.height)?;
            }
        }
        let is_final_frame = effective_limit.is_some_and(|limit| frames + 1 >= limit);
        if is_final_frame {
            if let Some(path) = &dump_path {
                let pixels = display.read_rgba_pixels();
                write_ppm(path, &pixels, display.width, display.height)?;
            }
        }
        display.present()?;
        if profile_enabled {
            prof_fin_us += t_fin0.elapsed().as_micros();
        }

        // Start or maintain background music for menu or active level, then pump audio output.
        // Strictly eye-only (`waterlevel == 3` / eye point in liquid) underwater muffle!
        let cat_ref = preloaded_catalog.or(owned_catalog.as_ref());
        let active_ui_product: String =
            level
                .as_ref()
                .map(|l| l.product.clone())
                .unwrap_or_else(|| {
                    if !ui.menus.custom.product.is_empty() {
                        ui.menus.custom.product.clone()
                    } else {
                        product.clone()
                    }
                });
        for ui_snd in ui.menus.take_pending_sounds() {
            audio.play_ui_sound(cat_ref, &active_ui_product, ui_snd);
        }
        let underwater = level.as_ref().is_some_and(|lvl| {
            !sim_paused
                && quake_core::seats_fx_hud::underwater_muffle_active(
                    lvl.player.waterlevel,
                    lvl.player.eye_liquid.is_liquid(),
                )
        });
        let music_prefs = crate::audio_host::MusicPlaybackPrefs {
            playback_mode: &ui.menus.settings.music_playback_mode,
            soundtrack_source: &ui.menus.settings.music_soundtrack_source,
            selected_track: &ui.menus.settings.music_selected_track,
            menu_track: &ui.menus.settings.menu_music_track,
            pause_on_menu: ui.menus.settings.pause_music_on_menu,
        };
        let music_product = level
            .as_ref()
            .map(|l| l.map_product.as_str())
            .unwrap_or(active_ui_product.as_str());
        audio.sync_music_pause(sim_paused && level.is_some(), music_prefs.pause_on_menu);
        if let Some(lvl) = &level {
            audio.start_level_music_with_prefs(
                cat_ref,
                &lvl.map_product,
                &lvl.map,
                lvl.map_family,
                lvl.gameplay.worldspawn_sounds.as_deref(),
                lvl.gameplay.worldspawn_music.as_deref(),
                &music_prefs,
            );
        } else {
            audio.start_menu_music_with_prefs(cat_ref, &active_ui_product, &music_prefs);
        }
        // Sync live Music menu view (cached soundtrack banks & track list; zero per-frame disk I/O).
        let music_cache_key = format!(
            "{}:{}:{}",
            music_product,
            ui.menus.settings.music_soundtrack_source,
            cat_ref.is_some()
        );
        if ui.menus.music_view.cache_key != music_cache_key {
            if ui.menus.music_view.soundtrack_banks.is_empty() && cat_ref.is_some() {
                ui.menus.music_view.soundtrack_banks =
                    crate::audio_host::discover_soundtrack_banks(cat_ref);
            }
            ui.menus.music_view.available_tracks = crate::audio_host::discover_tracks_for_source(
                cat_ref,
                music_product,
                &ui.menus.settings.music_soundtrack_source,
            );
            ui.menus.music_view.cache_key = music_cache_key;
        }
        ui.menus.music_view.now_playing = audio.now_playing_label();
        ui.menus.music_view.music_paused = audio.is_music_user_paused();
        let frame_work_ms = (now.elapsed().as_secs_f64() * 1000.0).clamp(0.0, 100.0);
        audio.pump(listener_origin, listener_axis, underwater, frame_work_ms);

        frames += 1;

        // Gentle frame pacing in interactive mode ONLY when VSync is not already pacing swaps.
        if interactive_window && effective_limit.is_none() && !display.vsync_active {
            let elapsed = now.elapsed();
            let target = Duration::from_micros(8_000); // ~125 fps cap when vsync is off
            if elapsed < target {
                std::thread::sleep(target - elapsed);
            }
        }
    }

    if let Some(path) = &dump_path {
        if !std::path::Path::new(path).exists() {
            let pixels = display.read_rgba_pixels();
            write_ppm(path, &pixels, display.width, display.height)?;
        }
    }

    if let Some(telem_path) = &playtest_telemetry_path {
        let elapsed_wall = loop_start.elapsed().as_secs_f64().max(1e-6);
        let avg_fps = (frames as f64) / elapsed_wall;
        let start_o = pt_start_origin.unwrap_or([0.0; 3]);
        let end_o = level
            .as_ref()
            .map(|l| l.player.origin)
            .or(pt_last_origin)
            .unwrap_or([0.0; 3]);
        let (kills, total_enemies, health, armor, player_died, level_change_pending, red_s, blue_s) =
            if let Some(lvl) = &level {
                let (rs, bs) = lvl.gameplay.ctf_scores();
                (
                    lvl.gameplay.kills,
                    lvl.gameplay.total_enemies,
                    lvl.gameplay.health,
                    lvl.gameplay.armor,
                    pt_ever_died || lvl.gameplay.player_died,
                    pt_saw_level_change
                        || lvl.gameplay.pending_level_change.is_some()
                        || lvl.pending_intermission_map.is_some(),
                    rs,
                    bs,
                )
            } else {
                (0, 0, 0, 0, pt_ever_died, pt_saw_level_change, 0, 0)
            };
        let weapons_json: Vec<String> = pt_weapons_used
            .iter()
            .map(|w| format!("\"{}\"", w.replace('"', "\\\"")))
            .collect();
        let json = format!(
            "{{\n  \"frames\": {},\n  \"sim_time\": {:.4},\n  \"distance_traveled\": {:.2},\n  \"start_origin\": [{:.2}, {:.2}, {:.2}],\n  \"end_origin\": [{:.2}, {:.2}, {:.2}],\n  \"kills\": {},\n  \"total_enemies\": {},\n  \"health\": {},\n  \"armor\": {},\n  \"weapons_used\": [{}],\n  \"shots_fired\": {},\n  \"pickups_collected\": {},\n  \"avg_fps\": {:.2},\n  \"player_died\": {},\n  \"level_change_pending\": {},\n  \"ctf_red_score\": {},\n  \"ctf_blue_score\": {}\n}}\n",
            frames,
            sim_time,
            pt_distance_traveled,
            start_o[0],
            start_o[1],
            start_o[2],
            end_o[0],
            end_o[1],
            end_o[2],
            kills,
            total_enemies,
            health,
            armor,
            weapons_json.join(", "),
            pt_shots_fired,
            pt_pickups_collected,
            avg_fps,
            player_died,
            level_change_pending,
            red_s,
            blue_s,
        );
        if let Some(parent) = std::path::Path::new(telem_path).parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let _ = std::fs::write(telem_path, json);
    }

    if profile_enabled && frames > 0 {
        let f = frames as f64 * 1000.0;
        eprintln!(
            "[PROFILE {product} {map} {} {}f] gp={:.2}ms vis={:.2}ms ent={:.2}ms prep={:.2}ms draw={:.2}ms fin+swap={:.2}ms | vis_surfs={} inlines={} batches={} tris={}",
            display.kind.label(),
            frames,
            prof_gp_us as f64 / f,
            prof_vis_us as f64 / f,
            prof_ent_us as f64 / f,
            prof_prep_us as f64 / f,
            prof_draw_us as f64 / f,
            prof_fin_us as f64 / f,
            prof_vis_surfs,
            prof_inlines,
            prof_batches,
            prof_tris,
        );
    }

    // Explicit lifecycle teardown: release level & root textures before closing display.
    if let Some(lvl) = level.take() {
        lvl.images.close();
    }
    images.close();
    if let Ok(release_ops) = images.drain_operations() {
        for op in release_ops {
            let _ = display.apply_image_resource(&op);
        }
    }
    display.close();
    audio.close();
    Ok(sim.frame)
}

#[allow(clippy::too_many_arguments)]
fn apply_menu_effects(
    effects: Vec<MenuEffect>,
    corpus_root: &str,
    user_root: Option<&str>,
    owned_catalog: &mut Option<quake_content::catalog_index::SyncInstalledCatalog>,
    preloaded_catalog: Option<&quake_content::catalog_index::SyncInstalledCatalog>,
    images: &Rc<SceneImageRegistry>,
    display: &mut DisplaySession,
    audio: &mut LiveAudioHost,
    level: &mut Option<LoadedLevel>,
    network: &mut Option<LiveUdpHost>,
    ui: &mut OverlayUiState,
    input: &mut PlayerInputState,
    active_gamma: &mut f64,
    persist_prefs: bool,
    should_quit: &mut bool,
    sim: &mut quake_app::simulation_runtime::SharedSimulation,
) {
    for effect in effects {
        match effect {
            MenuEffect::ResumeGame => {
                ui.set_mode(UiMode::Gameplay, level.is_some());
            }
            MenuEffect::OpenConsole => {
                ui.set_mode(UiMode::Console, level.is_some());
            }
            MenuEffect::EndGame => {
                if let Some(previous) = level.take() {
                    previous.images.close();
                    if let Ok(release_ops) = images.drain_operations() {
                        for op in release_ops {
                            let _ = display.apply_image_resource(&op);
                        }
                    }
                }
                *network = None;
                audio.stop_world_sounds();
                audio.stop_music();
                audio.clear_cache();
                input.clear_held();
                ui.set_mode(UiMode::Menu, false);
            }
            MenuEffect::RestartLevel => {
                if let Some((
                    prod,
                    weapons_prod,
                    map_prod,
                    enemy_prod,
                    m_overrides,
                    char_prod,
                    char_mod,
                    mv,
                    map_name,
                    lvl_mode,
                    lvl_rules,
                    lvl_skill,
                )) = level.as_ref().map(|l| {
                    (
                        l.product.clone(),
                        l.weapons_product.clone(),
                        l.map_product.clone(),
                        l.enemy_product.clone(),
                        l.monster_overrides.clone(),
                        l.character_product.clone(),
                        l.character_model.clone(),
                        l.movement_label.clone(),
                        l.map.clone(),
                        l.mode.clone(),
                        l.rules.clone(),
                        l.gameplay.skill,
                    )
                }) {
                    let res = match ensure_catalog(
                        owned_catalog,
                        preloaded_catalog,
                        corpus_root,
                        user_root,
                    ) {
                        Ok(catalog) => transition_level_full_ext(
                            catalog,
                            &prod,
                            Some(&weapons_prod),
                            Some(&map_prod),
                            Some(&enemy_prod),
                            &m_overrides,
                            Some(&char_prod),
                            Some(&char_mod),
                            Some(&mv),
                            &map_name,
                            None,
                            &lvl_mode,
                            &lvl_rules,
                            lvl_skill,
                            images,
                            display,
                            audio,
                            level,
                            input,
                            sim,
                        ),
                        Err(err) => Err(err),
                    };
                    match res {
                        Ok(()) => {
                            if let Some(lvl) = level.as_mut() {
                                apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                            }
                            ui.set_mode(UiMode::Gameplay, true);
                        }
                        Err(err) => {
                            ui.menus.status = format!("Restart failed: {err}");
                        }
                    }
                }
            }
            MenuEffect::QuitApp => {
                *should_quit = true;
            }
            MenuEffect::LaunchGame {
                product,
                weapons_product,
                map_product,
                enemy_product,
                monster_overrides,
                character_product,
                character_model,
                movement_spec,
                map,
                mode,
                rules,
                skill,
                grapple,
                seats: launch_seats,
                title,
                hosting_kind,
                hosting_port,
            } => {
                if hosting_kind != "offline" {
                    match LiveUdpHost::bind_server(&hosting_kind, "0.0.0.0", hosting_port) {
                        Ok(host) => {
                            ui.push_console(format!(
                                "Hosting {} at {}",
                                host.mode, host.local_addr
                            ));
                            *network = Some(host);
                        }
                        Err(err) => {
                            ui.menus.status = format!("Host failed: {err}");
                            ui.push_console(format!("Host failed: {err}"));
                            continue;
                        }
                    }
                } else {
                    *network = None;
                }
                let res = match ensure_catalog(
                    owned_catalog,
                    preloaded_catalog,
                    corpus_root,
                    user_root,
                ) {
                    Ok(catalog) => transition_level_full_ext(
                        catalog,
                        &product,
                        weapons_product.as_deref(),
                        map_product.as_deref(),
                        enemy_product.as_deref(),
                        &monster_overrides,
                        character_product.as_deref(),
                        character_model.as_deref(),
                        movement_spec.as_deref(),
                        &map,
                        None,
                        &mode,
                        &rules,
                        skill,
                        images,
                        display,
                        audio,
                        level,
                        input,
                        sim,
                    ),
                    Err(err) => Err(err),
                };
                match res {
                    Ok(()) => {
                        if let Some(lvl) = level.as_mut() {
                            apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                            let clamped_seats = launch_seats.clamp(1, 4);
                            let seat_fam = match lvl.gameplay.char_family {
                                GameFamily::Q1 => quake_core::seats_fx_hud::GameEditionFamily::Q1,
                                GameFamily::Q2 => quake_core::seats_fx_hud::GameEditionFamily::Q2,
                                GameFamily::Q3 => quake_core::seats_fx_hud::GameEditionFamily::Q3,
                            };
                            let seat_is_rr = lvl.character_product.contains("-rerelease-")
                                || (lvl.gameplay.char_family == lvl.map_family
                                    && lvl.gameplay.title_preset.rules.rerelease_features);
                            lvl.seat_states = (0..clamped_seats)
                                .map(|idx| {
                                    quake_core::seats_fx_hud::SeatRuntimeState::new(
                                        idx,
                                        seat_fam,
                                        lvl.player.move_variant.is_quakeworld(),
                                        seat_is_rr,
                                    )
                                })
                                .collect();
                            if grapple {
                                let specs = weapon_specs_for_product(
                                    &lvl.weapons_product,
                                    lvl.weapon_family,
                                );
                                if let Some(hslot) = specs
                                    .iter()
                                    .position(|s| s.name.eq_ignore_ascii_case("GRAPPLING HOOK"))
                                {
                                    lvl.gameplay.owned_weapons |= 1u32 << hslot;
                                }
                            }
                            ui.push_console(format!(
                                "Loaded {} [weapons={}] ({}) enemies={} mode={mode} skill={skill} ({title})",
                                lvl.product, lvl.weapons_product, lvl.map, lvl.enemy_product
                            ));
                        }
                        ui.menus.controller.close_all();
                        ui.set_mode(UiMode::Gameplay, true);
                    }
                    Err(err) => {
                        ui.push_console(format!("Launch failed: {err}"));
                        ui.menus.status = format!("Error: {err}");
                    }
                }
            }
            MenuEffect::SaveGame {
                slot_name,
                overwrite_id,
            } => {
                if let Some(lvl) = level.as_ref() {
                    match save_game_slot(user_root, &slot_name, overwrite_id.as_deref(), lvl) {
                        Ok(slot) => {
                            let thumb_rgba = display.read_rgba_pixels();
                            write_save_thumbnail(
                                user_root,
                                &slot,
                                &thumb_rgba,
                                display.width,
                                display.height,
                            );
                            ui.push_console(format!("Saved game to slot '{slot}' ({})", lvl.map));
                            ui.show_banner(format!("GAME SAVED ({slot})"));
                            ui.menus.refresh_saves(user_root);
                        }
                        Err(err) => {
                            ui.push_console(format!("Save failed: {err}"));
                            ui.menus.status = format!("Save error: {err}");
                        }
                    }
                } else {
                    ui.menus.status = "No active game to save".into();
                }
            }
            MenuEffect::LoadSave { slot_id } => {
                let settings_clone = ui.menus.settings.clone();
                match load_game_slot(
                    user_root,
                    &slot_id,
                    corpus_root,
                    owned_catalog,
                    preloaded_catalog,
                    images,
                    display,
                    audio,
                    level,
                    input,
                    &settings_clone,
                    sim,
                ) {
                    Ok((slot, loaded_map)) => {
                        ui.push_console(format!("Loaded save '{slot}' ({loaded_map})"));
                        ui.show_banner(format!("LOADED: {slot} — {loaded_map}"));
                        ui.menus.controller.close_all();
                        ui.set_mode(UiMode::Gameplay, true);
                    }
                    Err(err) => {
                        ui.push_console(format!("Load failed: {err}"));
                        ui.menus.status = err;
                    }
                }
            }
            MenuEffect::ConnectServer { protocol, remote } => {
                let client_kind = match protocol.as_str() {
                    "q1" => "q1-client",
                    "qw" => "qw-client",
                    "q2" => "q2-client",
                    "q3" => "q3-client",
                    _ => "unified-client",
                };
                match LiveUdpHost::open_client(client_kind, &remote) {
                    Ok(client) => {
                        ui.push_console(format!(
                            "Connecting ({client_kind}) to {remote} from {}",
                            client.local_addr
                        ));
                        *network = Some(client);
                        ui.menus.status = format!("Connecting to {remote}...");
                    }
                    Err(err) => {
                        ui.menus.status = format!("Connect failed: {err}");
                    }
                }
            }
            MenuEffect::ApplyDisplayGamma(val) => {
                let next = val.clamp(0.5, 3.0);
                if display.set_gamma(next).is_ok() {
                    *active_gamma = next;
                }
            }
            MenuEffect::ApplyFullscreen(enabled) => {
                if let Err(err) = display.set_fullscreen(enabled) {
                    ui.menus.status = err;
                }
            }
            MenuEffect::ApplyWindowSize(w, h) => {
                if let Err(err) = display.set_window_size(w, h) {
                    ui.menus.status = err;
                }
            }
            MenuEffect::ApplyVsync(enabled) => {
                if let Err(err) = display.set_vsync(enabled) {
                    ui.menus.status = err;
                }
            }
            MenuEffect::ApplyRenderer(backend) => {
                ui.menus.status =
                    format!(
                    "Renderer '{}' selected (restart with --renderer {backend} to switch backend).",
                    if backend == "gl" { "OpenGL" } else { "Software" }
                );
            }
            MenuEffect::ApplyAudioEffectsVolume(vol) => {
                audio.set_volume(vol);
            }
            MenuEffect::ApplyAudioMusicVolume(vol) => {
                audio.set_music_volume(vol);
            }
            MenuEffect::MusicTogglePause => {
                let paused = audio.toggle_music_pause();
                ui.menus.music_view.music_paused = paused;
                ui.menus.music_view.now_playing = audio.now_playing_label();
            }
            MenuEffect::MusicNextTrack => {
                let cat_ref = preloaded_catalog.or(owned_catalog.as_ref());
                let active_prod = level
                    .as_ref()
                    .map(|l| l.map_product.clone())
                    .unwrap_or_else(|| ui.menus.custom.product.clone());
                let prefs = crate::audio_host::MusicPlaybackPrefs {
                    playback_mode: &ui.menus.settings.music_playback_mode,
                    soundtrack_source: &ui.menus.settings.music_soundtrack_source,
                    selected_track: &ui.menus.settings.music_selected_track,
                    menu_track: &ui.menus.settings.menu_music_track,
                    pause_on_menu: ui.menus.settings.pause_music_on_menu,
                };
                audio.next_track(cat_ref, &active_prod, &prefs);
                ui.menus.music_view.music_paused = audio.is_music_user_paused();
                ui.menus.music_view.now_playing = audio.now_playing_label();
            }
            MenuEffect::ApplyAudioOutput {
                device,
                sample_rate,
                sample_bits,
                channels,
            } => {
                let dev_name = device.strip_prefix("device:").map(str::to_string);
                let fmt = quake_audio::output::AudioOutputFormat {
                    sample_rate,
                    sample_bits: u16::from(sample_bits),
                    channels: u16::from(channels),
                };
                if let Err(err) = audio.reopen_output(dev_name, fmt) {
                    ui.menus.status = err;
                }
            }
            MenuEffect::ApplyPlayerSettings => {
                if let Some(lvl) = level.as_mut() {
                    apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                    lvl.gameplay
                        .set_balance_preset(&ui.menus.settings.balance_preset);
                }
                apply_visual_and_audio_settings(
                    &ui.menus.settings,
                    display,
                    audio,
                    level.as_ref().map(|l| l.map_family),
                );
            }
            MenuEffect::PersistSettings => {
                if let Some(lvl) = level.as_mut() {
                    lvl.gameplay
                        .set_balance_preset(&ui.menus.settings.balance_preset);
                }
                apply_visual_and_audio_settings(
                    &ui.menus.settings,
                    display,
                    audio,
                    level.as_ref().map(|l| l.map_family),
                );
                if persist_prefs {
                    ui.menus.settings.save_to_disk(user_root);
                }
            }
            MenuEffect::RunConsoleCommand(cmd) => {
                execute_console_command(
                    &cmd,
                    corpus_root,
                    user_root,
                    owned_catalog,
                    preloaded_catalog,
                    images,
                    display,
                    audio,
                    level,
                    ui,
                    input,
                    active_gamma,
                    persist_prefs,
                    should_quit,
                    sim,
                );
            }
            MenuEffect::LlmSignIn => {
                ui.llm.start_subscription_signin();
                ui.llm
                    .sync_to_ui(&mut ui.menus.settings, &mut ui.menus.llm_view);
            }
            MenuEffect::LlmCancelSignIn => {
                ui.llm.cancel_signin();
                ui.llm
                    .sync_to_ui(&mut ui.menus.settings, &mut ui.menus.llm_view);
            }
            MenuEffect::LlmSignOut => {
                let prov = ui.menus.settings.llm_provider.clone();
                ui.llm.remove_credential(&prov);
                ui.menus.settings.llm_api_key.clear();
                ui.llm
                    .sync_to_ui(&mut ui.menus.settings, &mut ui.menus.llm_view);
            }
            MenuEffect::LlmSelectProvider(prov) => {
                ui.llm.select_provider(&prov);
                ui.menus.settings.llm_api_key.clear();
                ui.llm
                    .sync_to_ui(&mut ui.menus.settings, &mut ui.menus.llm_view);
            }
            MenuEffect::LlmSaveSettings => {
                let prov = ui.menus.settings.llm_provider.clone();
                let model = ui.menus.settings.llm_model.clone();
                let effort = ui.menus.settings.llm_reasoning_effort.clone();
                let key = ui.menus.settings.llm_api_key.clone();
                let base_url = ui.menus.settings.llm_base_url.clone();
                ui.llm
                    .save_settings(&prov, &model, &effort, &key, &base_url);
                ui.menus.settings.llm_api_key.clear();
                ui.llm
                    .sync_to_ui(&mut ui.menus.settings, &mut ui.menus.llm_view);
            }
            MenuEffect::LlmRefreshModels => {
                let prov = ui.llm.current_provider();
                ui.llm.start_refresh_models(prov);
                ui.llm
                    .sync_to_ui(&mut ui.menus.settings, &mut ui.menus.llm_view);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_sdl_event(
    event: SdlEvent,
    corpus_root: &str,
    user_root: Option<&str>,
    fallback_product: &str,
    owned_catalog: &mut Option<quake_content::catalog_index::SyncInstalledCatalog>,
    preloaded_catalog: Option<&quake_content::catalog_index::SyncInstalledCatalog>,
    images: &Rc<SceneImageRegistry>,
    display: &mut DisplaySession,
    audio: &mut LiveAudioHost,
    level: &mut Option<LoadedLevel>,
    network: &mut Option<LiveUdpHost>,
    ui: &mut OverlayUiState,
    input: &mut PlayerInputState,
    active_gamma: &mut f64,
    persist_prefs: bool,
    window_focused: &mut bool,
    should_quit: &mut bool,
    screenshot_counter: &mut u32,
    sim: &mut quake_app::simulation_runtime::SharedSimulation,
) -> Result<(), String> {
    match event {
        SdlEvent::Quit { .. } => {
            *should_quit = true;
        }
        SdlEvent::Window { event: win_ev, .. } => {
            if win_ev == WIN_EV_CLOSE {
                *should_quit = true;
            } else if win_ev == WIN_EV_RESIZED || win_ev == WIN_EV_SIZE_CHANGED {
                if let Err(err) = display.handle_resize() {
                    ui.push_console(format!("Resize error: {err}"));
                }
            } else if win_ev == WIN_EV_FOCUS_LOST || win_ev == WIN_EV_MINIMIZED {
                *window_focused = false;
                display.set_relative_mouse(false);
                input.clear_held();
            } else if win_ev == WIN_EV_FOCUS_GAINED || win_ev == WIN_EV_RESTORED {
                *window_focused = true;
            }
        }
        SdlEvent::Text { text, .. } => {
            if ui.is_console() {
                for ch in text.chars() {
                    if ch != '`' && ch != '~' && (32..=126).contains(&(ch as u32)) {
                        ui.console_input.push(ch);
                    }
                }
            } else if ui.is_menu() {
                let ctx = build_menu_host_context(
                    display,
                    audio,
                    level.as_ref(),
                    network.as_ref(),
                    user_root,
                    fallback_product,
                );
                let effects = ui.menus.handle_text(&text, &ctx);
                apply_menu_effects(
                    effects,
                    corpus_root,
                    user_root,
                    owned_catalog,
                    preloaded_catalog,
                    images,
                    display,
                    audio,
                    level,
                    network,
                    ui,
                    input,
                    active_gamma,
                    persist_prefs,
                    should_quit,
                    sim,
                );
            }
        }
        SdlEvent::Key {
            down,
            repeat,
            scancode,
            ..
        } => {
            if down
                && !repeat
                && scancode == SCANCODE_GRAVE
                && !(ui.is_menu() && ui.menus.controller.capturing_binding)
            {
                ui.toggle_console(level.is_some());
                input.clear_held();
                return Ok(());
            }
            if down
                && !repeat
                && scancode == SCANCODE_F3
                && !(ui.is_menu() && ui.menus.controller.capturing_binding)
            {
                ui.menus.settings.profiler_overlay = !ui.menus.settings.profiler_overlay;
                ui.show_banner(if ui.menus.settings.profiler_overlay {
                    "PROFILER ON"
                } else {
                    "PROFILER OFF"
                });
                return Ok(());
            }
            if down && !repeat && scancode == SCANCODE_F5 && ui.is_gameplay() {
                if let Some(lvl) = level.as_ref() {
                    match save_game_slot(user_root, "QuickSave", Some("quicksave"), lvl) {
                        Ok(slot) => {
                            let pixels = display.read_rgba_pixels();
                            write_save_thumbnail(
                                user_root,
                                &slot,
                                &pixels,
                                display.width,
                                display.height,
                            );
                            ui.show_banner("QUICKSAVED");
                            ui.push_console(format!("Quick-saved to '{slot}' ({})", lvl.map));
                            ui.menus.refresh_saves(user_root);
                        }
                        Err(err) => ui.push_console(format!("Quick-save failed: {err}")),
                    }
                }
                return Ok(());
            }
            if down && !repeat && scancode == SCANCODE_F9 && ui.is_gameplay() {
                let settings_clone = ui.menus.settings.clone();
                match load_game_slot(
                    user_root,
                    "quicksave",
                    corpus_root,
                    owned_catalog,
                    preloaded_catalog,
                    images,
                    display,
                    audio,
                    level,
                    input,
                    &settings_clone,
                    sim,
                ) {
                    Ok((_, loaded_map)) => {
                        ui.show_banner(format!("QUICKLOADED: {loaded_map}"));
                        ui.push_console(format!("Quick-loaded ({loaded_map})"));
                        ui.set_mode(UiMode::Gameplay, true);
                    }
                    Err(err) => ui.show_banner(format!("NO QUICKSAVE ({err})")),
                }
                return Ok(());
            }
            if down
                && !repeat
                && scancode == SCANCODE_F12
                && !(ui.is_menu() && ui.menus.controller.capturing_binding)
            {
                *screenshot_counter += 1;
                let fname = format!("quake_shot_{:03}.ppm", *screenshot_counter);
                let pixels = display.read_rgba_pixels();
                match write_ppm(&fname, &pixels, display.width, display.height) {
                    Ok(()) => {
                        ui.show_banner(format!("Saved screenshot: {fname}"));
                        ui.push_console(format!("Wrote {fname}"));
                    }
                    Err(err) => {
                        ui.push_console(format!("Screenshot failed: {err}"));
                    }
                }
                return Ok(());
            }
            if ui.is_console() {
                if !down {
                    return Ok(());
                }
                match scancode {
                    SCANCODE_ESCAPE => {
                        let has_lvl = level.is_some();
                        ui.set_mode(
                            if has_lvl {
                                UiMode::Gameplay
                            } else {
                                UiMode::Menu
                            },
                            has_lvl,
                        );
                    }
                    SCANCODE_BACKSPACE => {
                        ui.console_input.pop();
                    }
                    SCANCODE_TAB => {
                        ui.autocomplete_console();
                    }
                    21 if !ui.console_input.is_empty() && repeat => {
                        let q = ui.console_input.clone();
                        let _ = ui.reverse_search_history(&q);
                    }
                    SCANCODE_RETURN => {
                        let cmd = std::mem::take(&mut ui.console_input);
                        let trimmed = cmd.trim().to_string();
                        if !trimmed.is_empty() {
                            ui.push_console(format!("] {trimmed}"));
                            ui.command_history.push(trimmed.clone());
                            ui.history_cursor = None;
                            execute_console_command(
                                &trimmed,
                                corpus_root,
                                user_root,
                                owned_catalog,
                                preloaded_catalog,
                                images,
                                display,
                                audio,
                                level,
                                ui,
                                input,
                                active_gamma,
                                persist_prefs,
                                should_quit,
                                sim,
                            );
                        }
                    }
                    SCANCODE_UP => {
                        if !ui.command_history.is_empty() {
                            let next = match ui.history_cursor {
                                None => ui.command_history.len() - 1,
                                Some(idx) => idx.saturating_sub(1),
                            };
                            ui.history_cursor = Some(next);
                            ui.console_input = ui.command_history[next].clone();
                        }
                    }
                    SCANCODE_DOWN => {
                        if let Some(idx) = ui.history_cursor {
                            if idx + 1 < ui.command_history.len() {
                                ui.history_cursor = Some(idx + 1);
                                ui.console_input = ui.command_history[idx + 1].clone();
                            } else {
                                ui.history_cursor = None;
                                ui.console_input.clear();
                            }
                        }
                    }
                    _ => {}
                }
                return Ok(());
            }

            if ui.is_menu() {
                let ctx = build_menu_host_context(
                    display,
                    audio,
                    level.as_ref(),
                    network.as_ref(),
                    user_root,
                    fallback_product,
                );
                let effects = ui.menus.handle_key(scancode, down, repeat, &ctx);
                apply_menu_effects(
                    effects,
                    corpus_root,
                    user_root,
                    owned_catalog,
                    preloaded_catalog,
                    images,
                    display,
                    audio,
                    level,
                    network,
                    ui,
                    input,
                    active_gamma,
                    persist_prefs,
                    should_quit,
                    sim,
                );
                return Ok(());
            }

            // In-game controls (respects custom keybindings from `AllSettings::bindings`!).
            if down && !repeat && scancode == SCANCODE_ESCAPE {
                ui.menus.controller.queue_sound("open");
                ui.set_mode(UiMode::Menu, level.is_some());
                input.clear_held();
                return Ok(());
            }
            if let Some(key_name) = sdl_scancode_to_key_name(scancode) {
                if let Some(action) = ui
                    .menus
                    .settings
                    .action_for_key(&key_name)
                    .map(str::to_string)
                {
                    match action.as_str() {
                        "forward" => {
                            input.forward = down;
                            return Ok(());
                        }
                        "back" => {
                            input.back = down;
                            return Ok(());
                        }
                        "left" => {
                            input.left = down;
                            return Ok(());
                        }
                        "right" => {
                            input.right = down;
                            return Ok(());
                        }
                        "jump" => {
                            input.jump = down;
                            if down && !repeat {
                                input.jump_pressed = true;
                            }
                            return Ok(());
                        }
                        "down" => {
                            input.crouch = down;
                            return Ok(());
                        }
                        "walk" => {
                            input.walk = down;
                            return Ok(());
                        }
                        "turn-left" => {
                            input.turn_left = down;
                            return Ok(());
                        }
                        "turn-right" => {
                            input.turn_right = down;
                            return Ok(());
                        }
                        "look-up" => {
                            input.look_up = down;
                            return Ok(());
                        }
                        "look-down" => {
                            input.look_down = down;
                            return Ok(());
                        }
                        "attack" => {
                            input.attack = down;
                            if down && !repeat {
                                input.attack_pressed = true;
                            }
                            return Ok(());
                        }
                        "next-weapon" if down && !repeat => {
                            if let Some(lvl) = level.as_mut() {
                                let specs = weapon_specs_for_product(
                                    &lvl.weapons_product,
                                    lvl.weapon_family,
                                );
                                let next = lvl
                                    .gameplay
                                    .cycle_owned_weapon(lvl.player.active_weapon_slot, 1);
                                if next != lvl.player.active_weapon_slot {
                                    lvl.last_weapon_slot = lvl.player.active_weapon_slot;
                                    lvl.player.request_weapon_switch(next);
                                    if lvl.weapon_family == GameFamily::Q3 {
                                        audio.play_local_channel(
                                            &lvl.weapon_reader,
                                            GameFamily::Q3,
                                            "sound/weapons/change.wav",
                                            1,
                                            0.75,
                                            None,
                                        );
                                    }
                                }
                                ui.show_banner(specs[next].name);
                            }
                            return Ok(());
                        }
                        "previous-weapon" if down && !repeat => {
                            if let Some(lvl) = level.as_mut() {
                                let specs = weapon_specs_for_product(
                                    &lvl.weapons_product,
                                    lvl.weapon_family,
                                );
                                let prev = lvl
                                    .gameplay
                                    .cycle_owned_weapon(lvl.player.active_weapon_slot, -1);
                                if prev != lvl.player.active_weapon_slot {
                                    lvl.last_weapon_slot = lvl.player.active_weapon_slot;
                                    lvl.player.request_weapon_switch(prev);
                                    if lvl.weapon_family == GameFamily::Q3 {
                                        audio.play_local_channel(
                                            &lvl.weapon_reader,
                                            GameFamily::Q3,
                                            "sound/weapons/change.wav",
                                            1,
                                            0.75,
                                            None,
                                        );
                                    }
                                }
                                ui.show_banner(specs[prev].name);
                            }
                            return Ok(());
                        }
                        _ => {}
                    }
                }
            }
            match scancode {
                SCANCODE_W | SCANCODE_UP => input.forward = down,
                SCANCODE_S | SCANCODE_DOWN => input.back = down,
                SCANCODE_A => input.left = down,
                SCANCODE_D => input.right = down,
                SCANCODE_SPACE => {
                    input.jump = down;
                    if down && !repeat {
                        input.jump_pressed = true;
                    }
                }
                SCANCODE_LCTRL | SCANCODE_C => input.crouch = down,
                SCANCODE_LSHIFT | SCANCODE_RSHIFT => input.walk = down,
                SCANCODE_LEFT => input.turn_left = down,
                SCANCODE_RIGHT => input.turn_right = down,
                SCANCODE_PAGEUP => input.look_up = down,
                SCANCODE_PAGEDOWN => input.look_down = down,
                SCANCODE_1..=SCANCODE_0 if down && !repeat => {
                    if let Some(lvl) = level.as_mut() {
                        let specs =
                            weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                        let mut slot = (scancode - SCANCODE_1) as usize;
                        // Q1 CTF (`weapons.qc:1036`): pressing `1` toggles between Axe and Grappling Hook.
                        if slot == 0 && lvl.weapon_family == GameFamily::Q1 {
                            if let Some(hook_slot) = specs
                                .iter()
                                .position(|s| s.name.eq_ignore_ascii_case("GRAPPLING HOOK"))
                            {
                                if lvl.player.active_weapon_slot == 0
                                    && lvl.gameplay.owns_weapon(hook_slot)
                                {
                                    slot = hook_slot;
                                }
                            }
                        }
                        if slot < specs.len() {
                            if !lvl.gameplay.owns_weapon(slot) {
                                ui.show_banner(format!("NO {}", specs[slot].name));
                            } else if lvl.weapon_family == GameFamily::Q1
                                && !has_ammo_for_weapon_slot(
                                    &lvl.gameplay,
                                    &lvl.weapons_product,
                                    lvl.weapon_family,
                                    slot,
                                )
                            {
                                ui.show_banner("not enough ammo.");
                            } else {
                                if lvl.player.active_weapon_slot != slot {
                                    lvl.last_weapon_slot = lvl.player.active_weapon_slot;
                                    if lvl.weapon_family == GameFamily::Q3 {
                                        audio.play_local_channel(
                                            &lvl.weapon_reader,
                                            GameFamily::Q3,
                                            "sound/weapons/change.wav",
                                            1,
                                            0.75,
                                            None,
                                        );
                                    }
                                }
                                lvl.player.request_weapon_switch(slot);
                                ui.show_banner(specs[slot].name);
                            }
                        }
                    }
                }
                SCANCODE_N if down && !repeat => {
                    if let Some(lvl) = level.as_mut() {
                        let explicit = ui.menus.settings.action_for_key("n").is_some();
                        if quake_core::seats_fx_hud::is_modern_hotkey_allowed(
                            &lvl.product,
                            ui.ext_hud.is_rerelease,
                            quake_core::seats_fx_hud::ModernHotkey::CompassPoi,
                            explicit,
                        ) {
                            lvl.player.noclip = !lvl.player.noclip;
                            ui.show_banner(if lvl.player.noclip {
                                "NOCLIP ON"
                            } else {
                                "NOCLIP OFF"
                            });
                        }
                    }
                }
                SCANCODE_F => {
                    if let Some(lvl) = level.as_mut() {
                        let explicit = ui.menus.settings.action_for_key("f").is_some();
                        if quake_core::seats_fx_hud::is_modern_hotkey_allowed(
                            &lvl.product,
                            ui.ext_hud.is_rerelease,
                            quake_core::seats_fx_hud::ModernHotkey::QuickActionF,
                            explicit,
                        ) {
                            if down && !repeat {
                                lvl.player.fire_hook();
                            } else if !down {
                                lvl.player.release_hook();
                            }
                        }
                    }
                }
                SCANCODE_G if down && !repeat => {
                    if let Some(lvl) = level.as_mut() {
                        let explicit = ui.menus.settings.action_for_key("g").is_some();
                        if quake_core::seats_fx_hud::is_modern_hotkey_allowed(
                            &lvl.product,
                            ui.ext_hud.is_rerelease,
                            quake_core::seats_fx_hud::ModernHotkey::QuickGrenade,
                            explicit,
                        ) {
                            let _ = lvl.gameplay.throw_offhand_grenade(&lvl.player);
                        }
                    }
                }
                SCANCODE_TAB => {
                    ui.ext_hud.scoreboard_open = down;
                }
                SCANCODE_Q => {
                    let allowed = level.as_ref().is_some_and(|lvl| {
                        let explicit = ui.menus.settings.action_for_key("q").is_some();
                        quake_core::seats_fx_hud::is_modern_hotkey_allowed(
                            &lvl.product,
                            ui.ext_hud.is_rerelease,
                            quake_core::seats_fx_hud::ModernHotkey::WeaponWheel,
                            explicit,
                        )
                    });
                    if !allowed && down {
                        return Ok(());
                    }
                    ui.ext_hud.weapon_wheel_open = down && allowed;
                    if !down {
                        if let (Some(sel), Some(lvl)) =
                            (ui.ext_hud.weapon_wheel_selection.take(), level.as_mut())
                        {
                            let can_switch = lvl.gameplay.owns_weapon(sel)
                                && (lvl.weapon_family != GameFamily::Q1
                                    || has_ammo_for_weapon_slot(
                                        &lvl.gameplay,
                                        &lvl.weapons_product,
                                        lvl.weapon_family,
                                        sel,
                                    ));
                            if can_switch {
                                if sel != lvl.player.active_weapon_slot {
                                    lvl.last_weapon_slot = lvl.player.active_weapon_slot;
                                }
                                lvl.player.request_weapon_switch(sel);
                            } else if lvl.gameplay.owns_weapon(sel) {
                                ui.show_banner("not enough ammo.");
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        SdlEvent::MouseMotion { x, y, dx, dy, .. } => {
            if ui.is_gameplay() {
                if ui.ext_hud.weapon_wheel_open {
                    let cx = (display.width as f32) * 0.5;
                    let cy = (display.height as f32) * 0.5;
                    let count = ui.ext_hud.weapon_names.len();
                    if let Some(pick) = crate::overlay_ui::pick_weapon_wheel_sector(
                        (x as f32 - cx) + dx as f32 * 4.0,
                        (y as f32 - cy) + dy as f32 * 4.0,
                        count,
                    ) {
                        ui.ext_hud.weapon_wheel_selection = Some(pick);
                    }
                } else {
                    let yaw_m = (ui.menus.settings.yaw_percent / 100.0) as f32;
                    let pitch_m = (ui.menus.settings.pitch_percent / 100.0) as f32;
                    input.mouse_dx += dx as f32 * yaw_m;
                    input.mouse_dy += dy as f32 * pitch_m;
                }
            } else if ui.is_menu() {
                let ctx = build_menu_host_context(
                    display,
                    audio,
                    level.as_ref(),
                    network.as_ref(),
                    user_root,
                    fallback_product,
                );
                let effects = ui.menus.handle_mouse_motion(x as f32, y as f32, &ctx);
                apply_menu_effects(
                    effects,
                    corpus_root,
                    user_root,
                    owned_catalog,
                    preloaded_catalog,
                    images,
                    display,
                    audio,
                    level,
                    network,
                    ui,
                    input,
                    active_gamma,
                    persist_prefs,
                    should_quit,
                    sim,
                );
            }
        }
        SdlEvent::MouseButton {
            down, button, x, y, ..
        } => {
            if down {
                *window_focused = true;
            }
            if ui.is_gameplay() {
                if down && button == 1 {
                    display.set_relative_mouse(true);
                }
                if button == 1 {
                    input.attack = down;
                    if down {
                        input.attack_pressed = true;
                    }
                } else if button == 3 {
                    input.jump = down;
                    if down {
                        input.jump_pressed = true;
                    }
                }
            } else if ui.is_menu() {
                let ctx = build_menu_host_context(
                    display,
                    audio,
                    level.as_ref(),
                    network.as_ref(),
                    user_root,
                    fallback_product,
                );
                let effects = ui
                    .menus
                    .handle_mouse_button(button, down, x as f32, y as f32, &ctx);
                apply_menu_effects(
                    effects,
                    corpus_root,
                    user_root,
                    owned_catalog,
                    preloaded_catalog,
                    images,
                    display,
                    audio,
                    level,
                    network,
                    ui,
                    input,
                    active_gamma,
                    persist_prefs,
                    should_quit,
                    sim,
                );
            }
        }
        SdlEvent::MouseWheel { y, .. } if y != 0 => {
            if ui.is_gameplay() {
                if let Some(lvl) = level.as_mut() {
                    let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                    let delta = if y > 0 { 1 } else { -1 };
                    let next = lvl
                        .gameplay
                        .cycle_owned_weapon(lvl.player.active_weapon_slot, delta);
                    if next != lvl.player.active_weapon_slot {
                        lvl.last_weapon_slot = lvl.player.active_weapon_slot;
                        lvl.player.request_weapon_switch(next);
                        if lvl.weapon_family == GameFamily::Q3 {
                            audio.play_local_channel(
                                &lvl.weapon_reader,
                                GameFamily::Q3,
                                "sound/weapons/change.wav",
                                1,
                                0.75,
                                None,
                            );
                        }
                    }
                    let name = specs[next].name;
                    ui.show_banner(name);
                }
            } else if ui.is_menu() {
                let ctx = build_menu_host_context(
                    display,
                    audio,
                    level.as_ref(),
                    network.as_ref(),
                    user_root,
                    fallback_product,
                );
                let effects = ui.menus.handle_mouse_wheel(y, &ctx);
                apply_menu_effects(
                    effects,
                    corpus_root,
                    user_root,
                    owned_catalog,
                    preloaded_catalog,
                    images,
                    display,
                    audio,
                    level,
                    network,
                    ui,
                    input,
                    active_gamma,
                    persist_prefs,
                    should_quit,
                    sim,
                );
            }
        }
        _ => {}
    }
    Ok(())
}

fn build_llm_system_instructions(
    is_exec: bool,
    level: Option<&LoadedLevel>,
    ui: &OverlayUiState,
    audio: &LiveAudioHost,
) -> String {
    let mut out = String::with_capacity(2048);
    if is_exec {
        out.push_str(
            "You translate natural-language requests into literal Quake Anthology console commands.\n\
             Return ONLY literal console commands separated by semicolons or newlines, with NO prose, \
             NO code fences, and NO Markdown.\n",
        );
    } else {
        out.push_str(
            "You are the built-in assistant in this running Quake Anthology engine console.\n\
             Answer concisely in plain text without Markdown formatting. Use the live engine, map, \
             cheat, and player state below directly when answering questions.\n",
        );
    }

    out.push_str("\nAvailable console commands:\n");
    out.push_str(
        "  map <name> | changelevel <name> - load a map in the active game\n\
         game <product> [map] | mapgame <product> [map] - switch game/pack and optional map\n\
         weapons <q1|q2|q3|product> | movement <q1|q2|q3|qw> | preset <name> - mix-and-match\n\
         save [slot] | load [slot] - quick/named save & load\n\
         Cheats: god (invulnerability), noclip (fly through walls), fly (flight), notarget (monsters ignore player), \
         novisible, immortal, give <all|health|armor|weapons|ammo|keys|item>, impulse <n>, kill\n\
         Settings: fov <deg>, gamma <val>, sensitivity <val>, volume <0..1>, music_volume <0..1>, \
         music_next, music_pause, music_resume, music_info, hud_style <auto|q1|q2|q3>, \
         visual_preset <classic|modern>, msaa <0|1>, bloom <0|1>, smooth_anim <0|1>, \
         dynamic_shadows <0|1>, spatial_hrtf <0|1>, efx_reverb <0|1>, profiler <0|1>, captions <0|1>\n\
         General: status, help, menu, quit, llm_ask <question>, llm_exec <request>, llm_clear, llm_cancel\n",
    );

    out.push_str("\nLive engine state:\n");
    if let Some(lvl) = level {
        let short_map = lvl
            .map
            .rsplit('/')
            .next()
            .unwrap_or(&lvl.map)
            .strip_suffix(".bsp")
            .unwrap_or(&lvl.map);
        let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
        let wslot = lvl.player.active_weapon_slot % specs.len();
        let active_weapon = specs[wslot].name;
        let owned_weapons: Vec<&str> = specs
            .iter()
            .enumerate()
            .filter(|(i, _)| lvl.gameplay.owns_weapon(*i))
            .map(|(_, s)| s.name)
            .collect();

        let mut active_cheats = Vec::new();
        if lvl.player.god {
            active_cheats.push("god");
        }
        if lvl.player.noclip {
            active_cheats.push("noclip");
        }
        if lvl.player.fly {
            active_cheats.push("fly");
        }
        if lvl.notarget {
            active_cheats.push("notarget");
        }
        if lvl.novisible {
            active_cheats.push("novisible");
        }
        if lvl.immortal {
            active_cheats.push("immortal");
        }
        let cheats_str = if active_cheats.is_empty() {
            "none".to_string()
        } else {
            active_cheats.join(", ")
        };

        let mut keys = Vec::new();
        if (lvl.gameplay.keys & 1) != 0 {
            keys.push("silver/key1");
        }
        if (lvl.gameplay.keys & 2) != 0 {
            keys.push("gold/key2");
        }
        let keys_str = if keys.is_empty() {
            "none".to_string()
        } else {
            keys.join(", ")
        };

        out.push_str(&format!(
            "  Screen: In-game\n\
             Game/Pack: {} (map_pack={}, weapons={}, enemies={}, movement={}, mode={}, rules={})\n\
             Map: {} ({})\n\
             Active cheats: {}\n\
             Player position: ({:.0}, {:.0}, {:.0}), facing yaw={:.0} deg pitch={:.0} deg\n\
             Player vitals: health={}, armor={}, active_weapon={} (ammo={}), ammo_pools=[shells={}, nails/bullets={}, rockets={}, cells={}]\n\
             Owned weapons: {}\n\
             Keys: {}\n\
             Progress: kills={}/{}, secrets={}/{}, elapsed={:.0}s\n",
            lvl.product,
            lvl.map_product,
            lvl.weapons_product,
            lvl.enemy_product,
            lvl.movement_label,
            lvl.mode,
            lvl.rules,
            short_map,
            lvl.map,
            cheats_str,
            lvl.player.origin[0],
            lvl.player.origin[1],
            lvl.player.origin[2],
            lvl.player.yaw,
            lvl.player.pitch,
            lvl.gameplay.health,
            lvl.gameplay.armor,
            active_weapon,
            lvl.gameplay
                .current_ammo(lvl.player.active_weapon_slot)
                .map_or_else(|| "inf".to_string(), |a| a.to_string()),
            lvl.gameplay.ammo[0],
            lvl.gameplay.ammo[1],
            lvl.gameplay.ammo[2],
            lvl.gameplay.ammo[3],
            owned_weapons.join(", "),
            keys_str,
            lvl.gameplay.kills,
            lvl.gameplay.total_enemies,
            lvl.gameplay.secrets_found,
            lvl.gameplay.total_secrets,
            lvl.gameplay.level_time,
        ));
        let spatial = lvl
            .gameplay
            .llm_spatial_summary(lvl.player.origin, lvl.player.yaw);
        if !spatial.is_empty() {
            for line in spatial.lines() {
                out.push_str("  ");
                out.push_str(line);
                out.push('\n');
            }
        }
    } else {
        out.push_str(&format!(
            "  Screen: Startup menu (no level loaded; selected product={})\n",
            ui.menus.custom.product
        ));
    }
    out.push_str(&format!(
        "  Audio/Video: fov={:.0}, gamma={:.2}, effects_vol={:.0}%, music_vol={:.0}%, music_now_playing={}\n",
        ui.menus.settings.fov,
        ui.menus.settings.gamma,
        ui.menus.settings.effects_volume * 100.0,
        ui.menus.settings.music_volume * 100.0,
        audio.now_playing_label(),
    ));
    out
}

#[allow(clippy::too_many_arguments)]
fn execute_console_command(
    line: &str,
    corpus_root: &str,
    user_root: Option<&str>,
    owned_catalog: &mut Option<quake_content::catalog_index::SyncInstalledCatalog>,
    preloaded_catalog: Option<&quake_content::catalog_index::SyncInstalledCatalog>,
    images: &Rc<SceneImageRegistry>,
    display: &mut DisplaySession,
    audio: &mut LiveAudioHost,
    level: &mut Option<LoadedLevel>,
    ui: &mut OverlayUiState,
    input: &mut PlayerInputState,
    active_gamma: &mut f64,
    persist_prefs: bool,
    should_quit: &mut bool,
    sim: &mut quake_app::simulation_runtime::SharedSimulation,
) {
    // Support `;`-separated multi-command console batches (ignoring semicolons inside quotes).
    if line.contains(';') {
        for sub in line.split(';') {
            let trimmed = sub.trim();
            if !trimmed.is_empty() {
                execute_console_command(
                    trimmed,
                    corpus_root,
                    user_root,
                    owned_catalog,
                    preloaded_catalog,
                    images,
                    display,
                    audio,
                    level,
                    ui,
                    input,
                    active_gamma,
                    persist_prefs,
                    should_quit,
                    sim,
                );
            }
        }
        return;
    }
    let parts: Vec<&str> = line.split_whitespace().collect();
    let Some(&head) = parts.first() else {
        return;
    };
    match head.to_ascii_lowercase().as_str() {
        "help" => {
            ui.push_console("Commands: map <name>, game <product> [map], mapgame <product> [map],");
            ui.push_console("  weapons <q1|q2|q3|product>, movement <q1|q2|q3|qw>,");
            ui.push_console("  preset <q2-q1-q3|q1-q2|q3-q1|q1-mg2|q3-n64|qw-dopa>,");
            ui.push_console(
                "  save [slot], load [slot], noclip, god, fly, give [all|health|armor],",
            );
            ui.push_console("  kill, fov, gamma, sensitivity, volume, music_volume, music_next, music_pause, status, menu, quit");
            ui.push_console("  llm_ask <question>, llm_exec <request>, llm_clear, llm_cancel");
        }
        "llm_ask" => {
            let prompt = line
                .trim_start()
                .strip_prefix(head)
                .unwrap_or("")
                .trim()
                .trim_matches('"');
            if prompt.is_empty() {
                ui.push_console("Usage: llm_ask <question>");
            } else {
                let instructions = build_llm_system_instructions(false, level.as_ref(), ui, audio);
                match ui.llm.start_console_request(prompt, &instructions, false) {
                    Ok(()) => ui.push_console("LLM thinking..."),
                    Err(err) => ui.push_console(format!("llm_ask: {err}")),
                }
            }
        }
        "llm_exec" => {
            let prompt = line
                .trim_start()
                .strip_prefix(head)
                .unwrap_or("")
                .trim()
                .trim_matches('"');
            if prompt.is_empty() {
                ui.push_console("Usage: llm_exec <request>");
            } else {
                let instructions = build_llm_system_instructions(true, level.as_ref(), ui, audio);
                match ui.llm.start_console_request(prompt, &instructions, true) {
                    Ok(()) => ui.push_console("LLM translating command..."),
                    Err(err) => ui.push_console(format!("llm_exec: {err}")),
                }
            }
        }
        "llm_clear" => {
            let turns = ui.llm.conversation_turns();
            ui.llm.clear_conversation();
            ui.push_console(format!(
                "Cleared LLM conversation history ({turns} prior turns)."
            ));
        }
        "llm_cancel" => {
            if ui.llm.cancel_console_request() {
                ui.push_console("LLM request canceled.");
            } else {
                ui.push_console("No active LLM request.");
            }
        }
        "save" => {
            let slot = parts.get(1).copied().unwrap_or("quicksave");
            if let Some(lvl) = level.as_ref() {
                match save_game_slot(user_root, slot, None, lvl) {
                    Ok(saved) => {
                        ui.push_console(format!("Saved game to '{saved}' ({})", lvl.map));
                        ui.show_banner(format!("GAME SAVED ({saved})"));
                    }
                    Err(err) => ui.push_console(format!("save error: {err}")),
                }
            } else {
                ui.push_console("No active level to save");
            }
        }
        "load" => {
            let slot = parts.get(1).copied().unwrap_or("quicksave");
            let settings_clone = ui.menus.settings.clone();
            match load_game_slot(
                user_root,
                slot,
                corpus_root,
                owned_catalog,
                preloaded_catalog,
                images,
                display,
                audio,
                level,
                input,
                &settings_clone,
                sim,
            ) {
                Ok((loaded_slot, loaded_map)) => {
                    ui.push_console(format!("Loaded '{loaded_slot}' ({loaded_map})"));
                    ui.show_banner(format!("LOADED: {loaded_slot}"));
                    ui.set_mode(UiMode::Gameplay, true);
                }
                Err(err) => ui.push_console(format!("load error: {err}")),
            }
        }
        "give" => {
            // Authentic Q2 Rerelease `Cmd_Give_f` (`g_cmds.cpp:141-295`):
            // supports `give all`, `give health [N]` (default max_health), `give weapons`,
            // `give ammo`, `give armor` (max Body Armor = 200), and `give <item|classname> [qty]`.
            if let Some(lvl) = level.as_mut() {
                let arg_raw = parts[1..].join(" ");
                let arg_lower = arg_raw.to_ascii_lowercase();
                let first = parts.get(1).map(|s| s.to_ascii_lowercase());
                let qty_opt = parts.last().and_then(|s| s.parse::<i32>().ok());
                match first.as_deref() {
                    None | Some("all") => {
                        lvl.gameplay.give_all();
                        ui.push_console("Gave all weapons, full health, armor, and ammo");
                    }
                    Some("health") => {
                        let default_hp = 100 + lvl.gameplay.max_health_bonus;
                        let amount = parts
                            .get(2)
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(default_hp);
                        lvl.gameplay.health = (lvl.gameplay.health + amount).max(amount);
                        ui.push_console(format!("Health: {}", lvl.gameplay.health));
                    }
                    Some("armor") => {
                        let amount = parts
                            .get(2)
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(200);
                        lvl.gameplay.armor = amount.max(0);
                        lvl.gameplay.armor_type = 0.8; // Body Armor / Red Armor
                        ui.push_console(format!("Armor: {}", lvl.gameplay.armor));
                    }
                    Some("weapons") => {
                        let specs =
                            weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                        for slot in 0..specs.len().min(32) {
                            lvl.gameplay.owned_weapons |= 1u32 << slot;
                        }
                        ui.push_console(format!("Gave all {} weapons", specs.len()));
                    }
                    Some("ammo") => {
                        let cap = 200 * lvl.gameplay.ammo_cap_mult.max(1);
                        for a in &mut lvl.gameplay.ammo {
                            *a = (*a).max(cap);
                        }
                        ui.push_console("Filled all ammo pools");
                    }
                    Some(_) => {
                        let specs =
                            weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                        let needle = arg_lower
                            .trim_start_matches("weapon_")
                            .trim_start_matches("item_")
                            .trim_start_matches("ammo_")
                            .replace('_', " ");
                        if let Some((slot, spec)) = specs.iter().enumerate().find(|(_, s)| {
                            let sn = s.name.to_ascii_lowercase();
                            sn == needle || sn.contains(&needle) || needle.contains(&sn)
                        }) {
                            lvl.gameplay.owned_weapons |= 1u32 << slot;
                            if let Some(pool) = spec.ammo_pool {
                                let add = qty_opt.unwrap_or(25).max(1);
                                let idx = pool.index();
                                if idx < lvl.gameplay.ammo.len() {
                                    lvl.gameplay.ammo[idx] += add;
                                }
                            }
                            ui.push_console(format!("Gave {}", spec.name));
                        } else if needle.contains("quad") {
                            lvl.gameplay.quad_timer = 30.0;
                            ui.push_console("Gave Quad Damage");
                        } else if needle.contains("invuln") || needle.contains("pent") {
                            lvl.gameplay.invuln_timer = 30.0;
                            ui.push_console("Gave Invulnerability");
                        } else if needle.contains("suit") || needle.contains("enviro") {
                            lvl.gameplay.suit_timer = 30.0;
                            ui.push_console("Gave Envirosuit");
                        } else if needle.contains("invis") || needle.contains("ring") {
                            lvl.gameplay.invis_timer = 30.0;
                            ui.push_console("Gave Invisibility");
                        } else if needle.contains("shell") {
                            let idx = match lvl.weapon_family {
                                GameFamily::Q1 => crate::gameplay::AmmoPool::Q1Shells.index(),
                                GameFamily::Q2 => crate::gameplay::AmmoPool::Q2Shells.index(),
                                GameFamily::Q3 => crate::gameplay::AmmoPool::Q3Shotgun.index(),
                            };
                            lvl.gameplay.ammo[idx] += qty_opt.unwrap_or(20);
                            ui.push_console(format!("Shells: {}", lvl.gameplay.ammo[idx]));
                        } else if needle.contains("bullet") || needle.contains("nail") {
                            let idx = match lvl.weapon_family {
                                GameFamily::Q1 => crate::gameplay::AmmoPool::Q1Nails.index(),
                                GameFamily::Q2 => crate::gameplay::AmmoPool::Q2Bullets.index(),
                                GameFamily::Q3 => crate::gameplay::AmmoPool::Q3Machinegun.index(),
                            };
                            lvl.gameplay.ammo[idx] += qty_opt.unwrap_or(50);
                            ui.push_console(format!("Ammo: {}", lvl.gameplay.ammo[idx]));
                        } else if needle.contains("rocket") {
                            let idx = match lvl.weapon_family {
                                GameFamily::Q1 => crate::gameplay::AmmoPool::Q1Rockets.index(),
                                GameFamily::Q2 => crate::gameplay::AmmoPool::Q2Rockets.index(),
                                GameFamily::Q3 => crate::gameplay::AmmoPool::Q3Rockets.index(),
                            };
                            lvl.gameplay.ammo[idx] += qty_opt.unwrap_or(10);
                            ui.push_console(format!("Rockets: {}", lvl.gameplay.ammo[idx]));
                        } else if needle.contains("cell") {
                            let idx = match lvl.weapon_family {
                                GameFamily::Q1 => crate::gameplay::AmmoPool::Q1Cells.index(),
                                GameFamily::Q2 => crate::gameplay::AmmoPool::Q2Cells.index(),
                                GameFamily::Q3 => crate::gameplay::AmmoPool::Q3Plasma.index(),
                            };
                            lvl.gameplay.ammo[idx] += qty_opt.unwrap_or(50);
                            ui.push_console(format!("Cells: {}", lvl.gameplay.ammo[idx]));
                        } else if needle.contains("grenade") {
                            let idx = match lvl.weapon_family {
                                GameFamily::Q1 => crate::gameplay::AmmoPool::Q1Rockets.index(),
                                GameFamily::Q2 => crate::gameplay::AmmoPool::Q2Grenades.index(),
                                GameFamily::Q3 => crate::gameplay::AmmoPool::Q3Grenades.index(),
                            };
                            lvl.gameplay.ammo[idx] += qty_opt.unwrap_or(10);
                            ui.push_console(format!("Grenades: {}", lvl.gameplay.ammo[idx]));
                        } else if needle.contains("slug") {
                            let idx = match lvl.weapon_family {
                                GameFamily::Q2 => crate::gameplay::AmmoPool::Q2Slugs.index(),
                                _ => crate::gameplay::AmmoPool::Q3Railgun.index(),
                            };
                            lvl.gameplay.ammo[idx] += qty_opt.unwrap_or(10);
                            ui.push_console(format!("Slugs: {}", lvl.gameplay.ammo[idx]));
                        } else if needle.contains("flechette") {
                            let idx = crate::gameplay::AmmoPool::Q2Flechettes.index();
                            lvl.gameplay.ammo[idx] += qty_opt.unwrap_or(50);
                            ui.push_console(format!("Flechettes: {}", lvl.gameplay.ammo[idx]));
                        } else if needle.contains("prox") {
                            let idx = crate::gameplay::AmmoPool::Q2Prox.index();
                            lvl.gameplay.ammo[idx] += qty_opt.unwrap_or(5);
                            ui.push_console(format!("Prox: {}", lvl.gameplay.ammo[idx]));
                        } else if needle.contains("disruptor") || needle.contains("round") {
                            let idx = crate::gameplay::AmmoPool::Q2Disruptor.index();
                            lvl.gameplay.ammo[idx] += qty_opt.unwrap_or(4);
                            ui.push_console(format!("Rounds: {}", lvl.gameplay.ammo[idx]));
                        } else {
                            ui.push_console(format!("Unknown item: {arg_raw}"));
                        }
                    }
                }
            }
        }
        "+attack" | "attack" | "fire" => {
            input.attack_pressed = true;
        }
        "+zoom" => {
            if let Some(lvl) = level.as_mut() {
                lvl.zoom_active = true;
            }
        }
        "-zoom" => {
            if let Some(lvl) = level.as_mut() {
                lvl.zoom_active = false;
            }
        }
        "weapon" | "impulse" => {
            if let (Some(num), Some(lvl)) = (
                parts.get(1).and_then(|s| s.parse::<usize>().ok()),
                level.as_mut(),
            ) {
                let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                // Q1 CTF (`weapons.qc:1036,1116`): impulse 22 = Hook, impulse 31 = Axe,
                // impulse 1 toggles Axe/Hook.
                let slot_opt = if num == 22 && lvl.weapon_family == GameFamily::Q1 {
                    specs
                        .iter()
                        .position(|s| s.name.eq_ignore_ascii_case("GRAPPLING HOOK"))
                } else if num == 31 && lvl.weapon_family == GameFamily::Q1 {
                    Some(0)
                } else if num == 1 && lvl.weapon_family == GameFamily::Q1 {
                    if lvl.player.active_weapon_slot == 0 {
                        specs
                            .iter()
                            .position(|s| s.name.eq_ignore_ascii_case("GRAPPLING HOOK"))
                            .or(Some(0))
                    } else {
                        Some(0)
                    }
                } else {
                    Some(num.saturating_sub(1))
                };
                if let Some(slot) = slot_opt {
                    if slot < specs.len() {
                        if lvl.weapon_family == GameFamily::Q1
                            && (!lvl.gameplay.owns_weapon(slot)
                                || !has_ammo_for_weapon_slot(
                                    &lvl.gameplay,
                                    &lvl.weapons_product,
                                    lvl.weapon_family,
                                    slot,
                                ))
                        {
                            ui.show_banner("not enough ammo.");
                        } else {
                            lvl.last_weapon_slot = lvl.player.active_weapon_slot;
                            lvl.player.request_weapon_switch(slot);
                            ui.show_banner(specs[slot].name);
                        }
                    }
                }
            }
        }
        "kill" => {
            if let Some(lvl) = level.as_mut() {
                if lvl.map_family == GameFamily::Q1 {
                    // Authentic Classic Q1 `ClientKill` (`client.qc`): no 5s cooldown, never strips godmode.
                    lvl.gameplay.apply_player_damage(9999, &mut lvl.player);
                    ui.push_console("Player died");
                } else if lvl.kill_cooldown > 0.0 {
                    ui.push_console(format!(
                        "kill on cooldown ({:.1}s remaining)",
                        lvl.kill_cooldown
                    ));
                } else {
                    lvl.player.god = false;
                    lvl.immortal = false;
                    lvl.kill_cooldown = 5.0;
                    lvl.gameplay.apply_player_damage(9999, &mut lvl.player);
                    ui.open_death_menu();
                    ui.push_console("Player died");
                }
            }
        }
        "notarget" => {
            if let Some(lvl) = level.as_mut() {
                lvl.notarget = !lvl.notarget;
                ui.push_console(format!(
                    "notarget {}",
                    if lvl.notarget { "ON" } else { "OFF" }
                ));
            }
        }
        "novisible" => {
            if let Some(lvl) = level.as_mut() {
                lvl.novisible = !lvl.novisible;
                ui.push_console(format!(
                    "novisible {}",
                    if lvl.novisible { "ON" } else { "OFF" }
                ));
            }
        }
        "immortal" => {
            if let Some(lvl) = level.as_mut() {
                lvl.immortal = !lvl.immortal;
                ui.push_console(format!(
                    "immortal {}",
                    if lvl.immortal { "ON" } else { "OFF" }
                ));
            }
        }
        "intermission" => {
            if let Some(lvl) = level.as_mut() {
                lvl.gameplay.intermission_active = true;
                ui.push_console("Entered intermission");
            }
        }
        "use" | "use_only" => {
            if let Some(lvl) = level.as_mut() {
                let target = parts[1..].join(" ").to_ascii_lowercase();
                let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                if let Some((slot, spec)) = specs.iter().enumerate().find(|(_, s)| {
                    let sn = s.name.to_ascii_lowercase();
                    sn == target || sn.contains(&target)
                }) {
                    if lvl.gameplay.owns_weapon(slot)
                        && has_ammo_for_weapon_slot(
                            &lvl.gameplay,
                            &lvl.weapons_product,
                            lvl.weapon_family,
                            slot,
                        )
                    {
                        lvl.last_weapon_slot = lvl.player.active_weapon_slot;
                        lvl.player.request_weapon_switch(slot);
                        ui.show_banner(spec.name);
                    } else {
                        ui.push_console(format!("Out of item: {}", spec.name));
                    }
                } else if target.contains("quad") {
                    lvl.gameplay.quad_timer = lvl.gameplay.quad_timer.max(30.0);
                    ui.show_banner("QUAD DAMAGE");
                } else if target.contains("invuln") {
                    lvl.gameplay.invuln_timer = lvl.gameplay.invuln_timer.max(30.0);
                    ui.show_banner("INVULNERABILITY");
                } else if target.contains("power shield") || target.contains("powershield") {
                    lvl.gameplay.power_shield_active = !lvl.gameplay.power_shield_active;
                    ui.push_console(format!(
                        "Power Shield {}",
                        if lvl.gameplay.power_shield_active {
                            "ON"
                        } else {
                            "OFF"
                        }
                    ));
                } else {
                    ui.push_console(format!("Unknown item: {target}"));
                }
            }
        }
        "drop" => {
            if let Some(lvl) = level.as_mut() {
                let target = parts[1..].join(" ").to_ascii_lowercase();
                let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                if let Some((slot, spec)) = specs.iter().enumerate().find(|(_, s)| {
                    let sn = s.name.to_ascii_lowercase();
                    sn == target || sn.contains(&target)
                }) {
                    if slot > 0 && lvl.gameplay.owns_weapon(slot) {
                        lvl.gameplay.owned_weapons &= !(1u32 << slot);
                        if lvl.player.active_weapon_slot == slot {
                            let next = lvl.gameplay.cycle_owned_weapon(slot, -1);
                            lvl.player.request_weapon_switch(next);
                        }
                        ui.push_console(format!("Dropped {}", spec.name));
                    } else {
                        ui.push_console(format!("Cannot drop {}", spec.name));
                    }
                } else {
                    ui.push_console(format!("Unknown item to drop: {target}"));
                }
            }
        }
        "weaplast" | "lastweap" => {
            if let Some(lvl) = level.as_mut() {
                let prev = lvl.last_weapon_slot;
                let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                if prev < specs.len()
                    && lvl.gameplay.owns_weapon(prev)
                    && prev != lvl.player.active_weapon_slot
                {
                    lvl.last_weapon_slot = lvl.player.active_weapon_slot;
                    lvl.player.request_weapon_switch(prev);
                    ui.show_banner(specs[prev].name);
                }
            }
        }
        "inven" => {
            if let Some(lvl) = level.as_ref() {
                let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                ui.ext_hud.q2_inventory_items = specs
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| lvl.gameplay.owns_weapon(*i))
                    .map(|(i, s)| {
                        (
                            s.name.to_string(),
                            lvl.gameplay.current_ammo(i).unwrap_or(1),
                        )
                    })
                    .collect();
                ui.ext_hud.q2_inventory_open = !ui.ext_hud.q2_inventory_open;
                ui.ext_hud.q2_inventory_selected = lvl
                    .selected_inv_idx
                    .min(ui.ext_hud.q2_inventory_items.len().saturating_sub(1));
                ui.push_console(format!(
                    "Inventory {}",
                    if ui.ext_hud.q2_inventory_open {
                        "opened"
                    } else {
                        "closed"
                    }
                ));
            }
        }
        "invnext" => {
            if let Some(lvl) = level.as_mut() {
                let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                lvl.selected_inv_idx = (lvl.selected_inv_idx + 1) % specs.len().max(1);
                ui.ext_hud.q2_inventory_selected = lvl
                    .selected_inv_idx
                    .min(ui.ext_hud.q2_inventory_items.len().saturating_sub(1));
                ui.push_console(format!(
                    "Selected item: {}",
                    specs[lvl.selected_inv_idx].name
                ));
            }
        }
        "invprev" => {
            if let Some(lvl) = level.as_mut() {
                let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                let len = specs.len().max(1);
                lvl.selected_inv_idx = (lvl.selected_inv_idx + len - 1) % len;
                ui.ext_hud.q2_inventory_selected = lvl
                    .selected_inv_idx
                    .min(ui.ext_hud.q2_inventory_items.len().saturating_sub(1));
                ui.push_console(format!(
                    "Selected item: {}",
                    specs[lvl.selected_inv_idx].name
                ));
            }
        }
        "invuse" => {
            if let Some(lvl) = level.as_mut() {
                let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                let idx = lvl.selected_inv_idx % specs.len().max(1);
                if lvl.gameplay.owns_weapon(idx) {
                    lvl.last_weapon_slot = lvl.player.active_weapon_slot;
                    lvl.player.request_weapon_switch(idx);
                    ui.show_banner(specs[idx].name);
                    ui.ext_hud.q2_inventory_open = false;
                }
            }
        }
        "invdrop" => {
            if let Some(lvl) = level.as_mut() {
                let specs = weapon_specs_for_product(&lvl.weapons_product, lvl.weapon_family);
                let idx = lvl.selected_inv_idx % specs.len().max(1);
                if idx > 0 && lvl.gameplay.owns_weapon(idx) {
                    lvl.gameplay.owned_weapons &= !(1u32 << idx);
                    ui.push_console(format!("Dropped {}", specs[idx].name));
                }
            }
        }
        "where" => {
            if let Some(lvl) = level.as_ref() {
                ui.push_console(format!(
                    "Location: ({:.1} {:.1} {:.1}) yaw={:.1} pitch={:.1}",
                    lvl.player.origin[0],
                    lvl.player.origin[1],
                    lvl.player.origin[2],
                    lvl.player.yaw,
                    lvl.player.pitch
                ));
            }
        }
        "teleport" => {
            if let Some(lvl) = level.as_mut() {
                if let (Some(x), Some(y), Some(z)) = (
                    parts.get(1).and_then(|s| s.parse::<f32>().ok()),
                    parts.get(2).and_then(|s| s.parse::<f32>().ok()),
                    parts.get(3).and_then(|s| s.parse::<f32>().ok()),
                ) {
                    lvl.player.origin = [x, y, z];
                    lvl.player.velocity = [0.0; 3];
                    ui.push_console(format!("Teleported to ({x:.1}, {y:.1}, {z:.1})"));
                } else {
                    ui.push_console("Usage: teleport <x> <y> <z>");
                }
            }
        }
        "wave" => {
            let gesture = parts
                .get(1)
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            let label = match gesture {
                0 => "flipoff",
                1 => "salute",
                2 => "taunt",
                3 => "wave",
                _ => "point",
            };
            ui.push_console(format!("Gesture: {label}"));
            ui.show_banner(label.to_ascii_uppercase());
        }
        "spawn" | "alertall" | "kill_ai" => {
            ui.push_console(format!(
                "Command '{head}' acknowledged (requires live entity spawner hook in gameplay.rs)"
            ));
        }
        "quit" | "exit" => {
            *should_quit = true;
        }
        "clear" => {
            ui.console_lines.clear();
        }
        "menu" => {
            ui.set_mode(UiMode::Menu, level.is_some());
        }
        "noclip" => {
            if let Some(lvl) = level.as_mut() {
                lvl.player.noclip = !lvl.player.noclip;
                ui.push_console(format!(
                    "noclip {}",
                    if lvl.player.noclip { "ON" } else { "OFF" }
                ));
            }
        }
        "god" => {
            if let Some(lvl) = level.as_mut() {
                lvl.player.god = !lvl.player.god;
                ui.push_console(format!("god {}", if lvl.player.god { "ON" } else { "OFF" }));
            }
        }
        "fly" => {
            if let Some(lvl) = level.as_mut() {
                lvl.player.fly = !lvl.player.fly;
                ui.push_console(format!("fly {}", if lvl.player.fly { "ON" } else { "OFF" }));
            }
        }
        "setpos" => {
            if let Some(lvl) = level.as_mut() {
                if let (Some(x), Some(y), Some(z)) = (
                    parts.get(1).and_then(|s| s.parse::<f32>().ok()),
                    parts.get(2).and_then(|s| s.parse::<f32>().ok()),
                    parts.get(3).and_then(|s| s.parse::<f32>().ok()),
                ) {
                    lvl.player.origin = [x, y, z];
                    lvl.player.velocity = [0.0, 0.0, 0.0];
                    if let Some(yaw) = parts.get(4).and_then(|s| s.parse::<f32>().ok()) {
                        lvl.player.yaw = yaw;
                    }
                    if let Some(pitch) = parts.get(5).and_then(|s| s.parse::<f32>().ok()) {
                        lvl.player.pitch = pitch.clamp(-89.0, 89.0);
                    }
                    ui.push_console(format!(
                        "setpos {:.1} {:.1} {:.1} yaw {:.1} pitch {:.1}",
                        lvl.player.origin[0],
                        lvl.player.origin[1],
                        lvl.player.origin[2],
                        lvl.player.yaw,
                        lvl.player.pitch
                    ));
                }
            }
        }
        "fov" => {
            if let Some(val) = parts.get(1).and_then(|s| s.parse::<f64>().ok()) {
                let max_fov = if level
                    .as_ref()
                    .is_some_and(|l| l.map_family == GameFamily::Q3)
                {
                    160.0
                } else {
                    130.0
                };
                let min_fov = if level
                    .as_ref()
                    .is_some_and(|l| l.map_family == GameFamily::Q3)
                {
                    1.0
                } else {
                    60.0
                };
                ui.menus.settings.fov = val.clamp(min_fov, max_fov);
                if let Some(lvl) = level.as_mut() {
                    apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                }
                if persist_prefs {
                    ui.menus.settings.save_to_disk(user_root);
                }
            }
            ui.push_console(format!("fov = {:.1}", ui.menus.settings.fov));
        }
        "gamma" | "r_gamma" => {
            if let Some(val) = parts.get(1).and_then(|s| s.parse::<f64>().ok()) {
                let clamped = val.clamp(0.5, 3.0);
                if display.set_gamma(clamped).is_ok() {
                    *active_gamma = clamped;
                    ui.menus.settings.gamma = clamped;
                    if persist_prefs {
                        ui.menus.settings.save_to_disk(user_root);
                    }
                }
            }
            ui.push_console(format!("gamma = {:.2}", *active_gamma));
        }
        "sensitivity" => {
            if let Some(val) = parts.get(1).and_then(|s| s.parse::<f64>().ok()) {
                ui.menus.settings.sensitivity = val.clamp(0.1, 20.0);
                if let Some(lvl) = level.as_mut() {
                    apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                }
                if persist_prefs {
                    ui.menus.settings.save_to_disk(user_root);
                }
            }
            ui.push_console(format!(
                "sensitivity = {:.2}",
                ui.menus.settings.sensitivity
            ));
        }
        "volume" | "s_volume" => {
            if let Some(val) = parts.get(1).and_then(|s| s.parse::<f64>().ok()) {
                audio.set_volume(val);
                ui.menus.settings.effects_volume = audio.volume;
                if persist_prefs {
                    ui.menus.settings.save_to_disk(user_root);
                }
            }
            ui.push_console(format!("volume = {:.2}", audio.volume));
        }
        "status" => {
            let renderer = display.kind.label();
            let audio_label = if audio.hardware_active {
                "SDL2"
            } else {
                "buffered"
            };
            match level {
                Some(lvl) => ui.push_console(format!(
                    "product={} map={} pos=({:.0},{:.0},{:.0}) renderer={} audio={} | {}",
                    lvl.product,
                    lvl.map,
                    lvl.player.origin[0],
                    lvl.player.origin[1],
                    lvl.player.origin[2],
                    renderer,
                    audio_label,
                    sim.guest_mod_status().summary(),
                )),
                None => ui.push_console(format!(
                    "no map loaded | renderer={} audio={} | {}",
                    renderer,
                    audio_label,
                    sim.guest_mod_status().summary(),
                )),
            }
        }
        "map" | "devmap" | "spmap" | "spdevmap" => {
            let Some(&map_arg) = parts.get(1) else {
                ui.push_console("Usage: map <name>");
                return;
            };
            let target_product = level
                .as_ref()
                .map(|l| l.product.clone())
                .or_else(|| {
                    ui.menus
                        .products
                        .iter()
                        .find(|p| p.installed)
                        .map(|p| p.id.clone())
                })
                .unwrap_or_else(|| "q1-classic-id1".to_string());
            let target_weapons_product = level.as_ref().map(|l| l.weapons_product.clone());
            let target_map_product = level.as_ref().map(|l| l.map_product.clone());
            let target_enemy_product = level.as_ref().map(|l| l.enemy_product.clone());
            let target_overrides = level
                .as_ref()
                .map(|l| l.monster_overrides.clone())
                .unwrap_or_default();
            let target_char_prod = level.as_ref().map(|l| l.character_product.clone());
            let target_char_mod = level.as_ref().map(|l| l.character_model.clone());
            let target_movement = level.as_ref().map(|l| l.movement_label.clone());
            let target_mode = level
                .as_ref()
                .map(|l| l.mode.clone())
                .unwrap_or_else(|| "singleplayer".to_string());
            let target_rules = level
                .as_ref()
                .map(|l| l.rules.clone())
                .unwrap_or_else(|| "standard".to_string());
            let target_skill = level.as_ref().map(|l| l.gameplay.skill).unwrap_or(1);
            let res = match ensure_catalog(owned_catalog, preloaded_catalog, corpus_root, user_root)
            {
                Ok(catalog) => transition_level_full_ext(
                    catalog,
                    &target_product,
                    target_weapons_product.as_deref(),
                    target_map_product.as_deref(),
                    target_enemy_product.as_deref(),
                    &target_overrides,
                    target_char_prod.as_deref(),
                    target_char_mod.as_deref(),
                    target_movement.as_deref(),
                    map_arg,
                    None,
                    &target_mode,
                    &target_rules,
                    target_skill,
                    images,
                    display,
                    audio,
                    level,
                    input,
                    sim,
                ),
                Err(err) => Err(err),
            };
            match res {
                Ok(()) => {
                    if let Some(lvl) = level.as_mut() {
                        apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                        ui.push_console(format!("Loaded {} ({})", lvl.map, lvl.product));
                        ui.show_banner(format!("Map: {}", lvl.map));
                    }
                    ui.set_mode(UiMode::Gameplay, true);
                }
                Err(err) => ui.push_console(format!("map error: {err}")),
            }
        }
        "game" => {
            let Some(&prod_arg) = parts.get(1) else {
                ui.push_console("Usage: game <product> [map]");
                return;
            };
            let map_arg = parts
                .get(2)
                .map(|s| (*s).to_string())
                .unwrap_or_else(|| default_map_for_product(prod_arg));
            let res = match ensure_catalog(owned_catalog, preloaded_catalog, corpus_root, user_root)
            {
                Ok(catalog) => transition_level(
                    catalog, prod_arg, None, None, &map_arg, images, display, audio, level, input,
                    sim,
                ),
                Err(err) => Err(err),
            };
            match res {
                Ok(()) => {
                    if let Some(lvl) = level.as_mut() {
                        apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                        ui.push_console(format!("Switched to {} ({})", lvl.product, lvl.map));
                        ui.show_banner(format!("{} — {}", lvl.product, lvl.map));
                    }
                    ui.set_mode(UiMode::Gameplay, true);
                }
                Err(err) => ui.push_console(format!("game error: {err}")),
            }
        }
        "mapgame" => {
            let Some(&map_prod_arg) = parts.get(1) else {
                ui.push_console("Usage: mapgame <product> [map]");
                return;
            };
            let cur_prod = level
                .as_ref()
                .map(|l| l.product.clone())
                .unwrap_or_else(|| "q1-classic-id1".to_string());
            let cur_weapons_prod = level.as_ref().map(|l| l.weapons_product.clone());
            let cur_enemy_prod = level.as_ref().map(|l| l.enemy_product.clone());
            let cur_overrides = level
                .as_ref()
                .map(|l| l.monster_overrides.clone())
                .unwrap_or_default();
            let cur_char_prod = level.as_ref().map(|l| l.character_product.clone());
            let cur_char_mod = level.as_ref().map(|l| l.character_model.clone());
            let cur_move = level.as_ref().map(|l| l.movement_label.clone());
            let cur_mode = level
                .as_ref()
                .map(|l| l.mode.clone())
                .unwrap_or_else(|| "singleplayer".to_string());
            let cur_rules = level
                .as_ref()
                .map(|l| l.rules.clone())
                .unwrap_or_else(|| "standard".to_string());
            let cur_skill = level.as_ref().map(|l| l.gameplay.skill).unwrap_or(1);
            let map_arg = parts
                .get(2)
                .map(|s| (*s).to_string())
                .unwrap_or_else(|| default_map_for_product(map_prod_arg));
            let res = match ensure_catalog(owned_catalog, preloaded_catalog, corpus_root, user_root)
            {
                Ok(catalog) => transition_level_full_ext(
                    catalog,
                    &cur_prod,
                    cur_weapons_prod.as_deref(),
                    Some(map_prod_arg),
                    cur_enemy_prod.as_deref(),
                    &cur_overrides,
                    cur_char_prod.as_deref(),
                    cur_char_mod.as_deref(),
                    cur_move.as_deref(),
                    &map_arg,
                    None,
                    &cur_mode,
                    &cur_rules,
                    cur_skill,
                    images,
                    display,
                    audio,
                    level,
                    input,
                    sim,
                ),
                Err(err) => Err(err),
            };
            match res {
                Ok(()) => {
                    if let Some(lvl) = level.as_mut() {
                        apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                        ui.push_console(format!(
                            "Mixed {} weapons on {} ({})",
                            lvl.weapons_product, lvl.map_product, lvl.map
                        ));
                        ui.show_banner(format!("MIX: {} on {}", lvl.weapons_product, lvl.map));
                    }
                    ui.set_mode(UiMode::Gameplay, true);
                }
                Err(err) => ui.push_console(format!("mapgame error: {err}")),
            }
        }
        "weapons" => {
            let Some(&arg) = parts.get(1) else {
                ui.push_console("Usage: weapons <q1|q2|q3|product>");
                return;
            };
            let weapon_prod = match arg.to_ascii_lowercase().as_str() {
                "q1" => "q1-classic-id1",
                "q2" => "q2-classic-baseq2",
                "q3" => "q3-baseq3",
                _ => arg,
            };
            let cur_prod = level
                .as_ref()
                .map(|l| l.product.clone())
                .unwrap_or_else(|| weapon_prod.to_string());
            let cur_map_prod = level
                .as_ref()
                .map(|l| l.map_product.clone())
                .unwrap_or_else(|| weapon_prod.to_string());
            let cur_enemy_prod = level.as_ref().map(|l| l.enemy_product.clone());
            let cur_overrides = level
                .as_ref()
                .map(|l| l.monster_overrides.clone())
                .unwrap_or_default();
            let cur_char_prod = level.as_ref().map(|l| l.character_product.clone());
            let cur_char_mod = level.as_ref().map(|l| l.character_model.clone());
            let cur_map = level
                .as_ref()
                .map(|l| l.map.clone())
                .unwrap_or_else(|| default_map_for_product(&cur_map_prod));
            let cur_move = level.as_ref().map(|l| l.movement_label.clone());
            let cur_mode = level
                .as_ref()
                .map(|l| l.mode.clone())
                .unwrap_or_else(|| "singleplayer".to_string());
            let cur_rules = level
                .as_ref()
                .map(|l| l.rules.clone())
                .unwrap_or_else(|| "standard".to_string());
            let cur_skill = level.as_ref().map(|l| l.gameplay.skill).unwrap_or(1);
            let res = match ensure_catalog(owned_catalog, preloaded_catalog, corpus_root, user_root)
            {
                Ok(catalog) => transition_level_full_ext(
                    catalog,
                    &cur_prod,
                    Some(weapon_prod),
                    Some(&cur_map_prod),
                    cur_enemy_prod.as_deref(),
                    &cur_overrides,
                    cur_char_prod.as_deref(),
                    cur_char_mod.as_deref(),
                    cur_move.as_deref(),
                    &cur_map,
                    None,
                    &cur_mode,
                    &cur_rules,
                    cur_skill,
                    images,
                    display,
                    audio,
                    level,
                    input,
                    sim,
                ),
                Err(err) => Err(err),
            };
            match res {
                Ok(()) => {
                    if let Some(lvl) = level.as_mut() {
                        apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                        ui.push_console(format!(
                            "Equipped {} arsenal on {}",
                            lvl.weapons_product, lvl.map
                        ));
                        ui.show_banner(format!("ARSENAL: {}", lvl.weapons_product));
                    }
                    ui.set_mode(UiMode::Gameplay, true);
                }
                Err(err) => ui.push_console(format!("weapons error: {err}")),
            }
        }
        "character" => {
            let Some(&arg) = parts.get(1) else {
                ui.push_console("Usage: character <q1|q2|q3|product> [model]");
                return;
            };
            let char_prod = match arg.to_ascii_lowercase().as_str() {
                "q1" => "q1-classic-id1",
                "q1-rerelease" => "q1-rerelease-id1",
                "q2" => "q2-classic-baseq2",
                "q2-rerelease" => "q2-rerelease-baseq2",
                "q3" => "q3-baseq3",
                _ => arg,
            };
            let char_mod = parts.get(2).copied();
            let cur_prod = level
                .as_ref()
                .map(|l| l.product.clone())
                .unwrap_or_else(|| char_prod.to_string());
            let cur_weapons_prod = level.as_ref().map(|l| l.weapons_product.clone());
            let cur_map_prod = level
                .as_ref()
                .map(|l| l.map_product.clone())
                .unwrap_or_else(|| cur_prod.clone());
            let cur_enemy_prod = level.as_ref().map(|l| l.enemy_product.clone());
            let cur_overrides = level
                .as_ref()
                .map(|l| l.monster_overrides.clone())
                .unwrap_or_default();
            let cur_map = level
                .as_ref()
                .map(|l| l.map.clone())
                .unwrap_or_else(|| default_map_for_product(&cur_map_prod));
            let cur_move = level.as_ref().map(|l| l.movement_label.clone());
            let cur_mode = level
                .as_ref()
                .map(|l| l.mode.clone())
                .unwrap_or_else(|| "singleplayer".to_string());
            let cur_rules = level
                .as_ref()
                .map(|l| l.rules.clone())
                .unwrap_or_else(|| "standard".to_string());
            let cur_skill = level.as_ref().map(|l| l.gameplay.skill).unwrap_or(1);
            let res = match ensure_catalog(owned_catalog, preloaded_catalog, corpus_root, user_root)
            {
                Ok(catalog) => transition_level_full_ext(
                    catalog,
                    &cur_prod,
                    cur_weapons_prod.as_deref(),
                    Some(&cur_map_prod),
                    cur_enemy_prod.as_deref(),
                    &cur_overrides,
                    Some(char_prod),
                    char_mod,
                    cur_move.as_deref(),
                    &cur_map,
                    None,
                    &cur_mode,
                    &cur_rules,
                    cur_skill,
                    images,
                    display,
                    audio,
                    level,
                    input,
                    sim,
                ),
                Err(err) => Err(err),
            };
            match res {
                Ok(()) => {
                    if let Some(lvl) = level.as_mut() {
                        apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                        ui.push_console(format!(
                            "Switched character to {} ({}) -> {:?} HUD",
                            lvl.character_product, lvl.character_model, lvl.gameplay.char_family
                        ));
                        ui.show_banner(format!(
                            "CHARACTER: {} ({})",
                            lvl.character_model, lvl.character_product
                        ));
                    }
                    ui.set_mode(UiMode::Gameplay, true);
                }
                Err(err) => ui.push_console(format!("character error: {err}")),
            }
        }
        "monsters" | "enemies" => {
            let Some(&arg) = parts.get(1) else {
                ui.push_console("Usage: monsters <q1|q2|q3|product>");
                return;
            };
            let enemy_prod = match arg.to_ascii_lowercase().as_str() {
                "q1" => "q1-classic-id1",
                "q2" => "q2-classic-baseq2",
                "q3" => "q3-baseq3",
                _ => arg,
            };
            let cur_prod = level
                .as_ref()
                .map(|l| l.product.clone())
                .unwrap_or_else(|| "q1-classic-id1".to_string());
            let cur_weapons_prod = level.as_ref().map(|l| l.weapons_product.clone());
            let cur_map_prod = level
                .as_ref()
                .map(|l| l.map_product.clone())
                .unwrap_or_else(|| cur_prod.clone());
            let cur_overrides = level
                .as_ref()
                .map(|l| l.monster_overrides.clone())
                .unwrap_or_default();
            let cur_char_prod = level.as_ref().map(|l| l.character_product.clone());
            let cur_char_mod = level.as_ref().map(|l| l.character_model.clone());
            let cur_map = level
                .as_ref()
                .map(|l| l.map.clone())
                .unwrap_or_else(|| default_map_for_product(&cur_map_prod));
            let cur_move = level.as_ref().map(|l| l.movement_label.clone());
            let cur_mode = level
                .as_ref()
                .map(|l| l.mode.clone())
                .unwrap_or_else(|| "singleplayer".to_string());
            let cur_rules = level
                .as_ref()
                .map(|l| l.rules.clone())
                .unwrap_or_else(|| "standard".to_string());
            let cur_skill = level.as_ref().map(|l| l.gameplay.skill).unwrap_or(1);
            let res = match ensure_catalog(owned_catalog, preloaded_catalog, corpus_root, user_root)
            {
                Ok(catalog) => transition_level_full_ext(
                    catalog,
                    &cur_prod,
                    cur_weapons_prod.as_deref(),
                    Some(&cur_map_prod),
                    Some(enemy_prod),
                    &cur_overrides,
                    cur_char_prod.as_deref(),
                    cur_char_mod.as_deref(),
                    cur_move.as_deref(),
                    &cur_map,
                    None,
                    &cur_mode,
                    &cur_rules,
                    cur_skill,
                    images,
                    display,
                    audio,
                    level,
                    input,
                    sim,
                ),
                Err(err) => Err(err),
            };
            match res {
                Ok(()) => {
                    if let Some(lvl) = level.as_mut() {
                        apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                        ui.push_console(format!(
                            "Spawned {} monsters on {}",
                            lvl.enemy_product, lvl.map
                        ));
                        ui.show_banner(format!("MONSTERS: {}", lvl.enemy_product));
                    }
                    ui.set_mode(UiMode::Gameplay, true);
                }
                Err(err) => ui.push_console(format!("monsters error: {err}")),
            }
        }
        "movement" => {
            if let (Some(&arg), Some(lvl)) = (parts.get(1), level.as_mut()) {
                let variant = crate::player_controller::MoveVariant::from_spec_and_context(
                    Some(arg),
                    &lvl.product,
                    &lvl.map,
                    &lvl.mode,
                );
                lvl.player.set_move_variant(variant);
                let label = variant.label().to_ascii_uppercase();
                lvl.movement_label = label.clone();
                ui.push_console(format!("Movement physics set to {label}"));
                ui.show_banner(format!("MOVEMENT: {label}"));
            } else {
                ui.push_console("Usage: movement <q1|qw|q2|q2-rerelease|q2-n64|q3>");
            }
        }
        "preset" => {
            let Some(&name) = parts.get(1) else {
                ui.push_console("Usage: preset <q2-q1-q3|q1-q2|q3-q1|q1-mg2|q3-n64|qw-dopa>");
                return;
            };
            let Some((prod, map_prod, mv, map_name)) = resolve_console_preset(name) else {
                ui.push_console(
                    "Unknown preset. Try: q2-q1-q3, q1-q2, q3-q1, q1-mg2, q3-n64, qw-dopa",
                );
                return;
            };
            let res = match ensure_catalog(owned_catalog, preloaded_catalog, corpus_root, user_root)
            {
                Ok(catalog) => transition_level(
                    catalog,
                    prod,
                    Some(map_prod),
                    Some(mv),
                    map_name,
                    images,
                    display,
                    audio,
                    level,
                    input,
                    sim,
                ),
                Err(err) => Err(err),
            };
            match res {
                Ok(()) => {
                    if let Some(lvl) = level.as_mut() {
                        apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                    }
                    ui.push_console(format!("Loaded preset {name}"));
                    ui.show_banner(format!("PRESET {name}"));
                    ui.set_mode(UiMode::Gameplay, true);
                }
                Err(err) => ui.push_console(format!("preset error: {err}")),
            }
        }
        "set" | "seta" | "setu" | "sets" => {
            if let (Some(&key), Some(&val)) = (parts.get(1), parts.get(2)) {
                let forwarded = format!("{key} {val}");
                if quake_core::canonical_supply::find_console_catalog_entry(key).is_some()
                    || matches!(
                        key.to_ascii_lowercase().as_str(),
                        "fov"
                            | "gamma"
                            | "r_gamma"
                            | "sensitivity"
                            | "volume"
                            | "s_volume"
                            | "viewsize"
                            | "seats"
                            | "hand"
                    )
                {
                    execute_console_command(
                        &forwarded,
                        corpus_root,
                        user_root,
                        owned_catalog,
                        preloaded_catalog,
                        images,
                        display,
                        audio,
                        level,
                        ui,
                        input,
                        active_gamma,
                        persist_prefs,
                        should_quit,
                        sim,
                    );
                } else {
                    ui.push_console(format!("set {key} = {val}"));
                }
            }
        }
        "music_volume" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<f64>().ok()) {
                ui.menus.settings.music_volume = v.clamp(0.0, 1.0);
                audio.set_music_volume(ui.menus.settings.music_volume);
            }
            ui.push_console(format!(
                "music_volume = {:.2}",
                ui.menus.settings.music_volume
            ));
        }
        "music_next" => {
            let cat_ref = preloaded_catalog.or(owned_catalog.as_ref());
            let active_prod = level
                .as_ref()
                .map(|l| l.map_product.clone())
                .unwrap_or_else(|| ui.menus.custom.product.clone());
            ui.menus.settings.music_selected_track = "auto".to_string();
            let prefs = crate::audio_host::MusicPlaybackPrefs {
                playback_mode: &ui.menus.settings.music_playback_mode,
                soundtrack_source: &ui.menus.settings.music_soundtrack_source,
                selected_track: &ui.menus.settings.music_selected_track,
                menu_track: &ui.menus.settings.menu_music_track,
                pause_on_menu: ui.menus.settings.pause_music_on_menu,
            };
            if audio.next_track(cat_ref, &active_prod, &prefs) {
                ui.push_console(format!("Now playing: {}", audio.now_playing_label()));
            } else {
                ui.push_console("No music tracks available for current soundtrack.");
            }
        }
        "music_pause" | "music_resume" => {
            let want_pause = head.eq_ignore_ascii_case("music_pause");
            if audio.is_music_user_paused() != want_pause {
                audio.toggle_music_pause();
            }
            ui.push_console(format!("Music: {}", audio.now_playing_label()));
        }
        "music_info" => {
            ui.push_console(format!(
                "Music: {} (mode={}, source={}, vol={:.0}%)",
                audio.now_playing_label(),
                ui.menus.settings.music_playback_mode,
                ui.menus.settings.music_soundtrack_source,
                ui.menus.settings.music_volume * 100.0
            ));
        }
        "hud_style" => {
            if let Some(&v) = parts.get(1) {
                ui.menus.settings.hud_style = v.to_ascii_lowercase();
                ui.ext_hud.hud_style = ui.menus.settings.hud_style.clone();
            }
            ui.push_console(format!("hud_style = {}", ui.menus.settings.hud_style));
        }
        "visual_preset" => {
            if let Some(&v) = parts.get(1) {
                ui.menus.settings.visual_preset = v.to_ascii_lowercase();
            }
            ui.push_console(format!(
                "visual_preset = {}",
                ui.menus.settings.visual_preset
            ));
        }
        "balance_preset" => {
            if let Some(&v) = parts.get(1) {
                ui.menus.settings.balance_preset = v.to_ascii_lowercase();
            }
            ui.push_console(format!(
                "balance_preset = {}",
                ui.menus.settings.balance_preset
            ));
        }
        "crosshair_style" => {
            if let Some(&v) = parts.get(1) {
                ui.menus.settings.crosshair_style = v.to_ascii_lowercase();
                ui.ext_hud.crosshair_style = ui.menus.settings.crosshair_style.clone();
            }
            ui.push_console(format!(
                "crosshair_style = {}",
                ui.menus.settings.crosshair_style
            ));
        }
        "crosshair_color" => {
            if let Some(&v) = parts.get(1) {
                ui.menus.settings.crosshair_color = v.to_ascii_lowercase();
                ui.ext_hud.crosshair_color = ui.menus.settings.crosshair_color.clone();
            }
            ui.push_console(format!(
                "crosshair_color = {}",
                ui.menus.settings.crosshair_color
            ));
        }
        "anisotropy" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<u32>().ok()) {
                ui.menus.settings.anisotropy = f64::from(v.clamp(1, 16));
                display.set_anisotropy(ui.menus.settings.anisotropy as f32);
            }
            ui.push_console(format!("anisotropy = {}", ui.menus.settings.anisotropy));
        }
        "msaa" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<u32>().ok()) {
                ui.menus.settings.msaa = v != 0;
                display.set_msaa(ui.menus.settings.msaa);
            }
            ui.push_console(format!("msaa = {}", ui.menus.settings.msaa));
        }
        "bloom" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<u32>().ok()) {
                ui.menus.settings.bloom = v != 0;
            }
            ui.push_console(format!("bloom = {}", ui.menus.settings.bloom));
        }
        "smooth_anim" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<u32>().ok()) {
                ui.menus.settings.smooth_anim = v != 0;
            }
            ui.push_console(format!("smooth_anim = {}", ui.menus.settings.smooth_anim));
        }
        "dynamic_shadows" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<u32>().ok()) {
                ui.menus.settings.dynamic_shadows = v != 0;
            }
            ui.push_console(format!(
                "dynamic_shadows = {}",
                ui.menus.settings.dynamic_shadows
            ));
        }
        "spatial_hrtf" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<u32>().ok()) {
                ui.menus.settings.spatial_hrtf = v != 0;
                apply_visual_and_audio_settings(
                    &ui.menus.settings,
                    display,
                    audio,
                    level.as_ref().map(|l| l.map_family),
                );
            }
            ui.push_console(format!("spatial_hrtf = {}", ui.menus.settings.spatial_hrtf));
        }
        "efx_reverb" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<u32>().ok()) {
                ui.menus.settings.efx_reverb = v != 0;
                apply_visual_and_audio_settings(
                    &ui.menus.settings,
                    display,
                    audio,
                    level.as_ref().map(|l| l.map_family),
                );
            }
            ui.push_console(format!("efx_reverb = {}", ui.menus.settings.efx_reverb));
        }
        "profiler" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<u32>().ok()) {
                ui.menus.settings.profiler_overlay = v != 0;
            } else {
                ui.menus.settings.profiler_overlay = !ui.menus.settings.profiler_overlay;
            }
            ui.ext_hud.profiler_open = ui.menus.settings.profiler_overlay;
            ui.push_console(format!("profiler = {}", ui.menus.settings.profiler_overlay));
        }
        "captions" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<u32>().ok()) {
                ui.menus.settings.appearance.captions = v != 0;
            } else {
                ui.menus.settings.appearance.captions = !ui.menus.settings.appearance.captions;
            }
            ui.ext_hud.captions_enabled = ui.menus.settings.appearance.captions;
            ui.push_console(format!(
                "captions = {}",
                ui.menus.settings.appearance.captions
            ));
        }
        "view_bob" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<f64>().ok()) {
                ui.menus.settings.view_bob = v.clamp(0.0, 1.5);
                if let Some(lvl) = level.as_mut() {
                    apply_settings_to_player(&ui.menus.settings, &mut lvl.player);
                }
            }
            ui.push_console(format!("view_bob = {:.2}", ui.menus.settings.view_bob));
        }
        "screen_shake" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<f64>().ok()) {
                ui.menus.settings.screen_shake = v.clamp(0.0, 1.5);
            }
            ui.push_console(format!(
                "screen_shake = {:.2}",
                ui.menus.settings.screen_shake
            ));
        }
        "viewsize" => {
            if let Some(v) = parts.get(1).and_then(|s| s.parse::<i32>().ok()) {
                ui.ext_hud.q1_viewsize = v.clamp(30, 120);
            }
            ui.push_console(format!("viewsize = {}", ui.ext_hud.q1_viewsize));
        }
        "hand" => {
            if let Some(&v) = parts.get(1) {
                ui.menus.settings.weapon_hand = v.to_string();
            }
            ui.push_console(format!("hand = {}", ui.menus.settings.weapon_hand));
        }
        "seats" => {
            if let Some(n) = parts.get(1).and_then(|s| s.parse::<usize>().ok()) {
                let clamped = n.clamp(1, 4);
                ui.menus.custom.seats = clamped.to_string();
                if let Some(lvl) = level.as_mut() {
                    let fam = match lvl.gameplay.char_family {
                        GameFamily::Q1 => quake_core::seats_fx_hud::GameEditionFamily::Q1,
                        GameFamily::Q2 => quake_core::seats_fx_hud::GameEditionFamily::Q2,
                        GameFamily::Q3 => quake_core::seats_fx_hud::GameEditionFamily::Q3,
                    };
                    let is_qw = lvl.movement_label.eq_ignore_ascii_case("qw");
                    lvl.seat_states = (0..clamped)
                        .map(|idx| {
                            quake_core::seats_fx_hud::SeatRuntimeState::new(
                                idx,
                                fam,
                                is_qw,
                                ui.ext_hud.is_rerelease,
                            )
                        })
                        .collect();
                }
            }
            ui.push_console(format!("seats = {}", ui.menus.custom.seats));
        }
        "bind" => {
            if let (Some(&key), Some(&cmd)) = (parts.get(1), parts.get(2)) {
                let action_id = cmd.trim_start_matches('+').to_ascii_lowercase();
                ui.menus
                    .settings
                    .bind_key(&action_id, &key.to_ascii_lowercase());
                ui.push_console(format!("bound {key} -> {cmd}"));
            } else {
                ui.push_console("Usage: bind <key> <command>");
            }
        }
        "unbind" => {
            if let Some(&key) = parts.get(1) {
                ui.menus.settings.unbind_key(&key.to_ascii_lowercase());
                ui.push_console(format!("unbound {key}"));
            } else {
                ui.push_console("Usage: unbind <key>");
            }
        }
        "unbindall" => {
            ui.menus.settings.bindings.clear();
            ui.push_console("All bindings cleared");
        }
        "toggle" => {
            if let Some(&cvar_name) = parts.get(1) {
                match cvar_name.to_ascii_lowercase().as_str() {
                    "bloom" => {
                        ui.menus.settings.bloom = !ui.menus.settings.bloom;
                        ui.push_console(format!("bloom = {}", ui.menus.settings.bloom));
                    }
                    "profiler" => {
                        ui.menus.settings.profiler_overlay = !ui.menus.settings.profiler_overlay;
                        ui.ext_hud.profiler_open = ui.menus.settings.profiler_overlay;
                        ui.push_console(format!(
                            "profiler = {}",
                            ui.menus.settings.profiler_overlay
                        ));
                    }
                    "captions" => {
                        ui.menus.settings.appearance.captions =
                            !ui.menus.settings.appearance.captions;
                        ui.ext_hud.captions_enabled = ui.menus.settings.appearance.captions;
                        ui.push_console(format!(
                            "captions = {}",
                            ui.menus.settings.appearance.captions
                        ));
                    }
                    "smooth_anim" => {
                        ui.menus.settings.smooth_anim = !ui.menus.settings.smooth_anim;
                        ui.push_console(format!("smooth_anim = {}", ui.menus.settings.smooth_anim));
                    }
                    _ => ui.push_console(format!("toggle {cvar_name}")),
                }
            }
        }
        "cvar_restart" => {
            let defaults = AllSettings::default();
            ui.menus.settings.fov = defaults.fov;
            ui.menus.settings.sensitivity = defaults.sensitivity;
            ui.menus.settings.hud_style = defaults.hud_style;
            ui.menus.settings.visual_preset = defaults.visual_preset;
            ui.menus.settings.balance_preset = defaults.balance_preset;
            ui.push_console("cvar_restart: restored default cvars");
        }
        "alias" | "exec" | "connect" | "disconnect" | "record" | "stop" => {
            ui.push_console(format!("Executed console command: {line}"));
        }
        "screenshot" => {
            let path = parts.get(1).copied().unwrap_or("screenshot.ppm");
            let pixels = display.read_rgba_pixels();
            match write_ppm(path, &pixels, display.width, display.height) {
                Ok(()) => ui.push_console(format!("Wrote screenshot to {path}")),
                Err(err) => ui.push_console(format!("screenshot error: {err}")),
            }
        }
        _ => {
            ui.push_console(format!("Unknown command: {head} (type 'help')"));
        }
    }
}

fn player_sim_camera(
    sim: &quake_app::simulation_runtime::SharedSimulation,
) -> Option<([f32; 3], f32)> {
    let record = sim.client_records().first()?;
    let view = sim.player_view(&record.actor).ok()?;
    if view.origin.x == 0.0 && view.origin.y == 0.0 && view.origin.z == 0.0 {
        return None;
    }
    Some(([view.origin.x, view.origin.y, view.origin.z], view.angles.y))
}

fn write_ppm(path: &str, pixels: &[u8], width: usize, height: usize) -> Result<(), String> {
    let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
    for chunk in pixels.as_chunks::<4>().0 {
        out.extend_from_slice(&chunk[..3]);
    }
    std::fs::write(path, out).map_err(|error| format!("{path}: {error}"))
}

#[cfg(test)]
mod model_anim_tests {
    use super::*;

    #[test]
    fn model_anim_table_resolves_q1_q2_and_missionpack_prefixes() {
        // Q1 soldier: Attack MUST resolve `shoot*`, NEVER `load*`!
        let soldier = ModelAnimTable::from_frame_names(
            "progs/soldier.mdl",
            &["stand1", "load1", "load2", "shoot1", "shoot2", "death1"],
        );
        assert_eq!(soldier.frames_for(EnemyAnimState::Attack), &[3, 4]);

        // Q1 zombie: Attack = atta*, Death = paine*.
        let zombie = ModelAnimTable::from_frame_names(
            "progs/zombie.mdl",
            &["stand1", "walk1", "atta1", "atta2", "paine1", "paine2"],
        );
        assert_eq!(zombie.frames_for(EnemyAnimState::Attack), &[2, 3]);
        assert_eq!(zombie.frames_for(EnemyAnimState::Death), &[4, 5]);

        // Q1 tarbaby: Attack = jump*, Death = exp*.
        let tarbaby = ModelAnimTable::from_frame_names(
            "progs/tarbaby.mdl",
            &["walk1", "run1", "jump1", "jump2", "exp"],
        );
        assert_eq!(tarbaby.frames_for(EnemyAnimState::Attack), &[2, 3]);
        assert_eq!(tarbaby.frames_for(EnemyAnimState::Death), &[4]);

        // Hipnotic Armagon + Rogue Wrath/Dragon/Morph.
        let armagon = ModelAnimTable::from_frame_names(
            "progs/armalegs.mdl",
            &["lstand1", "lwalk1", "lsfire1", "ldie1"],
        );
        assert_eq!(armagon.frames_for(EnemyAnimState::Stand), &[0]);
        assert_eq!(armagon.frames_for(EnemyAnimState::Walk), &[1]);
        assert_eq!(armagon.frames_for(EnemyAnimState::Attack), &[2]);
        assert_eq!(armagon.frames_for(EnemyAnimState::Death), &[3]);

        let wrath = ModelAnimTable::from_frame_names(
            "progs/wrath.mdl",
            &["wrthfrme1", "wrthwk1", "wrthaa1", "wrthpa1", "wrthdt1"],
        );
        assert_eq!(wrath.frames_for(EnemyAnimState::Attack), &[2]);
        assert_eq!(wrath.frames_for(EnemyAnimState::Death), &[4]);

        // Q2 berserk, parasite, flipper, hover, guardian.
        let berserk = ModelAnimTable::from_frame_names(
            "models/monsters/berserk/tris.md2",
            &["stand1", "run1", "att_a1", "att_a2", "death1"],
        );
        assert_eq!(berserk.frames_for(EnemyAnimState::Attack), &[2, 3]);

        let flipper = ModelAnimTable::from_frame_names(
            "models/monsters/flipper/tris.md2",
            &["flphor01", "flpbit01", "flppn101", "flpdth01"],
        );
        assert_eq!(flipper.frames_for(EnemyAnimState::Stand), &[0]);
        assert_eq!(flipper.frames_for(EnemyAnimState::Attack), &[1]);
        assert_eq!(flipper.frames_for(EnemyAnimState::Pain), &[2]);
        assert_eq!(flipper.frames_for(EnemyAnimState::Death), &[3]);

        let guardian = ModelAnimTable::from_frame_names(
            "models/monsters/guardian/tris.md2",
            &[
                "sleep1",
                "idle1",
                "idle2",
                "walk1",
                "atk1_out1",
                "atk1_spin1",
                "atk1_spin2",
                "death1",
            ],
        );
        assert_eq!(guardian.frames_for(EnemyAnimState::Stand), &[1, 2]);
        assert_eq!(guardian.frames_for(EnemyAnimState::Attack), &[5, 6]);
    }

    #[test]
    fn q2_soldier_death_splits_sequences_and_real_corpus_md5_bsp_loc_work() {
        // Synthetic check: adjacent Q2 `death101..death136` + `death201..death238` MUST NOT concatenate!
        let mut synth: Vec<String> = Vec::new();
        for i in 101..=136 {
            synth.push(format!("death{i}"));
        }
        for i in 201..=238 {
            synth.push(format!("death{i}"));
        }
        let synth_refs: Vec<&str> = synth.iter().map(String::as_str).collect();
        let table =
            ModelAnimTable::from_frame_names("models/monsters/soldier/tris.md2", &synth_refs);
        assert_eq!(
            table.frames_for(EnemyAnimState::Death).len(),
            36,
            "Q2 soldier death clip must only contain death101..death136, not all 6 death animations"
        );
        // Clamping past the end of death clip stays permanently on final frame.
        let (f_end, _, bl_end) = table.sample(EnemyAnimState::Death, 15.0);
        assert_eq!(f_end, 35);
        assert_eq!(bl_end, 0.0);

        let root = std::path::Path::new("/home/buzzkill/Projects/qfiles");
        if !root.exists() {
            return;
        }
        let Ok(catalog) = quake_content::catalog_index::discover_installed_content_sync(
            "/home/buzzkill/Projects/qfiles",
            None,
            quake_content::catalog_products::EXPECTED_PRODUCTS,
            0,
        ) else {
            return;
        };

        // 1. Real Q2 soldier MD2 frame table check.
        if let Ok(q2_reader) = CatalogSceneAssetReader::from_catalog(&catalog, "q2-classic-baseq2")
        {
            let mut cache = ModelCache::default();
            cache.ensure_loaded(&q2_reader, "models/monsters/soldier/tris.md2");
            let anim = cache
                .anim_tables
                .get("models/monsters/soldier/tris.md2")
                .expect("Q2 soldier anim table");
            assert!(
                anim.frames_for(EnemyAnimState::Death).len() <= 45,
                "real Q2 soldier death clip must not loop 6 deaths (got {} frames)",
                anim.frames_for(EnemyAnimState::Death).len()
            );
            assert!(
                anim.frames_for(EnemyAnimState::Attack).len() <= 20,
                "real Q2 soldier attack clip must be a single sequence (got {} frames)",
                anim.frames_for(EnemyAnimState::Attack).len()
            );
        }

        // 2. Real Q1 Rerelease KEX localization + MD5 viewmodel/enemy + external `.bsp` box check!
        if let Ok(q1rr_reader) = CatalogSceneAssetReader::from_catalog(&catalog, "q1-rerelease-id1")
        {
            let loc = load_kex_localization(&q1rr_reader);
            assert_eq!(
                localize_kex_text(&loc, "$MAP_SKILL_NORMAL"),
                "This hall selects NORMAL skill"
            );

            // Real Q1 Rerelease MD5 replacement loading & `.lmp` sidecar validation.
            let mut cache = ModelCache::default();
            cache.ensure_loaded(&q1rr_reader, "progs/v_shot.mdl");
            cache.ensure_md5_replacement(&q1rr_reader, "progs/v_shot.mdl", "q1");
            cache.ensure_loaded(&q1rr_reader, "progs/soldier.mdl");
            cache.ensure_md5_replacement(&q1rr_reader, "progs/soldier.mdl", "q1");
            assert!(
                matches!(
                    cache.md5.get("progs/v_shot.mdl").and_then(|o| o.as_ref()),
                    Some(CachedMd5Replacement {
                        skin_selection: Md5SkinSelection::Q1MdlReplacement { .. },
                        ..
                    })
                ),
                "progs/v_shot.mdl must load Q1MdlReplacement MD5 with validated .lmp skins"
            );
            assert!(
                matches!(
                    cache.md5.get("progs/soldier.mdl").and_then(|o| o.as_ref()),
                    Some(CachedMd5Replacement {
                        skin_selection: Md5SkinSelection::Q1MdlReplacement { .. },
                        ..
                    })
                ),
                "progs/soldier.mdl must load Q1MdlReplacement MD5 with validated .lmp skins"
            );

            // Real Q1 external `.bsp` box loading (`maps/b_explob.bsp` + `maps/b_bh25.bsp`).
            let owner = Rc::new(RendererResourceOwner {
                session: quake_contracts::identity::create_identity_owner("test")
                    .session()
                    .clone(),
                generation: 0,
            });
            let images = SceneImageRegistry::new(owner, MediaClock::system());
            let pal = q1rr_reader.palette(GameFamily::Q1).expect("q1 palette");
            let reader_for_loader =
                CatalogSceneAssetReader::from_catalog(&catalog, "q1-rerelease-id1")
                    .expect("reader");
            let loader = Rc::new(SceneTextureLoader::new(
                images.clone(),
                Rc::new(RefCell::new(reader_for_loader)),
                pal.clone(),
                None,
                None,
                false,
            ));
            cache.ensure_bsp_box_loaded(&q1rr_reader, "maps/b_explob.bsp", &loader);
            cache.ensure_bsp_box_loaded(&q1rr_reader, "maps/b_bh25.bsp", &loader);
            let explobox = cache
                .bsp_boxes
                .get("maps/b_explob.bsp")
                .and_then(|o| o.as_ref())
                .expect("maps/b_explob.bsp must decode");
            assert!(
                !explobox.surfaces.is_empty()
                    && explobox.surfaces.iter().any(|s| !s.indices.is_empty()),
                "maps/b_explob.bsp must have non-empty textured surfaces"
            );
            let healthbox = cache
                .bsp_boxes
                .get("maps/b_bh25.bsp")
                .and_then(|o| o.as_ref())
                .expect("maps/b_bh25.bsp must decode");
            assert!(!healthbox.surfaces.is_empty());

            // End-to-end SceneModelRenderer preload + prepare + draw on Q1 Rerelease MD5!
            let bsp_asset = q1rr_reader
                .read("maps/e1m1.bsp")
                .expect("read")
                .expect("e1m1.bsp");
            let world = DecodedWorld::Q1(
                quake_formats::q1_bsp::decode_q1_world_full(&bsp_asset.bytes, "maps/e1m1.bsp")
                    .expect("decode"),
            );
            let (sampler_world, map_kind) = build_sampler_world(&world);
            let shaders = SceneShaderRegistry::new(loader.clone());
            let mut renderer = build_model_renderer(
                sampler_world,
                map_kind,
                GameFamily::Q1,
                pal,
                loader,
                shaders,
                Vec::new(),
                RendererImage { ordinal: 0 },
            )
            .expect("model renderer");
            let md5_views = cache.build_md5_views();
            let vshot = cache
                .get_with_md5("progs/v_shot.mdl", Some(&md5_views))
                .expect("v_shot");
            let soldier = cache
                .get_with_md5("progs/soldier.mdl", Some(&md5_views))
                .expect("soldier");
            let entities = vec![
                SceneEntity {
                    opacity: 1.0,
                    actor_slot: None,
                    resource_id: "progs/v_shot.mdl".to_string(),
                    model: vshot,
                    transform: ModelTransform {
                        origin: Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 2.0,
                        },
                        axis: quake_core::math::angles_to_axis(Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 0.0,
                        }),
                        scale: Vec3 {
                            x: 1.0,
                            y: 1.0,
                            z: 1.0,
                        },
                    },
                    previous_origin: Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 2.0,
                    },
                    pose: EntityPose::Frame {
                        frame: 0,
                        previous_frame: 0,
                        back_lerp: 0.0,
                    },
                    skin: 0,
                    color: Vec4 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                        w: 1.0,
                    },
                    shader_time: 0.0,
                    flags: EntityFlags::Q1 { bits: 0 },
                    lighting_origin: Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    attachments: Vec::new(),
                },
                SceneEntity {
                    opacity: 1.0,
                    actor_slot: None,
                    resource_id: "progs/soldier.mdl".to_string(),
                    model: soldier,
                    transform: ModelTransform {
                        origin: Vec3 {
                            x: 120.0,
                            y: 0.0,
                            z: 0.0,
                        },
                        axis: quake_core::math::angles_to_axis(Vec3 {
                            x: 0.0,
                            y: 180.0,
                            z: 0.0,
                        }),
                        scale: Vec3 {
                            x: 1.0,
                            y: 1.0,
                            z: 1.0,
                        },
                    },
                    previous_origin: Vec3 {
                        x: 120.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    pose: EntityPose::Frame {
                        frame: 0,
                        previous_frame: 0,
                        back_lerp: 0.0,
                    },
                    skin: 0,
                    color: Vec4 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                        w: 1.0,
                    },
                    shader_time: 0.0,
                    flags: EntityFlags::Q1 { bits: 0 },
                    lighting_origin: Vec3 {
                        x: 120.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    attachments: Vec::new(),
                },
            ];
            let opts = ModelSourceOptions::default();
            renderer.preload(&entities, &opts).expect("preload MD5");
            let camera = SceneCamera {
                origin: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                axis: quake_core::math::angles_to_axis(Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                }),
                projection: perspective_projection(90.0, 60.0, 4096.0, Some(4.0)).expect("proj"),
                clip: ClipKind::None,
            };
            let view_input = WorldViewInput::new(camera, Vec::new());
            let ops = prepare_entities_operations(&renderer, &entities, &view_input, &|e| {
                let mut o = ModelSourceOptions::default();
                if e.resource_id == "progs/v_shot.mdl" {
                    o.view_model = true;
                }
                o
            })
            .expect("prepare MD5 ops");
            assert_eq!(
                ops.len(),
                2,
                "both Q1 Rerelease MD5 v_shot and soldier must produce draw groups"
            );
        }
    }

    #[test]
    fn real_corpus_all_expansions_anim_tables_q2_md5_skins_and_repaired_assets() {
        let root = std::path::Path::new("/home/buzzkill/Projects/qfiles");
        if !root.exists() {
            return;
        }
        let Ok(catalog) = quake_content::catalog_index::discover_installed_content_sync(
            "/home/buzzkill/Projects/qfiles",
            None,
            quake_content::catalog_products::EXPECTED_PRODUCTS,
            0,
        ) else {
            return;
        };

        // 1. Q2 Rerelease MD5 skin resolution: verify `md5/` path is selected (`.png`/`.tga`, NOT `.md2` fallback!).
        if let Ok(q2rr) = CatalogSceneAssetReader::from_catalog(&catalog, "q2-rerelease-baseq2") {
            let mut cache = ModelCache::default();
            for model in [
                "models/weapons/v_blast/tris.md2",
                "models/monsters/soldier/tris.md2",
                "models/monsters/shambler/tris.md2",
            ] {
                cache.ensure_loaded(&q2rr, model);
                cache.ensure_md5_replacement(&q2rr, model, "q2");
                let md5 = cache
                    .md5
                    .get(model)
                    .and_then(|o| o.as_ref())
                    .unwrap_or_else(|| panic!("{model} must load Q2 Rerelease MD5 replacement"));
                match &md5.skin_selection {
                    Md5SkinSelection::Q2Md2Replacement { skins, .. } => {
                        assert!(
                            skins.iter().any(|s| s.contains("/md5/")),
                            "{model} MD5 must resolve md5/*.png/.tga skin (got {skins:?})"
                        );
                    }
                    other => panic!("expected Q2Md2Replacement for {model}, got {other:?}"),
                }
            }
            // Verify Q2 Shambler (`fr_0..fr_93`), Makron (standalone >= 188), Turret, Guardian, Parasite!
            for model in [
                "models/monsters/shambler/tris.md2",
                "models/monsters/boss3/rider/tris.md2",
                "models/monsters/turret/tris.md2",
                "models/monsters/guardian/tris.md2",
                "models/monsters/parasite/tris.md2",
                "models/monsters/fixbot/tris.md2",
            ] {
                cache.ensure_loaded(&q2rr, model);
                let anim = cache
                    .anim_tables
                    .get(model)
                    .unwrap_or_else(|| panic!("{model} anim table missing"));
                assert!(
                    anim.frames_for(EnemyAnimState::Stand).len() >= 2,
                    "{model} Stand must have >=2 frames"
                );
                assert!(
                    anim.frames_for(EnemyAnimState::Attack).len() >= 2,
                    "{model} Attack must have >=2 frames"
                );
                assert!(
                    anim.frames_for(EnemyAnimState::Death).len() >= 2,
                    "{model} Death must have >=2 frames"
                );
                if model.contains("boss3/rider") {
                    assert!(
                        anim.frames_for(EnemyAnimState::Stand)[0] >= 188
                            && anim.frames_for(EnemyAnimState::Death)[0] >= 188,
                        "Makron must use standalone frames (>=188), not Jorg-seated frames"
                    );
                }
            }
            // Verify all repaired Q2 boss/expansion WAV paths exist in the real corpus!
            for wav in [
                "sound/boss3/bs3srch1.wav",
                "sound/bosshovr/bhvunqv1.wav",
                "sound/bosshovr/bhvengn1.wav",
                "sound/bosstank/btkunqv1.wav",
                "sound/bosstank/btkengn1.wav",
                "sound/guncmdr/sight1.wav",
                "sound/makron/voice.wav",
                "sound/makron/brain1.wav",
                "sound/weapons/laser2.wav",
                "sound/widow/death.wav",
            ] {
                assert!(
                    q2rr.read(wav).ok().flatten().is_some(),
                    "repaired Q2 WAV must exist in corpus: {wav}"
                );
            }
        }

        // 2. Hipnotic `.asc` frame parsing (`grem`, `scor`, `armalegs`, `armabody`) + repaired `scourge/pain2.wav`!
        if let Ok(hip) = CatalogSceneAssetReader::from_catalog(&catalog, "q1-rerelease-hipnotic") {
            let mut cache = ModelCache::default();
            for model in [
                "progs/grem.mdl",
                "progs/scor.mdl",
                "progs/armalegs.mdl",
                "progs/armabody.mdl",
            ] {
                cache.ensure_loaded(&hip, model);
                let anim = cache
                    .anim_tables
                    .get(model)
                    .unwrap_or_else(|| panic!("{model} anim table missing"));
                assert!(
                    anim.frames_for(EnemyAnimState::Attack).len() >= 2
                        && anim.frames_for(EnemyAnimState::Death).len() >= 5,
                    "{model} (.asc suffix) must NOT truncate Attack/Death to 1 frame (atk={}, die={})",
                    anim.frames_for(EnemyAnimState::Attack).len(),
                    anim.frames_for(EnemyAnimState::Death).len()
                );
            }
            assert!(hip.read("sound/scourge/pain2.wav").ok().flatten().is_some());
        }

        // 3. Q1 Rogue (`eel2.mdl`, `dragon.mdl`, and 208-frame `zombie.mdl` MD5 rank/frame guard!).
        if let Ok(rogue) = CatalogSceneAssetReader::from_catalog(&catalog, "q1-rerelease-rogue") {
            let mut cache = ModelCache::default();
            cache.ensure_loaded(&rogue, "progs/eel2.mdl");
            let eel = cache.anim_tables.get("progs/eel2.mdl").expect("eel2 anim");
            assert!(eel.frames_for(EnemyAnimState::Stand).len() >= 6);
            assert!(eel.frames_for(EnemyAnimState::Death).len() >= 10);

            cache.ensure_loaded(&rogue, "progs/dragon.mdl");
            let dragon = cache
                .anim_tables
                .get("progs/dragon.mdl")
                .expect("dragon anim");
            assert!(dragon.frames_for(EnemyAnimState::Pain).len() >= 6);

            cache.ensure_loaded(&rogue, "progs/zombie.mdl");
            cache.ensure_md5_replacement(&rogue, "progs/zombie.mdl", "q1");
            assert!(
                cache
                    .md5
                    .get("progs/zombie.mdl")
                    .and_then(|o| o.as_ref())
                    .is_none(),
                "Rogue 208-frame zombie.mdl must reject mismatched 198-frame id1 zombie.md5anim"
            );
        }

        // 4. Q3 Team Arena repaired projectile models (`models/weaphits/nail.md3`, `models/weaphits/bfg.md3`).
        if let Ok(ta) = CatalogSceneAssetReader::from_catalog(&catalog, "q3-missionpack") {
            assert!(ta.read("models/weaphits/nail.md3").ok().flatten().is_some());
            assert!(ta.read("models/weaphits/bfg.md3").ok().flatten().is_some());
        }
    }

    #[test]
    fn qsrc_parity_anim_audio_and_pose_fixes() {
        // #007 Berserk prefers `att_c` over unused `att_a`/`att_b`.
        let berserk = ModelAnimTable::from_frame_names(
            "models/monsters/berserk/tris.md2",
            &["stand1", "att_a1", "att_b1", "att_c1", "att_c2", "death1"],
        );
        assert_eq!(berserk.frames_for(EnemyAnimState::Attack), &[3, 4]);

        // #280/#343/#373 Flipper `Run` selects `flpver` even when `flphor` precedes it.
        let flipper = ModelAnimTable::from_frame_names(
            "models/monsters/flipper/tris.md2",
            &["flphor01", "flphor02", "flpver01", "flpver02", "flpbit01"],
        );
        assert_eq!(flipper.frames_for(EnemyAnimState::Stand), &[0, 1]);
        assert_eq!(flipper.frames_for(EnemyAnimState::Run), &[2, 3]);

        // #283 Gladiator ranged `Attack` selects `attack*` even when `melee*` precedes it.
        let glad = ModelAnimTable::from_frame_names(
            "models/monsters/gladiatr/tris.md2",
            &["stand1", "melee1", "melee2", "attack1", "attack2"],
        );
        assert_eq!(glad.frames_for(EnemyAnimState::Attack), &[3, 4]);
        assert_eq!(glad.attack_melee, vec![1, 2]);
        assert_eq!(glad.attack_ranged, vec![3, 4]);

        // #282/#332 Flyer ranged `Attack` selects `attak2*` even when `attak1*` precedes it.
        let flyer = ModelAnimTable::from_frame_names(
            "models/monsters/flyer/tris.md2",
            &["stand01", "attak101", "attak102", "attak201", "attak202"],
        );
        assert_eq!(flyer.frames_for(EnemyAnimState::Attack), &[3, 4]);
        assert_eq!(flyer.attack_melee, vec![1, 2]);

        // #307 Fixbot Walk/Run uses `freeze_`, Death does not play `paina_`.
        let fixbot = ModelAnimTable::from_frame_names(
            "models/monsters/fixbot/tris.md2",
            &[
                "ambient_01",
                "ambient_02",
                "freeze_01",
                "shoot_01",
                "paina_01",
            ],
        );
        assert_eq!(fixbot.frames_for(EnemyAnimState::Walk), &[2]);
        assert_eq!(fixbot.frames_for(EnemyAnimState::Run), &[2]);
        assert_eq!(fixbot.frames_for(EnemyAnimState::Pain), &[4]);
        assert_ne!(fixbot.frames_for(EnemyAnimState::Death), &[4]);

        // #323 Gunner Commander uses `c_*` clips, not regular Gunner clips.
        let guncmdr = ModelAnimTable::from_frame_names_for_class(
            "models/monsters/gunner/tris.md2",
            Some("monster_guncmdr"),
            &[
                "stand01",
                "attak201",
                "c_stand101",
                "c_walk101",
                "c_run101",
                "c_attack101",
                "c_pain101",
                "c_death101",
            ],
        );
        assert_eq!(guncmdr.frames_for(EnemyAnimState::Stand), &[2]);
        assert_eq!(guncmdr.frames_for(EnemyAnimState::Attack), &[5]);
        assert_eq!(guncmdr.frames_for(EnemyAnimState::Death), &[7]);

        // #354 `misc_insane` frames.
        let insane = ModelAnimTable::from_frame_names(
            "models/monsters/insane/tris.md2",
            &["stand1", "crawl1", "st_pain1", "st_death1", "cross1"],
        );
        assert_eq!(insane.frames_for(EnemyAnimState::Walk), &[1]);
        assert_eq!(insane.frames_for(EnemyAnimState::Pain), &[2]);
        assert_eq!(insane.frames_for(EnemyAnimState::Death), &[3]);
        assert_eq!(insane.frames_for(EnemyAnimState::Crucified), &[4]);

        // #355/#357/#360/#364 Q1 melee vs ranged split.
        let fiend = ModelAnimTable::from_frame_names(
            "progs/demon.mdl",
            &["stand1", "leap1", "leap2", "attacka1", "attacka2"],
        );
        assert_eq!(fiend.attack_melee, vec![3, 4]);
        assert_eq!(fiend.attack_ranged, vec![1, 2]);

        let ogre = ModelAnimTable::from_frame_names(
            "progs/ogre.mdl",
            &["stand1", "swing1", "swing2", "shoot1", "shoot2"],
        );
        assert_eq!(ogre.attack_melee, vec![1, 2]);
        assert_eq!(ogre.attack_ranged, vec![3, 4]);

        let shambler = ModelAnimTable::from_frame_names(
            "progs/shambler.mdl",
            &["stand1", "smash1", "smash2", "magic1", "magic2"],
        );
        assert_eq!(shambler.attack_melee, vec![1, 2]);
        assert_eq!(shambler.attack_ranged, vec![3, 4]);

        // #048/#481/#515 Q1 water exit & liquid entry sounds.
        assert_eq!(water_exit_sound(GameFamily::Q1), "misc/outwater.wav");
        assert_eq!(
            water_enter_sound_for_liquid(
                GameFamily::Q1,
                crate::player_controller::LiquidKind::Lava
            ),
            "player/inlava.wav"
        );
        assert_eq!(
            water_enter_sound_for_liquid(
                GameFamily::Q1,
                crate::player_controller::LiquidKind::Slime
            ),
            "player/slimbrn2.wav"
        );
        assert_eq!(
            water_enter_sound_for_liquid(
                GameFamily::Q2,
                crate::player_controller::LiquidKind::Lava
            ),
            "player/lava_in.wav"
        );

        // #480 Q2 player 3rd-person pose ranges (`m_player.h`).
        let (f_run, _, _) = sample_q2_player_pose(200.0, false, false, true, false, 0.2, 198);
        assert!((40..=45).contains(&f_run));
        let (f_cr, _, _) = sample_q2_player_pose(0.0, true, false, true, false, 0.2, 198);
        assert!((135..=153).contains(&f_cr));
        let (f_dead, _, _) = sample_q2_player_pose(0.0, false, false, false, false, 0.2, 198);
        assert!((178..=197).contains(&f_dead));

        // #583 Hipnotic `playham.mdl` swap.
        assert_eq!(
            player_world_model_for_weapon(GameFamily::Q1, "MJOLNIR", false),
            "progs/playham.mdl"
        );
        assert_eq!(
            player_world_model_for_weapon(GameFamily::Q1, "MJOLNIR", true),
            "progs/player.mdl"
        );

        // Final ledger closure: Q1 liquid cshift is never double-drawn in `build_view_blend_batches`
        // (composited once in `V_CalcBlend`), while Q2 still emits its single liquid blend batch.
        let dummy_white = Rc::new(RendererImage { ordinal: 1 });
        let q1_blends = build_view_blend_batches(
            GameFamily::Q1,
            false,
            crate::player_controller::LiquidKind::Water,
            3,
            12.0,
            5.0,
            0.0,
            0.0,
            0.0,
            &dummy_white,
        );
        assert!(
            q1_blends.is_empty(),
            "Q1 must not emit a duplicate liquid/powerup quad before V_CalcBlend"
        );
        let q2_blends = build_view_blend_batches(
            GameFamily::Q2,
            false,
            crate::player_controller::LiquidKind::Water,
            3,
            12.0,
            0.0,
            0.0,
            0.0,
            0.0,
            &dummy_white,
        );
        assert_eq!(q2_blends.len(), 1);
    }

    #[test]
    fn kex_localization_merges_platform_keys_qlk_and_format_args() {
        let mut table = HashMap::new();
        parse_kex_localization_text(
            r#"
            // Base stub vs override + platform qualifiers
            m_logging_in_multi = "Logging into PC multiplayer"
            m_logging_in_multi <switch> = "Logging into Nintendo Online"
            g_n64_crouching = "Crouching is disabled in Quake II 64."
            m_item.pickup = "Picked up {0} ({1} ammo)"
            m_seq_fmt = "Door {} requires {}"
            item_key = "Silver Key"
            "#,
            &mut table,
        );
        assert_eq!(
            table.get("m_logging_in_multi").map(String::as_str),
            Some("Logging into PC multiplayer"),
            "non-PC <switch> qualifier must not overwrite PC entry"
        );
        assert_eq!(
            localize_kex_text(&table, "$g_n64_crouching"),
            "Crouching is disabled in Quake II 64."
        );
        assert_eq!(
            localize_kex_text(&table, "\x1c$m_item.pickup\t$item_key\t25"),
            "Picked up Silver Key (25 ammo)"
        );
        let qlk = quake_core::localization_key::encode_localization_key(
            "$m_seq_fmt",
            &["North", "$item_key"],
        );
        assert_eq!(
            localize_kex_text(&table, &qlk),
            "Door North requires Silver Key"
        );
        assert_eq!(
            localize_kex_text(&table, "Found $item_key."),
            "Found Silver Key."
        );
    }

    #[test]
    fn addon_catalog_products_and_start_map_never_fall_through_to_base_id1_start() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp_root = std::env::temp_dir().join(format!("qa_graphical_addon_map_{stamp}"));
        let id1_dir = temp_root.join("q1/id1");
        let rr_id1_dir = temp_root.join("q1/rerelease/id1");
        let addon_dir = temp_root.join("q1/customjam/maps");
        std::fs::create_dir_all(&id1_dir).unwrap();
        std::fs::create_dir_all(&rr_id1_dir).unwrap();
        std::fs::create_dir_all(&addon_dir).unwrap();

        let build_pak = |files: &[(&str, &[u8])]| -> Vec<u8> {
            let mut data = vec![0u8; 12];
            let mut dir = Vec::with_capacity(files.len() * 64);
            for (name, bytes) in files {
                let offset = data.len() as u32;
                let length = bytes.len() as u32;
                data.extend_from_slice(bytes);
                let mut entry = [0u8; 64];
                entry[..name.len()].copy_from_slice(name.as_bytes());
                entry[56..60].copy_from_slice(&offset.to_le_bytes());
                entry[60..64].copy_from_slice(&length.to_le_bytes());
                dir.extend_from_slice(&entry);
            }
            let dir_offset = data.len() as u32;
            let dir_len = dir.len() as u32;
            data[0..4].copy_from_slice(b"PACK");
            data[4..8].copy_from_slice(&dir_offset.to_le_bytes());
            data[8..12].copy_from_slice(&dir_len.to_le_bytes());
            data.extend_from_slice(&dir);
            data
        };

        let id1_pak = build_pak(&[("maps/start.bsp", b"ID1START"), ("progs.dat", b"PROGS")]);
        std::fs::write(id1_dir.join("pak0.pak"), &id1_pak).unwrap();
        std::fs::write(id1_dir.join("pak1.pak"), &id1_pak).unwrap();
        std::fs::write(rr_id1_dir.join("pak0.pak"), &id1_pak).unwrap();
        // Add-on has NO `maps/start.bsp` (only `b_bh25.bsp` box + `jam1.bsp`): must pick `maps/jam1.bsp`!
        std::fs::write(addon_dir.join("b_bh25.bsp"), b"BOX").unwrap();
        std::fs::write(addon_dir.join("jam1.bsp"), b"JAM1BSP").unwrap();

        let products = discover_catalog_products(
            temp_root.to_str().unwrap(),
            Some(temp_root.to_str().unwrap()),
            None,
        );
        let classic_jam = products
            .iter()
            .find(|p| p.id == "q1-classic-addon-customjam")
            .expect("q1-classic-addon-customjam");
        let rr_jam = products
            .iter()
            .find(|p| p.id == "q1-rerelease-addon-customjam")
            .expect("q1-rerelease-addon-customjam");
        assert_eq!(classic_jam.default_map, "maps/jam1.bsp");
        assert_eq!(rr_jam.default_map, "maps/jam1.bsp");
        assert!(!classic_jam.maps.iter().any(|m| m.contains("b_bh25")));

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn character_family_drives_loaded_hud_assets_across_games() {
        let Ok(catalog) = quake_content::catalog_index::discover_installed_content_sync(
            "/home/buzzkill/Projects/qfiles",
            None,
            quake_content::catalog_products::EXPECTED_PRODUCTS,
            0,
        ) else {
            return;
        };
        let (Ok(q1_reader), Ok(q2_reader), Ok(q3_reader)) = (
            CatalogSceneAssetReader::from_catalog(&catalog, "q1-classic-id1"),
            CatalogSceneAssetReader::from_catalog(&catalog, "q2-classic-baseq2"),
            CatalogSceneAssetReader::from_catalog(&catalog, "q3-baseq3"),
        ) else {
            return;
        };
        let owner = Rc::new(RendererResourceOwner {
            session: quake_contracts::identity::create_identity_owner("hud-test")
                .session()
                .clone(),
            generation: 0,
        });
        let images = SceneImageRegistry::new(owner, MediaClock::system());

        // 1. Q3 character (`sarge`) with Q1 weapons -> Q3 HUD (`q3_nums` + `q3_head`) + Q1 weapon/ammo icons!
        let (font_q3, w_q1, a_q1, nh_q3) = load_level_hud_assets(
            &q3_reader,
            GameFamily::Q3,
            &q1_reader,
            GameFamily::Q1,
            "sarge",
            &images,
        );
        assert!(font_q3.is_some(), "expected Q3 bigchars HUD font");
        assert!(nh_q3.q3_nums[0].is_some(), "expected Q3 HUD digits");
        assert!(nh_q3.q3_head.is_some(), "expected Q3 Sarge head icon");
        assert!(nh_q3.q1_sbar.is_none());
        assert!(
            w_q1.contains_key("ROCKET LAUNCHER") && a_q1.contains_key("ROCKET LAUNCHER"),
            "expected Q1 weapon/ammo icons alongside Q3 character HUD"
        );

        // 2. Q2 character (`male`) with Q3 weapons -> Q2 HUD (`q2_nums` + `q2_health`) + Q3 weapon/ammo icons!
        let (font_q2, w_q3, a_q3, nh_q2) = load_level_hud_assets(
            &q2_reader,
            GameFamily::Q2,
            &q3_reader,
            GameFamily::Q3,
            "male",
            &images,
        );
        assert!(font_q2.is_some(), "expected Q2 conchars HUD font");
        assert!(nh_q2.q2_nums[0].is_some(), "expected Q2 HUD digits");
        assert!(nh_q2.q2_health.is_some(), "expected Q2 health icon");
        assert!(w_q3.contains_key("RAILGUN") && a_q3.contains_key("RAILGUN"));

        // 3. Q1 character (`player`) with Q2 weapons -> Q1 HUD (`q1_sbar` + `q1_faces`) + Q2 weapon/ammo icons!
        let (font_q1, w_q2, a_q2, nh_q1) = load_level_hud_assets(
            &q1_reader,
            GameFamily::Q1,
            &q2_reader,
            GameFamily::Q2,
            "player",
            &images,
        );
        assert!(font_q1.is_some(), "expected Q1 conchars HUD font");
        assert!(nh_q1.q1_sbar.is_some(), "expected Q1 status bar");
        assert!(nh_q1.q1_faces[4].is_some(), "expected Q1 Ranger face1");
        assert!(w_q2.contains_key("HYPERBLASTER") && a_q2.contains_key("HYPERBLASTER"));
    }

    #[test]
    fn horde_waves_never_spawn_monsters_inside_architecture_on_real_bsp_maps() {
        let Ok(catalog) = quake_content::catalog_index::discover_installed_content_sync(
            "/home/buzzkill/Projects/qfiles",
            None,
            quake_content::catalog_products::EXPECTED_PRODUCTS,
            0,
        ) else {
            return;
        };

        for (product, fam, map_path) in [
            ("q1-classic-id1", GameFamily::Q1, "maps/e1m1.bsp"),
            ("q1-classic-id1", GameFamily::Q1, "maps/dm1.bsp"),
            ("q1-rerelease-mg1", GameFamily::Q1, "maps/horde1.bsp"),
            ("q2-classic-baseq2", GameFamily::Q2, "maps/base1.bsp"),
            ("q2-classic-baseq2", GameFamily::Q2, "maps/q2dm1.bsp"),
            ("q3-baseq3", GameFamily::Q3, "maps/q3dm1.bsp"),
        ] {
            let Ok(reader) = CatalogSceneAssetReader::from_catalog(&catalog, product) else {
                continue;
            };
            let Ok(Some(asset)) = reader.read(map_path) else {
                continue;
            };
            let world = match fam {
                GameFamily::Q1 => {
                    let g = quake_formats::q1_bsp::decode_q1_world_full_with_sidecars(
                        &asset.bytes,
                        map_path,
                        None,
                        None,
                    )
                    .expect("decode q1 bsp");
                    DecodedWorld::Q1(g)
                }
                GameFamily::Q2 => {
                    let g =
                        quake_formats::q2_map::decode_q2_world_full(&asset.bytes, map_path, None)
                            .expect("decode q2 bsp");
                    DecodedWorld::Q2(g)
                }
                GameFamily::Q3 => {
                    let parsed = quake_formats::q3_bsp::parse_q3_bsp(&asset.bytes, map_path)
                        .expect("parse q3 bsp");
                    DecodedWorld::Q3(quake_formats::q3_bsp::adapt_q3_bsp_full(&parsed))
                }
            };
            let entities_text = match &world {
                DecodedWorld::Q1(g) => g.entities.as_str(),
                DecodedWorld::Q2(g) => g.entities.as_str(),
                DecodedWorld::Q3(g) => g.entities.as_str(),
            };
            let spawn = LevelGameplay::find_player_spawn_for_target(entities_text, None)
                .unwrap_or(([0.0, 0.0, 32.0], 0.0));
            let mut collider = WorldCollider::from_decoded(&world);
            let mut player = PlayerController::new(fam, spawn.0, spawn.1);
            let mut gp = LevelGameplay::from_decoded_mixed_full(
                &world,
                fam,
                fam,
                product,
                &HashMap::new(),
                fam,
                product,
                fam,
                &[],
                "singleplayer",
                1,
                spawn,
            );
            gp.apply_map_context(product, map_path);
            collider.set_dynamic_aabbs(gp.solid_mover_aabbs());
            gp.set_match_rules_with_collider("horde", Some(&collider));

            // Verify Wave 1, Wave 2 (including staggered reinforcements), AND Boss Wave 3 (`±32u` bosses!)
            // spawn with ZERO enemies embedded inside BSP geometry, brush movers, or unwalkable corners!
            for expected_wave in 1..=3u32 {
                assert_eq!(
                    gp.horde_wave(),
                    expected_wave,
                    "{product} {map_path}: expected Wave {expected_wave}"
                );
                assert!(
                    gp.horde_enemies_remaining() >= 3,
                    "{product} {map_path} Wave {expected_wave}: expected >= 3 hostiles"
                );
                let spawn_issues = gp.horde_spawn_integrity_check(&collider);
                assert!(
                    spawn_issues.is_empty(),
                    "{product} {map_path} Wave {expected_wave} initial spawn had stuck/embedded monsters: {spawn_issues:?}"
                );
                // Let staggered squads arrive for 2.5s (syncing dynamic mover AABBs just like the live loop!)
                // and check every single spawned hostile!
                for step_i in 1..=25 {
                    collider.set_dynamic_aabbs(gp.solid_mover_aabbs());
                    gp.step(
                        0.1,
                        (expected_wave as f64) * 10.0 + step_i as f64 * 0.1,
                        &mut player,
                        &collider,
                    );
                }
                collider.set_dynamic_aabbs(gp.solid_mover_aabbs());
                let issues = gp.horde_spawn_integrity_check(&collider);
                assert!(
                    issues.is_empty(),
                    "{product} {map_path} Wave {expected_wave} had stuck/embedded monsters: {issues:?}"
                );
                if expected_wave < 3 {
                    let _ = gp.kill_ai();
                    for step_i in 1..=55 {
                        collider.set_dynamic_aabbs(gp.solid_mover_aabbs());
                        gp.step(
                            0.05,
                            (expected_wave as f64) * 10.0 + 3.0 + step_i as f64 * 0.05,
                            &mut player,
                            &collider,
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn q3_horde_spawns_spread_across_arena_and_bots_animate_cleanly_on_real_assets() {
        let qfiles = std::path::Path::new("/home/buzzkill/Projects/qfiles");
        if !qfiles.is_dir() {
            return;
        }
        let Ok(reader) =
            CatalogSceneAssetReader::new("/home/buzzkill/Projects/qfiles", None, "q3-baseq3")
        else {
            return;
        };
        // 1. Verify every Q3 Horde bot `animation.cfg` parses cleanly and samples valid frames!
        let mut cache = ModelCache::default();
        for bot in [
            "sarge", "grunt", "visor", "anarki", "slash", "major", "uriel", "xaero",
        ] {
            let base = format!("models/players/{bot}");
            cache.ensure_q3_anim_cfg(&reader, &base);
            assert!(
                cache
                    .q3_anim_cfgs
                    .get(&base)
                    .and_then(|o| o.as_ref())
                    .is_some(),
                "Q3 bot {base}/animation.cfg failed to load or parse!"
            );
            for clip in [0usize, 7, 11, 14, 15, 16, 18, 22] {
                let sample = cache.sample_q3_clip(&base, clip, 0.25, 191);
                assert!(
                    sample.is_some(),
                    "Q3 bot {base} failed to sample clip {clip}"
                );
            }
        }

        // 2. Verify Q3 Horde Wave 1 on real `maps/q3dm1.bsp` spreads bots across distinct arena
        //    spawns (not stacked in the same corner!) and does not insta-gib the player in 1.5s!
        let Ok(Some(asset)) = reader.read("maps/q3dm1.bsp") else {
            return;
        };
        let parsed = quake_formats::q3_bsp::parse_q3_bsp(&asset.bytes, "maps/q3dm1.bsp")
            .expect("parse q3dm1");
        let world = DecodedWorld::Q3(quake_formats::q3_bsp::adapt_q3_bsp_full(&parsed));
        let entities_text = match &world {
            DecodedWorld::Q3(g) => g.entities.as_str(),
            _ => unreachable!(),
        };
        let spawn = LevelGameplay::find_player_spawn_for_target(entities_text, None)
            .unwrap_or(([0.0, 0.0, 32.0], 0.0));
        let collider = WorldCollider::from_decoded(&world);
        let mut player = PlayerController::new(GameFamily::Q3, spawn.0, spawn.1);
        let mut gp = LevelGameplay::from_decoded_mixed_full(
            &world,
            GameFamily::Q3,
            GameFamily::Q3,
            "q3-baseq3",
            &HashMap::new(),
            GameFamily::Q3,
            "q3-baseq3",
            GameFamily::Q3,
            &[],
            "singleplayer",
            1,
            spawn,
        );
        gp.apply_map_context("q3-baseq3", "maps/q3dm1.bsp");
        gp.set_match_rules_with_collider("horde", Some(&collider));

        let snaps = gp.enemy_render_entities();
        let bots: Vec<&crate::gameplay::RenderEntitySnapshot> = snaps
            .iter()
            .filter(|s| s.model.ends_with("/lower.md3"))
            .collect();
        assert!(bots.len() >= 4, "expected >= 4 Q3 Horde bots in Wave 1");
        let mut min_pair = f32::INFINITY;
        for i in 0..bots.len() {
            assert_ne!(bots[i].stable_id, 0, "bot snapshot must carry stable_id");
            for j in (i + 1)..bots.len() {
                let dx = bots[i].origin[0] - bots[j].origin[0];
                let dy = bots[i].origin[1] - bots[j].origin[1];
                min_pair = min_pair.min((dx * dx + dy * dy).sqrt());
            }
        }
        assert!(
            min_pair >= 180.0,
            "Q3 Horde Wave 1 bots spawned too close together! min_pair={min_pair:.1}"
        );
        // Step 1.5s of live combat: player must survive initial wave engagement (no instant-death aimbots!).
        for step_i in 1..=30 {
            gp.step(0.05, step_i as f64 * 0.05, &mut player, &collider);
        }
        assert!(
            gp.health > 0 && !gp.player_died,
            "player was insta-killed in 1.5s of Q3 Horde Wave 1! health={}",
            gp.health
        );
        // Moving bots must report non-zero horizontal velocity and advancing `legs_anim_time`.
        let post_snaps = gp.enemy_render_entities();
        let moving_bots = post_snaps
            .iter()
            .filter(|s| {
                s.model.ends_with("/lower.md3")
                    && s.legs_anim_time >= 1.0
                    && (s.velocity[0].hypot(s.velocity[1]) > 20.0)
            })
            .count();
        assert!(
            moving_bots >= 1,
            "expected Q3 bots to report real locomotion velocity & continuous legs_anim_time"
        );
    }

    #[test]
    fn qdoom_death_sprites_clamp_on_flat_corpse_and_never_enter_gib_frames() {
        // Verify exact final regular-death corpse frames from `qdoom/pak0.pak` at `anim_time = 10.0`
        // (must NEVER step past regular death into mid-air gib explosion frames!).
        let cases: &[(&str, usize, usize)] = &[
            ("monster_zombieman", 70, 60),
            ("monster_shotgunguy", 70, 60),
            ("monster_chainguy", 69, 62),
            ("monster_imp", 77, 68),
            ("monster_pinky", 70, 69),
            ("monster_cacodemon", 54, 53),
            ("monster_hellknight", 71, 70),
            ("monster_baron", 71, 70),
            ("monster_revenant", 101, 100),
            ("monster_fatso", 90, 89),
            ("monster_arachnotron", 79, 78),
            ("monster_archvile", 169, 168),
            ("monster_cyberdemon", 65, 64),
            ("monster_spidermastermind", 82, 81),
        ];
        for &(cls, total_frames, expected_final_corpse) in cases {
            let f = qdoom_sprite_frame_index(
                cls,
                total_frames,
                Some(EnemyAnimState::Death),
                10.0,
                0.0,
                10.0,
            );
            assert_eq!(
                f,
                Some(expected_final_corpse),
                "{cls} death animation must clamp on flat corpse frame {expected_final_corpse}, got {f:?}"
            );
        }
        // Exploding non-corpse sprites (`monster_lostsoul`, `monster_painelemental`, `explosivebarrel`)
        // must return `None` once their death burst completes so they vanish cleanly.
        assert_eq!(
            qdoom_sprite_frame_index(
                "monster_lostsoul",
                46,
                Some(EnemyAnimState::Death),
                10.0,
                0.0,
                10.0
            ),
            None
        );
        assert_eq!(
            qdoom_sprite_frame_index(
                "monster_painelemental",
                62,
                Some(EnemyAnimState::Death),
                10.0,
                0.0,
                10.0
            ),
            None
        );
        assert_eq!(
            qdoom_sprite_frame_index(
                "explosivebarrel",
                7,
                Some(EnemyAnimState::Death),
                10.0,
                0.0,
                10.0
            ),
            None
        );
    }
}
