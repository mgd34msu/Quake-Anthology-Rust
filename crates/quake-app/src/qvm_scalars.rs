// NEEDS-LIB-REGISTRATION: pub mod qvm_scalars; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later

//! QVM application scalars.
//!
//! Ports `src/app/bootstrap/q3-client/qvm-scalars.ts`: the pure
//! input kernels (`actionCommands`, `bindingCommand`, `physical`,
//! the QVM `CG_KEY_GETKEY` inverse), `qvmClientInputSyscall`, and
//! the `QvmApplicationScalars.dispatch` sequencing. The display
//! leg delegates to `app_qvm_display.rs`, the `UI_GETCLIENTSTATE`
//! record layout is reused from `scores.rs`, the free-memory
//! clamp from `app_selected_weapon.rs`, and the guest string pack
//! (`Q_strncpyz`) and calendar record (`QvmCalendar`) from
//! `quake-guest`. FFI seams mirror `app_qvm_display.rs`:
//! `Err` is a TS throw, `Ok(None)` is the TS `null` "not mine"
//! result, `Ok(Some(n))` is the handled trap result.

use crate::app_qvm_display::{
    qvm_display_syscall, qvm_word_i32, QvmDisplayCallInput, QvmDisplayGuest, QvmDisplayHost,
    QvmDisplayKind, QvmDisplayRole, QvmFontSource, QvmShaderSource,
};
use crate::app_selected_weapon::memory_remaining;
use crate::scores::{
    CS_BYTES, CS_OFF_CLIENT_NUM, CS_OFF_CONNECTS, CS_OFF_MESSAGE, CS_OFF_PHASE, CS_OFF_SERVER_NAME,
    CS_STR_CAP,
};
use quake_contracts::math::Vec3;
use quake_contracts::ui::{InputBinding, InputBindingTarget, PhysicalInput};
use quake_core::input_keys::keynum_to_string;
use quake_guest::qvm_common::QvmCalendar;
use quake_guest::qvm_memory::q_strncpyz;

/// `KeyCode.Mouse1` (first mouse key code).
pub const QVM_KEY_MOUSE1: i64 = 178;
/// `KeyCode.Mouse5` (last mouse key code).
pub const QVM_KEY_MOUSE5: i64 = 182;

/// `actionCommands` lookup: returns the QVM command text for an
/// input action, or `None` when the action has no mapping.
pub fn qvm_action_command(action: &str) -> Option<&'static str> {
    match action {
        "attack" => Some("+attack"),
        "jump" => Some("+moveup"),
        "forward" => Some("+forward"),
        "back" => Some("+back"),
        "move-left" => Some("+moveleft"),
        "move-right" => Some("+moveright"),
        "move-up" => Some("+moveup"),
        "move-down" => Some("+movedown"),
        "use" => Some("+use"),
        "crouch" => Some("+movedown"),
        "walk" => Some("+speed"),
        "scores" => Some("+scores"),
        "next-weapon" => Some("weapnext"),
        "previous-weapon" => Some("weapprev"),
        "menu" => Some("togglemenu"),
        _ => None,
    }
}

/// `bindingCommand`: command targets pass through; action targets
/// resolve through `actionCommands` (empty when unmapped).
pub fn qvm_binding_command(is_command: bool, command_text: &str, action: &str) -> String {
    if is_command {
        command_text.to_string()
    } else {
        qvm_action_command(action).unwrap_or("").to_string()
    }
}

/// `physicalMouseButton` / `quakeMouseButton`: button 2 and 3 swap.
pub fn qvm_physical_mouse_button(quake_button: i64) -> i64 {
    match quake_button {
        2 => 3,
        3 => 2,
        other => other,
    }
}

/// `physical`: mouse-button physical input (button 1..=5) when the
/// key is in the `Mouse1..=Mouse5` range, else `None` (keyboard).
pub fn qvm_physical_mouse(key: i64) -> Option<i64> {
    if (QVM_KEY_MOUSE1..=QVM_KEY_MOUSE5).contains(&key) {
        Some(qvm_physical_mouse_button(key - QVM_KEY_MOUSE1 + 1))
    } else {
        None
    }
}

