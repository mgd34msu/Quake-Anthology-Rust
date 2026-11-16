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
    if index >= CLASSIC_LIGHTSTYLE_FIRST && index < CLASSIC_LIGHTSTYLE_FIRST + CLASSIC_LIGHTSTYLE_COUNT {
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
    for (kind, base) in [("model", CLASSIC_MODEL_BASE), ("sound", CLASSIC_SOUND_BASE), ("image", CLASSIC_IMAGE_BASE)] {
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
    if index >= RERELEASE_LIGHTSTYLE_FIRST && index < RERELEASE_LIGHTSTYLE_FIRST + RERELEASE_LIGHTSTYLE_COUNT {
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
        self.bytes.push((value as u8) & 0xff);
    }
    pub fn short(&mut self, value: i64) {
        let bits = (value as i64) as u16;
        self.bytes.push((bits & 0xff) as u8);
        self.bytes.push(((bits >> 8) & 0xff) as u8);
    }
    pub fn long(&mut self, value: i64) {
        let bits = (value as i64) as u32;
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
    8 | if volume != 1.0 { 1 } else { 0 } | if attenuation != 1.0 { 2 } else { 0 } | if positioned { 4 } else { 0 }
        | if offset != 0.0 { 16 } else { 0 }
}

/// Classic sound parameter validation.
pub fn classic_sound_params_ok(volume: f64, attenuation: f64, offset: f64) -> bool {
    (0.0..=1.0).contains(&volume) && (0.0..=4.0).contains(&attenuation) && (0.0..=0.255).contains(&offset)
}

/// Classic sound destination from channel bits and attenuation.
pub fn classic_sound_destination(channel: i64, attenuation: f64) -> i64 {
    let base = if (channel & 8) != 0 || attenuation == 0.0 { 0 } else { 1 };
    base + if (channel & 8) == 0 && (channel & 16) != 0 {
        3
    } else {
        0
    }
}

/// Rerelease `sound()` flags: entity bit 3, volume 0, attenuation
/// 1, positioned 2, time offset 4, extended index (5) for
/// `soundIndex > 255`.
pub fn rerelease_sound_flags(has_entity: bool, volume: f64, attenuation: f64, time_offset: f64, sound_index: i64) -> i64 {
    (if has_entity { 8 } else { 0 })
        | if volume != 1.0 { 1 } else { 0 }
        | if attenuation != 1.0 { 2 } else { 0 }
        | 4
        | if time_offset != 0.0 { 16 } else { 0 }
        | if sound_index > 255 { 32 } else { 0 }
}

/// Rerelease sound parameter validation.
pub fn rerelease_sound_params_ok(volume: f64, attenuation: f64, time_offset: f64, sound_index: i64) -> bool {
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
        let next = text[separator + 1..].find('\\').map(|index| separator + 1 + index);
        let (key, end) = (text[cursor..separator].to_string(), next.unwrap_or(text.len()));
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
    if key.len() >= 64 || value.len() >= 256 || key.contains(['\\', '"', ';']) || value.contains(['\\', '"', ';']) {
        return Ok(input.to_string());
    }
    let (pairs, tail) = parse_info_pairs(input);
    let mut output: Vec<(String, String)> = pairs
        .into_iter()
        .filter(|(existing, _)| existing != key)
        .collect();
    let remaining: usize = output.iter().map(|(existing, existing_value)| existing.len() + existing_value.len() + 2).sum();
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
        Some(slash) => (appearance[..slash].to_string(), appearance[slash + 1..].to_string()),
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
        return Err(format!("Q3 network fast restart is incompatible: {plan_kind}"));
    }
    if !round_current {
        return Err("Q3 network source round is already retired".to_string());
    }
    Ok(())
}

/// Rebind rule: a new round must retain the server state and product.
pub fn q3_source_round_rebind(new_round_present: bool, state_retained: bool, product_retained: bool) -> Result<(), String> {
    if !new_round_present || !state_retained || !product_retained {
        return Err("Q3 network requires a new round with retained server state and product".to_string());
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
pub fn guest_bots_checkpoint_gate(checkpoint: &Q3GuestBotsCheckpoint, expected_assets: &str) -> Result<(), String> {
    if checkpoint.version != 1 {
        return Err("Invalid guest bot checkpoint version".to_string());
    }
    if checkpoint.assets != expected_assets {
        return Err("Guest bot assets differ from saved source".to_string());
    }
    if !checkpoint.memory_present || !checkpoint.library_present || !checkpoint.bsp_present || !checkpoint.navigation_present {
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
        return Err(format!("Bot map {requested} does not match active guest world {active}"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_configstring_tables() {
        assert_eq!(classic_resource_base("model"), Some(32));
        assert_eq!(classic_resource_base("sound"), Some(288));
        assert_eq!(classic_resource_base("image"), Some(544));
        assert_eq!(classic_resource_base("nope"), None);
        assert!(classic_configstring_ok(2079));
        assert!(!classic_configstring_ok(2080));
        assert_eq!(classic_lightstyle(800), Some(0));
        assert_eq!(classic_lightstyle(1055), Some(255));
        assert_eq!(classic_lightstyle(1056), None);
        assert!(classic_model_notify(33));
        assert!(!classic_model_notify(32));
        let seeds = classic_seed_map("maps/q2dm1.bsp", 3);
        assert_eq!(seeds[0], (33usize, "maps/q2dm1.bsp".to_string()));
        assert_eq!(seeds[1], (34usize, "*1".to_string()));
        assert_eq!(classic_resource_slot(33), Some(("model", 1)));
        assert_eq!(classic_resource_slot(1), None);
    }

    #[test]
    fn rerelease_configstring_tables() {
        assert_eq!(rerelease_resource_base("model"), Some((62, 8192)));
        assert!(rerelease_configstring_ok(12447, "x"));
        assert!(!rerelease_configstring_ok(12448, "x"));
        assert!(!rerelease_configstring_ok(1, "a\0b"));
        assert_eq!(rerelease_lightstyle(10814), Some(0));
        assert_eq!(rerelease_lightstyle(11070), None);
        let seeds = rerelease_seed_map("maps/q2dm1.bsp", 3);
        assert_eq!(seeds[0], (63usize, "maps/q2dm1.bsp".to_string()));
        assert_eq!(seeds[1], (64usize, "*1".to_string()));
        assert!(rerelease_is_weapon_model(63, "#weapon.md2"));
        assert!(!rerelease_is_weapon_model(63, "weapon.md2"));
        assert_eq!(rerelease_skin_index(5), 11587);
    }

    #[test]
    fn shared_validation() {
        assert!(maxclients_ok(1));
        assert!(maxclients_ok(256));
        assert!(!maxclients_ok(0));
        assert!(!maxclients_ok(257));
        assert!(frame_milliseconds_ok(20));
        assert!(frame_milliseconds_ok(10));
        assert!(!frame_milliseconds_ok(7));
        assert!(!frame_milliseconds_ok(0));
        assert!(classic_model_capacity_ok(255));
        assert!(!classic_model_capacity_ok(256));
        assert!(rerelease_model_capacity_ok(8190));
        assert!(!rerelease_model_capacity_ok(8191));
        assert!(!configstring_changed(Some("x"), "x"));
        assert!(configstring_changed(None, "x"));
    }

    #[test]
    fn byte_writer_encoders() {
        let mut writer = ByteWriter::new();
        writer.byte(13);
        writer.short(300);
        writer.string("hi");
        assert_eq!(writer.finish(), vec![13, 44, 1, b'h', b'i', 0]);
        let mut packet = ByteWriter::new();
        packet.pos([8.0, -8.0, 0.5]);
        assert_eq!(packet.finish(), vec![64, 192, 4]);
        let mut angle = ByteWriter::new();
        angle.angle(90.0);
        assert_eq!(angle.finish(), vec![64]);
        let mut floats = ByteWriter::new();
        floats.float(1.0);
        floats.long(-1);
        assert_eq!(floats.finish(), vec![0, 0, 128, 63, 255, 255, 255, 255]);
        let mut dir = ByteWriter::new();
        assert_eq!(dir.dir([0.0, 0.0, 0.0]), 0);
    }

    #[test]
    fn print_and_multicast_packets() {
        assert_eq!(print_opcode(true), 15);
        assert_eq!(print_opcode(false), 10);
        assert_eq!(print_packet(true, 5, "center"), vec![15, b'c', b'e', b'n', b't', b'e', b'r', 0]);
        assert_eq!(print_packet(false, 2, "hi"), vec![10, 2, b'h', b'i', 0]);
        assert_eq!(multicast_scope(0), Some(("all", false)));
        assert_eq!(multicast_scope(1), Some(("phs", false)));
        assert_eq!(multicast_scope(2), Some(("pvs", false)));
        assert_eq!(multicast_scope(3), Some(("all", true)));
        assert_eq!(multicast_scope(6), None);
        assert!(audience_accepts(1, 8));
        assert!(!audience_accepts(0, 8));
        assert_eq!(configstring_packet(5, "x"), vec![13, 5, 0, b'x', 0]);
    }

    #[test]
    fn sound_flags_and_destinations() {
        assert_eq!(classic_sound_flags(1.0, 1.0, false, 0.0), 8);
        assert_eq!(classic_sound_flags(0.5, 2.0, true, 0.1), 8 | 1 | 2 | 4 | 16);
        assert!(classic_sound_params_ok(0.5, 1.0, 0.0));
        assert!(!classic_sound_params_ok(2.0, 1.0, 0.0));
        assert_eq!(classic_sound_destination(0, 1.0), 1);
        assert_eq!(classic_sound_destination(8, 1.0), 0);
        assert_eq!(classic_sound_destination(16, 1.0), 4);
        assert_eq!(rerelease_sound_flags(true, 1.0, 1.0, 0.0, 10), 8 | 4);
        assert_eq!(rerelease_sound_flags(false, 0.5, 2.0, 0.1, 300), 1 | 2 | 4 | 16 | 32);
        assert!(rerelease_sound_params_ok(0.5, 1.0, 0.0, 2047));
        assert!(!rerelease_sound_params_ok(0.5, 1.0, 0.0, 2048));
    }

    #[test]
    fn info_string_set_remove() {
        let input = "\\name\\Bob\\skill\\3\\";
        assert_eq!(info_set(input, "skill", "4"), Ok("\\name\\Bob\\skill\\4\\".to_string()));
        // TS Info_SetValueForKey preserves the original tail (trailing \); Rust left has it
        assert_eq!(info_set(input, "newkey", "v"), Ok("\\name\\Bob\\skill\\3\\newkey\\v\\".to_string()));
        assert_eq!(info_remove(input, "name"), "\\skill\\3\\".to_string());
        assert_eq!(info_set("x", "bad;key", "v"), Ok("x".to_string()));
        assert_eq!(info_set("x", "k", "v;v"), Ok("x".to_string()));
    }

    #[test]
    fn appearance_helpers() {
        assert_eq!(model_alpha(0.5, 32), 0.5);
        assert_eq!(model_alpha(0.0, 32), 0.3);
        assert_eq!(model_alpha(0.0, 0), 1.0);
        assert_eq!(model_scale(0.0), 1.0);
        assert_eq!(model_scale(2.5), 2.5);
        let mut skins = HashMap::new();
        skins.insert(1313usize, "player\\female/skin".to_string());
        assert_eq!(skin_configstring(&skins, 1), "player\\female/skin");
        assert_eq!(skin_configstring(&skins, 2), "player\\male/grunt");
        assert_eq!(split_appearance("player\\male/grunt"), ("male".to_string(), "grunt".to_string()));
        assert_eq!(split_appearance("male"), ("male".to_string(), "grunt".to_string()));
    }

    #[test]
    fn q3_engine_and_runtime_surface() {
        assert_eq!(Q3EngineKind::Qvm.as_str(), "qvm");
        assert_eq!(Q3EngineKind::Native.as_str(), "native");
        assert!(Q3HostKind::Native.has_source_round());
        assert!(!Q3HostKind::Guest.has_source_round());
        assert_eq!(q3_admission_rejected(Some("full")), Some("full".to_string()));
        assert_eq!(q3_admission_rejected(None), None);
        assert!(q3_source_round_preflight("source-reset", true).is_ok());
        assert!(q3_source_round_preflight("other", true).is_err());
        assert!(q3_source_round_preflight("source-reset", false).is_err());
        assert!(q3_source_round_rebind(true, true, true).is_ok());
        assert!(q3_source_round_rebind(false, true, true).is_err());
        assert!(q3_restore_requires_guest("restore", true).is_ok());
        assert!(q3_restore_requires_guest("restore", false).is_err());
        assert!(q3_server_id_ok("restore", 5, 5).is_ok());
        assert!(q3_server_id_ok("restore", 5, 6).is_err());
        assert!(q3_pure_enabled(1));
        assert!(q3_flood_protect(1));
        assert_eq!(q3_guest_occupied(&[1, 3]), vec![1, 3]);
        let mut occupied: HashSet<i64> = HashSet::new();
        occupied.insert(1);
        assert!(occupied.contains(&1));
    }
}
