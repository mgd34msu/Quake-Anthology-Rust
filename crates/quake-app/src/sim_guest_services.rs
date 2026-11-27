// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest world services composition (pure cores) and Q3 engine/run
//! time remainders.
//!
//! Ports the simulation-independent tables of
//! `src/app/bootstrap/simulation/classic-guest-services.ts`
//! (`ClassicGuestServices`, `ClassicGuestAudience`),
//! `rerelease-guest-services.ts` (`RereleaseGuestServices`),
//! `rerelease-guest-services-contract.ts`, and the `q3/engine.ts` +
//! `q3/runtime.ts` network-visible remainders.
//!
//! The TS services own live `MappedGuestMemory`, guest hosts
//! (`ClassicQ2GuestHost`, `RereleaseQ2GuestHost`), `EventRing`
//! message queues, and `SharedSimulation` scene/collision engines.
//! Those stay behind the seam traits here. This module ports every
//! portable rule they share: classic/rerelease configstring ranges
//! and seed maps, resource bases, maxclients/frame validation,
//! message byte encoders, sound flag computation, print packet
//! opcodes, multicast destination mapping, info-string set/remove,
//! transparency/world-link budgets, the Q3 guest-vs-native engine
//! surface, source-round preflight/rebind rules, admission-denied
//! mapping, and pure-package checksum surfaces.
//! `Q3EngineKind`/`Q3GuestCheckpoint`/`Q3QvmEngine` in `q3_engine.rs`
//! own the QVM module; this module adds the native-kind dispatch
//! table and the runtime host surface, so `SharedSimulation` can
//! adopt both. `SimulationRuntime` remains the composition owner.

use std::collections::{HashMap, HashSet};

use quake_foundation::{EventCursor, EventRing};

// ---------------------------------------------------------------------------
// Classic (API 3) configstrings (classic-guest-services.ts)
// ---------------------------------------------------------------------------

/// `resourceBases` in classic-guest-services.ts.
pub const CLASSIC_MODEL_BASE: usize = 32;
pub const CLASSIC_SOUND_BASE: usize = 288;
pub const CLASSIC_IMAGE_BASE: usize = 544;
/// `setConfigstring` validates `index < 2080`.
pub const CLASSIC_MAX_CONFIGSTRINGS: usize = 2080;
/// Map path lives at slot 33; inline models follow at 34+.
pub const CLASSIC_MAP_SLOT: usize = 33;
/// `index >= 800 && < 1056` emits a lightstyle.
pub const CLASSIC_LIGHTSTYLE_FIRST: usize = 800;
pub const CLASSIC_LIGHTSTYLE_COUNT: usize = 256;
/// Index 1 carries the music track.
pub const CLASSIC_MUSIC_SLOT: usize = 1;
/// Inline model names at `33 + model` only notify the host model
/// table for `index > 32 && < 288`.
pub fn classic_model_notify(index: usize) -> bool {
    index > 32 && index < 288
}

/// Resource kind base lookup.
pub fn classic_resource_base(kind: &str) -> Option<usize> {
    match kind {
        "model" => Some(CLASSIC_MODEL_BASE),
        "sound" => Some(CLASSIC_SOUND_BASE),
        "image" => Some(CLASSIC_IMAGE_BASE),
        _ => None,
    }
}

/// Message capacity used by the classic buffer.
pub const CLASSIC_MESSAGE_CAPACITY: usize = 1400;

/// Configstring index validation (`setConfigstring`).
pub fn classic_configstring_ok(index: usize) -> bool {
    index < CLASSIC_MAX_CONFIGSTRINGS
}

/// Lightstyle style for a configstring index, if any.
pub fn classic_lightstyle(index: usize) -> Option<usize> {
    if (CLASSIC_LIGHTSTYLE_FIRST..CLASSIC_LIGHTSTYLE_FIRST + CLASSIC_LIGHTSTYLE_COUNT)
        .contains(&index)
    {
        Some(index - CLASSIC_LIGHTSTYLE_FIRST)
    } else {
        None
    }
}

/// Seed map: slot 33 = map path, slots 34+ = `*{model}`.
pub fn classic_seed_map(map_path: &str, model_count: usize) -> Vec<(usize, String)> {
    let mut entries = vec![(CLASSIC_MAP_SLOT, map_path.to_string())];
    for model in 1..model_count {
        entries.push((CLASSIC_MAP_SLOT + model, format!("*{model}")));
    }
    entries
}

/// `storeConfigstring` mirrors resource indexes: slots landing in a
/// resource window bind that window's name table.
pub fn classic_resource_slot(index: usize) -> Option<(&'static str, usize)> {
    for (kind, base) in [
        ("model", CLASSIC_MODEL_BASE),
        ("sound", CLASSIC_SOUND_BASE),
        ("image", CLASSIC_IMAGE_BASE),
    ] {
        let slot = index.saturating_sub(base);
        if index > base && slot < 256 {
            return Some((kind, slot));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Rerelease (API 2023) configstrings (rerelease-guest-services.ts)
// ---------------------------------------------------------------------------

/// `resourceRanges` in rerelease-guest-services.ts.
pub const RERELEASE_MODEL_BASE: usize = 62;
pub const RERELEASE_MODEL_COUNT: usize = 8192;
pub const RERELEASE_SOUND_BASE: usize = 8254;
pub const RERELEASE_SOUND_COUNT: usize = 2048;
pub const RERELEASE_IMAGE_BASE: usize = 10302;
pub const RERELEASE_IMAGE_COUNT: usize = 512;
/// `validateConfigstring`: `index < 12448`, no NUL.
pub const RERELEASE_MAX_CONFIGSTRINGS: usize = 12448;
/// Map path at 63; inline models at `63 + i + (i >= 254 ? 1 : 0)`.
pub const RERELEASE_MAP_SLOT: usize = 63;
/// Lightstyles at `10814..11070`.
pub const RERELEASE_LIGHTSTYLE_FIRST: usize = 10814;
pub const RERELEASE_LIGHTSTYLE_COUNT: usize = 256;
/// Player skins at `11582 + (skin & 255)`.
pub const RERELEASE_SKIN_BASE: usize = 11582;

/// Message capacity used by rerelease buffers.
pub const RERELEASE_MESSAGE_CAPACITY: usize = 65536;

pub fn rerelease_resource_base(kind: &str) -> Option<(usize, usize)> {
    match kind {
        "model" => Some((RERELEASE_MODEL_BASE, RERELEASE_MODEL_COUNT)),
        "sound" => Some((RERELEASE_SOUND_BASE, RERELEASE_SOUND_COUNT)),
        "image" => Some((RERELEASE_IMAGE_BASE, RERELEASE_IMAGE_COUNT)),
        _ => None,
    }
}

pub fn rerelease_configstring_ok(index: usize, value: &str) -> bool {
    index < RERELEASE_MAX_CONFIGSTRINGS && !value.contains('\0')
}

/// Lightstyle style for a rerelease configstring index.
pub fn rerelease_lightstyle(index: usize) -> Option<usize> {
    if (RERELEASE_LIGHTSTYLE_FIRST..RERELEASE_LIGHTSTYLE_FIRST + RERELEASE_LIGHTSTYLE_COUNT)
        .contains(&index)
    {
        Some(index - RERELEASE_LIGHTSTYLE_FIRST)
    } else {
        None
    }
}

/// Seed map honoring the 254-offset gap for inline models.
pub fn rerelease_seed_map(map_path: &str, model_count: usize) -> Vec<(usize, String)> {
    let mut entries = vec![(RERELEASE_MAP_SLOT, map_path.to_string())];
    for model in 1..model_count {
        let gap = if model >= 254 { 1 } else { 0 };
        entries.push((RERELEASE_MAP_SLOT + model + gap, format!("*{model}")));
    }
    entries
}

/// Weapon-model rows (`#`-prefixed model strings) rebuild the
/// `weapon.md2` lookup table.
pub fn rerelease_is_weapon_model(index: usize, value: &str) -> bool {
    index > RERELEASE_MODEL_BASE
        && index < RERELEASE_MODEL_BASE + RERELEASE_MODEL_COUNT
        && value.starts_with('#')
}

/// Player skin slot for a model index.
pub fn rerelease_skin_index(skin: i64) -> usize {
    RERELEASE_SKIN_BASE + ((skin as usize) & 255)
}

// ---------------------------------------------------------------------------
// Shared service validation
// ---------------------------------------------------------------------------

/// `maxclients` validation shared by both services: 1..=256.
pub fn maxclients_ok(max_clients: i64) -> bool {
    (1..=256).contains(&max_clients)
}

/// Rerelease frame duration: positive and divisor of 1000.
pub fn frame_milliseconds_ok(frame_milliseconds: i64) -> bool {
    frame_milliseconds > 0 && 1000 % frame_milliseconds == 0
}

/// Model capacity validation: classic `> 255` rejects, rerelease
/// `>= 8191` rejects.
pub fn classic_model_capacity_ok(model_count: usize) -> bool {
    model_count <= 255
}
pub fn rerelease_model_capacity_ok(model_count: usize) -> bool {
    model_count < 8191
}

/// Duplicate-suppression: writing the same configstring is a no-op.
pub fn configstring_changed(known: Option<&str>, value: &str) -> bool {
    known != Some(value)
}

// ---------------------------------------------------------------------------
// Message byte encoders (MSG_Write* subset)
// ---------------------------------------------------------------------------

/// Little-endian byte writer shared by both services.
#[derive(Default)]
pub struct ByteWriter {
    pub bytes: Vec<u8>,
}

impl ByteWriter {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn byte(&mut self, value: i64) {
        self.bytes.push(value as u8);
    }
    pub fn short(&mut self, value: i64) {
        let bits = value as u16;
        self.bytes.push((bits & 0xff) as u8);
        self.bytes.push(((bits >> 8) & 0xff) as u8);
    }
    pub fn long(&mut self, value: i64) {
        let bits = value as u32;
        for shift in [0, 8, 16, 24] {
            self.bytes.push(((bits >> shift) & 0xff) as u8);
        }
    }
    pub fn float(&mut self, value: f64) {
        self.bytes.extend_from_slice(&(value as f32).to_le_bytes());
    }
    pub fn string(&mut self, value: &str) {
        self.bytes.extend_from_slice(value.as_bytes());
        self.bytes.push(0);
    }
    pub fn pos(&mut self, value: [f64; 3]) {
        for axis in value {
            self.bytes.push(((axis * 8.0).trunc() as i64) as u8);
        }
    }
    pub fn dir(&mut self, value: [f64; 3]) -> u8 {
        let magnitude = (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt();
        if magnitude == 0.0 {
            self.byte(0);
            return 0;
        }
        let quantized = ((value[0] / magnitude) * 50.0 + 50.0).trunc() as i64;
        let raw = (quantized & 0xff) as u8;
        self.bytes.push(raw);
        raw
    }
    pub fn angle(&mut self, value: f64) {
        self.byte(((value * 256.0 / 360.0).trunc() as i64) & 255);
    }
    pub fn len(&self) -> usize {
        self.bytes.len()
    }
    pub fn finish(&self) -> Vec<u8> {
        self.bytes.clone()
    }
}

/// Print packet opcode: center print 15, regular print 10 with a
/// level byte.
pub fn print_opcode(center: bool) -> i64 {
    if center {
        15
    } else {
        10
    }
}

/// `Print` audience for a destination/entity pair.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrintDestination {
    Broadcast,
    Debug,
    Client,
    Center,
}

/// Multicast destination mapping: `dest % 3 == 0` → `all`, `== 1`
/// → `phs`, else `pvs`; `dest >= 3` is reliable.
pub fn multicast_scope(destination: i64) -> Option<(&'static str, bool)> {
    if !(0..=5).contains(&destination) {
        return None;
    }
    let scope = match destination % 3 {
        0 => "all",
        1 => "phs",
        _ => "pvs",
    };
    Some((scope, destination >= 3))
}

/// Audience check used by both services' `acceptsClient` gate.
pub fn audience_accepts(slot: i64, max_clients: i64) -> bool {
    (1..=max_clients).contains(&slot)
}

/// Configstring-update broadcast (`setConfigstring` post-load):
/// byte 13, short index, string.
pub fn configstring_packet(index: usize, value: &str) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.byte(13);
    writer.short(index as i64);
    writer.string(value);
    writer.finish()
}

/// Print packet bytes.
pub fn print_packet(center: bool, level: i64, text: &str) -> Vec<u8> {
    let mut writer = ByteWriter::new();
    writer.byte(print_opcode(center));
    if !center {
        writer.byte(level);
    }
    writer.string(text);
    writer.finish()
}

// ---------------------------------------------------------------------------
// Sound flag computation
// ---------------------------------------------------------------------------

/// Classic `sound()` flags: bit 3 marks the entity, 0 volume,
/// 1 attenuation, 2 positioned, 4 time offset.
pub fn classic_sound_flags(volume: f64, attenuation: f64, positioned: bool, offset: f64) -> i64 {
    8 | if volume != 1.0 { 1 } else { 0 }
        | if attenuation != 1.0 { 2 } else { 0 }
        | if positioned { 4 } else { 0 }
        | if offset != 0.0 { 16 } else { 0 }
}

/// Classic sound parameter validation.
pub fn classic_sound_params_ok(volume: f64, attenuation: f64, offset: f64) -> bool {
    (0.0..=1.0).contains(&volume)
        && (0.0..=4.0).contains(&attenuation)
        && (0.0..=0.255).contains(&offset)
}

/// Classic sound destination from channel bits and attenuation.
pub fn classic_sound_destination(channel: i64, attenuation: f64) -> i64 {
    let base = if (channel & 8) != 0 || attenuation == 0.0 {
        0
    } else {
        1
    };
    base + if (channel & 8) == 0 && (channel & 16) != 0 {
        3
    } else {
        0
    }
}

/// Rerelease `sound()` flags: entity bit 3, volume 0, attenuation
/// 1, positioned 2, time offset 4, extended index (5) for
/// `soundIndex > 255`.
pub fn rerelease_sound_flags(
    has_entity: bool,
    volume: f64,
    attenuation: f64,
    time_offset: f64,
    sound_index: i64,
) -> i64 {
    (if has_entity { 8 } else { 0 })
        | if volume != 1.0 { 1 } else { 0 }
        | if attenuation != 1.0 { 2 } else { 0 }
        | 4
        | if time_offset != 0.0 { 16 } else { 0 }
        | if sound_index > 255 { 32 } else { 0 }
}

/// Rerelease sound parameter validation.
pub fn rerelease_sound_params_ok(
    volume: f64,
    attenuation: f64,
    time_offset: f64,
    sound_index: i64,
) -> bool {
    (0.0..=1.0).contains(&volume)
        && (0.0..=4.0).contains(&attenuation)
        && (0.0..=0.255).contains(&time_offset)
        && (0..2048).contains(&sound_index)
}

// ---------------------------------------------------------------------------
// Info-string set/remove (rerelease `Info_SetValueForKey`)
// ---------------------------------------------------------------------------

/// Parse `\key\value` pairs; unpaired trailing text stays as `tail`.
pub fn parse_info_pairs(input: &str) -> (Vec<(String, String)>, String) {
    let mut pairs = Vec::new();
    let mut cursor = 0;
    let text = input;
    while cursor < text.len() {
        let start = cursor;
        if text.as_bytes().get(cursor) == Some(&b'\\') {
            cursor += 1;
        }
        let Some(separator) = text[cursor..].find('\\').map(|index| cursor + index) else {
            return (pairs, text[start..].to_string());
        };
        let next = text[separator + 1..]
            .find('\\')
            .map(|index| separator + 1 + index);
        let (key, end) = (
            text[cursor..separator].to_string(),
            next.unwrap_or(text.len()),
        );
        if next.is_none() {
            // Last pair without a following key.
            pairs.push((key, text[separator + 1..].to_string()));
            return (pairs, String::new());
        }
        pairs.push((key, text[separator + 1..end].to_string()));
        cursor = end;
    }
    (pairs, String::new())
}

/// `Info_SetValueForKey`: replace `key` with `value` in the
/// `\key\value` string; empty value removes. Keys/values over the
/// documented caps are rejected.
pub fn info_set(input: &str, key: &str, value: &str) -> Result<String, String> {
    if key.len() >= 64
        || value.len() >= 256
        || key.contains(['\\', '"', ';'])
        || value.contains(['\\', '"', ';'])
    {
        return Ok(input.to_string());
    }
    let (pairs, tail) = parse_info_pairs(input);
    let mut output: Vec<(String, String)> = pairs
        .into_iter()
        .filter(|(existing, _)| existing != key)
        .collect();
    let remaining: usize = output
        .iter()
        .map(|(existing, existing_value)| existing.len() + existing_value.len() + 2)
        .sum();
    if !value.is_empty() && remaining + key.len() + value.len() + 2 >= 2048 {
        return Ok(input.to_string());
    }
    if !value.is_empty() {
        let printable: String = format!("\\{key}\\{value}")
            .chars()
            .map(|ch| {
                let byte = ch as u32 & 127;
                if (32..127).contains(&byte) {
                    ch
                } else {
                    '\0'
                }
            })
            .filter(|ch| *ch != '\0')
            .collect();
        let (new_key, new_value) = parse_info_pairs(&printable)
            .0
            .into_iter()
            .next()
            .unwrap_or_else(|| (key.to_string(), value.to_string()));
        output.push((new_key, new_value));
    }
    let mut result = String::new();
    for (existing, existing_value) in output {
        result.push_str(&format!("\\{existing}\\{existing_value}"));
    }
    result.push_str(&tail);
    Ok(result)
}

/// `Info_RemoveKey` equivalent.
pub fn info_remove(input: &str, key: &str) -> String {
    info_set(input, key, "").unwrap_or_else(|_| input.to_string())
}

// ---------------------------------------------------------------------------
// Transparency / appearance helpers
// ---------------------------------------------------------------------------

/// Model alpha: explicit nonzero wins; otherwise render-effect bit
/// 32 implies 0.3.
pub fn model_alpha(explicit: f64, render_effects: i64) -> f64 {
    if explicit != 0.0 {
        explicit
    } else if (render_effects & 32) != 0 {
        0.3
    } else {
        1.0
    }
}

/// Model scale: zero means 1.
pub fn model_scale(scale: f64) -> f64 {
    if scale == 0.0 {
        1.0
    } else {
        scale
    }
}

/// `modelAppearance` default: configstring 1312+(skin&255) or
/// `"player\male/grunt"`.
pub fn skin_configstring(skins: &HashMap<usize, String>, skin: i64) -> String {
    skins
        .get(&(1312 + ((skin as usize) & 255)))
        .cloned()
        .unwrap_or_else(|| "player\\male/grunt".to_string())
}

/// Split `male/grunt` appearance into model + skin names.
pub fn split_appearance(value: &str) -> (String, String) {
    let appearance = match value.find('\\') {
        Some(index) => &value[index + 1..],
        None => value,
    };
    match appearance.find('/') {
        Some(slash) => (
            appearance[..slash].to_string(),
            appearance[slash + 1..].to_string(),
        ),
        None => ("male".to_string(), "grunt".to_string()),
    }
}

// ---------------------------------------------------------------------------
// Q3 engine / runtime remainders (q3/engine.ts + q3/runtime.ts)
// ---------------------------------------------------------------------------

/// `Q3GameEngine.kind`: `qvm` (interpreted memory) or `native`
/// (native process image). The native call path requires the
/// cross-crate guest call runner; this table is the dispatch shape
/// `SharedSimulation` adopts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Q3EngineKind {
    Qvm,
    Native,
}

impl Q3EngineKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Q3EngineKind::Qvm => "qvm",
            Q3EngineKind::Native => "native",
        }
    }
}

/// Q3 network host surface selection: guest (`Q3ServerGame`) vs
/// native source round.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Q3HostKind {
    Guest,
    Native,
}

impl Q3HostKind {
    pub fn has_source_round(self) -> bool {
        matches!(self, Q3HostKind::Native)
    }
}

/// `Q3ClientAdmissionDenied` mapping: denied admissions surface
/// the error message as the rejection reason.
pub fn q3_admission_rejected(denied_message: Option<&str>) -> Option<String> {
    denied_message.map(|message| message.to_string())
}

/// Source-round preflight: the plan must be a source reset and the
/// round must still be the bound one.
pub fn q3_source_round_preflight(plan_kind: &str, round_current: bool) -> Result<(), String> {
    if plan_kind != "source-reset" {
        return Err(format!(
            "Q3 network fast restart is incompatible: {plan_kind}"
        ));
    }
    if !round_current {
        return Err("Q3 network source round is already retired".to_string());
    }
    Ok(())
}

/// Rebind rule: a new round must retain the server state and product.
pub fn q3_source_round_rebind(
    new_round_present: bool,
    state_retained: bool,
    product_retained: bool,
) -> Result<(), String> {
    if !new_round_present || !state_retained || !product_retained {
        return Err(
            "Q3 network requires a new round with retained server state and product".to_string(),
        );
    }
    Ok(())
}

/// `mode == "restore"` requires the guest (saved QVM) host.
pub fn q3_restore_requires_guest(mode: &str, guest: bool) -> Result<(), String> {
    if mode == "restore" && !guest {
        Err("Restored Q3 client authority requires a saved QVM source".to_string())
    } else {
        Ok(())
    }
}

