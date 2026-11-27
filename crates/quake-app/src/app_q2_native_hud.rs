// NEEDS-LIB-REGISTRATION: pub mod app_q2_native_hud; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 native HUD media and draw commands.
//! Port of `src/app/bootstrap/q2-native-hud.ts` (`ApplicationQ2NativeHud`,
//! `NativeQ2HudRendering`): mounted Q2 pictures and conchars rendered
//! through the normal seat-clipped `UiDrawCommand` renderer. This
//! module owns the content/revision gate, the loaded-picture caches,
//! the prepared operation snapshot, and the `commands` command list;
//! layout operations stay in `crate::q2_hud_stat` and provider
//! mounts, texture upload, and warn delivery stay behind the
//! [`Q2NativeHudAssets`] seam.
//!
//! Divergences: the TS rerelease table (`NativeQ2HudTable`) is
//! a no-op here (the Rust layout kernel consumes no table, so no
//! rows/columns state is kept); `prepare` is synchronous (the TS
//! texture loads are awaited); pictures are dimensions-only records
//! (the TS `PictureAsset` image/material kind check is vacuous for
//! host-loaded images); the throwing `assertCurrent` closure is a
//! `FnMut() -> Result<(), String>`; glyph units are UTF-8 bytes
//! under `xor` (`TextEncoder`) and UTF-16 code units otherwise
//! (`charCodeAt`); and `commands` returns `Err` for the
//! unprepared-font case the TS throws.

use std::collections::{HashMap, HashSet};

use quake_contracts::math::{Vec2, Vec4};
use quake_contracts::ui::{Rect, UiDrawCommand, UiDrawContext};
use quake_world::session_mods::NativeHudMode;

use crate::q2_hud_stat::{
    q2_native_hud_operations, NativeQ2HudArsenal, NativeQ2HudFrame, NativeQ2HudOperation,
};
use crate::ui_controller::Q2HudEnv;

/// Resource prefix for loaded HUD pictures (`resource:q2-native-hud:<content>/<path>`).
pub const RESOURCE_PREFIX: &str = "resource:q2-native-hud:";
/// Stale-revision error (`Native HUD media is retired`).
pub const HUD_MEDIA_RETIRED: &str = "Native HUD media is retired";
/// Missing-font error (`Native HUD font was not prepared`).
pub const HUD_FONT_NOT_PREPARED: &str = "Native HUD font was not prepared";
/// `warnOnce` key for skipped layouts (`q2-native-hud-layout`).
pub const HUD_LAYOUT_WARN_KEY: &str = "q2-native-hud-layout";
/// Fallback texture path for absent player pictures.
pub const GRUNT_FALLBACK_PATH: &str = "players/male/grunt_i.pcx";

const WHITE: Vec4 = Vec4 {
    x: 1.0,
    y: 1.0,
    z: 1.0,
    w: 1.0,
};
const BLACK: Vec4 = Vec4 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
    w: 1.0,
};

/// Texture path for a picture name: a leading `/` or `\` is
/// stripped, otherwise the name lives under `pics/<name>.pcx`.
pub fn hud_texture_path(name: &str) -> String {
    match name.strip_prefix('/').or_else(|| name.strip_prefix('\\')) {
        Some(rest) => rest.to_string(),
        None => format!("pics/{name}.pcx"),
    }
}

/// Resource id for one loaded HUD texture path.
pub fn hud_resource_id(content: &str, path: &str) -> String {
    format!("{RESOURCE_PREFIX}{content}/{path}")
}

/// `NativeQ2HudRendering`: the layout environment plus the font
/// resource and scale for `font-text` commands.
pub struct NativeQ2HudRendering {
    /// `NativeQ2HudEnvironment` part (font flag, line height,
    /// measure and localize callbacks).
    pub hud: Q2HudEnv,
    /// Font resource id for `font-text` commands.
    pub font: String,
    /// Font scale multiplier for `font-text` commands.
    pub font_scale: f64,
}

impl NativeQ2HudRendering {
    /// The `NativeQ2HudEnvironment` part passed to layout.
    pub fn env(&self) -> &Q2HudEnv {
        &self.hud
    }
}

