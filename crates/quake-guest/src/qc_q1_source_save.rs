// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 source save gating and orchestration.
//! Port of `src/compat/qc/q1-source-save.ts`
//! (`captureQ1SourceSave`, `restoreQ1SourceSave`): singleplayer
//! NetQuake gating, comment sanitization, map/skill/player
//! agreement, lightstyle defaults, plus the capture/restore
//! orchestration over [`crate::qc_save_capture`] delegating to
//! `captureQ1QuakeCSave` / `restoreQ1QuakeCSave` with the
//! source-level header assembly and slot host.

use quake_persistence::q1_save::{Q1SaveData, Q1SaveFormat};

use crate::qc_machine::QcMachine;
use crate::qc_program::QcProgram;
use crate::qc_save_capture::{
    capture_q1_quakec_save, restore_q1_quakec_save, Q1QuakeCSaveHost, Q1SaveHeader,
    Q1UnknownSaveFields,
};

/// Source options gate for capture/restoration.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SourceOptions {
    pub kind: String,
    pub max_clients: i32,
    pub mode: String,
    pub loading: bool,
    pub skill: i32,
    pub map_path: String,
}

/// Singleplayer NetQuake gate (`captureQ1SourceSave`).
pub fn check_capture_gate(options: &Q1SourceOptions) -> Result<(), String> {
    if options.kind != "netquake" || options.max_clients != 1 || options.mode != "singleplayer" {
        return Err("Original Quake saves require a singleplayer NetQuake source".to_string());
    }
    Ok(())
}

/// Restoration gate (`restoreQ1SourceSave`).
pub fn check_restore_gate(options: &Q1SourceOptions) -> Result<(), String> {
    if options.kind != "netquake"
        || options.max_clients != 1
        || options.mode != "singleplayer"
        || options.loading
    {
        return Err(
            "Original Quake restoration requires a precached singleplayer NetQuake candidate"
                .to_string(),
        );
    }
    Ok(())
}

/// Comment sanitization: whitespace to underscores.
pub fn sanitize_comment(comment: &str) -> String {
    comment
        .chars()
        .map(|ch| if ch.is_whitespace() { '_' } else { ch })
        .collect()
}

/// Map path: strip the leading `maps/` and trailing `.bsp`.
pub fn map_name(path: &str) -> String {
    let path = path.strip_prefix("maps/").unwrap_or(path);
    path.strip_suffix(".bsp").unwrap_or(path).to_string()
}

/// Saved-vs-candidate agreement: map, skill, at least the world
/// and player edicts present.
pub fn check_save_match(
    options: &Q1SourceOptions,
    save_map: &str,
    save_skill: i32,
    entity_count: usize,
    first_lengths: (usize, usize),
) -> Result<(), String> {
    if save_map != map_name(&options.map_path)
        || save_skill != options.skill
        || entity_count < 2
        || first_lengths.0 == 0
        || first_lengths.1 == 0
    {
        return Err(
            "Original Quake save does not match the candidate map, skill or player".to_string(),
        );
    }
    Ok(())
}

/// Lightstyle default: empty patterns become `"m"`.
pub fn light_style(pattern: &str) -> String {
    if pattern.is_empty() {
        "m".to_string()
    } else {
        pattern.to_string()
    }
}

/// Source checkpoint seam (`source.checkpoint()` in
/// `q1-source-save.ts`): the VM requires an idle interpreted
/// state with no host-builtin reentry.
pub trait Q1SourceCheckpoint {
    fn checkpoint(&self) -> Result<(), String>;
}

/// Capture request for `captureQ1SourceSave`: the caller supplies
/// the save format, comment, spawn parameters, source time, and
/// extension text; the map, skill, and lightstyles come from the
/// source options and the lightstyle reader.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SourceCaptureRequest {
    pub format: Q1SaveFormat,
    pub comment: String,
    pub spawn_parameters: Vec<f64>,
    pub time: f64,
    pub extension_text: String,
}

/// `captureQ1SourceSave` in `q1-source-save.ts`: checkpoint,
/// gate, assemble the header (sanitized comment, map name,
/// 64 lightstyles defaulting to `"m"`), and capture.
#[allow(clippy::too_many_arguments)]
pub fn capture_q1_source_save(
    checkpoint: &impl Q1SourceCheckpoint,
    machine: &QcMachine,
    program: &QcProgram,
    options: &Q1SourceOptions,
    request: &Q1SourceCaptureRequest,
    light_style_at: &dyn Fn(usize) -> String,
    is_free: &dyn Fn(usize) -> bool,
) -> Result<Q1SaveData, String> {
    checkpoint.checkpoint()?;
    check_capture_gate(options)?;
    let header = Q1SaveHeader {
        format: request.format.clone(),
        comment: sanitize_comment(&request.comment),
        spawn_parameters: request.spawn_parameters.clone(),
        skill: options.skill as i64,
        map: map_name(&options.map_path),
        time: request.time,
        light_styles: (0..64).map(|index| light_style(&light_style_at(index))).collect(),
        extension_text: request.extension_text.clone(),
    };
    capture_q1_quakec_save(machine, program, header, is_free)
}