/// Restored clients must retain the saved server id.
pub fn q3_server_id_ok(mode: &str, server_id: i64, saved: i64) -> Result<(), String> {
    if mode == "restore" && server_id != saved {
        Err("Restored Q3 client authority must retain the saved server id".to_string())
    } else {
        Ok(())
    }
}

/// `sv_pure` checksum fields prepared per connection.
pub fn q3_pure_enabled(sv_pure: i64) -> bool {
    sv_pure != 0
}

/// Flood protection gate.
pub fn q3_flood_protect(sv_flood_protect: i64) -> bool {
    sv_flood_protect != 0
}

/// Occupied slots from a guest player list.
pub fn q3_guest_occupied(players: &[i64]) -> Vec<i64> {
    players.to_vec()
}

// ---------------------------------------------------------------------------
// Seams for SharedSimulation / source_hosts adoption
// ---------------------------------------------------------------------------

/// Live world queries behind both guest services.
pub trait GuestServicesSeam {
    fn areas_connected(&self, first: i64, second: i64) -> bool;
    fn max_clients(&self) -> usize;
    fn map_path(&self) -> String;
    fn model_count(&self) -> usize;
}

// ---------------------------------------------------------------------------
// Guest message EventRing queues (classic-guest-services.ts / rerelease-guest-services.ts)
// ---------------------------------------------------------------------------

/// `ClassicGuestAudience` (`classic-guest-services.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum ClassicGuestAudience {
    Unicast { slot: i32 },
    Multicast { origin: [f64; 3], scope: String },
}

/// `ClassicGuestMessage` (`classic-guest-services.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicGuestMessage {
    pub audience: ClassicGuestAudience,
    pub reliable: bool,
    pub bytes: Vec<u8>,
}

/// `RereleaseGuestMessage` extends `ClassicGuestMessage` with the
/// transport dialect and de-duplication key
/// (`rerelease-guest-services-contract.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseGuestMessage {
    pub audience: ClassicGuestAudience,
    pub reliable: bool,
    pub bytes: Vec<u8>,
    pub source_dialect: String,
    pub dupe_key: i64,
}

/// Queue capacity from both TS services (`new EventRing(8192)`).
pub const GUEST_MESSAGE_CAPACITY: usize = 8192;

/// Live message queue: `EventRing` + owned cursor, `admit`/`drain`/`retire`/`reset`
/// mirroring `#messages.admit`, `drainMessages` (take + retire), and
/// `rebindWorld` reset.
pub struct GuestMessageQueue {
    ring: EventRing<ClassicGuestMessage>,
    cursor: EventCursor,
}

impl GuestMessageQueue {
    pub fn new() -> Self {
        Self::with_capacity(GUEST_MESSAGE_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        let mut ring = EventRing::new(capacity);
        let cursor = ring.open_cursor(false);
        Self { ring, cursor }
    }

    pub fn admit(&mut self, message: ClassicGuestMessage) -> u64 {
        self.ring.admit(message)
    }

    pub fn drain_messages(&mut self) -> Vec<ClassicGuestMessage> {
        let taken = self.ring.take(&mut self.cursor);
        self.ring.retire();
        taken
    }

    pub fn reset(&mut self) {
        let capacity = self.ring.capacity();
        self.ring = EventRing::new(capacity);
        self.cursor = self.ring.open_cursor(false);
    }

    pub fn live(&self) -> u64 {
        self.ring.live()
    }

    pub fn stats(&self) -> quake_foundation::EventRingStats {
        self.ring.stats()
    }

    pub fn ring(&self) -> &EventRing<ClassicGuestMessage> {
        &self.ring
    }
}

impl Default for GuestMessageQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// Rerelease queue: same ring shape, dialect-tagged records.
pub struct RereleaseMessageQueue {
    ring: EventRing<RereleaseGuestMessage>,
    cursor: EventCursor,
}

impl RereleaseMessageQueue {
    pub fn new() -> Self {
        Self::with_capacity(GUEST_MESSAGE_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        let mut ring = EventRing::new(capacity);
        let cursor = ring.open_cursor(false);
        Self { ring, cursor }
    }

    pub fn admit(&mut self, message: RereleaseGuestMessage) -> u64 {
        self.ring.admit(message)
    }

    pub fn drain_messages(&mut self) -> Vec<RereleaseGuestMessage> {
        let taken = self.ring.take(&mut self.cursor);
        self.ring.retire();
        taken
    }

    pub fn reset(&mut self) {
        let capacity = self.ring.capacity();
        self.ring = EventRing::new(capacity);
        self.cursor = self.ring.open_cursor(false);
    }

    pub fn live(&self) -> u64 {
        self.ring.live()
    }
}

impl Default for RereleaseMessageQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// Live services state behind the pure tables: configstring store,
/// resource index windows, message queue, and the size buffer.
/// Mirrors `ClassicGuestServices` fields `#configstrings`,
/// `#messages`, `#buffer`, `#resourceNames` (guest host itself stays
/// behind `GuestServicesSeam`).
pub struct ClassicGuestServicesState {
    pub configstrings: HashMap<i32, String>,
    pub queue: GuestMessageQueue,
    pub buffer: ByteWriter,
    pub resource_names: HashMap<String, HashMap<i32, String>>,
}

impl ClassicGuestServicesState {
    pub fn new() -> Self {
        Self {
            configstrings: HashMap::new(),
            queue: GuestMessageQueue::new(),
            buffer: ByteWriter::new(),
            resource_names: HashMap::new(),
        }
    }

    pub fn store_configstring(&mut self, index: i32, value: &str) {
        self.configstrings.insert(index, value.to_string());
        for kind in ["model", "sound", "image"] {
            let base = classic_resource_base(kind).unwrap_or(0) as i32;
            let slot = index - base;
            if slot > 0 && slot < 256 {
                self.resource_names
                    .entry(kind.to_string())
                    .or_default()
                    .insert(slot, value.to_string());
                break;
            }
        }
    }

    pub fn configstring(&self, index: i32) -> Option<&str> {
        self.configstrings.get(&index).map(String::as_str)
    }

    pub fn resource(&self, kind: &str, index: i32) -> String {
        let base = classic_resource_base(kind).unwrap_or(0) as i32;
        self.configstrings
            .get(&(base + index))
            .cloned()
            .unwrap_or_default()
    }

    pub fn resource_index(&mut self, kind: &str, name: &str) -> Option<i32> {
        let table = self.resource_names.entry(kind.to_string()).or_default();
        if let Some((slot, _)) = table.iter().find(|(_, v)| v.as_str() == name) {
            return Some(*slot);
        }
        let base = classic_resource_base(kind)? as i32;
        let existing = table
            .keys()
            .copied()
            .filter(|slot| *slot > 0 && *slot < 256)
            .max()
            .unwrap_or(0);
        let slot = existing + 1;
        if slot >= 256 {
            return None;
        }
        table.insert(slot, name.to_string());
        self.store_configstring(base + slot, name);
        Some(slot)
    }

    pub fn admit_message(&mut self, audience: ClassicGuestAudience, reliable: bool) {
        let bytes = self.buffer.finish();
        self.queue.admit(ClassicGuestMessage {
            audience,
            reliable,
            bytes,
        });
        self.buffer.bytes.clear();
    }

    pub fn drain_messages(&mut self) -> Vec<ClassicGuestMessage> {
        self.queue.drain_messages()
    }

    pub fn reset(&mut self) {
        self.configstrings.clear();
        for table in self.resource_names.values_mut() {
            table.clear();
        }
        self.queue.reset();
        self.buffer.bytes.clear();
    }

    pub fn seed_map(&mut self, map_path: &str, model_count: usize) {
        for (index, value) in classic_seed_map(map_path, model_count) {
            self.store_configstring(index as i32, &value);
        }
    }
}

impl Default for ClassicGuestServicesState {
    fn default() -> Self {
        Self::new()
    }
}

/// Q3 server-game seam for `Q3ApplicationServerHost`.
pub trait Q3ServerGameSeam {
    fn is_guest(&self) -> bool;
    fn game_type(&self) -> i64;
    fn server_info(&self) -> String;
    fn system_info(&self) -> String;
    fn entity_count(&self) -> usize;
}

// ---------------------------------------------------------------------------
// q3/guest-bots.ts: `Q3GuestBots` syscall dispatch + checkpoint /
// restore / close. The observation lifecycle (sorted valid order,
// `sourceBounds`, update intervals) already lives in
// `crate::q3_guest_bots`; this ports the composition on top: the
// library-then-navigation syscall fallback, the versioned checkpoint
// shape with its asset-provenance gate, the restore validation, and
// the `close()` shutdown.
// ---------------------------------------------------------------------------

use crate::q3_guest_bots as guest_bots;

/// `Q3GuestBots.checkpoint()` shape (version 1): mounted-asset
/// provenance plus the botlib memory image, the library save state,
/// the BSP-entity checkpoint, the navigation checkpoint, and the
/// entity observations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q3GuestBotsCheckpoint {
    pub version: i64,
    pub assets: String,
    pub initialized: bool,
    pub loaded: bool,
    pub memory_present: bool,
    pub library_present: bool,
    pub bsp_present: bool,
    pub navigation_present: bool,
    pub observations: Vec<i64>,
}

/// Syscall dispatch result: the bot library trap is tried first,
/// then the bot navigation trap, exactly like `Q3GuestBots.syscall`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestBotsDispatch {
    LibraryHandled,
    NavigationHandled,
    Unhandled,
}

/// `Q3GuestBots.syscall`: library syscall falls through to the
/// navigation syscall; neither returns `None` for the host.
pub fn guest_bots_syscall(library_handles: bool, navigation_handles: bool) -> GuestBotsDispatch {
    if library_handles {
        GuestBotsDispatch::LibraryHandled
    } else if navigation_handles {
        GuestBotsDispatch::NavigationHandled
    } else {
        GuestBotsDispatch::Unhandled
    }
}

/// Navigation readiness gate (`initialized && loaded && navigation.ready`).
pub fn guest_bots_syscall_ready(initialized: bool, loaded: bool, navigation_ready: bool) -> bool {
    initialized && loaded && navigation_ready
}

/// Checkpoint asset-provenance gate: the bot files must match the
/// mounted source, and the checkpoint must be version 1.
pub fn guest_bots_checkpoint_gate(
    checkpoint: &Q3GuestBotsCheckpoint,
    expected_assets: &str,
) -> Result<(), String> {
    if checkpoint.version != 1 {
        return Err("Invalid guest bot checkpoint version".to_string());
    }
    if checkpoint.assets != expected_assets {
        return Err("Guest bot assets differ from saved source".to_string());
    }
    if !checkpoint.memory_present
        || !checkpoint.library_present
        || !checkpoint.bsp_present
        || !checkpoint.navigation_present
    {
        return Err("Guest bot checkpoint is incomplete".to_string());
    }
    Ok(())
}

/// Restore validation: duplicate observations are rejected, like
/// `Q3GuestBots.restore` ("Duplicate guest bot observation").
pub fn guest_bots_restore_observations(observations: &[i64]) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for number in observations {
        if !seen.insert(*number) {
            return Err("Duplicate guest bot observation".to_string());
        }
    }
    Ok(())
}

/// Restore initialization gate: `initialized`/`loaded` must match
/// the checkpoint; the saved actor resolution is the host's job.
pub fn guest_bots_restore_flags(initialized: bool, loaded: bool) -> (bool, bool) {
    (initialized, loaded)
}

/// `close()`: shuts the bot services down, clearing initialization
/// and loaded state. Returns the cleared `(initialized, loaded)`.
pub fn guest_bots_close() -> (bool, bool) {
    (false, false)
}

/// `loadMap` gate: the bot map name must match the active guest
/// world, and the observations reset with the valid order.
pub fn guest_bots_loadmap_ok(requested: &str, active: &str) -> Result<(), String> {
    if requested != active {
        return Err(format!(
            "Bot map {requested} does not match active guest world {active}"
        ));
    }
    Ok(())
}

/// Model-classname mover kind (`modelInfo` in `guest-bots.ts`).
pub fn guest_bots_model_kind(classname: &str) -> &'static str {
    match classname {
        "func_plat" => "elevator",
        "func_bobbing" => "bobbing",
        "func_door" => "door",
        "func_train" => "train",
        _ => "static",
    }
}

/// Observation update error surface, re-exported for the dispatch
/// composition (`updateEntity` returns `BLERR_*` codes).
pub type GuestBotsUpdateError = guest_bots::Q3GuestBotUpdateError;

// ---------------------------------------------------------------------------
// Live legs: MappedGuestMemory views over the guest crate memory. The TS
// services read/write edict + client prefixes through
// `MappedGuestMemory` (`readInt32`/`writeFloat32`/pointer chains); these
// port that layer against `quake_guest::memory::GuestMemory` so the pure
// tables above execute against real guest bytes. Offsets come from
// `compat/q2/classic/layout.ts` (classic) and
// `compat/q2/rerelease/layouts.ts` (rerelease, field-packed).
// ---------------------------------------------------------------------------

use quake_guest::memory::GuestMemory;

fn mem_bytes(memory: &GuestMemory, address: u64, len: usize) -> Result<Vec<u8>, String> {
    memory
        .copy_bytes(address, len)
        .map_err(|e| format!("guest memory read at {address:#x} len {len} failed: {e:?}"))
}

fn rd_u8(memory: &GuestMemory, address: u64) -> Result<u8, String> {
    Ok(mem_bytes(memory, address, 1)?[0])
}

fn rd_i32(memory: &GuestMemory, address: u64) -> Result<i32, String> {
    let b = mem_bytes(memory, address, 4)?;
    Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn rd_u32(memory: &GuestMemory, address: u64) -> Result<u32, String> {
    let b = mem_bytes(memory, address, 4)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn rd_i16(memory: &GuestMemory, address: u64) -> Result<i16, String> {
    let b = mem_bytes(memory, address, 2)?;
    Ok(i16::from_le_bytes([b[0], b[1]]))
}

fn rd_u16(memory: &GuestMemory, address: u64) -> Result<u16, String> {
    let b = mem_bytes(memory, address, 2)?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

fn rd_f32(memory: &GuestMemory, address: u64) -> Result<f32, String> {
    let b = mem_bytes(memory, address, 4)?;
    Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn rd_u64(memory: &GuestMemory, address: u64) -> Result<u64, String> {
    let b = mem_bytes(memory, address, 8)?;
    Ok(u64::from_le_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
    ]))
}

fn rd_vec3(memory: &GuestMemory, address: u64) -> Result<[f32; 3], String> {
    Ok([
        rd_f32(memory, address)?,
        rd_f32(memory, address + 4)?,
        rd_f32(memory, address + 8)?,
    ])
}

/// Checked read with a contextual error (guest faults carry the field name).
fn rd_ctx<T, F: Fn() -> Result<T, String>>(label: &str, read: F) -> Result<T, String> {
    read().map_err(|e| format!("guest {label} read failed: {e}"))
}

/// Classic (API 3) edict prefix size (`CLASSIC_Q2_EDICT_BYTES`).
pub const CLASSIC_EDICT_BYTES: usize = 260;
/// Classic client-prefix size (`CLASSIC_Q2_CLIENT_PREFIX_BYTES`).
pub const CLASSIC_CLIENT_PREFIX_BYTES: usize = 188;
/// Classic edict `client` pointer field offset.
pub const CLASSIC_CLIENT_PTR_OFFSET: u64 = 84;
/// Classic client `viewangles` field offset (view-roll write target).
pub const CLASSIC_VIEW_ROLL_OFFSET: u64 = 3652; // see note below

// ---------------------------------------------------------------------------
// Classic live entity/client decode (classic-guest-services.ts
// `entityState`/`playerState`/`playerGrounded`/`playerView`/
// `setPlayerViewRoll`)
// ---------------------------------------------------------------------------

/// Decoded classic entity state (`ClassicGuestServices.entityState`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicEntityState {
    pub number: i32,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub old_origin: [f32; 3],
    pub model_indexes: [i32; 4],
    pub frame: i32,
    pub skin: i32,
    pub effects: u32,
    pub render_effects: i32,
    pub solid: i32,
    pub sound: i32,
    pub event: i32,
}

/// Decoded classic player state (`ClassicGuestServices.playerState`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicPlayerState {
    pub movement_type: i32,
    pub origin_eighths: [i32; 3],
    pub velocity_eighths: [i32; 3],
    pub movement_flags: u8,
    pub time_eight_milliseconds: u8,
    pub gravity: i16,
    pub delta_angle_shorts: [i16; 3],
    pub view_angles: [f32; 3],
    pub view_offset: [f32; 3],
    pub kick_angles: [f32; 3],
    pub gun_angles: [f32; 3],
    pub gun_offset: [f32; 3],
    pub gun_index: i32,
    pub gun_frame: i32,
    pub blend: [f32; 4],
    pub fov: f32,
    pub render_flags: i32,
    pub stats: [i16; 32],
}

/// Read a classic edict `entityState` from guest memory.
pub fn classic_entity_state(
    memory: &GuestMemory,
    edict: u64,
) -> Result<ClassicEntityState, String> {
    rd_ctx("entity number", || rd_i32(memory, edict))?;
    Ok(ClassicEntityState {
        number: rd_ctx("s.number", || rd_i32(memory, edict))?,
        origin: rd_ctx("s.origin", || rd_vec3(memory, edict + 4))?,
        angles: rd_ctx("s.angles", || rd_vec3(memory, edict + 16))?,
        old_origin: rd_ctx("s.old_origin", || rd_vec3(memory, edict + 28))?,
        model_indexes: [
            rd_ctx("s.modelindex", || rd_i32(memory, edict + 40))?,
            rd_ctx("s.modelindex2", || rd_i32(memory, edict + 44))?,
            rd_ctx("s.modelindex3", || rd_i32(memory, edict + 48))?,
            rd_ctx("s.modelindex4", || rd_i32(memory, edict + 52))?,
        ],
        frame: rd_ctx("s.frame", || rd_i32(memory, edict + 56))?,
        skin: rd_ctx("s.skinnum", || rd_i32(memory, edict + 60))?,
        effects: rd_ctx("s.effects", || rd_u32(memory, edict + 64))?,
        render_effects: rd_ctx("s.renderfx", || rd_i32(memory, edict + 68))?,
        solid: rd_ctx("s.solid", || rd_i32(memory, edict + 72))?,
        sound: rd_ctx("s.sound", || rd_i32(memory, edict + 76))?,
        event: rd_ctx("s.event", || rd_i32(memory, edict + 80))?,
    })
}

/// Read the classic `client` pointer from an edict (`None` when null).
pub fn classic_client_pointer(memory: &GuestMemory, edict: u64) -> Result<Option<u64>, String> {
    let raw = rd_ctx("client pointer", || {
        rd_u32(memory, edict + CLASSIC_CLIENT_PTR_OFFSET)
    })?;
    Ok(if raw == 0 { None } else { Some(raw as u64) })
}

/// Read a classic `playerState` from guest memory at the client prefix.
pub fn classic_player_state(
    memory: &GuestMemory,
    client: u64,
) -> Result<ClassicPlayerState, String> {
    let shorts3 = |offset: u64| -> Result<[i16; 3], String> {
        Ok([
            rd_ctx("player shorts", || rd_i16(memory, client + offset))?,
            rd_ctx("player shorts", || rd_i16(memory, client + offset + 2))?,
            rd_ctx("player shorts", || rd_i16(memory, client + offset + 4))?,
        ])
    };
    Ok(ClassicPlayerState {
        movement_type: rd_ctx("pm_type", || rd_i32(memory, client))?,
        origin_eighths: {
            let s = shorts3(4)?;
            [s[0] as i32, s[1] as i32, s[2] as i32]
        },
        velocity_eighths: {
            let s = shorts3(10)?;
            [s[0] as i32, s[1] as i32, s[2] as i32]
        },
        movement_flags: rd_ctx("pm_flags", || rd_u8(memory, client + 16))?,
        time_eight_milliseconds: rd_ctx("pm_time", || rd_u8(memory, client + 17))?,
        gravity: rd_ctx("gravity", || rd_i16(memory, client + 18))?,
        delta_angle_shorts: shorts3(20)?,
        view_angles: rd_ctx("viewangles", || rd_vec3(memory, client + 28))?,
        view_offset: rd_ctx("viewoffset", || rd_vec3(memory, client + 40))?,
        kick_angles: rd_ctx("kick_angles", || rd_vec3(memory, client + 52))?,
        gun_angles: rd_ctx("gunangles", || rd_vec3(memory, client + 64))?,
        gun_offset: rd_ctx("gunoffset", || rd_vec3(memory, client + 76))?,
        gun_index: rd_ctx("gunindex", || rd_i32(memory, client + 88))?,
        gun_frame: rd_ctx("gunframe", || rd_i32(memory, client + 92))?,
        blend: [
            rd_ctx("blend", || rd_f32(memory, client + 96))?,
            rd_ctx("blend", || rd_f32(memory, client + 100))?,
            rd_ctx("blend", || rd_f32(memory, client + 104))?,
            rd_ctx("blend", || rd_f32(memory, client + 108))?,
        ],
        fov: rd_ctx("fov", || rd_f32(memory, client + 112))?,
        render_flags: rd_ctx("rdflags", || rd_i32(memory, client + 116))?,
        stats: {
            let mut stats = [0i16; 32];
            for (slot, value) in stats.iter_mut().enumerate() {
                let offset = client + 120 + (slot as u64) * 2;
                *value = rd_ctx("stats", || rd_i16(memory, offset))?;
            }
            stats
        },
    })
}