/// `CG_KEY_GETKEY` inverse: key code for a mouse physical button.
pub fn qvm_mouse_key_button(physical_button: i64) -> i64 {
    QVM_KEY_MOUSE1 + qvm_physical_mouse_button(physical_button) - 1
}

// ---------------------------------------------------------------------------
// Live dispatch below (`qvmClientInputSyscall` and
// `QvmApplicationScalars.dispatch` in TS). Import numbers are the
// auto-numbered members of `QvmUiImport` / `QvmCgameImport` in
// `compat/qvm/abi.ts`.

/// Client binding seam (`QvmClientInput` in TS):
/// `BindingCommandSeat` (`bindings`/`binding`/`bind`/`unbind`/
/// `unbindAll`) plus `SeatInput.isDown` and `clearStates`.
pub trait QvmClientInput {
    fn is_down(&self, input: &PhysicalInput) -> bool;
    fn binding(&self, input: &PhysicalInput) -> Option<InputBindingTarget>;
    fn bindings(&self) -> Vec<InputBinding>;
    fn bind(&mut self, input: PhysicalInput, target: InputBindingTarget);
    fn unbind(&mut self, input: &PhysicalInput);
    fn unbind_all(&mut self);
    fn clear_states(&mut self);
}

/// `o.clientState()` snapshot (`QvmApplicationScalarOptions` in TS).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QvmClientState {
    pub phase: i32,
    pub connect_packet_count: i32,
    pub client_number: i32,
    pub server_name: String,
    pub message: String,
}

/// `LightingSample` (`lightForPoint` result; RGB in source byte
/// units, written as three `Vec3` words).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct QvmLightSample {
    pub ambient_light: Vec3,
    pub directed_light: Vec3,
    pub light_dir: Vec3,
}

/// Application seam (`QvmApplicationScalarOptions` in TS). The
/// renderer/viewport/media/service surface is the sibling
/// [`QvmDisplayHost`] (plus font/shader sources). `real_time`
/// carries the `QvmCalendar` fields (`year` is years-since-1900,
/// matching the record word) next to the epoch milliseconds.
/// `clipboard_text` folds `readSdlClipboard` + `TextDecoder`
/// (empty when SDL yields no clipboard bytes).
pub trait QvmApplicationScalarOptions {
    fn assert_current(&mut self) -> Result<(), String>;
    fn client_state(&self) -> QvmClientState;
    fn light_for_point(&self, point: Vec3) -> QvmLightSample;
    fn key_catcher(&self) -> i32;
    fn set_key_catcher(&mut self, value: i32);
    fn overstrike(&self) -> bool;
    fn set_overstrike(&mut self, value: bool);
    fn free_bytes(&self) -> u64;
    fn real_time(&self) -> (QvmCalendar, i64);
    fn clipboard_text(&self) -> String;
}