/// One loaded Q2 picture's pixel size (the TS texture `image` facts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeHudTexture {
    pub width: u32,
    pub height: u32,
}

/// One retained HUD picture (`pictures` entries in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeHudPicture {
    pub width: f64,
    pub height: f64,
}

/// Host seam for content providers and Q2 picture bytes. The host
/// owns mounts, texture upload, and warn delivery; the HUD owns
/// keys, caches, and revision state. Texture options are fixed to
/// the TS call (`family: "q2"`, no mipmap, clamp wrap); an absent
/// picture result is `None` and the fallback is
/// [`Q2NativeHudAssets::missing_texture`].
pub trait Q2NativeHudAssets {
    fn provider(&mut self, content: &str) -> Result<(), String>;
    fn load_texture(&mut self, content: &str, path: &str) -> Option<NativeHudTexture>;
    fn missing_texture(&self) -> NativeHudTexture;
    fn warn_once(&mut self, key: &str, text: &str);
}

/// Staleness gate (`current` in TS): the caller's assert runs
/// first, then the revision check.
fn check_live(
    snapshot: u64,
    revision: u64,
    assert_current: &mut dyn FnMut() -> Result<(), String>,
) -> Result<(), String> {
    assert_current()?;
    if snapshot != revision {
        return Err(HUD_MEDIA_RETIRED.to_string());
    }
    Ok(())
}

/// `ApplicationQ2NativeHud`: prepared native HUD media and commands.
// No `Debug`/`Clone`: the stored environment carries the sibling
// `Q2HudEnv` closures.
#[derive(Default)]
pub struct ApplicationQ2NativeHud {
    pictures: HashMap<String, NativeHudPicture>,
    ids: HashMap<String, String>,
    content: Option<String>,
    revision: u64,
    environment: Option<NativeQ2HudRendering>,
    prepared_operations: Option<Vec<NativeQ2HudOperation>>,
}

impl ApplicationQ2NativeHud {
    pub fn new() -> Self {
        Self::default()
    }

    /// `clear`: drops the table state, the prepared snapshot, and
    /// the environment, retires the revision, and evicts the
    /// picture and id caches.
    pub fn clear(&mut self) {
        self.prepared_operations = None;
        self.environment = None;
        self.revision = self.revision.wrapping_add(1);
        self.content = None;
        self.ids.clear();
        self.pictures.clear();
    }

    /// `picture`: the retained picture for a resource id.
    pub fn picture(&self, resource: &str) -> Option<&NativeHudPicture> {
        self.pictures.get(resource)
    }