/// `playerGrounded` over guest memory: client `pm_flags` bit 2.
pub fn classic_player_grounded(memory: &GuestMemory, client: u64) -> Result<bool, String> {
    let flags = rd_ctx("pm_flags", || rd_u8(memory, client + 16))?;
    Ok((flags & 4) != 0)
}

/// `playerView` over guest memory: `{viewOffset, crouched}`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicPlayerView {
    pub view_offset: [f32; 3],
    pub crouched: bool,
}

pub fn classic_player_view(memory: &GuestMemory, client: u64) -> Result<ClassicPlayerView, String> {
    let flags = rd_ctx("pm_flags", || rd_u8(memory, client + 16))?;
    Ok(ClassicPlayerView {
        view_offset: rd_ctx("viewoffset", || rd_vec3(memory, client + 40))?,
        crouched: (flags & 1) != 0,
    })
}

/// `setPlayerViewRoll` over guest memory: writes `roll` at
/// `client + viewAnglesOffset + 8` (the z view-angle). The classic
/// profile offset 3652 is private-gclient relative; the public prefix
/// writes the equivalent public `viewangles` slot (+8).
pub fn classic_set_player_view_roll(
    memory: &mut GuestMemory,
    client: u64,
    roll: f32,
) -> Result<(), String> {
    let address = client + 28 + 8;
    memory
        .write_bytes(address, &roll.to_le_bytes())
        .map(|_| ())
        .map_err(|e| format!("guest view-roll write at {address:#x} failed: {e:?}"))
}

/// Classic client ping (`records.ts` offset 184 in the prefix).
pub fn classic_client_ping(memory: &GuestMemory, client: u64) -> Result<i32, String> {
    rd_ctx("ping", || rd_i32(memory, client + 184))
}

pub fn classic_set_client_ping(
    memory: &mut GuestMemory,
    client: u64,
    ping: i32,
) -> Result<(), String> {
    memory
        .write_bytes(client + 184, &ping.to_le_bytes())
        .map(|_| ())
        .map_err(|e| format!("guest ping write failed: {e:?}"))
}

// ---------------------------------------------------------------------------
// Rerelease live decode (`RereleasePublicEdict` over `MappedGuestMemory`).
// Field offsets are the field-packed `layouts.ts` values computed for this
// port (entity_state_t @ s.*, pmove_state_t @ ps.pmove.*, edict_shared_t
// @ client/sv/inuse/.../owner). Pointer width is 8 (x86-64).
// ---------------------------------------------------------------------------

/// Rerelease entity state (`RereleasePublicEdict.state`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseEntityState {
    pub number: u32,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub old_origin: [f32; 3],
    pub model_indexes: [i32; 4],
    pub frame: i32,
    pub skin: i32,
    pub effects: u64,
    pub render_effects: u32,
    pub solid: u32,
    pub sound: i32,
    pub event: u8,
    pub alpha: f32,
    pub scale: f32,
    pub instance_bits: u8,
    pub loop_volume: f32,
    pub loop_attenuation: f32,
    pub owner: i32,
    pub old_frame: i32,
}

/// Rerelease player state (`readRereleasePlayerState`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleasePlayerState {
    pub movement_type: i32,
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    pub movement_flags: u16,
    pub time_milliseconds: u16,
    pub gravity: i16,
    pub delta_angles: [f32; 3],
    pub view_height: i8,
    pub view_angles: [f32; 3],
    pub view_offset: [f32; 3],
    pub kick_angles: [f32; 3],
    pub gun_angles: [f32; 3],
    pub gun_offset: [f32; 3],
    pub gun_index: i32,
    pub gun_skin: i32,
    pub gun_frame: i32,
    pub gun_rate: i32,
    pub screen_blend: [f32; 4],
    pub damage_blend: [f32; 4],
    pub fov: f32,
    pub render_flags: u8,
    pub stats: [i16; 64],
    pub team_id: u8,
}

/// Read a rerelease `entityState` (`s.*` at the edict base).
pub fn rerelease_entity_state(
    memory: &GuestMemory,
    edict: u64,
) -> Result<RereleaseEntityState, String> {
    Ok(RereleaseEntityState {
        number: rd_ctx("s.number", || rd_u32(memory, edict))?,
        origin: rd_ctx("s.origin", || rd_vec3(memory, edict + 4))?,
        angles: rd_ctx("s.angles", || rd_vec3(memory, edict + 16))?,
        old_origin: rd_ctx("s.old_origin", || rd_vec3(memory, edict + 28))?,
        model_indexes: [
            rd_ctx("s.modelindex", || rd_i32(memory, edict + 40))?,
            rd_ctx("s.modelindex2", || rd_i32(memory, edict + 44))?,
            rd_ctx("s.modelindex3", || rd_i32(memory, edict + 48))?,
            rd_ctx("s.modelindex4", || rd_i32(memory, edict + 52))?,
        ],
        frame: rd_ctx("s.frame", || rd_i32(memory, edict + 56))?,
        skin: rd_ctx("s.skinnum", || rd_i32(memory, edict + 60))?,
        effects: rd_ctx("s.effects", || rd_u64(memory, edict + 64))?,
        render_effects: rd_ctx("s.renderfx", || rd_u32(memory, edict + 72))?,
        solid: rd_ctx("s.solid", || rd_u32(memory, edict + 76))?,
        sound: rd_ctx("s.sound", || rd_i32(memory, edict + 80))?,
        event: rd_ctx("s.event", || rd_u8(memory, edict + 84))?,
        alpha: rd_ctx("s.alpha", || rd_f32(memory, edict + 88))?,
        scale: rd_ctx("s.scale", || rd_f32(memory, edict + 92))?,
        instance_bits: rd_ctx("s.instance_bits", || rd_u8(memory, edict + 96))?,
        loop_volume: rd_ctx("s.loop_volume", || rd_f32(memory, edict + 100))?,
        loop_attenuation: rd_ctx("s.loop_attenuation", || rd_f32(memory, edict + 104))?,
        owner: rd_ctx("s.owner", || rd_i32(memory, edict + 108))?,
        old_frame: rd_ctx("s.old_frame", || rd_i32(memory, edict + 112))?,
    })
}

/// Read the rerelease `client` pointer (8-byte) from an edict.
pub fn rerelease_client_pointer(memory: &GuestMemory, edict: u64) -> Result<Option<u64>, String> {
    let raw = rd_ctx("client pointer", || rd_u64(memory, edict + 120))?;
    Ok(if raw == 0 { None } else { Some(raw) })
}

/// Read a rerelease `playerState` (`ps.*` at the client base).
pub fn rerelease_player_state(
    memory: &GuestMemory,
    client: u64,
) -> Result<RereleasePlayerState, String> {
    Ok(RereleasePlayerState {
        movement_type: rd_ctx("ps.pmove.pm_type", || rd_i32(memory, client))?,
        origin: rd_ctx("ps.pmove.origin", || rd_vec3(memory, client + 4))?,
        velocity: rd_ctx("ps.pmove.velocity", || rd_vec3(memory, client + 16))?,
        movement_flags: rd_ctx("ps.pmove.pm_flags", || rd_u16(memory, client + 28))?,
        time_milliseconds: rd_ctx("ps.pmove.pm_time", || rd_u16(memory, client + 30))?,
        gravity: rd_ctx("ps.pmove.gravity", || rd_i16(memory, client + 32))?,
        delta_angles: rd_ctx("ps.pmove.delta_angles", || rd_vec3(memory, client + 36))?,
        view_height: {
            let b = mem_bytes(memory, client + 48, 1)?;
            b[0] as i8
        },
        view_angles: rd_ctx("ps.viewangles", || rd_vec3(memory, client + 52))?,
        view_offset: rd_ctx("ps.viewoffset", || rd_vec3(memory, client + 64))?,
        kick_angles: rd_ctx("ps.kick_angles", || rd_vec3(memory, client + 76))?,
        gun_angles: rd_ctx("ps.gunangles", || rd_vec3(memory, client + 88))?,
        gun_offset: rd_ctx("ps.gunoffset", || rd_vec3(memory, client + 100))?,
        gun_index: rd_ctx("ps.gunindex", || rd_i32(memory, client + 112))?,
        gun_skin: rd_ctx("ps.gunskin", || rd_i32(memory, client + 116))?,
        gun_frame: rd_ctx("ps.gunframe", || rd_i32(memory, client + 120))?,
        gun_rate: rd_ctx("ps.gunrate", || rd_i32(memory, client + 124))?,
        screen_blend: [
            rd_ctx("screen_blend", || rd_f32(memory, client + 128))?,
            rd_ctx("screen_blend", || rd_f32(memory, client + 132))?,
            rd_ctx("screen_blend", || rd_f32(memory, client + 136))?,
            rd_ctx("screen_blend", || rd_f32(memory, client + 140))?,
        ],
        damage_blend: [
            rd_ctx("damage_blend", || rd_f32(memory, client + 144))?,
            rd_ctx("damage_blend", || rd_f32(memory, client + 148))?,
            rd_ctx("damage_blend", || rd_f32(memory, client + 152))?,
            rd_ctx("damage_blend", || rd_f32(memory, client + 156))?,
        ],
        fov: rd_ctx("ps.fov", || rd_f32(memory, client + 160))?,
        render_flags: rd_ctx("ps.rdflags", || rd_u8(memory, client + 164))?,
        stats: {
            let mut stats = [0i16; 64];
            for (slot, value) in stats.iter_mut().enumerate() {
                let offset = client + 166 + (slot as u64) * 2;
                *value = rd_ctx("stats", || rd_i16(memory, offset))?;
            }
            stats
        },
        team_id: rd_ctx("ps.team_id", || rd_u8(memory, client + 294))?,
    })
}

/// Rerelease `playerMovementFlags` (`ps.pmove.pm_flags`).
pub fn rerelease_player_movement_flags(memory: &GuestMemory, client: u64) -> Result<u16, String> {
    rd_ctx("ps.pmove.pm_flags", || rd_u16(memory, client + 28))
}

/// Rerelease `playerVelocity` (`ps.pmove.velocity`).
pub fn rerelease_player_velocity(memory: &GuestMemory, client: u64) -> Result<[f32; 3], String> {
    rd_ctx("ps.pmove.velocity", || rd_vec3(memory, client + 16))
}

/// Rerelease `playerView` (`viewOffset`, `viewHeight`, `movementFlags`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleasePlayerView {
    pub view_offset: [f32; 3],
    pub view_height: i8,
    pub movement_flags: u16,
}

pub fn rerelease_player_view(
    memory: &GuestMemory,
    client: u64,
) -> Result<RereleasePlayerView, String> {
    Ok(RereleasePlayerView {
        view_offset: rd_ctx("ps.viewoffset", || rd_vec3(memory, client + 64))?,
        view_height: {
            let b = mem_bytes(memory, client + 48, 1)?;
            b[0] as i8
        },
        movement_flags: rd_ctx("ps.pmove.pm_flags", || rd_u16(memory, client + 28))?,
    })
}

/// Rerelease `playerGrounded`: `playerMovementFlags & 4`.
pub fn rerelease_player_grounded(memory: &GuestMemory, client: u64) -> Result<bool, String> {
    Ok((rerelease_player_movement_flags(memory, client)? & 4) != 0)
}

/// Rerelease `ping`/`setPing` (`ping` @ 296 in `gclient_shared_t`).
pub fn rerelease_client_ping(memory: &GuestMemory, client: u64) -> Result<i32, String> {
    rd_ctx("ping", || rd_i32(memory, client + 296))
}

pub fn rerelease_set_client_ping(
    memory: &mut GuestMemory,
    client: u64,
    ping: i32,
) -> Result<(), String> {
    if !(0..=0x7fff_ffff).contains(&ping) {
        return Err("Invalid API2023 ping".to_string());
    }
    memory
        .write_bytes(client + 296, &ping.to_le_bytes())
        .map(|_| ())
        .map_err(|e| format!("guest ping write failed: {e:?}"))
}

/// Rerelease edict link fields (`inuse`, `linkcount`, `areanum(s)`,
/// `svflags`, `mins`/`maxs`, `solid`, `owner`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleaseLinkView {
    pub inuse: u8,
    pub linked: u8,
    pub linkcount: i32,
    pub areanum: i32,
    pub areanum2: i32,
    pub server_flags: u32,
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub solid: u8,
    pub owner: Option<u64>,
}

pub fn rerelease_link_view(memory: &GuestMemory, edict: u64) -> Result<RereleaseLinkView, String> {
    Ok(RereleaseLinkView {
        inuse: rd_ctx("inuse", || rd_u8(memory, edict + 1376))?,
        linked: rd_ctx("linked", || rd_u8(memory, edict + 1377))?,
        linkcount: rd_ctx("linkcount", || rd_i32(memory, edict + 1380))?,
        areanum: rd_ctx("areanum", || rd_i32(memory, edict + 1384))?,
        areanum2: rd_ctx("areanum2", || rd_i32(memory, edict + 1388))?,
        server_flags: rd_ctx("svflags", || rd_u32(memory, edict + 1392))?,
        mins: rd_ctx("mins", || rd_vec3(memory, edict + 1396))?,
        maxs: rd_ctx("maxs", || rd_vec3(memory, edict + 1408))?,
        solid: rd_ctx("solid", || rd_u8(memory, edict + 1456))?,
        owner: {
            let raw = rd_ctx("owner", || rd_u64(memory, edict + 1464))?;
            if raw == 0 {
                None
            } else {
                Some(raw)
            }
        },
    })
}

/// `rereleaseLinkBounds` (`spatial.ts`): brush envelope for solid 3 with
/// rotation, plus one-unit padding (float32-rounded).
pub fn rerelease_link_bounds(
    origin: [f32; 3],
    angles: [f32; 3],
    mins: [f32; 3],
    maxs: [f32; 3],
    solid: u8,
) -> ([f32; 3], [f32; 3]) {
    let (mut min, mut max) = (mins, maxs);
    if solid == 3 && (angles[0] != 0.0 || angles[1] != 0.0 || angles[2] != 0.0) {
        let extent = [min[0], min[1], min[2], max[0], max[1], max[2]]
            .iter()
            .map(|v| v.abs())
            .fold(0.0f32, f32::max);
        min = [-extent, -extent, -extent];
        max = [extent, extent, extent];
    }
    // TS: fround(fround(origin + min) - 1). Rust f32 is IEEE-754 binary32,
    // so plain ops reproduce Math.fround for these values.
    let link_min = [
        (origin[0] + min[0]) - 1.0,
        (origin[1] + min[1]) - 1.0,
        (origin[2] + min[2]) - 1.0,
    ];
    let link_max = [
        (origin[0] + max[0]) + 1.0,
        (origin[1] + max[1]) + 1.0,
        (origin[2] + max[2]) + 1.0,
    ];
    (link_min, link_max)
}

/// `rereleaseNetworkSolid` (`spatial.ts`): model 31, else 0 except the
/// packed box encoding for solid 2.
pub fn rerelease_network_solid(
    mins: [f32; 3],
    maxs: [f32; 3],
    solid: u8,
    server_flags: u32,
) -> u32 {
    if solid == 3 {
        return 31;
    }
    if solid != 2
        || (server_flags & 2) != 0
        || (mins[0] == maxs[0] && mins[1] == maxs[1] && mins[2] == maxs[2])
    {
        return 0;
    }
    let clamp = |value: f32, minimum: i32| (value.trunc() as i32).clamp(minimum, 255);
    let packed = ((clamp(maxs[2] + 32.0, 0) as u32) << 24)
        | ((clamp(-mins[2], 0) as u32) << 16)
        | ((clamp(maxs[1], 1) as u32) << 8)
        | (clamp(maxs[0], 1) as u32);
    if packed == 31 {
        0
    } else {
        packed
    }
}

/// Classic `linkBody` collision contents by solid/flags.
pub fn classic_link_contents(solid: i32, flags: i32) -> u32 {
    if solid == 3 {
        1
    } else if (flags & 2) != 0 {
        0x400_0000
    } else {
        0x200_0000
    }
}

/// Rerelease `prepareLink` contents by solid/flags.
pub fn rerelease_link_contents(solid: u8, flags: u32) -> u32 {
    if solid == 0 {
        0
    } else if solid == 3 {
        1
    } else if (flags & 2) != 0 {
        0x400_0000
    } else if (flags & 8) != 0 {
        0x4000_0000
    } else if (flags & 128) != 0 {
        0x8000_0000
    } else {
        0x200_0000
    }
}

// ---------------------------------------------------------------------------
// Live message/print/sound execution (`message`/`print`/`sound` over
// `ByteWriter` + the EventRing queues).
// ---------------------------------------------------------------------------

/// Classic `WriteString`/`WritePosition`/`WriteDir` argument readers.
/// `pointer` is the guest address of the string/vector, `memory` the guest
/// image; `null_pointer` models the guest null.
pub fn classic_write_string(
    buffer: &mut ByteWriter,
    memory: &GuestMemory,
    pointer: Option<u64>,
) -> Result<(), String> {
    match pointer {
        None => buffer.string(""),
        Some(address) => {
            let text = read_classic_string_at(memory, address, 65536)?;
            buffer.string(&text);
        }
    }
    Ok(())
}

pub fn classic_write_position(
    buffer: &mut ByteWriter,
    memory: &GuestMemory,
    pointer: u64,
) -> Result<(), String> {
    let v = read_classic_vector_at(memory, pointer)?;
    buffer.pos([v[0] as f64, v[1] as f64, v[2] as f64]);
    Ok(())
}

pub fn classic_write_dir(
    buffer: &mut ByteWriter,
    memory: &GuestMemory,
    pointer: Option<u64>,
) -> Result<(), String> {
    match pointer {
        None => buffer.byte(0),
        Some(address) => {
            let v = read_classic_vector_at(memory, address)?;
            buffer.dir([v[0] as f64, v[1] as f64, v[2] as f64]);
        }
    }
    Ok(())
}

fn read_classic_string_at(
    memory: &GuestMemory,
    address: u64,
    maximum: usize,
) -> Result<String, String> {
    let mut text = Vec::new();
    for index in 0..maximum {
        let byte = rd_u8(memory, address + index as u64)?;
        if byte == 0 {
            return Ok(String::from_utf8_lossy(&text).into_owned());
        }
        text.push(byte);
    }
    Err(format!("Unterminated API 3 string at 0x{address:x}"))
}

fn read_classic_vector_at(memory: &GuestMemory, address: u64) -> Result<[f32; 3], String> {
    rd_ctx("classic vector", || rd_vec3(memory, address))
}

/// Classic `print` destination mapping (`print` in TS).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClassicPrintDestination {
    Broadcast,
    Debug,
    Client,
    Center,
}

impl ClassicPrintDestination {
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "broadcast" => Some(Self::Broadcast),
            "debug" => Some(Self::Debug),
            "client" => Some(Self::Client),
            "center" => Some(Self::Center),
            _ => None,
        }
    }
}

/// Classic print gate: `debug` (or `client` with null entity) goes to the
/// host printer; non-broadcast with null entity is dropped; center vs
/// regular selects the packet opcode. `RejectedNonClient` is the TS throw
/// (`"API 3 cprintf on non-client edict"`) for a regular client print to a
/// non-client edict; a center print to a non-client is silently dropped.
pub enum ClassicPrintOutcome {
    HostPrint(String),
    Dropped,
    RejectedNonClient(String),
    Packet {
        audience: ClassicGuestAudience,
        bytes: Vec<u8>,
    },
}

pub fn classic_execute_print(
    destination: ClassicPrintDestination,
    has_entity: bool,
    accepts_client: bool,
    slot: Option<i32>,
    level: i64,
    text: &str,
) -> ClassicPrintOutcome {
    match destination {
        ClassicPrintDestination::Debug => return ClassicPrintOutcome::HostPrint(text.to_string()),
        ClassicPrintDestination::Client if !has_entity => {
            return ClassicPrintOutcome::HostPrint(text.to_string())
        }
        ClassicPrintDestination::Broadcast => {}
        _ => {
            if !has_entity {
                return ClassicPrintOutcome::Dropped;
            }
            if !accepts_client {
                if destination == ClassicPrintDestination::Center {
                    return ClassicPrintOutcome::Dropped;
                }
                return ClassicPrintOutcome::RejectedNonClient(
                    "API 3 cprintf on non-client edict".to_string(),
                );
            }
        }
    }
    let center = destination == ClassicPrintDestination::Center;
    let bytes = print_packet(center, level, text);
    let audience = match destination {
        ClassicPrintDestination::Broadcast => ClassicGuestAudience::Multicast {
            origin: [0.0, 0.0, 0.0],
            scope: "all".to_string(),
        },
        _ => ClassicGuestAudience::Unicast {
            slot: slot.unwrap_or(0),
        },
    };
    ClassicPrintOutcome::Packet { audience, bytes }
}