/// `QvmCgameImport.CG_UPDATESCREEN` (`compat/qvm/abi.ts`).
pub const QVM_CG_UPDATESCREEN: i32 = 17;
/// `QvmCgameImport.CG_MEMORY_REMAINING`.
pub const QVM_CG_MEMORY_REMAINING: i32 = 58;
/// `QvmCgameImport.CG_KEY_ISDOWN`.
pub const QVM_CG_KEY_ISDOWN: i32 = 60;
/// `QvmCgameImport.CG_KEY_GETCATCHER`.
pub const QVM_CG_KEY_GETCATCHER: i32 = 61;
/// `QvmCgameImport.CG_KEY_SETCATCHER`.
pub const QVM_CG_KEY_SETCATCHER: i32 = 62;
/// `QvmCgameImport.CG_KEY_GETKEY`.
pub const QVM_CG_KEY_GETKEY: i32 = 63;
/// `QvmCgameImport.CG_REAL_TIME`.
pub const QVM_CG_REAL_TIME: i32 = 70;
/// `QvmCgameImport.CG_R_LIGHTFORPOINT`.
pub const QVM_CG_R_LIGHTFORPOINT: i32 = 73;
/// `QvmUiImport.UI_UPDATESCREEN` (`compat/qvm/abi.ts`).
pub const QVM_UI_UPDATESCREEN: i32 = 28;
/// `QvmUiImport.UI_KEY_KEYNUMTOSTRINGBUF`.
pub const QVM_UI_KEY_KEYNUMTOSTRINGBUF: i32 = 33;
/// `QvmUiImport.UI_KEY_GETBINDINGBUF`.
pub const QVM_UI_KEY_GETBINDINGBUF: i32 = 34;
/// `QvmUiImport.UI_KEY_SETBINDING`.
pub const QVM_UI_KEY_SETBINDING: i32 = 35;
/// `QvmUiImport.UI_KEY_ISDOWN`.
pub const QVM_UI_KEY_ISDOWN: i32 = 36;
/// `QvmUiImport.UI_KEY_GETOVERSTRIKEMODE`.
pub const QVM_UI_KEY_GETOVERSTRIKEMODE: i32 = 37;
/// `QvmUiImport.UI_KEY_SETOVERSTRIKEMODE`.
pub const QVM_UI_KEY_SETOVERSTRIKEMODE: i32 = 38;
/// `QvmUiImport.UI_KEY_CLEARSTATES`.
pub const QVM_UI_KEY_CLEARSTATES: i32 = 39;
/// `QvmUiImport.UI_KEY_GETCATCHER`.
pub const QVM_UI_KEY_GETCATCHER: i32 = 40;
/// `QvmUiImport.UI_KEY_SETCATCHER`.
pub const QVM_UI_KEY_SETCATCHER: i32 = 41;
/// `QvmUiImport.UI_GETCLIPBOARDDATA`.
pub const QVM_UI_GETCLIPBOARDDATA: i32 = 42;
/// `QvmUiImport.UI_GETCLIENTSTATE`.
pub const QVM_UI_GETCLIENTSTATE: i32 = 44;
/// `QvmUiImport.UI_MEMORY_REMAINING`.
pub const QVM_UI_MEMORY_REMAINING: i32 = 52;
/// `QvmUiImport.UI_REAL_TIME`.
pub const QVM_UI_REAL_TIME: i32 = 64;

/// `physical`: contracts form of a trap key word. Negative words
/// wrap into the `u32` code space (`as u32`, matching how
/// `bindings.rs` casts back with `as i32`).
pub fn qvm_physical(key: i64) -> PhysicalInput {
    match qvm_physical_mouse(key) {
        Some(button) => PhysicalInput::MouseButton {
            button: button as u32,
        },
        None => PhysicalInput::Key { code: key as u32 },
    }
}

/// `bindingCommand` over a contracts target (action names via
/// `InputAction::name`, the same spellings `qvm_action_command`
/// keys on).
fn binding_command_of(target: &InputBindingTarget) -> String {
    match target {
        InputBindingTarget::Command { text } => qvm_binding_command(true, text, ""),
        InputBindingTarget::Action { action } => qvm_binding_command(false, "", action.name()),
    }
}

/// `guest.writeString(word, text, capacity)`: `Q_strncpyz` pack
/// into a guest span. A null word or an over-long capacity fails
/// in the guest seam, `capacity < 1` is the `Q_strncpyz`
/// destsize throw (see `quake_guest::qvm_memory::q_strncpyz`).
pub fn qvm_write_string<G: QvmDisplayGuest>(
    guest: &mut G,
    word: i32,
    text: &str,
    capacity: i32,
) -> Result<(), String> {
    if capacity < 1 {
        return Err("Q_strncpyz: destsize < 1".to_string());
    }
    let span = guest.span_mut(word, capacity as usize)?;
    q_strncpyz(span, text, capacity as usize)
}

/// Guest pointer plus a small record offset (`pointer + 12` in
/// TS). `Err` when the sum leaves the signed 32-bit word range
/// the TS pointer check admits.
pub fn qvm_pointer_add(pointer: i32, offset: i32) -> Result<i32, String> {
    i32::try_from(pointer as i64 + offset as i64)
        .map_err(|_| "QVM pointer must be a signed 32-bit word".to_string())
}

/// `vector(view, offset)`: three little-endian floats.
pub fn qvm_read_vec3(bytes: &[u8], offset: usize) -> Result<Vec3, String> {
    let window = bytes
        .get(offset..offset + 12)
        .ok_or_else(|| format!("QVM vector span too short for offset {offset}"))?;
    Ok(Vec3 {
        x: f32::from_le_bytes(window[0..4].try_into().expect("4-byte window")),
        y: f32::from_le_bytes(window[4..8].try_into().expect("4-byte window")),
        z: f32::from_le_bytes(window[8..12].try_into().expect("4-byte window")),
    })
}

