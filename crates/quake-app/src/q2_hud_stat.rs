// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Q2 HUD stat reader and layout/inventory operations.
//! Port of `src/ui/hud/q2-native.ts` (`nativeQ2HudStat`,
//! `NativeQ2HudLayoutError`, `NativeQ2HudFrame`, `NativeQ2HudOperation`,
//! `NativeQ2HudArsenal`, `q2LayoutOperations`, `q2NativeHudOperations`):
//! public playerstate and received stats/configstrings only.
//!
//! Divergences (inherited from the `ui_controller` rerelease sibling,
//! which `q2LayoutOperations`/`q2NativeHudOperations` delegate to for
//! rerelease/KEX protocols): `Fill` carries black (the sibling drops
//! color), rerelease text maps `font` to the font-text/text kinds, and
//! the rerelease path consumes no arsenal or table (the sibling has no
//! field for either, so the TS table default is a no-op here).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use quake_contracts::math::Vec4;
use quake_contracts::protocol::Q2ProtocolIdentity;
use quake_contracts::session::NativeInventoryReadout;
use quake_core::common_parse::{TextParseError, Tokenizer};
use quake_core::game_numeric::game_atoi;
use quake_network::q2_channel::Q2ChannelProtocolKind;
use quake_world::session_mods::NativeHudMode;

use crate::net_q2_client::q2_application_layout;
use crate::ui_controller::{
    q2_rerelease_inventory, q2_rerelease_layout, Q2HudEnv, Q2HudFrame, Q2HudOperation,
};

/// `NativeQ2HudLayoutError`: a server-supplied layout or stat reference
/// outside source limits; callers skip the HUD frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQ2HudLayoutError(pub String);

impl std::fmt::Display for NativeQ2HudLayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for NativeQ2HudLayoutError {}

/// `NativeQ2HudFrame`: public playerstate and received configstrings
/// only; `player_number` is zero based.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeQ2HudFrame {
    pub protocol: Q2ProtocolIdentity,
    pub stats: Vec<i64>,
    /// Configstrings indexed by configstring number.
    pub configstrings: Vec<String>,
    pub layout: String,
    pub inventory: Vec<i64>,
    pub player_number: i64,
    pub server_frame: i64,
    pub time_milliseconds: f64,
    pub frame_time_milliseconds: Option<f64>,
}

/// `NativeQ2HudArsenal` icon: `{ resource, aspect }`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeQ2HudIcon {
    pub resource: String,
    pub aspect: f64,
}

/// `NativeQ2HudArsenal.selectedItem`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeQ2HudSelectedItem {
    pub label: String,
    pub localized_label: String,
    pub icon: Option<NativeQ2HudIcon>,
}

/// `NativeQ2HudArsenal.ammunition`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeQ2HudAmmunition {
    pub count: Option<i64>,
    pub icon: Option<NativeQ2HudIcon>,
}

/// `NativeQ2HudArsenal`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeQ2HudArsenal {
    pub selected_item: Option<NativeQ2HudSelectedItem>,
    pub inventory: Option<NativeInventoryReadout>,
    pub ammunition: Option<NativeQ2HudAmmunition>,
}

/// `NativeQ2HudOperation`: one layout output.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeQ2HudOperation {
    FontText {
        x: f64,
        y: f64,
        text: String,
        alternate: bool,
    },
    SizedPicture {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        name: String,
    },
    Fill {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        color: Vec4,
    },
    Picture {
        x: f64,
        y: f64,
        name: String,
        anchor: Option<String>,
    },
    ArsenalPicture {
        x: f64,
        y: f64,
        resource: String,
        aspect: f64,
    },
    Text {
        x: f64,
        y: f64,
        text: String,
        alternate: bool,
        shadow: Option<bool>,
        xor: Option<bool>,
    },
}