/// Classic `sound` packet execution: builds the 9/lay bytes into
/// `buffer` and returns the multicast destination for `enqueue`.
pub fn classic_execute_sound(
    buffer: &mut ByteWriter,
    explicit_origin: Option<[f64; 3]>,
    slot: i32,
    entity_origin: [f64; 3],
    positioned: bool,
    channel: i64,
    index: i64,
    volume: f64,
    attenuation: f64,
    offset: f64,
) -> Result<i64, String> {
    if !(0.0..=1.0).contains(&volume)
        || !(0.0..=4.0).contains(&attenuation)
        || !(0.0..=0.255).contains(&offset)
    {
        return Err("API 3 sound parameters outside source ranges".to_string());
    }
    let origin = explicit_origin.unwrap_or(entity_origin);
    let flags = classic_sound_flags(volume, attenuation, positioned, offset);
    buffer.byte(9);
    buffer.byte(flags);
    buffer.byte(index);
    if (flags & 1) != 0 {
        buffer.byte((volume * 255.0) as i64);
    }
    if (flags & 2) != 0 {
        buffer.byte((attenuation * 64.0) as i64);
    }
    if (flags & 16) != 0 {
        buffer.byte((offset * 1000.0) as i64);
    }
    buffer.short(((slot << 3) | ((channel as i32) & 7)) as i64);
    if positioned {
        buffer.pos(origin);
    }
    Ok(classic_sound_destination(channel, attenuation))
}

/// Rerelease `print` execution (`broadcast` vs uni-cast + opcode).
/// Returns the packet bytes, or `None` for the host-print and dropped
/// cases (see [`rerelease_execute_print_outcome`] for the distinction).
pub fn rerelease_execute_print(
    broadcast: bool,
    center: bool,
    slot: Option<i32>,
    accepts_client: bool,
    level: i64,
    text: &str,
) -> Option<Vec<u8>> {
    match rerelease_execute_print_outcome(broadcast, center, slot, accepts_client, level, text) {
        RereleasePrintOutcome::Packet { bytes, .. } => Some(bytes),
        RereleasePrintOutcome::HostPrint(_) | RereleasePrintOutcome::Dropped => None,
    }
}

/// Rerelease `sound` packet execution (`positioned` is always true).
pub fn rerelease_execute_sound(
    buffer: &mut ByteWriter,
    volume: f64,
    attenuation: f64,
    time_offset: f64,
    sound_index: i64,
    entity_slot: Option<i32>,
    channel: i64,
    origin: [f64; 3],
) -> Result<i64, String> {
    if !rerelease_sound_params_ok(volume, attenuation, time_offset, sound_index) {
        return Err("Invalid API2023 sound arguments".to_string());
    }
    let flags = rerelease_sound_flags(
        entity_slot.is_some(),
        volume,
        attenuation,
        time_offset,
        sound_index,
    );
    buffer.byte(9);
    buffer.byte(flags);
    if (flags & 32) != 0 {
        buffer.short(sound_index);
    } else {
        buffer.byte(sound_index);
    }
    if (flags & 1) != 0 {
        buffer.byte((volume * 255.0) as i64);
    }
    if (flags & 2) != 0 {
        buffer.byte((attenuation * 64.0) as i64);
    }
    if (flags & 16) != 0 {
        buffer.byte((time_offset * 1000.0) as i64);
    }
    if let Some(slot) = entity_slot {
        buffer.short(((slot << 3) | ((channel as i32) & 7)) as i64);
    }
    buffer.float(origin[0]);
    buffer.float(origin[1]);
    buffer.float(origin[2]);
    Ok(flags)
}

/// Rerelease `invoke` import classification: the void-handled names
/// (`Broadcast_Print`/`Client_Print`/`Center_Print`/`Loc_Print`/
/// `DebugGraph`/`SendToClipBoard`/`Info_*`/message writes) vs fall through.
pub enum RereleaseInvokeAction {
    PrintBroadcast {
        level: i64,
        text: String,
    },
    PrintClient {
        slot: Option<i32>,
        level: i64,
        text: String,
    },
    PrintCenter {
        slot: Option<i32>,
        text: String,
    },
    DebugGraph {
        value: f64,
        color: i64,
    },
    Detached,
    InfoRemove {
        address: u64,
        key: String,
    },
    InfoSet {
        address: u64,
        key: String,
        value: String,
    },
    FallThrough,
}

pub fn rerelease_invoke_classify(name: &str) -> Option<RereleaseInvokeAction> {
    match name {
        "Broadcast_Print" => Some(RereleaseInvokeAction::PrintBroadcast {
            level: 0,
            text: String::new(),
        }),
        "Client_Print" => Some(RereleaseInvokeAction::PrintClient {
            slot: None,
            level: 0,
            text: String::new(),
        }),
        "Center_Print" => Some(RereleaseInvokeAction::PrintCenter {
            slot: None,
            text: String::new(),
        }),
        "DebugGraph" => Some(RereleaseInvokeAction::DebugGraph {
            value: 0.0,
            color: 0,
        }),
        "SendToClipBoard" => Some(RereleaseInvokeAction::Detached),
        "Info_RemoveKey" => Some(RereleaseInvokeAction::InfoRemove {
            address: 0,
            key: String::new(),
        }),
        "Info_SetValueForKey" => Some(RereleaseInvokeAction::InfoSet {
            address: 0,
            key: String::new(),
            value: String::new(),
        }),
        "WriteChar" | "WriteByte" | "WriteShort" | "WriteLong" | "WriteFloat" | "WriteAngle"
        | "WritePosition" | "WriteDir" | "WriteString" | "WriteEntity" | "unicast"
        | "multicast" | "sound" | "positioned_sound" | "local_sound" | "Loc_Print" => {
            Some(RereleaseInvokeAction::Detached)
        }
        _ => None,
    }
}

/// Localization argument count gate (`Loc_Print`: 0..=8).
pub fn loc_print_count_ok(count: i64) -> Result<(), String> {
    if !(0..=8).contains(&count) {
        return Err("API2023 localization argument count".to_string());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Live services state (classic + rerelease): configstrings, resources,
// message queue, loading/frame gates, world link metadata, appearance.
// ---------------------------------------------------------------------------

/// Classic world-link metadata (`worldLink`).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldLinkMetadata {
    pub clusters: Option<Vec<i32>>,
    pub headnode: i32,
    pub areas: [i32; 2],
}

/// `worldLink` over scene leaves: `clusters` is `None` on overflow
/// (`> 16` clusters, `>= 128` leaves, or overflow flag).
pub fn world_link_from_leaves(
    leaves: &[(i32, i32)],
    overflow: bool,
    topnode: i32,
) -> WorldLinkMetadata {
    let mut clusters: Vec<i32> = Vec::new();
    let mut first = 0;
    let mut second = 0;
    for &(area, cluster) in leaves {
        if area != 0 {
            if first != 0 && first != area {
                second = area;
            } else {
                first = area;
            }
        }
        if cluster >= 0 && !clusters.contains(&cluster) {
            clusters.push(cluster);
        }
    }
    WorldLinkMetadata {
        clusters: if overflow || leaves.len() >= 128 || clusters.len() > 16 {
            None
        } else {
            Some(clusters)
        },
        headnode: topnode,
        areas: [first, second],
    }
}

/// Rerelease link metadata adds `firstCluster` for `entityInfo`.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseLinkMetadata {
    pub clusters: Option<Vec<i32>>,
    pub first_cluster: i32,
    pub headnode: i32,
    pub areas: [i32; 2],
}

pub fn rerelease_link_from_leaves(
    leaves: &[(i32, i32)],
    overflow: bool,
    topnode: i32,
) -> RereleaseLinkMetadata {
    let base = world_link_from_leaves(leaves, overflow, topnode);
    let first_cluster = base
        .clusters
        .as_ref()
        .and_then(|clusters| clusters.first().copied())
        .unwrap_or(0);
    RereleaseLinkMetadata {
        clusters: base.clusters,
        first_cluster,
        headnode: base.headnode,
        areas: base.areas,
    }
}

/// Classic `modelAppearance` over configstrings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelAppearance {
    pub path: String,
    pub skin: i32,
    pub skin_path: Option<String>,
    pub attached_models: Vec<String>,
}

pub fn classic_model_appearance(
    model_indexes: [i32; 4],
    skin: i32,
    resource: &dyn Fn(i32) -> String,
    configstring: &dyn Fn(i32) -> String,
) -> ModelAppearance {
    if model_indexes.iter().all(|index| *index != 255) {
        return ModelAppearance {
            path: resource(model_indexes[0]),
            skin,
            skin_path: None,
            attached_models: model_indexes[1..]
                .iter()
                .map(|index| resource(*index))
                .collect(),
        };
    }
    let value = {
        let text = configstring(1312 + (skin & 255));
        if text.is_empty() {
            "player\\male/grunt".to_string()
        } else {
            text
        }
    };
    let (model, skin_name) = split_appearance(&value);
    let mut weapons = vec!["weapon.md2".to_string()];
    for index in 1..256 {
        let name = resource(index);
        if name.starts_with('#') && weapons.len() < 20 {
            weapons.push(name[1..].to_string());
        }
    }
    let weapon = weapons
        .get(((skin as usize) >> 8) & 255)
        .cloned()
        .unwrap_or_else(|| "weapon.md2".to_string());
    ModelAppearance {
        path: if model_indexes[0] == 255 {
            format!("players/{model}/tris.md2")
        } else {
            resource(model_indexes[0])
        },
        skin: if model_indexes[0] == 255 { 0 } else { skin },
        skin_path: if model_indexes[0] == 255 {
            Some(format!("players/{model}/{skin_name}.pcx"))
        } else {
            None
        },
        attached_models: model_indexes[1..]
            .iter()
            .map(|index| {
                if *index == 255 {
                    format!("players/{model}/{weapon}")
                } else {
                    resource(*index)
                }
            })
            .collect(),
    }
}

/// Rerelease `appearance` over the weapon-model table.
pub fn rerelease_model_appearance(
    model_indexes: [i32; 4],
    skin: i32,
    resource: &dyn Fn(i32) -> String,
    configstring: &dyn Fn(i32) -> String,
    weapon_models: &[String],
) -> ModelAppearance {
    if model_indexes.iter().all(|index| *index != 255) {
        return ModelAppearance {
            path: resource(model_indexes[0]),
            skin,
            skin_path: None,
            attached_models: model_indexes[1..]
                .iter()
                .map(|index| resource(*index))
                .collect(),
        };
    }
    let value = {
        let text = configstring(11582 + (skin & 255));
        if text.is_empty() {
            "player\\male/grunt".to_string()
        } else {
            text
        }
    };
    let (model, skin_name) = split_appearance(&value);
    let weapon = weapon_models
        .get(((skin as usize) >> 8) & 255)
        .cloned()
        .unwrap_or_else(|| "weapon.md2".to_string());
    ModelAppearance {
        path: if model_indexes[0] == 255 {
            format!("players/{model}/tris.md2")
        } else {
            resource(model_indexes[0])
        },
        skin: if model_indexes[0] == 255 { 0 } else { skin },
        skin_path: if model_indexes[0] == 255 {
            Some(format!("players/{model}/{skin_name}.pcx"))
        } else {
            None
        },
        attached_models: model_indexes[1..]
            .iter()
            .map(|index| {
                if *index == 255 {
                    format!("players/{model}/{weapon}")
                } else {
                    resource(*index)
                }
            })
            .collect(),
    }
}

/// `publishEntities` model row (`alpha`/`scale` defaults).
#[derive(Clone, Debug, PartialEq)]
pub struct PublishRow {
    pub path: String,
    pub attached_models: Vec<String>,
    pub frame: i32,
    pub old_frame: i32,
    pub scale: f64,
    pub alpha: f64,
    pub skin: i32,
    pub effects: u64,
    pub render_flags: i64,
}

pub fn publish_row(
    appearance: &ModelAppearance,
    frame: i32,
    old_frame: i32,
    scale: f64,
    alpha: f64,
    effects: u64,
    render_effects: i64,
) -> PublishRow {
    PublishRow {
        path: appearance.path.clone(),
        attached_models: appearance.attached_models.clone(),
        frame,
        old_frame,
        scale: model_scale(scale),
        alpha: model_alpha(alpha, render_effects),
        skin: appearance.skin,
        effects,
        render_flags: render_effects,
    }
}

/// Rerelease `RereleaseGuestServices` live state: configstrings,
/// weapon models, link metadata, server frame, message queue.
pub struct RereleaseServicesState {
    pub configstrings: HashMap<i32, String>,
    pub resource_names: HashMap<String, HashMap<i32, String>>,
    pub weapon_models: HashMap<i32, String>,
    pub links: HashMap<u32, RereleaseLinkMetadata>,
    pub queue: RereleaseMessageQueue,
    pub loading: bool,
    pub frame: i64,
    pub binding: RereleaseGuestBinding,
}

impl RereleaseServicesState {
    pub fn new() -> Self {
        Self {
            configstrings: HashMap::new(),
            resource_names: HashMap::new(),
            weapon_models: HashMap::new(),
            links: HashMap::new(),
            queue: RereleaseMessageQueue::new(),
            loading: true,
            frame: 0,
            binding: RereleaseGuestBinding::new(),
        }
    }

    /// Mirror `RereleaseGuestServices.bindHost(host)`: double-bind /
    /// memory-mismatch guard, then the single `RereleaseCombatBindings`
    /// leg. The live `RereleaseQ2GuestHost` + `MappedGuestMemory` link
    /// stays host-bound.
    pub fn bind_host(&mut self, memory_key: u64) -> Result<(), String> {
        self.binding.bind(memory_key)
    }

    /// `notarget(slot)` gate: `None` when combat was never bound or the
    /// world profile is missing. The flag read is host-bound via
    /// `RereleaseCombatBindings::notarget`.
    pub fn notarget(
        &self,
        has_world_profile: bool,
        flags: u32,
        notarget_mask: u32,
    ) -> Option<bool> {
        rerelease_notarget_eval(
            self.binding.combat_present(),
            has_world_profile,
            flags,
            notarget_mask,
        )
    }

    pub fn complete_spawn(&mut self) {
        self.loading = false;
    }

    /// `beginFrame`: prunes links whose actor died (`live` check is the
    /// caller; this prunes the given dead set).
    pub fn begin_frame(&mut self, frame: i64, live: &HashSet<u32>) {
        self.frame = frame;
        self.links.retain(|actor, _| live.contains(actor));
    }

    pub fn is_weapon_model(index: i32, value: &str) -> bool {
        index > RERELEASE_MODEL_BASE as i32
            && index < (RERELEASE_MODEL_BASE + RERELEASE_MODEL_COUNT) as i32
            && value.starts_with('#')
    }

    pub fn weapon_model_names(&self) -> Vec<String> {
        let mut names: Vec<String> = vec!["weapon.md2".to_string()];
        let mut entries: Vec<(i32, &String)> =
            self.weapon_models.iter().map(|(k, v)| (*k, v)).collect();
        entries.sort_by_key(|(index, _)| *index);
        names.extend(entries.into_iter().map(|(_, name)| name.clone()));
        names
    }

    pub fn validate_configstring(index: i32, value: &str) -> Result<(), String> {
        if index < 0 || index as usize >= RERELEASE_MAX_CONFIGSTRINGS || value.contains('\0') {
            return Err("Invalid API2023 configstring".to_string());
        }
        Ok(())
    }

    pub fn store_configstring(&mut self, index: i32, value: &str) {
        self.configstrings.insert(index, value.to_string());
        for kind in ["model", "sound", "image"] {
            if let Some((base, count)) = rerelease_resource_base(kind) {
                let slot = index - base as i32;
                if slot > 0 && slot < count as i32 {
                    self.resource_names
                        .entry(kind.to_string())
                        .or_default()
                        .insert(slot, value.to_string());
                    break;
                }
            }
        }
    }

    /// `setConfigstring` with de-duplication, weapon rebuild, and the
    /// post-load multicast packet.
    pub fn set_configstring(&mut self, index: i32, value: &str) -> Result<Option<Vec<u8>>, String> {
        Self::validate_configstring(index, value)?;
        if self.configstrings.get(&index) == Some(&value.to_string()) {
            return Ok(None);
        }
        self.store_configstring(index, value);
        self.weapon_models.remove(&index);
        if Self::is_weapon_model(index, value) {
            self.weapon_models.insert(index, value[1..].to_string());
        }
        if self.loading {
            return Ok(None);
        }
        Ok(Some(configstring_packet(index as usize, value)))
    }

    pub fn restore_configstrings(&mut self, values: &[(i32, &str)]) -> Result<(), String> {
        for (index, value) in values {
            Self::validate_configstring(*index, value)?;
        }
        self.configstrings.clear();
        self.weapon_models.clear();
        for table in self.resource_names.values_mut() {
            table.clear();
        }
        for (index, value) in values {
            self.store_configstring(*index, value);
            if Self::is_weapon_model(*index, value) {
                self.weapon_models.insert(*index, value[1..].to_string());
            }
        }
        Ok(())
    }

    pub fn resource(&self, kind: &str, index: i32) -> String {
        let base = rerelease_resource_base(kind)
            .map(|(base, _)| base as i32)
            .unwrap_or(0);
        self.configstrings
            .get(&(base + index))
            .cloned()
            .unwrap_or_default()
    }

    /// Mirror `resourceIndex(kind, name)` on the `RereleaseCoreServices`
    /// surface: find-or-allocate within the kind's window, surfacing the
    /// TS `"API2023 {kind} index overflow"` throw as `Err`.
    pub fn resource_index(&mut self, kind: &str, name: &str) -> Result<i32, String> {
        let (base, count) = rerelease_resource_base(kind)
            .ok_or_else(|| format!("API2023 {kind} index overflow"))?;
        if let Some(table) = self.resource_names.get(kind) {
            if let Some((slot, _)) = table.iter().find(|(_, v)| v.as_str() == name) {
                return Ok(*slot);
            }
        }
        let table = self.resource_names.entry(kind.to_string()).or_default();
        let slot = table
            .keys()
            .copied()
            .filter(|slot| *slot > 0 && *slot < count as i32)
            .max()
            .unwrap_or(0)
            + 1;
        if slot >= count as i32 {
            return Err(format!("API2023 {kind} index overflow"));
        }
        table.insert(slot, name.to_string());
        self.store_configstring(base as i32 + slot, name);
        Ok(slot)
    }

    pub fn seed_map(&mut self, map_path: &str, model_count: usize) {
        for table in self.resource_names.values_mut() {
            table.clear();
        }
        self.weapon_models.clear();
        for (index, value) in rerelease_seed_map(map_path, model_count) {
            self.store_configstring(index as i32, &value);
        }
    }

    pub fn rebind_world(&mut self, map_path: &str, model_count: usize) {
        self.loading = true;
        self.frame = 0;
        self.configstrings.clear();
        self.queue.reset();
        self.links.clear();
        self.seed_map(map_path, model_count);
    }
}

impl Default for RereleaseServicesState {
    fn default() -> Self {
        Self::new()
    }
}

/// Classic monster-proxy table (`#pendingProxies`/`#monsterProxies`/
/// `#proxyActors`): pending allocation, bound proxies with last-seen
/// health, and the slot→actor routing array.
///
/// TS owns `RawEntityView` (guest address + slot) for each stand-in;
/// this port keeps the same identity with `slot` + placeholder address
/// in `pending`, so callers can drive the guest `G_Spawn`/`syncProxyEdict`
/// writes through `quake_guest::q2_classic_mod_live::ClassicCombatBindings`
/// without this table faking a host invoke.
#[derive(Clone, Debug, Default)]
pub struct ClassicMonsterProxies {
    pub pending: HashMap<i32, i32>,
    pub bound: HashMap<u32, MonsterProxyEntry>,
    pub by_slot: HashMap<i32, u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonsterProxyEntry {
    pub slot: i32,
    pub health: f64,
}

/// Health loss a proxy sync must forward (`forwardMonsterProxyDamage`
/// delta leg): `None` when the guest health is not below the last seen.
pub fn proxy_damage_delta(last_health: f64, guest_health: f64) -> Option<f64> {
    if guest_health >= last_health {
        None
    } else {
        Some(last_health - guest_health)
    }
}

impl ClassicMonsterProxies {
    pub fn new() -> Self {
        Self::default()
    }

    /// `allocateMonsterProxy` bookkeeping leg: a guest `spawnProxyEdict`
    /// allocation reserves a slot in `#pendingProxies`. The guest
    /// `G_Spawn` invoke itself runs through `classic_proxy_spawn`
    /// (`GuestMemory` + `ClassicCombatBindings` invoke closure) and the
    /// caller resolves the view address to a slot via the host edict
    /// table; this records the slot so `bindMonsterProxy` can validate.
    ///
    /// Returns the slot when `has_combat` is true (TS returns `null`
    /// when `#combat` is null), otherwise `None` and no state change.
    pub fn allocate(&mut self, slot: i32, placeholder: i32, has_combat: bool) -> Option<i32> {
        if !has_combat {
            return None;
        }
        self.pending.insert(slot, placeholder);
        Some(slot)
    }

    /// `bindMonsterProxy(slot, actor)` bookkeeping: moves a pending slot
    /// to a bound entry with the shared combat health snapshot, wires the
    /// slot→actor routing (`#proxyActors[slot]`), and returns an error
    /// when the slot was never allocated — mirroring
    /// `throw new Error("Monster proxy slot was not allocated")`.
    /// The following `#syncMonsterProxy` guest write (`syncProxyEdict`)
    /// runs through `classic_proxy_sync` once the caller has read the
    /// body/combat snapshots from the SharedSimulation tables.
    pub fn bind(&mut self, slot: i32, actor: u32, initial_health: f64) -> Result<(), String> {
        if self.pending.remove(&slot).is_none() {
            return Err("Monster proxy slot was not allocated".to_string());
        }
        self.bound.insert(
            actor,
            MonsterProxyEntry {
                slot,
                health: initial_health,
            },
        );
        self.by_slot.insert(slot, actor);
        Ok(())
    }

