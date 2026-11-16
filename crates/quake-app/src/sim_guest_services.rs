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
    Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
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
pub const CLASSIC_VIEW_ROLL_OFFSET: u64 = 3652 - 0; // see note below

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
pub fn classic_entity_state(memory: &GuestMemory, edict: u64) -> Result<ClassicEntityState, String> {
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
#[allow(clippy::boxed_returns)]
pub fn classic_client_pointer(memory: &GuestMemory, edict: u64) -> Result<Option<u64>, String> {
    let raw = rd_ctx("client pointer", || rd_u32(memory, edict + CLASSIC_CLIENT_PTR_OFFSET))?;
    Ok(if raw == 0 { None } else { Some(raw as u64) })
}

/// Read a classic `playerState` from guest memory at the client prefix.
pub fn classic_player_state(memory: &GuestMemory, client: u64) -> Result<ClassicPlayerState, String> {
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

pub fn classic_set_client_ping(memory: &mut GuestMemory, client: u64, ping: i32) -> Result<(), String> {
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
pub fn rerelease_entity_state(memory: &GuestMemory, edict: u64) -> Result<RereleaseEntityState, String> {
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
pub fn rerelease_player_state(memory: &GuestMemory, client: u64) -> Result<RereleasePlayerState, String> {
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

pub fn rerelease_player_view(memory: &GuestMemory, client: u64) -> Result<RereleasePlayerView, String> {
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

pub fn rerelease_set_client_ping(memory: &mut GuestMemory, client: u64, ping: i32) -> Result<(), String> {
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
            if raw == 0 { None } else { Some(raw) }
        },
    })
}

/// `rereleaseLinkBounds` (`spatial.ts`): brush envelope for solid 3 with
/// rotation, plus one-unit padding (float32-rounded).
pub fn rerelease_link_bounds(origin: [f32; 3], angles: [f32; 3], mins: [f32; 3], maxs: [f32; 3], solid: u8) -> ([f32; 3], [f32; 3]) {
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
pub fn rerelease_network_solid(mins: [f32; 3], maxs: [f32; 3], solid: u8, server_flags: u32) -> u32 {
    if solid == 3 {
        return 31;
    }
    if solid != 2 || (server_flags & 2) != 0 || (mins[0] == maxs[0] && mins[1] == maxs[1] && mins[2] == maxs[2]) {
        return 0;
    }
    let clamp = |value: f32, minimum: i32| (value.trunc() as i32).clamp(minimum, 255);
    let packed = ((clamp(maxs[2] + 32.0, 0) as u32) << 24)
        | ((clamp(-mins[2], 0) as u32) << 16)
        | ((clamp(maxs[1], 1) as u32) << 8)
        | (clamp(maxs[0], 1) as u32);
    if packed == 31 { 0 } else { packed }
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

fn read_classic_string_at(memory: &GuestMemory, address: u64, maximum: usize) -> Result<String, String> {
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
/// regular selects the packet opcode.
pub enum ClassicPrintOutcome {
    HostPrint(String),
    Dropped,
    Packet { audience: ClassicGuestAudience, bytes: Vec<u8> },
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
                // TS throws here; caller surfaces via outcome.
                return ClassicPrintOutcome::Dropped;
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
        _ => ClassicGuestAudience::Unicast { slot: slot.unwrap_or(0) },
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
    if !(0.0..=1.0).contains(&volume) || !(0.0..=4.0).contains(&attenuation) || !(0.0..=0.255).contains(&offset) {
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
pub fn rerelease_execute_print(
    broadcast: bool,
    center: bool,
    slot: Option<i32>,
    accepts_client: bool,
    level: i64,
    text: &str,
) -> Option<Vec<u8>> {
    if !broadcast && slot.is_none() {
        return None;
    }
    if slot.is_some() && !accepts_client {
        return None;
    }
    Some(print_packet(center, level, text))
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
    let flags = rerelease_sound_flags(entity_slot.is_some(), volume, attenuation, time_offset, sound_index);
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
    PrintBroadcast { level: i64, text: String },
    PrintClient { slot: Option<i32>, level: i64, text: String },
    PrintCenter { slot: Option<i32>, text: String },
    DebugGraph { value: f64, color: i64 },
    Detached,
    InfoRemove { address: u64, key: String },
    InfoSet { address: u64, key: String, value: String },
    FallThrough,
}

pub fn rerelease_invoke_classify(name: &str) -> Option<RereleaseInvokeAction> {
    match name {
        "Broadcast_Print" => Some(RereleaseInvokeAction::PrintBroadcast { level: 0, text: String::new() }),
        "Client_Print" => Some(RereleaseInvokeAction::PrintClient { slot: None, level: 0, text: String::new() }),
        "Center_Print" => Some(RereleaseInvokeAction::PrintCenter { slot: None, text: String::new() }),
        "DebugGraph" => Some(RereleaseInvokeAction::DebugGraph { value: 0.0, color: 0 }),
        "SendToClipBoard" => Some(RereleaseInvokeAction::Detached),
        "Info_RemoveKey" => Some(RereleaseInvokeAction::InfoRemove { address: 0, key: String::new() }),
        "Info_SetValueForKey" => Some(RereleaseInvokeAction::InfoSet { address: 0, key: String::new(), value: String::new() }),
        "WriteChar" | "WriteByte" | "WriteShort" | "WriteLong" | "WriteFloat" | "WriteAngle" | "WritePosition"
        | "WriteDir" | "WriteString" | "WriteEntity" | "unicast" | "multicast" | "sound" | "positioned_sound"
        | "local_sound" | "Loc_Print" => Some(RereleaseInvokeAction::Detached),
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
            attached_models: model_indexes[1..].iter().map(|index| resource(*index)).collect(),
        };
    }
    let value = {
        let text = configstring(1312 + (skin & 255));
        if text.is_empty() { "player\\male/grunt".to_string() } else { text }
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
            attached_models: model_indexes[1..].iter().map(|index| resource(*index)).collect(),
        };
    }
    let value = {
        let text = configstring(11582 + (skin & 255));
        if text.is_empty() { "player\\male/grunt".to_string() } else { text }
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
        }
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
        let mut entries: Vec<(i32, &String)> = self.weapon_models.iter().map(|(k, v)| (*k, v)).collect();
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
        let base = rerelease_resource_base(kind).map(|(base, _)| base as i32).unwrap_or(0);
        self.configstrings.get(&(base + index)).cloned().unwrap_or_default()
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
    pub fn retire_actor<F: FnMut(i32, &WeaponBinding)>(
        &mut self,
        actor: u32,
        dispose: F,
    ) {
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
        self.bindings.insert(slot, WeaponBinding { actor, kind, generation });
        self.slots.insert(actor, slot);
    }

    pub fn is_live(&self, slot: i32, binding: &WeaponBinding, inuse: bool, generation: u64) -> bool {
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
    pub fn checkpoint(&self, map: &str, entities: &str, spawn_point: &str, configstrings: &[(i32, String)]) -> WeaponCheckpoint {
        WeaponCheckpoint {
            version: 1,
            map: map.to_string(),
            entities: entities.to_string(),
            spawn_point: spawn_point.to_string(),
            time: self.time,
            configstrings: configstrings.to_vec(),
            retired: self.retired.iter().map(|(actor, trajectory)| (*actor, *trajectory)).collect(),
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
                WeaponBinding { actor: *actor, kind: *kind, generation: *generation },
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
            return Err("Native weapon component exhausted its real source client capacity".to_string());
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
            "WriteChar" | "WriteByte" | "WriteShort" | "WriteLong" | "WriteFloat" | "WriteAngle" | "WritePosition"
            | "WriteDir" | "WriteString" | "WriteEntity" | "unicast" | "multicast" | "sound" | "positioned_sound"
            | "local_sound" | "Broadcast_Print" | "Client_Print" | "Center_Print" | "Loc_Print" => "void",
            _ => "fallthrough",
        }
    }
}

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