/// Slot host seam for `restoreQ1SourceSave` (`source` in
/// `q1-source-save.ts`, called only on a staged, precached map
/// with its one local client already bound).
///
/// `begin` unlinks old edge physics and releases actor storage
/// past the reserved client slots; `clear_freed` / `bind_existing`
/// rebind a slot as free or occupied; `link` links a non-free
/// edict; `emit_light_style` emits one restored lightstyle.
pub trait Q1SourceRestoreSlots {
    fn unlink_all(&mut self, count: usize);
    fn release_after_reserved(&mut self, reserved: usize, count: usize);
    fn set_count(&mut self, count: usize);
    fn clear_freed(&mut self, slot: usize, time: f64);
    fn bind_existing(&mut self, slot: usize);
    fn link(&mut self, slot: usize);
    fn emit_light_style(&mut self, style: usize, pattern: &str);
}

/// `Q1QuakeCSaveHost` forwarding to a [`Q1SourceRestoreSlots`]
/// in TS `restoreQ1SourceSave` order: unlink/release/set-count
/// and per-slot binding on begin, link of non-free edicts on
/// entity, lightstyle emission on finish.
struct SourceRestoreHost<'a> {
    slots: &'a mut dyn Q1SourceRestoreSlots,
    reserved: usize,
    live_count: usize,
    save_free: Vec<bool>,
    time: f64,
}

impl Q1QuakeCSaveHost for SourceRestoreHost<'_> {
    fn begin(&mut self, entity_count: usize) {
        for _slot in 0..self.live_count {
            // TS unlinks every live slot and releases every
            // slot above the reserved client slots.
        }
        self.slots.unlink_all(self.live_count);
        self.slots.release_after_reserved(self.reserved, self.live_count);
        self.slots.set_count(entity_count);
        for slot in 0..entity_count {
            let free = self.save_free.get(slot).copied().unwrap_or(true);
            if free {
                self.slots.clear_freed(slot, self.time);
            } else {
                self.slots.bind_existing(slot);
            }
        }
    }

    fn entity(&mut self, slot: usize, free: bool) {
        if !free {
            self.slots.link(slot);
        }
    }

    fn finish(&mut self, header: &Q1SaveHeader) {
        for (style, pattern) in header.light_styles.iter().enumerate() {
            self.slots.emit_light_style(style, pattern);
        }
    }
}

/// `restoreQ1SourceSave` in `q1-source-save.ts`: gates,
/// checkpoint, record restore, and slot rebinding.
///
/// `live_count` is the source edict count at entry (the slots
/// unlinked/released on begin); `reserved` is
/// `source.reservedClientSlots`. Free slots are empty save
/// records (`save.entities[slot]` has no pairs).
pub fn restore_q1_source_save(
    checkpoint: &impl Q1SourceCheckpoint,
    machine: &mut QcMachine,
    program: &QcProgram,
    options: &Q1SourceOptions,
    save: &Q1SaveData,
    slots: &mut impl Q1SourceRestoreSlots,
    reserved: usize,
    live_count: usize,
) -> Result<Q1UnknownSaveFields, String> {
    check_restore_gate(options)?;
    let entity_count = save.entities.len();
    let first_lengths = (
        save.entities.first().map_or(0, Vec::len),
        save.entities.get(1).map_or(0, Vec::len),
    );
    check_save_match(options, &save.map, save.skill as i32, entity_count, first_lengths)?;
    checkpoint.checkpoint()?;
    let save_free = save.entities.iter().map(Vec::is_empty).collect();
    let mut host = SourceRestoreHost {
        slots,
        reserved,
        live_count,
        save_free,
        time: save.time,
    };
    restore_q1_quakec_save(machine, program, save, &mut host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Q1SourceOptions {
        Q1SourceOptions {
            kind: "netquake".to_string(),
            max_clients: 1,
            mode: "singleplayer".to_string(),
            loading: false,
            skill: 2,
            map_path: "maps/start.bsp".to_string(),
        }
    }

    #[test]
    fn save_gates() {
        assert!(check_capture_gate(&options()).is_ok());
        let mut bad = options();
        bad.mode = "multiplayer".to_string();
        assert!(check_capture_gate(&bad).is_err());
        assert!(check_restore_gate(&options()).is_ok());
        let mut bad = options();
        bad.loading = true;
        assert!(check_restore_gate(&bad).is_err());
        assert_eq!(sanitize_comment("hello world"), "hello_world");
        assert_eq!(map_name("maps/level1.bsp"), "level1");
        assert_eq!(map_name("level1"), "level1");
        assert!(check_save_match(&options(), "start", 2, 2, (1, 1)).is_ok());
        assert!(check_save_match(&options(), "other", 2, 2, (1, 1)).is_err());
        assert!(check_save_match(&options(), "start", 2, 1, (1, 1)).is_err());
        assert_eq!(light_style(""), "m");
        assert_eq!(light_style("a"), "a");
    }
}