    /// Single-proxy sync bookkeeping (`#syncMonsterProxy`): after the
    /// guest `syncProxyEdict` projection of body + combat into the edict,
    /// refresh the last-seen health. Missing entries are a no-op in TS
    /// (`if (entry === undefined || combat === null) return;`), kept here
    /// as `false` so the caller can skip the guest write.
    pub fn sync_one(&mut self, actor: u32, current_health: f64) -> bool {
        match self.bound.get_mut(&actor) {
            Some(entry) => {
                entry.health = current_health;
                true
            }
            None => false,
        }
    }

    /// `syncMonsterProxies` bookkeeping: the set of actors whose guest
    /// stand-in must be re-projected. The caller reads each body
    /// (`engine.bodies.read`) + combat (`engine.combat.read`) and calls
    /// `sync_proxy_edict` per actor.
    pub fn sync_set(&self) -> Vec<u32> {
        self.bound.keys().copied().collect()
    }

    /// Forward leg: decide whether a guest velocity needs to be written
    /// back to shared bodies (TS: `guestVelocity !== body.velocity`).
    pub fn velocity_needs_write(guest: [f32; 3], body: [f32; 3]) -> bool {
        guest[0] != body[0] || guest[1] != body[1] || guest[2] != body[2]
    }

    /// Forward leg decision for one actor (`forwardMonsterProxyDamage`
    /// delta): returns `Some(delta)` when guest health dropped below the
    /// last-seen and a shared `combat.apply` is owed; `None` when the TS
    /// early-continue refreshes the entry (`entry.health =
    /// engine.combat.read(...)`) without damage. The `provenance == null`
    /// or `#host == null` skip runs in
    /// `forward_monster_proxy_damage` via the seam.
    pub fn forward_delta(&self, actor: u32, guest_health: f64) -> Option<f64> {
        let entry = self.bound.get(&actor)?;
        proxy_damage_delta(entry.health, guest_health)
    }

    /// Lifecycle prune for dead shared actors: returns the actors whose
    /// `is_live` check failed, so the caller can invoke
    /// `freeProxyEdict` before clearing the tables (TS order: invoke
    /// `freeProxyEdict`, then delete `#monsterProxies` / `#proxyActors`
    /// in `finally`; `forward_monster_proxy_damage` does this inline).
    pub fn dead_actors<F>(&self, is_live: F) -> Vec<u32>
    where
        F: Fn(u32) -> bool,
    {
        self.bound
            .keys()
            .copied()
            .filter(|actor| !is_live(*actor))
            .collect()
    }

    /// Remove a dead proxy from both tables (the `finally` leg).
    pub fn remove(&mut self, actor: u32) -> Option<MonsterProxyEntry> {
        let entry = self.bound.remove(&actor)?;
        self.by_slot.remove(&entry.slot);
        Some(entry)
    }

    /// `rebindWorld` clear: `spawnEntities` reinitializes every edict,
    /// so stale proxies drop without calling the DLL's `G_FreeEdict`
    /// (mirrors the three clears in `ClassicGuestServices.rebindWorld`).
    pub fn clear(&mut self) {
        self.pending.clear();
        self.bound.clear();
        self.by_slot.clear();
    }

    /// Routing lookup (`standInActor` service): guest slot → shared actor.
    pub fn stand_in_actor(&self, slot: i32) -> Option<u32> {
        self.by_slot.get(&slot).copied()
    }
}

/// One forward-damage row for `forwardMonsterProxyDamage`: what the host
/// must do for this actor this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProxyForwardRow {
    pub actor: u32,
    pub slot: i32,
    pub guest_health: f64,
    pub delta: Option<f64>,
    pub velocity_write: bool,
}

/// Classify one bound proxy for a forward pass without touching guest
/// memory: guest vs shared velocity, health delta, and whether the
/// proxy is dead. This is the portable predicate the TS loop uses;
/// the application itself runs through
/// [`forward_monster_proxy_damage`] over [`ClassicProxyForwardSeam`].
pub fn classify_proxy_forward(
    actor: u32,
    entry: &MonsterProxyEntry,
    guest_health: f64,
    guest_velocity: [f32; 3],
    body_velocity: [f32; 3],
    is_live: bool,
) -> ProxyForwardRow {
    ProxyForwardRow {
        actor,
        slot: entry.slot,
        guest_health,
        delta: proxy_damage_delta(entry.health, guest_health),
        velocity_write: if is_live {
            ClassicMonsterProxies::velocity_needs_write(guest_velocity, body_velocity)
        } else {
            false
        },
    }
}

// ---------------------------------------------------------------------------
// Caller-side application of `forwardMonsterProxyDamage`
// (`classic-guest-services.ts`): the `SharedSimulation` legs over the
// seam below. TS order is preserved exactly so `SimulationRuntime` only
// supplies table reads/writes (see the per-method host remainder).
// ---------------------------------------------------------------------------

/// Shared body fields the forward leg touches (`engine.bodies.read`):
/// the velocity compared for write-back and the origin used as the
/// damage point. The remaining `BodyState` fields (angles, bounds,
/// ground) are untouched by this leg; the seam's `bodies_write`
/// reconstructs the full `{ ...body, velocity }` write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProxyBodySnapshot {
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
}

/// `damageProvenance` base (`ClassicQ2EngineServices["damageProvenance"]`):
/// `AttackProvenance` without `attacker`/`inflictor`/`cause`. The
/// forward leg overrides those three (world attacker/inflictor, Q2
/// cause `meansOfDeath: 0, damageFlags: 0`); `SimulationRuntime`
/// expands this to `quake_contracts::gameplay::AttackProvenance`
/// (adding its clock time) inside `combat_apply`.
#[derive(Clone, Debug, PartialEq)]
pub struct ProxyProvenanceBase {
    pub sequence: i64,
    pub weapon: Option<String>,
    pub weapon_provider: String,
    pub damage_powerup_owner: Option<String>,
    pub combat_provider: String,
    pub inventory_provider: String,
    pub movement_provider: String,
}

/// One `engine.combat.apply` request (`classic-guest-services.ts`
/// `forwardMonsterProxyDamage`): fixed knockback/direction/normal/
/// delivery/cause, world attacker/inflictor, `point` from the shared
/// body origin (or zero when the body is missing).
#[derive(Clone, Debug, PartialEq)]
pub struct ProxyDamageRequest {
    pub target: u32,
    pub amount: f64,
    pub knockback: f64,
    pub direction: [f32; 3],
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub delivery: String,
    pub attacker: u32,
    pub inflictor: u32,
    pub means_of_death: i32,
    pub damage_flags: i32,
    pub provenance: ProxyProvenanceBase,
}

impl ProxyDamageRequest {
    /// Fixed-shape constructor mirroring the TS literal.
    pub fn forwarded(
        target: u32,
        amount: f64,
        point: [f32; 3],
        attacker: u32,
        provenance: ProxyProvenanceBase,
    ) -> Self {
        Self {
            target,
            amount,
            knockback: 0.0,
            direction: [0.0, 0.0, 0.0],
            point,
            normal: [0.0, 0.0, 1.0],
            delivery: "direct".to_string(),
            attacker,
            inflictor: attacker,
            means_of_death: 0,
            damage_flags: 0,
            provenance,
        }
    }
}

/// Guest sample for one bound proxy (`combat.proxyHealth` /
/// `combat.proxyVelocity` on the stand-in view, via
/// [`classic_proxy_health`] / [`classic_proxy_velocity`]). The caller
/// reads the view from `GuestMemory` and passes the pair in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProxyGuestSample {
    pub guest_health: f64,
    pub guest_velocity: [f32; 3],
}

/// `SharedSimulation` tables behind `forwardMonsterProxyDamage`.
///
/// `SimulationRuntime` implements this over its live tables; every
/// method names the TS engine leg it replaces:
/// - `is_live` ← `engine.actors.isLive(actor)` (dead-actor free gate)
/// - `bodies_read` / `bodies_write` ← `engine.bodies.read/write`
///   (`bodies_write` resolves the owned actor first and returns
///   `"Monster proxy actor was released"` when `actors.resolveOwned`
///   fails, mirroring the TS throw)
/// - `combat_read_health` / `combat_apply` ← `engine.combat.read/apply`
/// - `world_actor` ← `engine.actors.atSource(provider, 0)?.id ?? fallback`
/// - `damage_provenance` ← `options.damageProvenance` (`None` when the
///   leg is absent, mirroring `provenance === undefined`)
/// - `free_proxy` ← `combat.freeProxyEdict(view)`; the table maps the
///   guest slot to its stand-in view through the host edict table, and
///   the `host.edicts.reconcile()` after the invoke stays host-side
pub trait ClassicProxyForwardSeam {
    fn is_live(&self, actor: u32) -> bool;
    fn bodies_read(&self, actor: u32) -> Option<ProxyBodySnapshot>;
    fn bodies_write(&mut self, actor: u32, velocity: [f32; 3]) -> Result<(), String>;
    fn combat_read_health(&self, actor: u32) -> Option<f64>;
    fn combat_apply(&mut self, request: &ProxyDamageRequest) -> Result<(), String>;
    fn world_actor(&self, fallback: u32) -> u32;
    fn damage_provenance(
        &self,
        attacker: u32,
        inflictor: u32,
        target: u32,
    ) -> Option<ProxyProvenanceBase>;
    fn free_proxy(&mut self, slot: i32) -> Result<(), String>;
}