    /// `prepare`: snapshots the environment and layout
    /// operations, then loads conchars, `field_3`, the `num` /
    /// `anum` digits, and every picture the layout names.
    /// Layout failures warn once and leave no operations (and
    /// therefore no pictures beyond the defaults); a changed
    /// content resets the HUD first.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        content: &str,
        hud_assets: &mut impl Q2NativeHudAssets,
        frame: &NativeQ2HudFrame,
        context: &UiDrawContext,
        scale: f64,
        mode: NativeHudMode,
        assert_current: &mut dyn FnMut() -> Result<(), String>,
        arsenal: Option<&NativeQ2HudArsenal>,
        environment: Option<NativeQ2HudRendering>,
    ) -> Result<(), String> {
        if self.content.as_deref() != Some(content) {
            self.clear();
            self.content = Some(content.to_string());
        }
        let revision = self.revision;
        self.environment = environment;
        check_live(revision, self.revision, assert_current)?;
        let area = &context.binding.safe_area;
        let environment_ref = self.environment.as_ref().map(|e| e.env());
        let ops = match q2_native_hud_operations(
            frame,
            area.width / scale,
            area.height / scale,
            None,
            mode,
            arsenal,
            environment_ref,
        ) {
            Ok(ops) => ops,
            Err(error) => {
                hud_assets.warn_once(
                    HUD_LAYOUT_WARN_KEY,
                    &format!("Native HUD layout skipped: {error}\n"),
                );
                Vec::new()
            }
        };
        self.prepared_operations = if self.environment.is_none() {
            None
        } else {
            Some(ops.clone())
        };
        hud_assets.provider(content)?;
        check_live(revision, self.revision, assert_current)?;
        let mut names: Vec<String> = vec!["conchars".to_string(), "field_3".to_string()];
        for prefix in ["num", "anum"] {
            for digit in 0..10 {
                names.push(format!("{prefix}_{digit}"));
            }
            names.push(format!("{prefix}_minus"));
        }
        for op in &ops {
            match op {
                NativeQ2HudOperation::Picture { name, .. }
                | NativeQ2HudOperation::SizedPicture { name, .. } => names.push(name.clone()),
                _ => {}
            }
        }
        let mut seen: HashSet<String> = HashSet::new();
        for name in names {
            if !seen.insert(name.clone()) || self.ids.contains_key(&name) {
                continue;
            }
            let path = hud_texture_path(&name);
            let mut texture = hud_assets.load_texture(content, &path);
            check_live(revision, self.revision, assert_current)?;
            if texture.is_none() && path.starts_with("players/") {
                texture = hud_assets.load_texture(content, GRUNT_FALLBACK_PATH);
                check_live(revision, self.revision, assert_current)?;
            }
            let dimensions = texture.unwrap_or_else(|| hud_assets.missing_texture());
            let id = hud_resource_id(content, &path);
            self.ids.insert(name, id.clone());
            self.pictures.insert(
                id,
                NativeHudPicture {
                    width: f64::from(dimensions.width),
                    height: f64::from(dimensions.height),
                },
            );
        }
        Ok(())
    }

    /// Picture/sized-picture command for one layout op. Unknown
    /// names are skipped, as in TS.
    fn push_image(
        &self,
        out: &mut Vec<UiDrawCommand>,
        area: &Rect,
        scale: f64,
        x: f64,
        y: f64,
        name: &str,
        sized: Option<(f64, f64)>,
        anchored_before: bool,
    ) {
        let Some(id) = self.ids.get(name) else {
            return;
        };
        let Some(picture) = self.pictures.get(id) else {
            return;
        };
        let (width, height) = sized.unwrap_or((picture.width, picture.height));
        let before = if anchored_before {
            picture.width + 2.0
        } else {
            0.0
        };
        out.push(UiDrawCommand::Image {
            rect: Rect {
                x: area.x + (x - before) * scale,
                y: area.y + y * scale,
                width: width * scale,
                height: height * scale,
            },
            resource: id.clone(),
            tex_coords: [Vec2 { x: 0.0, y: 0.0 }, Vec2 { x: 1.0, y: 1.0 }],
            color: WHITE,
        });
    }

    /// `commands`: the seat-clipped command list. Prepared
    /// operations win; otherwise the layout is recomputed with
    /// `binding`, and layout failures produce no operations.
    #[allow(clippy::too_many_arguments)]
    pub fn commands(
        &self,
        frame: &NativeQ2HudFrame,
        context: &UiDrawContext,
        scale: f64,
        binding: &dyn Fn(&str) -> String,
        mode: NativeHudMode,
        arsenal: Option<&NativeQ2HudArsenal>,
    ) -> Result<Vec<UiDrawCommand>, String> {
        let area = &context.binding.safe_area;
        let mut out: Vec<UiDrawCommand> = vec![UiDrawCommand::Clip {
            rect: Some(area.clone()),
        }];
        let font = self.ids.get("conchars");
        let operations: Vec<NativeQ2HudOperation> = match &self.prepared_operations {
            Some(ops) => ops.clone(),
            None => q2_native_hud_operations(
                frame,
                area.width / scale,
                area.height / scale,
                Some(binding),
                mode,
                arsenal,
                self.environment.as_ref().map(|e| e.env()),
            )
            .unwrap_or_default(),
        };
        for op in operations {
            match op {
                NativeQ2HudOperation::Fill {
                    x,
                    y,
                    width,
                    height,
                    color,
                } => {
                    out.push(UiDrawCommand::Fill {
                        rect: Rect {
                            x: area.x + x * scale,
                            y: area.y + y * scale,
                            width: width * scale,
                            height: height * scale,
                        },
                        color,
                    });
                }
                NativeQ2HudOperation::FontText {
                    x,
                    y,
                    text,
                    alternate,
                } => {
                    let environment = self
                        .environment
                        .as_ref()
                        .ok_or_else(|| HUD_FONT_NOT_PREPARED.to_string())?;
                    out.push(UiDrawCommand::Text {
                        origin: Vec2 {
                            x: (area.x + x * scale) as f32,
                            y: (area.y + y * scale) as f32,
                        },
                        text: text.clone(),
                        font: environment.font.clone(),
                        scale: environment.font_scale * scale,
                        color: if alternate {
                            Vec4 {
                                x: 112.0 / 255.0,
                                y: 1.0,
                                z: 52.0 / 255.0,
                                w: 1.0,
                            }
                        } else {
                            WHITE
                        },
                        align: "left".to_string(),
                        shadow: true,
                    });
                }
                NativeQ2HudOperation::ArsenalPicture {
                    x,
                    y,
                    resource,
                    aspect,
                } => {
                    let width = 24.0 * aspect.min(1.0);
                    let height = 24.0 / aspect.max(1.0);
                    out.push(UiDrawCommand::Image {
                        rect: Rect {
                            x: area.x + (x + (24.0 - width) / 2.0) * scale,
                            y: area.y + (y + (24.0 - height) / 2.0) * scale,
                            width: width * scale,
                            height: height * scale,
                        },
                        resource: resource.clone(),
                        tex_coords: [Vec2 { x: 0.0, y: 0.0 }, Vec2 { x: 1.0, y: 1.0 }],
                        color: WHITE,
                    });
                }
                NativeQ2HudOperation::Picture { x, y, name, anchor } => {
                    self.push_image(
                        &mut out,
                        area,
                        scale,
                        x,
                        y,
                        name.as_str(),
                        None,
                        anchor.as_deref() == Some("before"),
                    );
                }
                NativeQ2HudOperation::SizedPicture {
                    x,
                    y,
                    width,
                    height,
                    name,
                } => {
                    self.push_image(
                        &mut out,
                        area,
                        scale,
                        x,
                        y,
                        name.as_str(),
                        Some((width, height)),
                        false,
                    );
                }
                NativeQ2HudOperation::Text {
                    x,
                    y,
                    text,
                    alternate,
                    shadow,
                    xor,
                } => {
                    let Some(font_id) = font else {
                        continue;
                    };
                    let xor_bytes = xor == Some(true);
                    let units: Vec<u32> = if xor_bytes {
                        text.as_bytes().iter().map(|b| u32::from(*b)).collect()
                    } else {
                        text.encode_utf16().map(u32::from).collect()
                    };
                    let alternate_bit = if alternate { 128_u32 } else { 0_u32 };
                    for (index, &unit) in units.iter().enumerate() {
                        let code = (if xor_bytes {
                            unit ^ alternate_bit
                        } else {
                            unit | alternate_bit
                        }) & 255;
                        if (code & 127) == 32 {
                            continue;
                        }
                        let column = (code & 15) as f32;
                        let row = (code >> 4) as f32;
                        let uv: [Vec2; 2] = [
                            Vec2 {
                                x: column / 16.0,
                                y: row / 16.0,
                            },
                            Vec2 {
                                x: (column + 1.0) / 16.0,
                                y: (row + 1.0) / 16.0,
                            },
                        ];
                        let rect = Rect {
                            x: area.x + (x + index as f64 * 8.0) * scale,
                            y: area.y + y * scale,
                            width: 8.0 * scale,
                            height: 8.0 * scale,
                        };
                        if shadow == Some(true) {
                            out.push(UiDrawCommand::Image {
                                rect: Rect {
                                    x: rect.x + scale,
                                    y: rect.y + scale,
                                    width: rect.width,
                                    height: rect.height,
                                },
                                resource: font_id.clone(),
                                tex_coords: uv,
                                color: BLACK,
                            });
                        }
                        out.push(UiDrawCommand::Image {
                            rect,
                            resource: font_id.clone(),
                            tex_coords: uv,
                            color: WHITE,
                        });
                    }
                }
            }
        }
        out.push(UiDrawCommand::Clip { rect: None });
        Ok(out)
    }
}