/// `nativeQ2HudStat`.
pub fn native_q2_hud_stat(
    stats: &[i64],
    index: i64,
    ammo_count: Option<Option<i64>>,
) -> Result<i64, String> {
    if index < 0 || index as usize >= stats.len() {
        return Err(format!("Q2 HUD stat {index} is outside playerstate"));
    }
    match (index, ammo_count) {
        (2, Some(Some(_))) => Ok(1),
        (2, Some(None)) => Ok(0),
        (3, Some(count)) => Ok(count.unwrap_or(-1)),
        _ => Ok(stats[index as usize]),
    }
}

fn is_rerelease(protocol: Q2ProtocolIdentity) -> bool {
    matches!(
        protocol,
        Q2ProtocolIdentity::Q2Rerelease { .. }
            | Q2ProtocolIdentity::Q2Kex { .. }
            | Q2ProtocolIdentity::Q2KexDemo { .. }
    )
}

fn channel_kind(protocol: Q2ProtocolIdentity) -> Q2ChannelProtocolKind {
    match protocol {
        Q2ProtocolIdentity::Q2Classic { .. } => Q2ChannelProtocolKind::Classic,
        Q2ProtocolIdentity::Q2R1Q2 { .. } => Q2ChannelProtocolKind::R1q2,
        Q2ProtocolIdentity::Q2Q2Pro { .. } => Q2ChannelProtocolKind::Q2pro,
        Q2ProtocolIdentity::Q2Rerelease { .. } => Q2ChannelProtocolKind::Rerelease,
        Q2ProtocolIdentity::Q2Kex { .. } => Q2ChannelProtocolKind::Kex,
        Q2ProtocolIdentity::Q2KexDemo { .. } => Q2ChannelProtocolKind::KexDemo,
        Q2ProtocolIdentity::Q2PrivateClassic { .. } => Q2ChannelProtocolKind::PrivateClassic,
    }
}

fn ui_frame(frame: &NativeQ2HudFrame) -> Q2HudFrame {
    Q2HudFrame {
        stats: frame.stats.clone(),
        configstrings: frame.configstrings.clone(),
        server_frame: frame.server_frame,
        frame_time_milliseconds: frame.frame_time_milliseconds,
        time_milliseconds: frame.time_milliseconds,
        player_number: frame.player_number as i32,
        classic: !is_rerelease(frame.protocol),
    }
}

fn native_op(op: Q2HudOperation) -> NativeQ2HudOperation {
    match op {
        Q2HudOperation::Text {
            x,
            y,
            text,
            alternate,
            font: true,
        } => NativeQ2HudOperation::FontText {
            x,
            y,
            text,
            alternate,
        },
        Q2HudOperation::Text {
            x,
            y,
            text,
            alternate,
            font: false,
        } => NativeQ2HudOperation::Text {
            x,
            y,
            text,
            alternate,
            shadow: Some(true),
            xor: Some(true),
        },
        Q2HudOperation::Picture { x, y, name } => NativeQ2HudOperation::Picture {
            x,
            y,
            name,
            anchor: None,
        },
        Q2HudOperation::SizedPicture {
            x,
            y,
            width,
            height,
            name,
        } => NativeQ2HudOperation::SizedPicture {
            x,
            y,
            width,
            height,
            name,
        },
        Q2HudOperation::Fill {
            x,
            y,
            width,
            height,
        } => NativeQ2HudOperation::Fill {
            x,
            y,
            width,
            height,
            color: Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
        },
    }
}

fn stat_of(
    frame: &NativeQ2HudFrame,
    index: i64,
    arsenal: Option<&NativeQ2HudArsenal>,
) -> Result<i64, NativeQ2HudLayoutError> {
    let ammo = arsenal.and_then(|a| a.ammunition.as_ref()).map(|m| m.count);
    native_q2_hud_stat(&frame.stats, index, ammo).map_err(NativeQ2HudLayoutError)
}