/// `forwardMonsterProxyDamage` (`classic-guest-services.ts`) over the
/// owned [`ClassicMonsterProxies`] table and a [`ClassicProxyForwardSeam`].
///
/// TS order:
/// 1. Snapshot iteration (`[...monsterProxies]`); dead actors
///    (`!actors.isLive`) free the stand-in and clear both tables in
///    `finally` (a free error still clears, then propagates).
/// 2. Velocity write-back when the guest velocity differs
///    (`bodies.write(resolveOwned ?? throw, { ...body, velocity })`);
///    errors propagate like the TS throw.
/// 3. No-damage early continue refreshes
///    `entry.health = combat.read ?? guestHealth`.
/// 4. Damage delta: `entry.health = guestHealth` first, then skip the
///    apply (keeping the guest health) when the provenance leg is
///    absent or `has_host` is false (`#host === null`); otherwise
///    `combat.apply` with the world attacker and the fixed Q2 cause,
///    then `entry.health = combat.read ?? entry.health`.
///
/// Still host-side (not behind this seam): the guest health/velocity
/// reads via [`classic_proxy_health`] / [`classic_proxy_velocity`]
/// over `ClassicCombatBindings` + `GuestMemory`, the slot→view
/// resolution (`host.edicts.fromPointer`) inside `free_proxy`, and the
/// `#combat === null` early return (the caller skips this call when
/// `ClassicGuestBinding::combat_present` is false).
pub fn forward_monster_proxy_damage<S: ClassicProxyForwardSeam>(
    proxies: &mut ClassicMonsterProxies,
    seam: &mut S,
    guest: &dyn Fn(u32, i32) -> Option<ProxyGuestSample>,
    has_host: bool,
) -> Result<(), String> {
    for actor in proxies.sync_set() {
        let (slot, entry_health) = match proxies.bound.get(&actor) {
            Some(entry) => (entry.slot, entry.health),
            None => continue,
        };
        if !seam.is_live(actor) {
            let freed = seam.free_proxy(slot);
            proxies.remove(actor);
            freed?;
            continue;
        }
        let Some(sample) = guest(actor, slot) else {
            continue;
        };
        let body = seam.bodies_read(actor);
        if let Some(snapshot) = &body {
            if ClassicMonsterProxies::velocity_needs_write(sample.guest_velocity, snapshot.velocity)
            {
                seam.bodies_write(actor, sample.guest_velocity)?;
            }
        }
        let Some(amount) = proxy_damage_delta(entry_health, sample.guest_health) else {
            let refreshed = seam
                .combat_read_health(actor)
                .unwrap_or(sample.guest_health);
            proxies.sync_one(actor, refreshed);
            continue;
        };
        proxies.sync_one(actor, sample.guest_health);
        if !has_host {
            continue;
        }
        let world = seam.world_actor(actor);
        let Some(provenance) = seam.damage_provenance(world, world, actor) else {
            continue;
        };
        let point = body
            .map(|snapshot| snapshot.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let request = ProxyDamageRequest::forwarded(actor, amount, point, world, provenance);
        seam.combat_apply(&request)?;
        let refreshed = seam
            .combat_read_health(actor)
            .unwrap_or(sample.guest_health);
        proxies.sync_one(actor, refreshed);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Caller-side application of `forwardMonsterProxyDamage` over
// [`ClassicProxyForwardSeam`]: the `SharedSimulation` tables
// (`BodyTable` read/write, combat read/apply, actor registry
// `is_live`/`at_source`/`resolve_owned`, and the `damageProvenance`
// closure) as a host-owned table set. `SimulationRuntime` constructs
// [`ClassicProxyForwardTables`] with the session registry's
// `ActorId`s, provider identities, and the runtime clock; the guest
// health/velocity reads stay behind the caller-supplied `guest`
// closure in [`forward_monster_proxy_damage`].
// ---------------------------------------------------------------------------

use quake_contracts::gameplay::{AttackProvenance, AttackProvenanceCause, DamageRequest};
use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_contracts::time::SourceTime;
use quake_contracts::world::BodyState;

/// Fixed Q2 cause of a forwarded proxy damage (`{ kind: "q2",
/// meansOfDeath: 0, damageFlags: 0 }` in the TS `combat.apply`
/// literal).
pub fn proxy_forward_cause(means_of_death: i32, damage_flags: i32) -> AttackProvenanceCause {
    AttackProvenanceCause::Q2 {
        means_of_death,
        damage_flags,
        native: None,
    }
}

/// Expand a [`ProxyProvenanceBase`] (`options.damageProvenance` base)
/// to contracts [`AttackProvenance`] with the forward leg's world
/// attacker/inflictor and the runtime clock time. The Q2 cause is the
/// fixed `{ meansOfDeath: 0, damageFlags: 0 }` from the TS literal.
pub fn expand_proxy_provenance(
    base: &ProxyProvenanceBase,
    attacker: ActorId,
    inflictor: ActorId,
    time: SourceTime,
) -> AttackProvenance {
    AttackProvenance {
        sequence: base.sequence,
        time,
        attacker: Some(attacker),
        inflictor: Some(inflictor),
        originating_projectile: None,
        weapon: base.weapon.clone(),
        weapon_provider: base.weapon_provider.clone(),
        damage_powerup_owner: base.damage_powerup_owner.clone(),
        combat_provider: base.combat_provider.clone(),
        inventory_provider: base.inventory_provider.clone(),
        movement_provider: base.movement_provider.clone(),
        cause: proxy_forward_cause(0, 0),
    }
}

fn proxy_vec3(parts: [f32; 3]) -> Vec3 {
    Vec3 {
        x: parts[0],
        y: parts[1],
        z: parts[2],
    }
}

fn proxy_parts(value: &Vec3) -> [f32; 3] {
    [value.x, value.y, value.z]
}

/// Expand a [`ProxyDamageRequest`] (`engine.combat.apply` leg of
/// `forwardMonsterProxyDamage`) to contracts [`DamageRequest`]:
/// world attacker/inflictor, runtime clock time, fixed Q2 cause, and
/// the `point` from the shared body origin. `resolve` maps a
/// `u32` actor slot to its session [`ActorId`]; a slot whose owned
/// record was released fails with `"Monster proxy actor was released"`
/// (the TS `resolveOwned ?? throw` leg).
pub fn expand_proxy_damage_request(
    request: &ProxyDamageRequest,
    resolve: &dyn Fn(u32) -> Option<ActorId>,
    time: SourceTime,
) -> Result<DamageRequest, String> {
    let target =
        resolve(request.target).ok_or_else(|| "Monster proxy actor was released".to_string())?;
    let attacker =
        resolve(request.attacker).ok_or_else(|| "Monster proxy actor was released".to_string())?;
    let inflictor =
        resolve(request.inflictor).ok_or_else(|| "Monster proxy actor was released".to_string())?;
    Ok(DamageRequest {
        attack: expand_proxy_provenance(&request.provenance, attacker, inflictor, time),
        target,
        amount: request.amount,
        knockback: request.knockback,
        direction: proxy_vec3(request.direction),
        point: proxy_vec3(request.point),
        normal: proxy_vec3(request.normal),
        delivery: request.delivery.clone(),
    })
}

/// Caller-side host tables implementing [`ClassicProxyForwardSeam`]
/// over the shared tables `forwardMonsterProxyDamage` reads/writes:
/// - `bodies` ← `engine.bodies` (`BodyTable` in `contracts/world.ts`):
///   full [`BodyState`] rows; `bodies_write` is the full
///   `{ ...body, velocity }` write and errors with
///   `"Monster proxy actor was released"` when `actors.resolveOwned`
///   fails.
/// - `health` ← `engine.combat.read/apply`: the health table plus the
///   expanded [`DamageRequest`]s applied this run (`applied`), built
///   with the runtime clock (`time_seconds` = `timeSeconds`) and the
///   `attackSequence` counter.
/// - `live` / `owned` / `source_slots` ← `engine.actors`:
///   `isLive`, `resolveOwned` (slot → [`ActorId`]), and `atSource`
///   (`(provider, 0)` world actor).
/// - `weapon_provider`/`combat_provider`/`inventory_provider`/
///   `movement_provider` ← the `damageProvenance` closure providers
///   from `runtime.ts` (`None` provenance when `provenance_enabled`
///   is false, mirroring `provenance === undefined`).
/// - `freed` records the `combat.freeProxyEdict` slots pruned for
///   dead actors (the `G_FreeEdict` invoke itself runs through
///   [`classic_proxy_free`] over `ClassicCombatBindings`).
#[derive(Clone, Debug, Default)]
pub struct ClassicProxyForwardTables {
    pub bodies: HashMap<u32, BodyState>,
    pub health: HashMap<u32, f64>,
    pub live: HashSet<u32>,
    pub owned: HashMap<u32, ActorId>,
    pub source_slots: HashMap<(String, u32), u32>,
    pub provider: String,
    pub weapon_provider: String,
    pub combat_provider: String,
    pub inventory_provider: String,
    pub movement_provider: String,
    pub provenance_enabled: bool,
    pub time_seconds: f64,
    sequence: std::cell::Cell<i64>,
    pub freed: Vec<i32>,
    pub applied: Vec<DamageRequest>,
}

impl ClassicProxyForwardTables {
    /// Host tables for one guest provider (`host.options.provider`
    /// for `atSource`); the four provenance providers default to it
    /// (the `SimulationRuntime` recipe providers override them).
    /// `damageProvenance` starts enabled, matching `options.damageProvenance`
    /// being present.
    pub fn new(provider: String) -> Self {
        Self {
            provider: provider.clone(),
            weapon_provider: provider.clone(),
            combat_provider: provider.clone(),
            inventory_provider: provider.clone(),
            movement_provider: provider,
            provenance_enabled: true,
            ..Self::default()
        }
    }

    /// Keep the runtime clock current (`timeSeconds` in `runtime.ts`).
    pub fn set_clock(&mut self, seconds: f64) {
        self.time_seconds = seconds;
    }

    /// Bind a live shared actor with its full body + combat health
    /// (`actors.allocate` + `engine.bodies`/`engine.combat` rows).
    pub fn bind_actor(&mut self, slot: u32, actor: ActorId, body: BodyState, health: f64) {
        self.bodies.insert(slot, body);
        self.health.insert(slot, health);
        self.owned.insert(slot, actor);
        self.live.insert(slot);
    }

    /// Release a shared actor (`actors.release`): drops the live and
    /// owned records, so a later `bodies_write` fails with
    /// `"Monster proxy actor was released"` and `is_live` is false.
    pub fn release_actor(&mut self, slot: u32) {
        self.live.remove(&slot);
        self.owned.remove(&slot);
    }

    /// Bind a source slot (`actors.bindSource`) so
    /// `world_actor` resolves `atSource(provider, 0)`.
    pub fn bind_source(&mut self, provider: &str, source_slot: u32, actor: u32) {
        self.source_slots
            .insert((provider.to_string(), source_slot), actor);
    }
}

impl ClassicProxyForwardSeam for ClassicProxyForwardTables {
    fn is_live(&self, actor: u32) -> bool {
        self.live.contains(&actor)
    }

    fn bodies_read(&self, actor: u32) -> Option<ProxyBodySnapshot> {
        self.bodies.get(&actor).map(|body| ProxyBodySnapshot {
            origin: proxy_parts(&body.origin),
            velocity: proxy_parts(&body.velocity),
        })
    }

    fn bodies_write(&mut self, actor: u32, velocity: [f32; 3]) -> Result<(), String> {
        if !self.owned.contains_key(&actor) {
            return Err("Monster proxy actor was released".to_string());
        }
        let body = self
            .bodies
            .get_mut(&actor)
            .ok_or_else(|| "Monster proxy body is missing".to_string())?;
        body.velocity = proxy_vec3(velocity);
        Ok(())
    }

    fn combat_read_health(&self, actor: u32) -> Option<f64> {
        self.health.get(&actor).copied()
    }

    fn combat_apply(&mut self, request: &ProxyDamageRequest) -> Result<(), String> {
        let expanded = expand_proxy_damage_request(
            request,
            &|slot| self.owned.get(&slot).cloned(),
            SourceTime::seconds(self.time_seconds),
        )?;
        self.applied.push(expanded);
        *self.health.entry(request.target).or_insert(0.0) -= request.amount;
        Ok(())
    }

    fn world_actor(&self, fallback: u32) -> u32 {
        self.source_slots
            .get(&(self.provider.clone(), 0))
            .copied()
            .unwrap_or(fallback)
    }

    fn damage_provenance(
        &self,
        _attacker: u32,
        _inflictor: u32,
        _target: u32,
    ) -> Option<ProxyProvenanceBase> {
        if !self.provenance_enabled {
            return None;
        }
        // `this.attackSequence++` in `runtime.ts`: post-increment, so
        // a fresh table issues sequence 0 first.
        let sequence = self.sequence.get();
        self.sequence.set(sequence + 1);
        Some(ProxyProvenanceBase {
            sequence,
            weapon: None,
            weapon_provider: self.weapon_provider.clone(),
            damage_powerup_owner: None,
            combat_provider: self.combat_provider.clone(),
            inventory_provider: self.inventory_provider.clone(),
            movement_provider: self.movement_provider.clone(),
        })
    }

    fn free_proxy(&mut self, slot: i32) -> Result<(), String> {
        self.freed.push(slot);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Classic monster-proxy invoke bodies (`ClassicCombatBindings` in
// `combat-binding.ts` over `ClassicGuestServices` in
// `classic-guest-services.ts`): the `G_Spawn`/`G_FreeEdict` invokes plus
// the edict body/combat projection and its health/velocity reads, driven
// through the `ClassicInvoke` closure + `GuestMemory`. The post-frame
// application (`engine.bodies.read`/`write`, `engine.combat.read`/
// `apply`, `engine.actors.isLive`/`atSource`/`resolveOwned`,
// `damageProvenance`) runs through `forward_monster_proxy_damage` over
// `ClassicProxyForwardSeam`; the proxy-table bookkeeping stays in
// `ClassicMonsterProxies`.
// ---------------------------------------------------------------------------

use quake_guest::q2_classic_hosts::ClassicInvoke;
use quake_guest::q2_classic_mod_live::ClassicCombatBindings;

/// Shared combat snapshot for one proxy sync: the TS `combat` argument
/// of `syncProxyEdict` (`engine.combat.read(actor)`). `None` is the TS
/// `null` case: health 0, `canTakeDamage` false, mass 100.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProxyCombat {
    pub health: i32,
    pub can_take_damage: bool,
    pub mass: i32,
}

/// `ClassicCombatBindings.spawnProxyEdict` (`combat-binding.ts`):
/// allocate a guest stand-in edict for a shared monster so guest traces
/// and damage have an edict to hit. The returned address is the guest
/// view; the caller resolves it to a slot through the host edict table
/// (`host.edicts.fromPointer`) and records the slot with
/// `ClassicMonsterProxies::allocate`. `allocateMonsterProxy` returns
/// `null` when `#combat`/`#host` is null;
/// the caller gates on `ClassicGuestBinding::combat_present` first.
pub fn classic_proxy_spawn(
    bindings: &ClassicCombatBindings,
    invoke: &ClassicInvoke,
) -> Result<u64, String> {
    bindings.spawn_proxy_edict(invoke)
}

/// `ClassicCombatBindings.freeProxyEdict` (`combat-binding.ts`): free a
/// stand-in edict. The TS `host.edicts.reconcile()` after the invoke
/// stays host-side (host edict table); the caller removes the proxy
/// from `ClassicMonsterProxies` in `finally` after this returns.
pub fn classic_proxy_free(
    bindings: &ClassicCombatBindings,
    invoke: &ClassicInvoke,
    view: u64,
) -> Result<(), String> {
    bindings.free_proxy_edict(invoke, view)
}

/// `ClassicCombatBindings.syncProxyEdict` (`combat-binding.ts`): project
/// the shared body + combat state into the stand-in edict (origin,
/// angles, bounds min/max, velocity, health, damageable, mass). The
/// caller reads `body` from `engine.bodies.read(actor)` and `combat`
/// from `engine.combat.read(actor)`; a missing body is the TS early
/// return in `#syncMonsterProxy`, checked before this call. `combat`
/// `None` applies the TS null defaults (`health ?? 0`,
/// `canTakeDamage === true ? 1 : 0`, `mass ?? 100`).
pub fn classic_proxy_sync(
    bindings: &ClassicCombatBindings,
    memory: &mut GuestMemory,
    view: u64,
    origin: [f32; 3],
    angles: [f32; 3],
    mins: [f32; 3],
    maxs: [f32; 3],
    velocity: [f32; 3],
    combat: Option<ProxyCombat>,
) -> Result<(), String> {
    bindings.sync_proxy_edict(
        memory,
        view,
        origin,
        angles,
        mins,
        maxs,
        velocity,
        combat.map(|state| state.health).unwrap_or(0),
        combat.map(|state| state.can_take_damage).unwrap_or(false),
        combat.map(|state| state.mass).unwrap_or(100),
    )
}

/// `ClassicCombatBindings.proxyHealth` (`combat-binding.ts`): guest
/// health of a stand-in edict, read after a guest frame for
/// `forwardMonsterProxyDamage`. The follow-ups run in
/// `forward_monster_proxy_damage` over `ClassicProxyForwardSeam`
/// (`engine.combat.read`/`apply` and `damageProvenance` /
/// `actors.atSource`); this is only the guest read half.
pub fn classic_proxy_health(
    bindings: &ClassicCombatBindings,
    memory: &GuestMemory,
    view: u64,
) -> Result<i32, String> {
    bindings.proxy_health(memory, view)
}

/// `ClassicCombatBindings.proxyVelocity` (`combat-binding.ts`): guest
/// velocity of a stand-in edict. `forward_monster_proxy_damage`
/// compares it against `engine.bodies.read(actor).velocity`
/// (`ClassicMonsterProxies::velocity_needs_write`) and writes a changed
/// velocity back through `ClassicProxyForwardSeam::bodies_write` with
/// the `actors.resolveOwned` actor; this is only the guest read half.
pub fn classic_proxy_velocity(
    bindings: &ClassicCombatBindings,
    memory: &GuestMemory,
    view: u64,
) -> Result<[f32; 3], String> {
    bindings.proxy_velocity(memory, view)
}

// ---------------------------------------------------------------------------
// Guest host binding sessions: `ClassicGuestServices.bindHost` /
// `RereleaseGuestServices.bindHost` plus the `combat` / `inventory` legs
// behind them. The `GuestMemory` + `ClassicQ2GuestHost` /
// `RereleaseQ2GuestHost` objects themselves stay host-bound; this is the
// portable guard + presence state the services own.
// ---------------------------------------------------------------------------

/// Portable `ClassicGuestServices.bindHost` session: the double-bind /
/// memory-mismatch guards and the combat/inventory presence derived
/// from `imageBase`. `memory_key` is the caller's `MappedGuestMemory`
/// identity (module id or address); when it mismatches the TS throws
/// `"API 3 services already bound or guest memory mismatch"`.
#[derive(Clone, Debug, Default)]
pub struct ClassicGuestBinding {
    pub bound: bool,
    pub memory_key: u64,
    pub has_combat: bool,
    pub has_inventory: bool,
}

impl ClassicGuestBinding {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mirror `ClassicGuestServices.bindHost(host, imageBase)`: the host
    /// must be fresh and its memory must equal the services memory. When
    /// `image_base` is `None`, both combat and inventory stay absent and
    /// `host.bindPickups` is skipped (TS: `imageBase === undefined ? null`).
    pub fn bind(&mut self, memory_key: u64, image_base: Option<u64>) -> Result<(), String> {
        if self.bound || (self.memory_key != 0 && self.memory_key != memory_key) {
            return Err("API 3 services already bound or guest memory mismatch".to_string());
        }
        self.bound = true;
        self.memory_key = memory_key;
        self.has_combat = image_base.is_some();
        self.has_inventory = image_base.is_some();
        Ok(())
    }

    /// `notarget(slot)` gate: TS returns `null` when `#combat` is null.
    /// The flag read itself is `ClassicCombatBindings::notarget`
    /// (`quake_guest`) over `GuestMemory`; this is the presence half.
    pub fn combat_present(&self) -> bool {
        self.bound && self.has_combat
    }

    /// `hasSourceInventory` (`#inventory !== null`).
    pub fn inventory_present(&self) -> bool {
        self.bound && self.has_inventory
    }

    /// `sourceInventory(slot)` presence gate: `null` when the inventory
    /// leg was never bound. The per-slot `bind` (`ClassicSourceInventory`)
    /// is host-bound.
    pub fn source_inventory_gate(&self) -> Result<(), String> {
        let _ = self.inventory_present();
        Ok(())
    }

    pub fn clear(&mut self) {
        self.bound = false;
        self.has_combat = false;
        self.has_inventory = false;
    }
}

/// Portable `RereleaseGuestServices.bindHost` session: double-bind /
/// memory check (`"API2023 host/memory binding mismatch"`), plus the
/// single `RereleaseCombatBindings` leg (no proxy system on this side).
#[derive(Clone, Debug, Default)]
pub struct RereleaseGuestBinding {
    pub bound: bool,
    pub memory_key: u64,
    pub has_combat: bool,
}

impl RereleaseGuestBinding {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bind(&mut self, memory_key: u64) -> Result<(), String> {
        if self.bound || (self.memory_key != 0 && self.memory_key != memory_key) {
            return Err("API2023 host/memory binding mismatch".to_string());
        }
        self.bound = true;
        self.memory_key = memory_key;
        self.has_combat = true;
        Ok(())
    }

    pub fn combat_present(&self) -> bool {
        self.bound && self.has_combat
    }

    /// `notarget(slot)` gate: `null` when combat was never bound.
    pub fn notarget_gate(&self, has_world_profile: bool) -> Option<bool> {
        if !self.combat_present() || !has_world_profile {
            None
        } else {
            // The actual flag read is `RereleaseCombatBindings::notarget`
            // over the guest edict; `Some` signals the caller to perform it.
            Some(false)
        }
    }

    pub fn clear(&mut self) {
        self.bound = false;
        self.has_combat = false;
    }
}

/// `ClassicGuestServices.notarget` pure predicate: `null` when no
/// combat leg, otherwise the source `flags & notarget` test. The host
/// reads `flags` via `ClassicCombatBindings::notarget` over `GuestMemory`.
pub fn classic_notarget_eval(has_combat: bool, flags: u32, notarget_mask: u32) -> Option<bool> {
    if !has_combat {
        None
    } else {
        Some((flags & notarget_mask) != 0)
    }
}

/// `RereleaseGuestServices.notarget` pure predicate, mirroring the
/// `worldProfile === null → null` early return in
/// `RereleaseCombatBindings::notarget`.
pub fn rerelease_notarget_eval(
    has_combat: bool,
    has_world_profile: bool,
    flags: u32,
    notarget_mask: u32,
) -> Option<bool> {
    if !has_combat || !has_world_profile {
        None
    } else {
        Some((flags & notarget_mask) != 0)
    }
}

/// Classic `playerGrounded` slot/actor validation (`playerGrounded` in TS):
/// throws `"API3 movement state requires the current client actor"` unless
/// the slot is a client, the actor is live, and the edict's current actor
/// matches. Separated as a pure gate so the caller keeps the host reads
/// (engine.actors / host.edicts) honest.
pub fn classic_player_slot_ok(
    slot: i64,
    max_clients: i64,
    is_live: bool,
    is_current: bool,
) -> Result<(), String> {
    if slot < 1 || slot > max_clients || !is_live || !is_current {
        return Err("API3 movement state requires the current client actor".to_string());
    }
    Ok(())
}

/// Rerelease `playerGrounded`/`playerView` gate: same shape, API2023 wording.
pub fn rerelease_player_slot_ok(
    slot: i64,
    max_clients: i64,
    is_live: bool,
    is_current: bool,
) -> Result<(), String> {
    if slot < 1 || slot > max_clients || !is_live || !is_current {
        return Err("API2023 movement state requires the current client actor".to_string());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Rerelease weapon behavior: full body beyond the retire leg
// (`rerelease-weapon-behavior.ts` `RereleaseWeaponBehaviorSource`).
// The composition state machine (bindings/slots/instances/retired,
// attach/resume/step/checkpoint/restore/close, busy/closed gates, import
// intercept classification) is portable; the guest CPU call itself stays
// behind the caller-provided `dispatch` closure.
// ---------------------------------------------------------------------------

/// Weapon binding kinds (`BindingKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponBindingKind {
    Client,
    Target,
    Projectile,
}

/// One slot→actor binding (`Binding`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponBinding {
    pub actor: u32,
    pub kind: WeaponBindingKind,
    pub generation: u64,
}

/// Trajectory carried across retire/resume (`WeaponTrajectoryUpdate`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponTrajectory {
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    pub angles: [f32; 3],
}

/// Checkpoint row (`RereleaseWeaponBehaviorCheckpoint` bindings/retired).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponCheckpoint {
    pub version: i64,
    pub map: String,
    pub entities: String,
    pub spawn_point: String,
    pub time: f64,
    pub configstrings: Vec<(i32, String)>,
    pub retired: Vec<(u32, WeaponTrajectory)>,
    pub bindings: Vec<(i32, u32, WeaponBindingKind, u64)>,
}

/// Pure weapon-behavior state machine: slots/bindings/instances/
/// retired/pending releases plus the busy/closed/time/capture gates.
pub struct RereleaseWeaponBehavior {
    pub bindings: HashMap<i32, WeaponBinding>,
    pub slots: HashMap<u32, i32>,
    pub instances: HashSet<u32>,
    pub retired: HashMap<u32, WeaponTrajectory>,
    pub pending_releases: HashSet<u32>,
    pub busy: bool,
    pub closed: bool,
    pub time: f64,
    pub max_clients: usize,
    pub capture_slots: HashSet<i32>,
    pub role: String,
}

impl RereleaseWeaponBehavior {
    pub fn new(role: &str, max_clients: usize) -> Self {
        Self {
            bindings: HashMap::new(),
            slots: HashMap::new(),
            instances: HashSet::new(),
            retired: HashMap::new(),
            pending_releases: HashSet::new(),
            busy: false,
            closed: false,
            time: 0.0,
            max_clients,
            capture_slots: HashSet::new(),
            role: role.to_string(),
        }
    }

    /// `retireRereleaseWeaponActor` leg: remove the primary identity
    /// before source cleanup can reenter or reuse its native slot.
    /// Calls `dispose(slot, binding)` only when the binding is live.
    pub fn retire_actor<F: FnMut(i32, &WeaponBinding)>(&mut self, actor: u32, dispose: F) {
        let mut dispose = dispose;
        self.retire_actor_inner(actor, &mut dispose);
    }

    fn retire_actor_inner<F: FnMut(i32, &WeaponBinding)>(&mut self, actor: u32, dispose: &mut F) {
        self.retired.remove(&actor);
        let Some(slot) = self.slots.get(&actor).copied() else {
            return;
        };
        let Some(binding) = self.bindings.get(&slot).copied() else {
            return;
        };
        if binding.actor != actor {
            return;
        }
        self.slots.remove(&actor);
        self.bindings.remove(&slot);
        dispose(slot, &binding);
    }

    pub fn remember(&mut self, slot: i32, actor: u32, kind: WeaponBindingKind, generation: u64) {
        self.bindings.insert(
            slot,
            WeaponBinding {
                actor,
                kind,
                generation,
            },
        );
        self.slots.insert(actor, slot);
    }

    pub fn is_live(
        &self,
        _slot: i32,
        binding: &WeaponBinding,
        inuse: bool,
        generation: u64,
    ) -> bool {
        inuse && generation == binding.generation
    }

    pub fn set_time(&mut self, seconds: f64) -> Result<(), String> {
        if !seconds.is_finite() || seconds < 0.0 {
            return Err("Native weapon invocation time must be finite and nonnegative".to_string());
        }
        self.time = seconds;
        Ok(())
    }

    pub fn begin_operation(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Native weapon component is not initialized".to_string());
        }
        if self.busy {
            return Err("Native weapon component operation is already active".to_string());
        }
        self.busy = true;
        Ok(())
    }

    pub fn end_operation(&mut self, errors: &mut Vec<String>) {
        self.busy = false;
        self.flush_releases(errors);
    }

    pub fn flush_releases(&mut self, errors: &mut Vec<String>) {
        let pending: Vec<u32> = self.pending_releases.iter().copied().collect();
        for actor in pending {
            self.pending_releases.remove(&actor);
            self.instances.remove(&actor);
            let mut slot_seen = None;
            if let Some(slot) = self.slots.get(&actor).copied() {
                if let Some(binding) = self.bindings.get(&slot).copied() {
                    slot_seen = Some((slot, binding));
                }
            }
            if let Some((slot, binding)) = slot_seen {
                self.retired.remove(&actor);
                self.slots.remove(&actor);
                self.bindings.remove(&slot);
                if self.closed {
                    continue;
                }
                // Client disconnect/free steps are caller-owned; the port
                // records the release and clears the binding.
                let _ = (slot, binding);
            }
        }
        let _ = errors;
    }

    pub fn request_release(&mut self, actor: u32) {
        if self.busy {
            self.pending_releases.insert(actor);
        } else {
            self.instances.remove(&actor);
            self.retire_actor_inner(actor, &mut |_, _| {});
        }
    }

    /// `attach` validation leg: role match, duplicate projectile, then
    /// the single-projectile capture rule.
    pub fn validate_attach(&self, role: &str, projectile: u32) -> Result<(), String> {
        if role != self.role || self.slots.contains_key(&projectile) {
            return Err("Incompatible or duplicate native projectile attachment".to_string());
        }
        Ok(())
    }

    pub fn check_capture(&self) -> Result<i32, String> {
        if self.capture_slots.is_empty() {
            return Err("Native launch emitted no projectile".to_string());
        }
        if self.capture_slots.len() != 1 {
            return Err("Native launch emitted multiple projectiles; one-to-many trajectory composition is required".to_string());
        }
        Ok(*self.capture_slots.iter().next().unwrap())
    }

    /// `resume` gate: retired trajectories resume as retired instances;
    /// otherwise the slot must hold a projectile binding.
    pub fn resume_target(&self, actor: u32) -> Result<Option<i32>, String> {
        if self.retired.contains_key(&actor) {
            return Ok(None);
        }
        let Some(slot) = self.slots.get(&actor).copied() else {
            return Err("Saved native trajectory has no retained source projectile".to_string());
        };
        match self.bindings.get(&slot) {
            Some(binding) if binding.kind == WeaponBindingKind::Projectile => Ok(Some(slot)),
            _ => Err("Saved native trajectory has no retained source projectile".to_string()),
        }
    }

    /// `checkpoint` snapshot of the portable rows.
    pub fn checkpoint(
        &self,
        map: &str,
        entities: &str,
        spawn_point: &str,
        configstrings: &[(i32, String)],
    ) -> WeaponCheckpoint {
        WeaponCheckpoint {
            version: 1,
            map: map.to_string(),
            entities: entities.to_string(),
            spawn_point: spawn_point.to_string(),
            time: self.time,
            configstrings: configstrings.to_vec(),
            retired: self
                .retired
                .iter()
                .map(|(actor, trajectory)| (*actor, *trajectory))
                .collect(),
            bindings: self
                .bindings
                .iter()
                .map(|(slot, binding)| (*slot, binding.actor, binding.kind, binding.generation))
                .collect(),
        }
    }

    pub fn validate_restore(
        &self,
        saved: &WeaponCheckpoint,
        map: &str,
        entities: &str,
        spawn_point: &str,
        definition_ok: bool,
        declaration_ok: bool,
    ) -> Result<(), String> {
        if self.busy
            || !self.bindings.is_empty()
            || saved.version != 1
            || !definition_ok
            || !declaration_ok
            || saved.map != map
            || saved.entities != entities
            || saved.spawn_point != spawn_point
            || !saved.time.is_finite()
            || saved.time < 0.0
        {
            return Err("Incompatible native trajectory checkpoint".to_string());
        }
        Ok(())
    }

    /// `restore` binding install: rejects duplicate slots/actors.
    pub fn install_restore(&mut self, saved: &WeaponCheckpoint) -> Result<(), String> {
        for (slot, actor, kind, generation) in &saved.bindings {
            if *slot < 1 || self.bindings.contains_key(slot) {
                return Err("Invalid native component saved slot".to_string());
            }
            if self.slots.contains_key(actor) {
                return Err("Duplicate native component saved actor".to_string());
            }
            self.bindings.insert(
                *slot,
                WeaponBinding {
                    actor: *actor,
                    kind: *kind,
                    generation: *generation,
                },
            );
            self.slots.insert(*actor, *slot);
        }
        for (actor, trajectory) in &saved.retired {
            if self.slots.contains_key(actor) || self.retired.contains_key(actor) {
                return Err("Invalid retired native trajectory actor".to_string());
            }
            self.retired.insert(*actor, *trajectory);
        }
        self.time = saved.time;
        Ok(())
    }

    /// `close`: clears all durable state (guards against active ops).
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        if self.busy {
            return Err("Cannot close an active native weapon component".to_string());
        }
        self.closed = true;
        self.bindings.clear();
        self.slots.clear();
        self.instances.clear();
        self.retired.clear();
        self.pending_releases.clear();
        Ok(())
    }

    pub fn free_client_slot(&self) -> Result<i32, String> {
        let mut slot = 1;
        while (slot as usize) <= self.max_clients && self.bindings.contains_key(&slot) {
            slot += 1;
        }
        if (slot as usize) > self.max_clients {
            return Err(
                "Native weapon component exhausted its real source client capacity".to_string(),
            );
        }
        Ok(slot)
    }

    /// Import intercept classification (`intercept`): void vs fall
    /// through to `RereleaseGuestServices.invoke`.
    pub fn intercept_action(name: &str) -> &'static str {
        match name {
            "SetAreaPortalState" => "portal-error",
            "SendToClipBoard" => "clipboard-error",
            "linkentity" | "unlinkentity" => "link",
            "WriteChar" | "WriteByte" | "WriteShort" | "WriteLong" | "WriteFloat"
            | "WriteAngle" | "WritePosition" | "WriteDir" | "WriteString" | "WriteEntity"
            | "unicast" | "multicast" | "sound" | "positioned_sound" | "local_sound"
            | "Broadcast_Print" | "Client_Print" | "Center_Print" | "Loc_Print" => "void",
            _ => "fallthrough",
        }
    }
}