/// `writeVector(view, value)`: three little-endian floats at
/// offset 0 (the `offset` is the `vector` read offset; writes in
/// TS always land at 0).
pub fn qvm_write_vec3(bytes: &mut [u8], offset: usize, value: Vec3) -> Result<(), String> {
    let window = bytes
        .get_mut(offset..offset + 12)
        .ok_or_else(|| format!("QVM vector span too short for offset {offset}"))?;
    window[0..4].copy_from_slice(&value.x.to_le_bytes());
    window[4..8].copy_from_slice(&value.y.to_le_bytes());
    window[8..12].copy_from_slice(&value.z.to_le_bytes());
    Ok(())
}

/// Fill the `UI_GETCLIENTSTATE` record (`qvm-scalars.ts` client
/// leg): the whole 3084-byte span zeroes (`guest.span(..).fill(0)`),
/// three LE ints land at offsets 0/4/8, then the server name (at 12)
/// and message (at 2060) pack via `Q_strncpyz` with 1024-byte caps
/// (layout constants from `scores.rs`). Returns the span length.
pub fn fill_client_state_record(
    record: &mut [u8],
    state: &QvmClientState,
) -> Result<usize, String> {
    if record.len() < CS_BYTES {
        return Err(format!(
            "client-state span too small: {} < {CS_BYTES}",
            record.len()
        ));
    }
    let record = &mut record[..CS_BYTES];
    for byte in record.iter_mut() {
        *byte = 0;
    }
    let put_i32 = |record: &mut [u8], offset: usize, value: i32| {
        record[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    put_i32(record, CS_OFF_PHASE, state.phase);
    put_i32(record, CS_OFF_CONNECTS, state.connect_packet_count);
    put_i32(record, CS_OFF_CLIENT_NUM, state.client_number);
    q_strncpyz(
        &mut record[CS_OFF_SERVER_NAME..CS_OFF_SERVER_NAME + CS_STR_CAP],
        &state.server_name,
        CS_STR_CAP,
    )?;
    q_strncpyz(
        &mut record[CS_OFF_MESSAGE..CS_OFF_MESSAGE + CS_STR_CAP],
        &state.message,
        CS_STR_CAP,
    )?;
    Ok(CS_BYTES)
}

/// Fill the `UI_REAL_TIME` / `CG_REAL_TIME` 36-byte record: the
/// nine `QvmCalendar::words` (`year` already years-since-1900, the
/// TS `getFullYear() - 1900` word) as LE ints at `index * 4`.
/// A null pointer skips the record entirely (the `pointer !== 0`
/// guard); this fill assumes the span.
pub fn fill_real_time_record(record: &mut [u8], calendar: &QvmCalendar) -> Result<usize, String> {
    if record.len() < 36 {
        return Err(format!("real-time span too small: {} < 36", record.len()));
    }
    let record = &mut record[..36];
    for (index, word) in calendar.words().iter().enumerate() {
        record[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    Ok(36)
}

/// The client input syscall (`qvmClientInputSyscall` in TS):
/// `UI_KEY_ISDOWN` / `CG_KEY_ISDOWN`, the UI binding buffer/clear
/// legs, and the `CG_KEY_GETKEY` reverse lookup (first binding
/// whose [`binding_command_of`] matches case-insensitively;
/// keyboard codes pass through, mouse buttons invert to
/// `Mouse1`-relative key codes, anything else is `-1`).
pub fn qvm_client_input_syscall<I, G>(
    call: &QvmDisplayCallInput<'_>,
    guest: &mut G,
    input: &mut I,
) -> Result<Option<i32>, String>
where
    I: QvmClientInput,
    G: QvmDisplayGuest,
{
    if call.kind != QvmDisplayKind::Engine {
        return Ok(None);
    }
    let Some(role) = call.role.display_role() else {
        return Ok(None);
    };
    if call.code
        == match role {
            QvmDisplayRole::Ui => QVM_UI_KEY_ISDOWN,
            QvmDisplayRole::Cgame => QVM_CG_KEY_ISDOWN,
        }
    {
        let physical = qvm_physical(qvm_word_i32(call.words, 4)? as i64);
        return Ok(Some(i32::from(input.is_down(&physical))));
    }
    if role == QvmDisplayRole::Ui {
        match call.code {
            QVM_UI_KEY_GETBINDINGBUF => {
                let physical = qvm_physical(qvm_word_i32(call.words, 4)? as i64);
                let text = input
                    .binding(&physical)
                    .map(|target| binding_command_of(&target))
                    .unwrap_or_default();
                qvm_write_string(
                    guest,
                    qvm_word_i32(call.words, 8)?,
                    &text,
                    qvm_word_i32(call.words, 12)?,
                )?;
                return Ok(Some(0));
            }
            QVM_UI_KEY_SETBINDING => {
                let physical = qvm_physical(qvm_word_i32(call.words, 4)? as i64);
                let text = guest.read_string(qvm_word_i32(call.words, 8)?)?;
                input.bind(physical, InputBindingTarget::Command { text });
                return Ok(Some(0));
            }
            QVM_UI_KEY_CLEARSTATES => {
                input.clear_states();
                return Ok(Some(0));
            }
            _ => {}
        }
    } else if call.code == QVM_CG_KEY_GETKEY {
        let name = guest.read_string(qvm_word_i32(call.words, 4)?)?;
        let wanted = name.to_lowercase();
        let binding = input
            .bindings()
            .into_iter()
            .find(|entry| binding_command_of(&entry.target).to_lowercase() == wanted);
        let code = match binding {
            Some(entry) => match entry.input {
                PhysicalInput::Key { code } => code as i32,
                PhysicalInput::MouseButton { button } => qvm_mouse_key_button(button as i64) as i32,
                _ => -1,
            },
            None => -1,
        };
        return Ok(Some(code));
    }
    Ok(None)
}

/// The scalars dispatcher (`QvmApplicationScalars.dispatch` in
/// TS): asserts currency first, gates engine ui/cgame traps, then
/// the display leg, client-state, memory, update-screen, input,
/// key-catcher, UI misc (keynum string, overstrike, clipboard),
/// real-time, and `CG_R_LIGHTFORPOINT`, in TS order. `update_screen`
/// runs the frame inline (the TS promise's post-step
/// `assertCurrent` is the trailing assert here).
pub fn qvm_scalars_syscall<H, G, F, S, I>(
    call: &QvmDisplayCallInput<'_>,
    host: &mut H,
    guest: &mut G,
    fonts: &mut F,
    shaders: &mut S,
    input: &mut I,
    update_screen: impl FnOnce() -> Result<(), String>,
) -> Result<Option<i32>, String>
where
    H: QvmApplicationScalarOptions + QvmDisplayHost,
    G: QvmDisplayGuest,
    F: QvmFontSource,
    S: QvmShaderSource,
    I: QvmClientInput,
{
    QvmApplicationScalarOptions::assert_current(&mut *host)?;
    if call.kind != QvmDisplayKind::Engine {
        return Ok(None);
    }
    let Some(role) = call.role.display_role() else {
        return Ok(None);
    };
    let ui = role == QvmDisplayRole::Ui;
    if let Some(result) = qvm_display_syscall(call, host, guest, fonts, shaders)? {
        return Ok(Some(result));
    }
    if ui && call.code == QVM_UI_GETCLIENTSTATE {
        let pointer = qvm_word_i32(call.words, 4)?;
        let state = host.client_state();
        let span = guest.span_mut(pointer, CS_BYTES)?;
        fill_client_state_record(span, &state)?;
        return Ok(Some(0));
    }
    if call.code
        == match role {
            QvmDisplayRole::Ui => QVM_UI_MEMORY_REMAINING,
            QvmDisplayRole::Cgame => QVM_CG_MEMORY_REMAINING,
        }
    {
        return Ok(Some(memory_remaining(host.free_bytes()) as i32));
    }
    if call.code
        == match role {
            QvmDisplayRole::Ui => QVM_UI_UPDATESCREEN,
            QvmDisplayRole::Cgame => QVM_CG_UPDATESCREEN,
        }
    {
        update_screen()?;
        QvmApplicationScalarOptions::assert_current(&mut *host)?;
        return Ok(Some(0));
    }
    if let Some(result) = qvm_client_input_syscall(call, guest, input)? {
        return Ok(Some(result));
    }
    if call.code
        == match role {
            QvmDisplayRole::Ui => QVM_UI_KEY_GETCATCHER,
            QvmDisplayRole::Cgame => QVM_CG_KEY_GETCATCHER,
        }
    {
        return Ok(Some(host.key_catcher()));
    }
    if call.code
        == match role {
            QvmDisplayRole::Ui => QVM_UI_KEY_SETCATCHER,
            QvmDisplayRole::Cgame => QVM_CG_KEY_SETCATCHER,
        }
    {
        host.set_key_catcher(qvm_word_i32(call.words, 4)?);
        return Ok(Some(0));
    }
    if ui {
        match call.code {
            QVM_UI_KEY_KEYNUMTOSTRINGBUF => {
                let destination = qvm_word_i32(call.words, 8)?;
                let text = keynum_to_string(qvm_word_i32(call.words, 4)?);
                qvm_write_string(guest, destination, &text, qvm_word_i32(call.words, 12)?)?;
                return Ok(Some(0));
            }
            QVM_UI_KEY_GETOVERSTRIKEMODE => return Ok(Some(i32::from(host.overstrike()))),
            QVM_UI_KEY_SETOVERSTRIKEMODE => {
                host.set_overstrike(qvm_word_i32(call.words, 4)? != 0);
                return Ok(Some(0));
            }
            QVM_UI_GETCLIPBOARDDATA => {
                let destination = qvm_word_i32(call.words, 4)?;
                let text = host.clipboard_text();
                qvm_write_string(guest, destination, &text, qvm_word_i32(call.words, 8)?)?;
                return Ok(Some(0));
            }
            _ => {}
        }
    }
    if call.code
        == match role {
            QvmDisplayRole::Ui => QVM_UI_REAL_TIME,
            QvmDisplayRole::Cgame => QVM_CG_REAL_TIME,
        }
    {
        let pointer = qvm_word_i32(call.words, 4)?;
        let (calendar, epoch_ms) = host.real_time();
        if pointer != 0 {
            let span = guest.span_mut(pointer, 36)?;
            fill_real_time_record(span, &calendar)?;
        }
        return Ok(Some((epoch_ms / 1000) as i32));
    }
    if !ui && call.code == QVM_CG_R_LIGHTFORPOINT {
        let point = {
            let span = guest.span_mut(qvm_word_i32(call.words, 4)?, 12)?;
            qvm_read_vec3(span, 0)?
        };
        let light = host.light_for_point(point);
        qvm_write_vec3(
            guest.span_mut(qvm_word_i32(call.words, 8)?, 12)?,
            0,
            light.ambient_light,
        )?;
        qvm_write_vec3(
            guest.span_mut(qvm_word_i32(call.words, 12)?, 12)?,
            0,
            light.directed_light,
        )?;
        qvm_write_vec3(
            guest.span_mut(qvm_word_i32(call.words, 16)?, 12)?,
            0,
            light.light_dir,
        )?;
        return Ok(Some(1));
    }
    Ok(None)
}

/// `QvmApplicationScalars` (`qvm-scalars.ts`): the `dispatch`
/// class composed of [`qvm_scalars_syscall`]. The TS class holds
/// only `options`; the Rust host is passed per call, so the
/// struct is a namespace for `dispatch`.
pub struct QvmApplicationScalars;

impl QvmApplicationScalars {
    /// `QvmApplicationScalars::dispatch` (`qvm_scalars_syscall`).
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch<H, G, F, S, I>(
        call: &QvmDisplayCallInput<'_>,
        host: &mut H,
        guest: &mut G,
        fonts: &mut F,
        shaders: &mut S,
        input: &mut I,
        update_screen: impl FnOnce() -> Result<(), String>,
    ) -> Result<Option<i32>, String>
    where
        H: QvmApplicationScalarOptions + QvmDisplayHost,
        G: QvmDisplayGuest,
        F: QvmFontSource,
        S: QvmShaderSource,
        I: QvmClientInput,
    {
        qvm_scalars_syscall(call, host, guest, fonts, shaders, input, update_screen)
    }
}