fn layout_token_cache() -> &'static Mutex<HashMap<String, Vec<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `layoutTokens`: a layout string rarely changes between frames, so its
/// tokens are kept; a malformed token is a layout error.
fn layout_tokens(source: &str) -> Result<Vec<String>, TextParseError> {
    {
        let cache = layout_token_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(tokens) = cache.get(source) {
            return Ok(tokens.clone());
        }
    }
    let mut parser = Tokenizer::named(source, "Q2 HUD layout");
    let mut tokens = Vec::new();
    while let Some(token) = parser.next_token(true)? {
        tokens.push(token.value);
    }
    let mut cache = layout_token_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if cache.len() >= 16 {
        cache.clear();
    }
    cache.insert(source.to_string(), tokens.clone());
    Ok(tokens)
}

fn configstring(frame: &NativeQ2HudFrame, index: i64) -> String {
    frame
        .configstrings
        .get(index as usize)
        .cloned()
        .unwrap_or_default()
}

fn push_picture(out: &mut Vec<NativeQ2HudOperation>, x: f64, y: f64, name: String) {
    if !name.is_empty() {
        out.push(NativeQ2HudOperation::Picture {
            x,
            y,
            name,
            anchor: None,
        });
    }
}

fn push_text(out: &mut Vec<NativeQ2HudOperation>, x: f64, y: f64, text: String, alternate: bool) {
    out.push(NativeQ2HudOperation::Text {
        x,
        y,
        text,
        alternate,
        shadow: None,
        xor: None,
    });
}

fn push_number(
    out: &mut Vec<NativeQ2HudOperation>,
    x: f64,
    y: f64,
    value: i64,
    digits: i64,
    alternate: bool,
) {
    let count = digits.min(5);
    if count < 1 {
        return;
    }
    let text = value.to_string();
    let length = (text.chars().count() as i64).min(count) as usize;
    let mut px = x + 2.0 + 16.0 * (count - length as i64) as f64;
    for digit in text.chars().take(length) {
        let name = if digit == '-' {
            "minus".to_string()
        } else {
            digit.to_string()
        };
        out.push(NativeQ2HudOperation::Picture {
            x: px,
            y,
            name: format!("{}_{}", if alternate { "anum" } else { "num" }, name),
            anchor: None,
        });
        px += 16.0;
    }
}

fn client_row(
    frame: &NativeQ2HudFrame,
    max_clients: i64,
    player_skins: i64,
    index: i64,
) -> Result<(String, String), NativeQ2HudLayoutError> {
    let raw = frame
        .configstrings
        .get(max_clients as usize)
        .map(String::as_str)
        .unwrap_or("256");
    let trimmed = raw.trim();
    let max = if trimmed.is_empty() {
        0.0
    } else {
        trimmed.parse::<f64>().unwrap_or(f64::NAN)
    };
    let bound = if max < 1.0 { 1.0 } else { max };
    if index < 0 || (index as f64) >= bound {
        return Err(NativeQ2HudLayoutError(format!(
            "Q2 HUD client {index} is outside clientinfo"
        )));
    }
    let info = configstring(frame, player_skins + index);
    let (name, skin) = match info.find('\\') {
        None => (info.clone(), "male/grunt".to_string()),
        Some(slash) => (info[..slash].to_string(), info[slash + 1..].to_string()),
    };
    let skin = if skin.is_empty() {
        "male/grunt".to_string()
    } else {
        skin
    };
    Ok((name, format!("/players/{skin}_i.pcx")))
}

fn layout_int(value: &str) -> i64 {
    game_atoi(value) as i64
}