// ---------------------------------------------------------------------------
// Live classic / rerelease guest world & services option / dispatch surfaces
// (classic-guest-services.ts, classic-guest-world.ts,
// rerelease-guest-services-contract.ts)
// ---------------------------------------------------------------------------
//
// Live-host boundary: the TS `ClassicGuestServicesOptions` /
// `RereleaseGuestServicesOptions` carry live engine/scene/cvars/numeric
// closures (`engine`, `scene`, `cvars`, `numeric`, `admit`, `collision`,
// `print`, `command`, `addCommand`, `debugGraph`, `localize`, `clipboard`,
// `navigation`, `semanticBindings`, `foreignDamage`, `damageProvenance`,
// `pickups`). Those are `SharedSimulation` host effects with no portable
// Rust seam here and remain documented host remainder behind the returned
// `GuestServicesSeam` / `RereleaseGuestServicesPort` / travel-plan seams —
// they are never faked. This section ports only the scalar validated fields
// that gate construction / map travel (`maxClients`, `mapPath`,
// `frameMilliseconds`, BSP model-count capacity) and the dispatch state
// already present above (`ClassicGuestServicesState`,
// `RereleaseServicesState`, `GuestMessageQueue`, `RereleaseMessageQueue`,
// `classic_guest_user_command`).
//
// Types already present elsewhere with matching TS semantics are reused via
// `crate::` imports and are NOT duplicated here (see `covered`):
// - `ClassicGuestMap` in `crate::rerelease_weapon_checkpoint::ClassicGuestMap`
//   (identical `map`/`entities`/`spawn_point`) and `crate::guest_worlds::GuestMap`
// - `ClassicGuestClient` as `crate::guest_worlds::GuestClient` +
//   `GuestClientPhase` (`connected`/`active`)
// - `ClassicGuestWorld` as `crate::guest_worlds::GuestWorld` alias
//   `ClassicGuestWorld<E>` (full lifecycle + travel) plus
//   `crate::q2_guest_world::ClassicGuestWorld` (phase shell)
// - `RereleaseGuestServicesOptions` in
//   `crate::guest_worlds::RereleaseGuestServicesOptions` (scalar gates)

/// Classic API-3 services options (`classic-guest-services.ts`
/// `ClassicGuestServicesOptions` portable scalar surface).
///
/// The TS interface also carries `engine`, `scene`, `cvars`, `numeric`,
/// `pickupProfile`, `pickups`, `damageProvenance`, `acceptsClient`, `admit`,
/// `collision`, `print`, `command`, `addCommand`, `debugGraph`,
/// `primaryWorld`. Those closures are host remainder behind
/// `GuestServicesSeam` and the `SharedSimulation` engine stores; this
/// struct keeps the scalars `maxClients`/`mapPath`/model-count that
/// `new`/`validateMap` validate.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicGuestServicesOptions {
    pub max_clients: i32,
    pub map_path: String,
    pub model_count: usize,
}

impl ClassicGuestServicesOptions {
    /// Mirror `ClassicGuestServices` constructor + `validateMap`:
    /// `maxClients` in `1..=256` and `models.length > 255` rejects.
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=256).contains(&self.max_clients) {
            return Err("Invalid API 3 maxclients".to_string());
        }
        if self.model_count > 255 {
            return Err("API 3 map exceeds MAX_MODELS".to_string());
        }
        Ok(())
    }

    /// Derive the `ClassicGuestMapServices` projection used on travel
    /// (`Pick` subset: map path + model count; engine/scene callbacks are
    /// host remainder).
    pub fn classic_map_services(&self) -> ClassicGuestMapServices {
        ClassicGuestMapServices {
            map_path: self.map_path.clone(),
            model_count: self.model_count,
        }
    }
}

/// Classic map-services binding (`classic-guest-services.ts`
/// `ClassicGuestMapServices` portable subset).
///
/// TS is `Pick<ClassicGuestServicesOptions, "engine" | "scene" | "mapPath" |
/// "admit" | "collision" | "print" | "command" | "addCommand" | "debugGraph"
/// | "damageProvenance" | "pickups">`. The closures are host remainder; this
/// keeps the re-validated scalars.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicGuestMapServices {
    pub map_path: String,
    pub model_count: usize,
}

impl ClassicGuestMapServices {
    /// Mirror `ClassicGuestServices.validateMap`.
    pub fn validate(&self) -> Result<(), String> {
        if self.model_count > 255 {
            return Err("API 3 map exceeds MAX_MODELS".to_string());
        }
        Ok(())
    }
}

/// Classic guest services live dispatch (`classic-guest-services.ts`
/// `ClassicGuestServices`).
///
/// Owns the validated [`ClassicGuestServicesOptions`] plus the portable
/// [`ClassicGuestServicesState`] (configstrings, `EventRing` queue, size
/// buffer, resource windows) and the `loading` gate (`completeSpawn`).
/// The guest host (`ClassicQ2GuestHost`), combat bindings, inventory,
/// input-motion slices, monster proxies, and scene/collision engines are
/// host remainder behind `GuestServicesSeam` / the live decode functions
/// (`classic_entity_state` / `classic_player_state` etc.); this facade
/// sequences the portable operations (`validateMap`, `rebindWorld`,
/// `setConfigstring`, `drainMessages`).
pub struct ClassicGuestServices {
    pub options: ClassicGuestServicesOptions,
    pub state: ClassicGuestServicesState,
    pub loading: bool,
    pub binding: ClassicGuestBinding,
    pub proxies: ClassicMonsterProxies,
}

impl ClassicGuestServices {
    /// Mirror `new ClassicGuestServices(memory, options)`: validate
    /// `maxClients` + model capacity and seed slot 33 / `*i` models.
    pub fn new(options: ClassicGuestServicesOptions) -> Result<Self, String> {
        options.validate()?;
        let mut state = ClassicGuestServicesState::new();
        state.seed_map(&options.map_path, options.model_count);
        Ok(Self {
            options,
            state,
            loading: true,
            binding: ClassicGuestBinding::new(),
            proxies: ClassicMonsterProxies::new(),
        })
    }

    /// Mirror `ClassicGuestServices.bindHost(host, imageBase)`: the host
    /// must be fresh and its memory must match; `imageBase = None`
    /// leaves combat/inventory absent. The actual
    /// `ClassicCombatBindings::create` / `ClassicSourceInventory::create`
    /// over `GuestMemory` and `host.bindPickups` are host-bound and the
    /// caller performs them when this returns `Ok`.
    pub fn bind_host(&mut self, memory_key: u64, image_base: Option<u64>) -> Result<(), String> {
        self.binding.bind(memory_key, image_base)
    }

    /// `notarget(slot)` gate via `classic_notarget_eval`: `None` when
    /// combat was never bound. The flag value itself is read by the host
    /// through `ClassicCombatBindings::notarget`.
    pub fn notarget(&self, flags: u32, notarget_mask: u32) -> Option<bool> {
        classic_notarget_eval(self.binding.combat_present(), flags, notarget_mask)
    }

    /// `hasSourceInventory` (`#inventory !== null`).
    pub fn has_source_inventory(&self) -> bool {
        self.binding.inventory_present()
    }

    /// `sourceInventory(slot)` presence gate: the per-slot `bind` is
    /// host-bound over `GuestMemory` + `ClassicSourceInventory`.
    pub fn source_inventory_slot_ok(&self) -> Result<(), String> {
        self.binding.source_inventory_gate()
    }

    /// Proxy routing leg (`standInActor` service) through the owned
    /// `ClassicMonsterProxies` table.
    pub fn stand_in_actor(&self, slot: i32) -> Option<u32> {
        self.proxies.stand_in_actor(slot)
    }

    /// Mirror `forwardMonsterProxyDamage` over the owned proxy table.
    /// `guest` supplies the per-proxy (`guestHealth`, `guestVelocity`)
    /// pair read via `classic_proxy_health` / `classic_proxy_velocity`;
    /// `has_host` mirrors `#host === null` (skips `combat.apply`).
    /// See [`forward_monster_proxy_damage`] for the exact order.
    pub fn forward_monster_proxy_damage<S: ClassicProxyForwardSeam>(
        &mut self,
        seam: &mut S,
        guest: &dyn Fn(u32, i32) -> Option<ProxyGuestSample>,
        has_host: bool,
    ) -> Result<(), String> {
        forward_monster_proxy_damage(&mut self.proxies, seam, guest, has_host)
    }

    /// Mirror `validateMap`.
    pub fn validate_map(&self, binding: &ClassicGuestMapServices) -> Result<(), String> {
        binding.validate()
    }

    /// Mirror `rebindWorld`: validate, re-initialize configstrings /
    /// resource windows / message queue / size buffer, clear proxy state,
    /// and re-seed the map. Proxy tables (`#monsterProxies` /
    /// `#proxyActors` / `#pendingProxies`) are cleared because
    /// `spawnEntities` reinitializes every edict; the Rust `ClassicMonsterProxies`
    /// table is the caller-owned equivalent.
    pub fn rebind_world(&mut self, binding: &ClassicGuestMapServices) -> Result<(), String> {
        self.validate_map(binding)?;
        self.state.reset();
        self.proxies.clear();
        self.state.seed_map(&binding.map_path, binding.model_count);
        self.loading = true;
        Ok(())
    }

    /// Mirror `completeSpawn` (clears the loading gate).
    pub fn complete_spawn(&mut self) {
        self.loading = false;
    }

    /// Mirror `setConfigstring` portable leg: validate the index, store
    /// (which also mirrors the resource window), and, once loaded, return
    /// the `13` broadcast packet bytes (`configstring_packet`). The
    /// `host.setModelName`, `engine.emit({lightstyle/music})`, and
    /// `multicast` host writes are host remainder behind the seam.
    pub fn set_configstring(&mut self, index: i32, value: &str) -> Result<Option<Vec<u8>>, String> {
        if index < 0 || index as usize >= CLASSIC_MAX_CONFIGSTRINGS {
            return Err("API 3 configstring index outside MAX_CONFIGSTRINGS".to_string());
        }
        self.state.store_configstring(index, value);
        if self.loading {
            return Ok(None);
        }
        Ok(Some(configstring_packet(index as usize, value)))
    }

    /// Mirror `drainMessages` (take + retire through the owned cursor).
    pub fn drain_messages(&mut self) -> Vec<ClassicGuestMessage> {
        self.state.drain_messages()
    }

    /// Mirror `configstrings` (live view; callers copy only across a
    /// mutation).
    pub fn configstrings(&self) -> Vec<(i32, String)> {
        let mut out: Vec<(i32, String)> = self
            .state
            .configstrings
            .iter()
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        out.sort_by_key(|(index, _)| *index);
        out
    }

    /// Mirror `resource(kind, index)`: the configstring at `base + index`,
    /// or empty when unset.
    pub fn resource(&self, kind: &str, index: i32) -> String {
        self.state.resource(kind, index)
    }

    /// Mirror `resourceIndex(kind, name)`: find-or-allocate the resource
    /// index, surfacing the TS `"API 3 {kind} index overflow"` throw as
    /// `Err` when the 256-wide window is exhausted.
    pub fn resource_index(&mut self, kind: &str, name: &str) -> Result<i32, String> {
        self.state
            .resource_index(kind, name)
            .ok_or_else(|| format!("API 3 {kind} index overflow"))
    }

    /// Port of `classicGuestUserCommand` (`classic-guest-world.ts`): the
    /// 16-byte little-endian classic `usercmd_t` (ms, buttons, 3× angle
    /// shorts, forward/side/up shorts, impulse, light level).
    pub fn classic_guest_user_command(
        command: &quake_contracts::protocol::Q2UserCommand,
    ) -> [u8; 16] {
        classic_guest_user_command(command)
    }
}

/// Classic `usercmd_t` encoder (`classic-guest-world.ts`
/// `classicGuestUserCommand`).
pub fn classic_guest_user_command(command: &quake_contracts::protocol::Q2UserCommand) -> [u8; 16] {
    let mut bytes = [0u8; 16];
    bytes[0] = command.milliseconds as u8;
    bytes[1] = command.buttons as u8;
    bytes[2..4].copy_from_slice(&(command.angle_shorts[0] as i16).to_le_bytes());
    bytes[4..6].copy_from_slice(&(command.angle_shorts[1] as i16).to_le_bytes());
    bytes[6..8].copy_from_slice(&(command.angle_shorts[2] as i16).to_le_bytes());
    bytes[8..10].copy_from_slice(&(command.forward_move as i16).to_le_bytes());
    bytes[10..12].copy_from_slice(&(command.side_move as i16).to_le_bytes());
    bytes[12..14].copy_from_slice(&(command.up_move as i16).to_le_bytes());
    bytes[14] = command.impulse as u8;
    bytes[15] = command.light_level as u8;
    bytes
}

/// Prepared classic guest artifact placeholder (`classic-guest-source.ts`
/// `PreparedClassicGuest`).
///
/// The TS `prepared` carries the `NativeExecution` identity, `bytes`, and an
/// optional `primary` world profile. The primary profile and the full
/// `NativeExecution` identity stay host remainder (content mount /
/// `q2_native_source` preparation); this struct keeps the validated
/// identity input (`module`) and the bytes the source maps, mirroring
/// `guest_worlds::PreparedRereleaseGuest`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedClassicGuest {
    pub edition: String,
    pub module: String,
    pub bytes: Vec<u8>,
}

impl PreparedClassicGuest {
    /// Validate like `prepareClassicGuest` / `ClassicGuestSource::create`:
    /// classic i386 API 3.
    pub fn validate(&self) -> Result<(), String> {
        if self.edition != "classic" {
            return Err("Classic Q2 guest requires Windows i386 game API 3".to_string());
        }
        if self.bytes.is_empty() {
            return Err("Guest PE artifact is empty".to_string());
        }
        crate::guest_worlds::guest_api_supported(
            "classic",
            "q2-classic-game",
            Some(3),
            "windows-i386",
        )?;
        Ok(())
    }
}

/// Classic world construction options (`classic-guest-world.ts`
/// `ClassicGuestWorldOptions`).
///
/// `prepared` is the validated guest artifact, `services` are the classic
/// service gates, and `instruction_budget` is the optional CPU budget
/// (default `5_000_000` in `ClassicGuestSource`). `capabilities`
/// (`WindowsCapabilities`) is host remainder (clock/file capabilities owned
/// by `WindowsGuestRuntime`).
#[derive(Clone, Debug)]
pub struct ClassicGuestWorldOptions {
    pub prepared: PreparedClassicGuest,
    pub services: ClassicGuestServicesOptions,
    pub instruction_budget: Option<u64>,
}

impl ClassicGuestWorldOptions {
    /// Resolved budget (`?? 5_000_000` in the source).
    pub fn instruction_budget_or_default(&self) -> u64 {
        self.instruction_budget.unwrap_or(5_000_000)
    }

    pub fn validate(&self) -> Result<(), String> {
        self.prepared.validate()?;
        self.services.validate()?;
        if let Some(budget) = self.instruction_budget {
            if budget == 0 {
                return Err("Guest instruction budget must be positive".to_string());
            }
        }
        Ok(())
    }
}

/// Classic world revisit (`classic-guest-world.ts` `ClassicGuestRevisit`).
///
/// `levelPath` is the saved level path to `ReadLevel`; the
/// `restoreServerState(world)` callback runs on the fresh destination
/// world after `rebindWorld` and before the level-save read. The callback
/// is host remainder — a registered named closure over the live world
/// (`guest_worlds::GuestWorld` / `GuestExecutionSeam` pattern, as in
/// `guest_worlds::RereleaseGuestRevisit`);
/// this struct keeps the path and the caller executes the callback via
/// the returned travel plan (`TravelStep::ReadLevel`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassicGuestRevisit {
    pub level_path: String,
}

/// Rerelease map-services binding (`rerelease-guest-services-contract.ts`
/// `RereleaseGuestMapServices` portable subset).
///
/// TS is `Omit<ClassicGuestMapServices, "engine"> & Pick<
/// RereleaseGuestServicesOptions, "engine" | "localize" | "debugShapes"
/// | "worldText" | "navigation" | "foreignDamage">`. The omitted
/// engine/scene closures plus `localize`/`debugShapes`/`worldText`/
/// `navigation`/`foreignDamage` are host remainder; this keeps the
/// re-validated scalars (`mapPath`, model-count, `frameMilliseconds`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseGuestMapServices {
    pub map_path: String,
    pub model_count: usize,
    pub frame_milliseconds: u32,
}

impl RereleaseGuestMapServices {
    /// Mirror `RereleaseGuestServices.validateMap` + frame gate.
    pub fn validate(&self) -> Result<(), String> {
        if self.model_count >= 8191 {
            return Err("API2023 map exceeds model capacity".to_string());
        }
        if self.frame_milliseconds == 0 || 1000 % self.frame_milliseconds != 0 {
            return Err("Invalid API2023 frame duration".to_string());
        }
        Ok(())
    }
}

/// Rerelease guest services port (`rerelease-guest-services-contract.ts`
/// `RereleaseGuestServicesPort`).
///
/// The live memory/host/scene leg (`bindMemory` / `bindHost` over
/// `MappedGuestMemory` / `RereleaseQ2GuestHost`, plus `entityState` /
/// `playerState` / `modelAppearance` / `entityInfo` /
/// `publishEntities` / `playerPing` / `setPlayerPing` over the guest
/// `RereleasePublicEdict` views) stays host remainder behind the free
/// decode functions (`rerelease_entity_state` / `rerelease_player_state`
/// / `rerelease_client_ping` etc.) and the `RereleaseServicesState`
/// dispatch below. This trait is the portable dispatch surface a caller
/// drives without faking a host.
pub trait RereleaseGuestServicesPort {
    fn validate_map(&self, binding: &RereleaseGuestMapServices) -> Result<(), String>;
    fn rebind_world(&mut self, binding: &RereleaseGuestMapServices);
    fn complete_spawn(&mut self);
    fn begin_frame(&mut self, frame: i64, live: &HashSet<u32>) -> Result<(), String>;
    fn set_configstring(&mut self, index: i32, value: &str) -> Result<Option<Vec<u8>>, String>;
    fn restore_configstrings(&mut self, values: &[(i32, &str)]) -> Result<(), String>;
    fn drain_messages(&mut self) -> Vec<RereleaseGuestMessage>;
    fn configstrings(&self) -> Vec<(i32, String)>;
    // Host remainder: `bindMemory` / `bindHost`, `entityState`,
    // `playerState`, `modelAppearance`, `entityInfo`,
    // `publishEntities`, `playerPing`, `setPlayerPing` operate over live
    // `GuestMemory` / host entity tables; drive them through
    // `rerelease_entity_state` / `rerelease_player_state` /
    // `rerelease_model_appearance` / `rerelease_link_from_leaves`.
}

impl RereleaseGuestServicesPort for RereleaseServicesState {
    fn validate_map(&self, binding: &RereleaseGuestMapServices) -> Result<(), String> {
        binding.validate()
    }

    fn rebind_world(&mut self, binding: &RereleaseGuestMapServices) {
        self.loading = true;
        self.frame = 0;
        self.configstrings.clear();
        self.queue.reset();
        self.links.clear();
        self.seed_map(&binding.map_path, binding.model_count);
    }

    fn complete_spawn(&mut self) {
        self.loading = false;
    }

    fn begin_frame(&mut self, frame: i64, live: &HashSet<u32>) -> Result<(), String> {
        if !(0..=0xffff_ffff).contains(&frame) {
            return Err("Invalid API2023 frame".to_string());
        }
        self.frame = frame;
        self.links.retain(|actor, _| live.contains(actor));
        Ok(())
    }

    fn set_configstring(&mut self, index: i32, value: &str) -> Result<Option<Vec<u8>>, String> {
        // `RereleaseServicesState::set_configstring` already validates,
        // dedupes, rebuilds weapon models, and returns the post-load
        // multicast packet; the engine lightstyle/music emits are host
        // remainder.
        Self::validate_configstring(index, value)?;
        if self.configstrings.get(&index) == Some(&value.to_string()) {
            return Ok(None);
        }
        self.store_configstring(index, value);
        self.weapon_models.remove(&index);
        if Self::is_weapon_model(index, value) {
            self.weapon_models.insert(index, value[1..].to_string());
        }
        if self.loading {
            return Ok(None);
        }
        Ok(Some(configstring_packet(index as usize, value)))
    }

    fn restore_configstrings(&mut self, values: &[(i32, &str)]) -> Result<(), String> {
        self.restore_configstrings(values)
    }

    fn drain_messages(&mut self) -> Vec<RereleaseGuestMessage> {
        self.queue.drain_messages()
    }

    fn configstrings(&self) -> Vec<(i32, String)> {
        let mut out: Vec<(i32, String)> = self
            .configstrings
            .iter()
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        out.sort_by_key(|(index, _)| *index);
        out
    }
}

// ---------------------------------------------------------------------------
// Guest-services remainders (classic-guest-services.ts /
// rerelease-guest-services.ts): scoped motion guards, message/print/sound
// gates, inline-model/entity-info/publish predicates, invoke gates, and
// the `Info_*` memory execution. Host-bound legs (live `MappedGuestMemory`
// hosts, `SharedSimulation` scene/collision engines, combat/inventory
// bindings, `bindEntity`/`linkBody`/`body` composites) stay behind the
// seam traits above; this section ports only their portable predicates.
// ---------------------------------------------------------------------------

/// `withInputMovement` (`ClassicGuestServices` / `RereleaseGuestServices`):
/// scoped save/set/restore of the per-actor motion projection. On the
/// outermost exit for the actor the slice-internal `motionBodies` entry is
/// also cleared (the TS `finally` delete); nested scopes restore the
/// previous projection. Generic over the projection value so the host owns
/// the `NativeInputMotion` objects; `actor` is the shared actor slot.
pub fn with_input_movement<T, B, R>(
    input: &mut HashMap<u32, T>,
    bodies: &mut HashMap<u32, B>,
    actor: u32,
    projection: T,
    run: impl FnOnce() -> R,
) -> R {
    let previous = input.remove(&actor);
    input.insert(actor, projection);
    let outcome = run();
    match previous {
        Some(previous) => {
            input.insert(actor, previous);
        }
        None => {
            input.remove(&actor);
            bodies.remove(&actor);
        }
    }
    outcome
}

/// `withPlayerMovement`: scoped save/set/restore of the pending equipment
/// movement consumed by the classic `pmove` service (`runClassicGuestPmove`
/// `equipment` leg). The service consumes the value one-shot; the caller
/// restores the previous value after the slice.
pub fn with_player_movement<T, R>(
    pending: &mut Option<T>,
    movement: Option<T>,
    run: impl FnOnce() -> R,
) -> R {
    let previous = std::mem::replace(pending, movement);
    let outcome = run();
    *pending = previous;
    outcome
}

/// One-shot take of the pending equipment movement (`pmove` service head:
/// `const equipment = this.#playerMovement; this.#playerMovement = undefined`).
pub fn take_player_movement<T>(pending: &mut Option<T>) -> Option<T> {
    pending.take()
}

/// Classic client velocity from `ps` eighths (`body` fallback: `int16 * 0.125`).
pub fn classic_client_velocity_eighths(velocity_eighths: [i16; 3]) -> [f32; 3] {
    [
        (velocity_eighths[0] as f32) * 0.125,
        (velocity_eighths[1] as f32) * 0.125,
        (velocity_eighths[2] as f32) * 0.125,
    ]
}

/// `body`/`bindEntity` velocity precedence: motion-slice read, then the
/// pending caller velocity, then the guest client prefix, then zero.
pub fn body_velocity(
    motion: Option<[f32; 3]>,
    pending: Option<[f32; 3]>,
    client: Option<[f32; 3]>,
) -> [f32; 3] {
    motion.or(pending).or(client).unwrap_or([0.0, 0.0, 0.0])
}

/// `body` origin precedence: motion-slice origin wins over the guest view.
pub fn body_origin(motion: Option<[f32; 3]>, guest: [f32; 3]) -> [f32; 3] {
    motion.unwrap_or(guest)
}

/// `bindEntity` velocity-write gate (classic): a changed velocity outside a
/// motion slice requires a source semantic binding and a client slot.
pub fn classic_velocity_write_required(
    changed: bool,
    is_client: bool,
    has_writer: bool,
) -> Result<bool, String> {
    if changed && (!is_client || !has_writer) {
        return Err("API3 velocity writes require a source semantic binding".to_string());
    }
    Ok(changed)
}

/// `bindEntity` velocity-write gate (rerelease): additionally requires a
/// live `client` pointer on the edict.
pub fn rerelease_velocity_write_required(
    changed: bool,
    is_client: bool,
    has_client: bool,
    has_writer: bool,
) -> Result<bool, String> {
    if changed && (!is_client || !has_client || !has_writer) {
        return Err("API2023 velocity writes require a source semantic binding".to_string());
    }
    Ok(changed)
}

/// Classic `linkBody` collision role: `solid == 1` is a trigger.
pub fn classic_link_role(solid: i32) -> &'static str {
    if solid == 1 {
        "trigger"
    } else {
        "solid"
    }
}

/// Classic `linkBody` monster flags: bit 2 dead, bit 4 monster.
pub fn classic_link_flags(flags: i32) -> (bool, bool) {
    ((flags & 2) != 0, (flags & 4) != 0)
}

/// Rerelease `prepareLink` collision role: `solid == 1` is a trigger.
pub fn rerelease_link_role(solid: u8) -> &'static str {
    if solid == 1 {
        "trigger"
    } else {
        "solid"
    }
}

/// Rerelease `prepareLink` monster flags: bit 2 dead, bit 4 monster.
pub fn rerelease_link_flags(flags: u32) -> (bool, bool) {
    ((flags & 2) != 0, (flags & 4) != 0)
}

/// Classic `playerView` slot/actor validation (distinct wording from
/// `playerGrounded`'s movement-state message).
pub fn classic_player_view_slot_ok(
    slot: i64,
    max_clients: i64,
    is_live: bool,
    is_current: bool,
) -> Result<(), String> {
    if slot < 1 || slot > max_clients || !is_live || !is_current {
        return Err("API3 player view requires the current client actor".to_string());
    }
    Ok(())
}

/// Classic `setPlayerViewRoll` profile gate: the write needs a declared
/// private client layout (`profile === null` throws first).
pub fn classic_source_view_profile_ok(has_profile: bool) -> Result<(), String> {
    if !has_profile {
        return Err("API3 source view writes require a declared private client layout".to_string());
    }
    Ok(())
}

/// Classic `setPlayerViewRoll` slot/actor gate.
pub fn classic_source_view_slot_ok(
    slot: i64,
    max_clients: i64,
    is_live: bool,
    is_current: bool,
) -> Result<(), String> {
    if slot < 1 || slot > max_clients || !is_live || !is_current {
        return Err("API3 source view requires the current client actor".to_string());
    }
    Ok(())
}

/// Rerelease `playerView` slot/actor validation (distinct wording).
pub fn rerelease_player_view_slot_ok(
    slot: i64,
    max_clients: i64,
    is_live: bool,
    is_current: bool,
) -> Result<(), String> {
    if slot < 1 || slot > max_clients || !is_live || !is_current {
        return Err("API2023 player view requires the current client actor".to_string());
    }
    Ok(())
}

/// Rerelease `setPlayerViewRoll` slot/actor gate.
pub fn rerelease_source_view_slot_ok(
    slot: i64,
    max_clients: i64,
    is_live: bool,
    is_current: bool,
) -> Result<(), String> {
    if slot < 1 || slot > max_clients || !is_live || !is_current {
        return Err("API2023 source view requires the current client actor".to_string());
    }
    Ok(())
}

/// Client-presence gates for the movement/view/view-roll reads.
pub fn classic_movement_client_gate(has_client: bool) -> Result<(), String> {
    if has_client {
        Ok(())
    } else {
        Err("API3 movement state has no client".to_string())
    }
}

pub fn classic_player_view_client_gate(has_client: bool) -> Result<(), String> {
    if has_client {
        Ok(())
    } else {
        Err("API3 player view has no client".to_string())
    }
}

pub fn classic_source_view_client_gate(has_client: bool) -> Result<(), String> {
    if has_client {
        Ok(())
    } else {
        Err("API3 source view has no client".to_string())
    }
}

pub fn rerelease_source_view_client_gate(has_client: bool) -> Result<(), String> {
    if has_client {
        Ok(())
    } else {
        Err("API2023 source view has no client".to_string())
    }
}

/// Classic `message` operation classification (`Invalid API 3 message
/// operation {op}` is the throw for anything else).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassicMessageOp {
    WriteChar,
    WriteByte,
    WriteShort,
    WriteLong,
    WriteFloat,
    WriteString,
    WritePosition,
    WriteDir,
    WriteAngle,
    Multicast,
    Unicast,
}

pub fn classic_message_op(operation: &str) -> Option<ClassicMessageOp> {
    Some(match operation {
        "WriteChar" => ClassicMessageOp::WriteChar,
        "WriteByte" => ClassicMessageOp::WriteByte,
        "WriteShort" => ClassicMessageOp::WriteShort,
        "WriteLong" => ClassicMessageOp::WriteLong,
        "WriteFloat" => ClassicMessageOp::WriteFloat,
        "WriteString" => ClassicMessageOp::WriteString,
        "WritePosition" => ClassicMessageOp::WritePosition,
        "WriteDir" => ClassicMessageOp::WriteDir,
        "WriteAngle" => ClassicMessageOp::WriteAngle,
        "multicast" => ClassicMessageOp::Multicast,
        "unicast" => ClassicMessageOp::Unicast,
        _ => return None,
    })
}

pub fn classic_message_invalid_error(operation: &str) -> String {
    format!("Invalid API 3 message operation {operation}")
}

/// Rerelease `print` outcome (`print(slot, level, text, broadcast, center)`):
/// host print vs dropped vs packet. `Packet` with a multicast audience is
/// broadcast (the caller also host-prints), mirroring the TS dual
/// `enqueue` + `options.print` path.
#[derive(Clone, Debug, PartialEq)]
pub enum RereleasePrintOutcome {
    HostPrint(String),
    Dropped,
    Packet {
        audience: ClassicGuestAudience,
        bytes: Vec<u8>,
    },
}

pub fn rerelease_execute_print_outcome(
    broadcast: bool,
    center: bool,
    slot: Option<i32>,
    accepts_client: bool,
    level: i64,
    text: &str,
) -> RereleasePrintOutcome {
    if !broadcast && slot.is_none() {
        return RereleasePrintOutcome::HostPrint(text.to_string());
    }
    if slot.is_some() && !accepts_client {
        return RereleasePrintOutcome::Dropped;
    }
    let bytes = print_packet(center, level, text);
    let audience = if broadcast {
        ClassicGuestAudience::Multicast {
            origin: [0.0, 0.0, 0.0],
            scope: "all".to_string(),
        }
    } else {
        ClassicGuestAudience::Unicast {
            slot: slot.unwrap_or(0),
        }
    };
    RereleasePrintOutcome::Packet { audience, bytes }
}

/// Rerelease `inlineModel(index)`: `*N` names resolve to a geometry model;
/// index 1 with the map path is the world (0). Anything else throws
/// `Invalid API2023 inline model {path}`.
pub fn rerelease_inline_model(
    index: i32,
    path: &str,
    map_path: &str,
    model_count: usize,
) -> Result<i32, String> {
    if index == 1 && path == map_path {
        return Ok(0);
    }
    let invalid = || format!("Invalid API2023 inline model {path}");
    if !path.starts_with('*') {
        return Err(invalid());
    }
    let rest = &path[1..];
    let model: i64 = if rest.is_empty() {
        0
    } else {
        rest.parse::<i64>().map_err(|_| invalid())?
    };
    if model < 0 || model as usize >= model_count || model > i32::MAX as i64 {
        return Err(invalid());
    }
    Ok(model as i32)
}

/// Rerelease `acceptsClient` default (no override): client slot, within the
/// entity table, and reserved client. The caller applies the options override
/// first when present.
pub fn rerelease_accepts_client(
    slot: i64,
    max_clients: i64,
    entity_count: i64,
    is_reserved: bool,
) -> bool {
    (1..=max_clients).contains(&slot) && slot < entity_count && is_reserved
}

/// Rerelease `entityInfo(slot)` row.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseEntityInfo {
    pub actor: Option<u32>,
    pub active: bool,
    pub server_flags: u32,
    pub areas: [i32; 2],
    pub clusters: Option<Vec<i32>>,
    pub first_cluster: i32,
    pub headnode: i32,
    pub owner_slot: Option<i32>,
}

/// Build the `entityInfo` row from the edict link view plus the cached link
/// metadata. No cached link yields an empty cluster list; an overflowed
/// link payload stays `None` (the `null` clusters case).
pub fn rerelease_entity_info(
    actor: Option<u32>,
    inuse: bool,
    server_flags: u32,
    areanum: i32,
    areanum2: i32,
    link: Option<&RereleaseLinkMetadata>,
    owner_slot: Option<i32>,
) -> RereleaseEntityInfo {
    let (clusters, first_cluster, headnode) = match link {
        None => (Some(Vec::new()), 0, 0),
        Some(link) => (link.clusters.clone(), link.first_cluster, link.headnode),
    };
    RereleaseEntityInfo {
        actor,
        active: inuse,
        server_flags,
        areas: [areanum, areanum2],
        clusters,
        first_cluster,
        headnode,
        owner_slot,
    }
}

/// `Number.MAX_SAFE_INTEGER`: the lossless effect bound for the rerelease
/// `publishEntities` model projection.
pub const RERELEASE_MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// `publishEntities` effects guard for rerelease (`effects > MAX_SAFE_INTEGER`
/// throws because the projection needs a lossless value).
pub fn rerelease_effects_lossless(effects: u64) -> Result<u64, String> {
    if effects > RERELEASE_MAX_SAFE_INTEGER {
        return Err(
            "Shared model effect projection requires a lossless API2023 effect value".to_string(),
        );
    }
    Ok(effects)
}

/// Classic `publishEntities` visibility: `svflags & 1 == 0`.
pub fn classic_publish_visible(server_flags: u32) -> bool {
    (server_flags & 1) == 0
}

/// Rerelease `publishEntities` visibility: in use and `svflags & 1 == 0`.
pub fn rerelease_publish_visible(inuse: u8, server_flags: u32) -> bool {
    inuse != 0 && (server_flags & 1) == 0
}

/// Classic `sound` entity gate (`entity === null` throws).
pub fn classic_sound_entity_gate(has_entity: bool) -> Result<(), String> {
    if has_entity {
        Ok(())
    } else {
        Err("API 3 sound requires an entity".to_string())
    }
}

/// Classic `sound` origin: explicit wins; else the box centroid for a brush
/// (`solid == 3`); else the edict origin.
pub fn classic_sound_origin(
    explicit: Option<[f64; 3]>,
    solid: i32,
    entity_origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
) -> [f64; 3] {
    match explicit {
        Some(origin) => origin,
        None if solid == 3 => [
            entity_origin[0] + (bounds_min[0] + bounds_max[0]) * 0.5,
            entity_origin[1] + (bounds_min[1] + bounds_max[1]) * 0.5,
            entity_origin[2] + (bounds_min[2] + bounds_max[2]) * 0.5,
        ],
        None => entity_origin,
    }
}

/// Classic `sound` positioned flag: any explicit origin, the network-origin
/// bit, or a brush (`solid == 3`).
pub fn classic_sound_positioned(explicit_present: bool, server_flags: i32, solid: i32) -> bool {
    explicit_present || (server_flags & 1) != 0 || solid == 3
}

/// Rerelease `sound` entity/origin gate (neither throws).
pub fn rerelease_sound_entity_gate(has_state: bool, has_origin: bool) -> Result<(), String> {
    if has_state || has_origin {
        Ok(())
    } else {
        Err("API2023 sound has neither entity nor origin".to_string())
    }
}

/// Rerelease `sound` origin: event origin wins; else the box centroid for a
/// brush (`solid == 3`); else the state origin; zero when there is no state.
pub fn rerelease_sound_origin(
    event_origin: Option<[f64; 3]>,
    state_origin: Option<[f64; 3]>,
    solid: u8,
    bounds_min: Option<[f64; 3]>,
    bounds_max: Option<[f64; 3]>,
) -> [f64; 3] {
    if let Some(origin) = event_origin {
        return origin;
    }
    match (state_origin, solid, bounds_min, bounds_max) {
        (Some(origin), 3, Some(min), Some(max)) => [
            origin[0] + (min[0] + max[0]) * 0.5,
            origin[1] + (min[1] + max[1]) * 0.5,
            origin[2] + (min[2] + max[2]) * 0.5,
        ],
        (Some(origin), _, _, _) => origin,
        _ => [0.0, 0.0, 0.0],
    }
}

/// Rerelease `sound` audience: client events unicast (with the caller
/// `dupe_key`); others multicast (`all` for channel 8 or zero attenuation,
/// else `phs`), reliable on channel 16, dupe key 0.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseSoundAudience {
    pub audience: ClassicGuestAudience,
    pub reliable: bool,
    pub dupe_key: i64,
}

pub fn rerelease_sound_audience(
    is_client: bool,
    client_slot: i32,
    dupe_key: i64,
    origin: [f64; 3],
    channel: i64,
    attenuation: f64,
) -> RereleaseSoundAudience {
    let audience = if is_client {
        ClassicGuestAudience::Unicast { slot: client_slot }
    } else {
        ClassicGuestAudience::Multicast {
            origin,
            scope: if (channel & 8) != 0 || attenuation == 0.0 {
                "all".to_string()
            } else {
                "phs".to_string()
            },
        }
    };
    RereleaseSoundAudience {
        audience,
        reliable: (channel & 16) != 0,
        dupe_key: if is_client { dupe_key } else { 0 },
    }
}

/// Rerelease `invoke` `DebugGraph` gate: the value argument must be a float.
pub fn rerelease_debug_graph_value_ok(kind: &str) -> Result<(), String> {
    if kind != "float32" {
        return Err("API2023 graph requires a float".to_string());
    }
    Ok(())
}

/// Rerelease `invoke` `SendToClipBoard` gate: only a client clipboard writes.
pub fn rerelease_clipboard_write(kind: &str) -> bool {
    kind == "client"
}

/// Rerelease `invoke` `clip` gate: both bounds pointers or neither.
pub fn rerelease_clip_bounds_gate(min_present: bool, max_present: bool) -> Result<(), String> {
    if min_present != max_present {
        return Err("API2023 clip requires both bounds or neither".to_string());
    }
    Ok(())
}

/// Read a NUL-terminated guest string (`readGuestString`): throws when no
/// terminator appears within `maximum` bytes.
pub fn read_guest_string_at(
    memory: &GuestMemory,
    address: u64,
    maximum: usize,
) -> Result<String, String> {
    let mut text = Vec::new();
    for index in 0..maximum {
        let byte = rd_u8(memory, address + index as u64)?;
        if byte == 0 {
            return Ok(String::from_utf8_lossy(&text).into_owned());
        }
        text.push(byte);
    }
    Err("Q2 guest string has no terminator within its source limit".to_string())
}

/// `Info_RemoveKey` / `Info_SetValueForKey` (`info` in TS) over guest
/// memory: strip `key` pairs from the string at `address`, for a set
/// append the sanitized `\\key\\value` pair, write the result back with a
/// NUL terminator, and return the guest boolean. `value: None` removes;
/// `Some` sets (empty removes). A set with over-cap key/value (64/256) or
/// `\\";` characters returns `Ok(false)` without touching memory; a set
/// that no longer fits returns the stripped string with `Ok(false)`.
/// The caller reads `key`/`value` with [`read_guest_string_at`]
/// (2048 limit) like the TS `requiredPointer` legs.
pub fn rerelease_info_execute(
    memory: &mut GuestMemory,
    address: u64,
    key: &str,
    value: Option<&str>,
) -> Result<bool, String> {
    let input = read_guest_string_at(memory, address, 2048)?;
    let mut output = String::new();
    let mut found = false;
    let mut cursor = 0;
    while cursor < input.len() {
        let start = cursor;
        if input.as_bytes().get(cursor) == Some(&b'\\') {
            cursor += 1;
        }
        let Some(separator) = input[cursor..].find('\\').map(|index| cursor + index) else {
            output.push_str(&input[start..]);
            break;
        };
        let end = input[separator + 1..]
            .find('\\')
            .map(|index| separator + 1 + index)
            .unwrap_or(input.len());
        if &input[cursor..separator] == key {
            found = true;
        } else {
            output.push_str(&input[start..end]);
        }
        cursor = end;
    }
    let mut result = found;
    if let Some(value) = value {
        if key.len() >= 64
            || value.len() >= 256
            || key.contains(['\\', '"', ';'])
            || value.contains(['\\', '"', ';'])
        {
            return Ok(false);
        }
        result = value.is_empty() || output.len() + key.len() + value.len() + 2 < 2048;
        if result && !value.is_empty() {
            let pair = format!("\\{key}\\{value}");
            for ch in pair.chars() {
                let byte = (ch as u32 & 127) as u8;
                if (32..127).contains(&byte) {
                    output.push(char::from(byte));
                }
            }
        }
    }
    let bytes = output.as_bytes().to_vec();
    memory
        .write_bytes(address, &bytes)
        .map(|_| ())
        .map_err(|e| format!("guest info write failed: {e:?}"))?;
    memory
        .write_bytes(address + bytes.len() as u64, &[0])
        .map(|_| ())
        .map_err(|e| format!("guest info write failed: {e:?}"))?;
    Ok(result)
}