fn layout_operations(
    source: &str,
    frame: &NativeQ2HudFrame,
    width: f64,
    height: f64,
    arsenal: Option<&NativeQ2HudArsenal>,
) -> Result<Vec<NativeQ2HudOperation>, NativeQ2HudLayoutError> {
    let config = q2_application_layout(channel_kind(frame.protocol));
    let tokens = layout_tokens(source).map_err(|e| NativeQ2HudLayoutError(e.message()))?;
    let mut out: Vec<NativeQ2HudOperation> = Vec::new();
    let mut pos = 0usize;
    let next = |pos: &mut usize| -> String {
        let value = tokens.get(*pos).cloned().unwrap_or_default();
        *pos += 1;
        value
    };
    let mut x = 0.0f64;
    let mut y = 0.0f64;
    while pos < tokens.len() {
        let token = tokens[pos].clone();
        pos += 1;
        match token.as_str() {
            "xl" => x = layout_int(&next(&mut pos)) as f64,
            "xr" => x = width + layout_int(&next(&mut pos)) as f64,
            "xv" => x = (width / 2.0).trunc() - 160.0 + layout_int(&next(&mut pos)) as f64,
            "yt" => y = layout_int(&next(&mut pos)) as f64,
            "yb" => y = height + layout_int(&next(&mut pos)) as f64,
            "yv" => y = (height / 2.0).trunc() - 120.0 + layout_int(&next(&mut pos)) as f64,
            "pic" => {
                let index = layout_int(&next(&mut pos));
                if index == 2 && arsenal.map(|a| a.ammunition.is_some()).unwrap_or(false) {
                    let ammo = arsenal.and_then(|a| a.ammunition.as_ref());
                    if let Some(ammo) = ammo {
                        if ammo.count.is_some() {
                            if let Some(icon) = &ammo.icon {
                                out.push(NativeQ2HudOperation::ArsenalPicture {
                                    x,
                                    y,
                                    resource: icon.resource.clone(),
                                    aspect: icon.aspect,
                                });
                            }
                        }
                    }
                } else if index == 6 && arsenal.map(|a| a.selected_item.is_some()).unwrap_or(false)
                {
                    let selected = arsenal.and_then(|a| a.selected_item.as_ref());
                    if stat_of(frame, index, arsenal)? != 0 {
                        if let Some(selected) = selected {
                            if let Some(icon) = &selected.icon {
                                out.push(NativeQ2HudOperation::ArsenalPicture {
                                    x,
                                    y,
                                    resource: icon.resource.clone(),
                                    aspect: icon.aspect,
                                });
                            }
                        }
                    }
                } else {
                    let image = stat_of(frame, index, arsenal)?;
                    if image < 0 || image >= config.max_images as i64 {
                        return Err(NativeQ2HudLayoutError(format!(
                            "Q2 HUD image {image} is outside configstrings"
                        )));
                    }
                    push_picture(
                        &mut out,
                        x,
                        y,
                        configstring(frame, config.images as i64 + image),
                    );
                }
            }
            "picn" => push_picture(&mut out, x, y, next(&mut pos)),
            "num" => {
                let digits = layout_int(&next(&mut pos));
                push_number(
                    &mut out,
                    x,
                    y,
                    stat_of(frame, layout_int(&next(&mut pos)), arsenal)?,
                    digits,
                    false,
                );
            }
            "hnum" => {
                let value = stat_of(frame, 1, arsenal)?;
                if (stat_of(frame, 15, arsenal)? & 1) != 0 {
                    push_picture(&mut out, x, y, "field_3".to_string());
                }
                let blink = (frame.server_frame >> 2) & 1 != 0;
                push_number(
                    &mut out,
                    x,
                    y,
                    value,
                    3,
                    value <= 0 || (value <= 25 && blink),
                );
            }
            "anum" => {
                let value = stat_of(frame, 3, arsenal)?;
                if value >= 0 {
                    if (stat_of(frame, 15, arsenal)? & 4) != 0 {
                        push_picture(&mut out, x, y, "field_3".to_string());
                    }
                    let blink = (frame.server_frame >> 2) & 1 != 0;
                    push_number(&mut out, x, y, value, 3, value <= 5 && blink);
                }
            }
            "rnum" => {
                let value = stat_of(frame, 5, arsenal)?;
                if value >= 1 {
                    if (stat_of(frame, 15, arsenal)? & 2) != 0 {
                        push_picture(&mut out, x, y, "field_3".to_string());
                    }
                    push_number(&mut out, x, y, value, 3, false);
                }
            }
            "stat_string" => {
                let index = stat_of(frame, layout_int(&next(&mut pos)), arsenal)?;
                if index < 0 || index >= config.max_config_strings as i64 {
                    return Err(NativeQ2HudLayoutError(
                        "Q2 HUD stat_string is outside configstrings".to_string(),
                    ));
                }
                push_text(&mut out, x, y, configstring(frame, index), false);
            }
            "string" => push_text(&mut out, x, y, next(&mut pos), false),
            "string2" => push_text(&mut out, x, y, next(&mut pos), true),
            "cstring" | "cstring2" => {
                let alternate = token == "cstring2";
                let mut py = y;
                for line in next(&mut pos).split('\n') {
                    let at_x = x + ((320.0 - line.chars().count() as f64 * 8.0) / 2.0).trunc();
                    push_text(&mut out, at_x, py, line.to_string(), alternate);
                    py += 8.0;
                }
            }
            "client" => {
                x = (width / 2.0).trunc() - 160.0 + layout_int(&next(&mut pos)) as f64;
                y = (height / 2.0).trunc() - 120.0 + layout_int(&next(&mut pos)) as f64;
                let (name, icon) = client_row(
                    frame,
                    config.max_clients as i64,
                    config.player_skins as i64,
                    layout_int(&next(&mut pos)),
                )?;
                let score = layout_int(&next(&mut pos));
                let ping = layout_int(&next(&mut pos));
                let time = layout_int(&next(&mut pos));
                push_text(&mut out, x + 32.0, y, name, true);
                push_text(&mut out, x + 32.0, y + 8.0, "Score: ".to_string(), false);
                push_text(&mut out, x + 88.0, y + 8.0, score.to_string(), true);
                push_text(
                    &mut out,
                    x + 32.0,
                    y + 16.0,
                    format!("Ping:  {ping}"),
                    false,
                );
                push_text(
                    &mut out,
                    x + 32.0,
                    y + 24.0,
                    format!("Time:  {time}"),
                    false,
                );
                push_picture(&mut out, x, y, icon);
            }
            "ctf" => {
                x = (width / 2.0).trunc() - 160.0 + layout_int(&next(&mut pos)) as f64;
                y = (height / 2.0).trunc() - 120.0 + layout_int(&next(&mut pos)) as f64;
                let index = layout_int(&next(&mut pos));
                let (name, _icon) = client_row(
                    frame,
                    config.max_clients as i64,
                    config.player_skins as i64,
                    index,
                )?;
                let score = layout_int(&next(&mut pos));
                let ping = layout_int(&next(&mut pos)).min(999);
                let short: String = name.chars().take(12).collect();
                push_text(
                    &mut out,
                    x,
                    y,
                    format!("{:>3} {:>3} {:<12}", score, ping, short),
                    index == frame.player_number,
                );
            }
            "if" if stat_of(frame, layout_int(&next(&mut pos)), arsenal)? == 0 => {
                while pos < tokens.len() {
                    if next(&mut pos) == "endif" {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// `q2LayoutOperations` (Q2 client/cl_scrn.c `SCR_ExecuteLayoutString`
/// and `SCR_DrawField`).
pub fn q2_layout_operations(
    source: &str,
    frame: &NativeQ2HudFrame,
    width: f64,
    height: f64,
    arsenal: Option<&NativeQ2HudArsenal>,
    environment: Option<&Q2HudEnv>,
) -> Result<Vec<NativeQ2HudOperation>, NativeQ2HudLayoutError> {
    if is_rerelease(frame.protocol) {
        let env = environment.ok_or_else(|| {
            NativeQ2HudLayoutError(
                "Rerelease HUD requires source localization and font services".to_string(),
            )
        })?;
        let ops = q2_rerelease_layout(source, &ui_frame(frame), width, height, env)
            .map_err(NativeQ2HudLayoutError)?;
        return Ok(ops.into_iter().map(native_op).collect());
    }
    layout_operations(source, frame, width, height, arsenal)
}

/// `q2NativeHudOperations` (Q2 client/cl_inv.c: fixed authored
/// background, selected-item scroll and source bindings).
pub fn q2_native_hud_operations(
    frame: &NativeQ2HudFrame,
    width: f64,
    height: f64,
    binding: Option<&dyn Fn(&str) -> String>,
    mode: NativeHudMode,
    arsenal: Option<&NativeQ2HudArsenal>,
    environment: Option<&Q2HudEnv>,
) -> Result<Vec<NativeQ2HudOperation>, NativeQ2HudLayoutError> {
    let rerelease = is_rerelease(frame.protocol);
    let layouts = frame.stats.get(13).copied().unwrap_or(0);
    let mut out: Vec<NativeQ2HudOperation> = Vec::new();
    if mode != NativeHudMode::LayoutOverlay && !(rerelease && (layouts & 4) != 0) {
        out.extend(q2_layout_operations(
            &configstring(frame, 5),
            frame,
            width,
            height,
            arsenal,
            environment,
        )?);
    }
    if (layouts & 1) != 0 {
        out.extend(q2_layout_operations(
            &frame.layout,
            frame,
            width,
            height,
            arsenal,
            environment,
        )?);
    }
    if mode == NativeHudMode::LayoutOverlay {
        return Ok(out);
    }
    if (layouts & 2) == 0 {
        return Ok(out);
    }
    if rerelease {
        let env = environment.ok_or_else(|| {
            NativeQ2HudLayoutError(
                "Rerelease HUD requires source localization and font services".to_string(),
            )
        })?;
        out.extend(
            q2_rerelease_inventory(&ui_frame(frame), width, height, env)
                .into_iter()
                .map(native_op),
        );
        return Ok(out);
    }
    let config = q2_application_layout(channel_kind(frame.protocol));
    let selected = frame.stats.get(12).copied().unwrap_or(0);
    struct Row {
        name: String,
        count: f64,
        selected: bool,
    }
    let rows: Vec<Row> = match arsenal.and_then(|a| a.inventory.as_ref()) {
        Some(inventory) => inventory
            .items
            .iter()
            .map(|row| Row {
                name: row.label.clone(),
                count: row.count,
                selected: inventory.selected.as_deref() == Some(row.item.as_str()),
            })
            .collect(),
        None => frame
            .inventory
            .iter()
            .enumerate()
            .filter(|(_, count)| **count != 0)
            .map(|(index, count)| Row {
                name: configstring(frame, config.items as i64 + index as i64),
                count: *count as f64,
                selected: index as i64 == selected,
            })
            .collect(),
    };
    let selected_row = if arsenal.and_then(|a| a.inventory.as_ref()).is_none() {
        if selected >= 0 && selected < frame.inventory.len() as i64 {
            frame.inventory[..selected as usize]
                .iter()
                .filter(|count| **count != 0)
                .count() as i64
        } else {
            0
        }
    } else {
        rows.iter()
            .position(|row| row.selected)
            .map(|index| index as i64)
            .unwrap_or(0)
            .max(0)
    };
    let top = (rows.len() as i64 - 17).min(selected_row - 8).max(0) as usize;
    let x = ((width - 256.0) / 2.0).floor();
    let y = ((height - 240.0) / 2.0).floor();
    out.push(NativeQ2HudOperation::Picture {
        x,
        y: y + 8.0,
        name: "inventory".to_string(),
        anchor: None,
    });
    push_text(
        &mut out,
        x + 24.0,
        y + 24.0,
        "hotkey ### item".to_string(),
        false,
    );
    push_text(
        &mut out,
        x + 24.0,
        y + 32.0,
        "------ --- ----".to_string(),
        false,
    );
    for (row, item) in rows.iter().skip(top).take(17).enumerate() {
        let py = y + 40.0 + row as f64 * 8.0;
        let hotkey = binding
            .map(|bind| bind(&format!("use {}", item.name)))
            .unwrap_or_default();
        push_text(
            &mut out,
            x + 24.0,
            py,
            format!("{:>6} {:>3} {}", hotkey, item.count, item.name),
            !item.selected,
        );
        if item.selected && (((frame.time_milliseconds / 100.0).trunc() as i64) & 1) != 0 {
            push_text(&mut out, x + 16.0, py, "\u{f}".to_string(), false);
        }
    }
    Ok(out)
}
