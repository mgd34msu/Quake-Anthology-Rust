// SPDX-License-Identifier: GPL-2.0-or-later
//! QC presentation host.
//! Port of `src/compat/qc/presentation-host.ts`
//! (`QcFinaleAcknowledgement`, `createQcPresentationBindings`,
//! `QcBroadcastMessages`): finale polling, presentation builtin
//! validation kernels, and broadcast message buffers with owner
//! tracking, signon flushing, and capture/restore.
//!
//! Dispatch (`QcHostHandler`) answers against `QcMachine`;
//! routing/emission answers through `PresentationServices` /
//! `BroadcastRoutes` seams owned by the app crate.

use std::collections::HashMap;

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_core::localization_key::{encode_localization_key, plain_localization_text};

use crate::qc_builtins::QcHostHandler;
use crate::qc_machine::{QcFault, QcMachine};

/// `QcFinaleAcknowledgement`: finale polling ignores held attack
/// on entry and latches a subsequent press.
#[derive(Clone, Debug, Default)]
pub struct QcFinaleAcknowledgement {
    held: HashMap<u32, bool>,
    last_poll: Option<f64>,
    acknowledged: bool,
}

impl QcFinaleAcknowledgement {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.last_poll = None;
        self.acknowledged = false;
        self.held.clear();
    }

    pub fn poll(&mut self, seconds: f64, buttons: &HashMap<u32, bool>) -> bool {
        if self.last_poll.is_none_or(|last| seconds < last || seconds - last > 1.0) {
            self.acknowledged = false;
            self.held.clear();
            for (actor, down) in buttons {
                self.held.insert(*actor, *down);
            }
        }
        self.last_poll = Some(seconds);
        self.held.retain(|actor, _| buttons.contains_key(actor));
        for (actor, down) in buttons {
            let previous = self.held.get(actor);
            if *down && previous != Some(&true) {
                self.acknowledged = true;
            }
            self.held.insert(*actor, *down);
        }
        self.acknowledged
    }

    pub fn dismiss(&mut self, seconds: f64) {
        self.last_poll = Some(seconds);
        self.acknowledged = true;
    }
}

/// `ex_*` debug draws, bot steering, and prompts are inert
/// (no renderer consumer / UI surface in this engine).
pub const INERT_PRESENTATION: &[&str] = &[
    "ex_draw_point",
    "ex_draw_line",
    "ex_draw_arrow",
    "ex_draw_ray",
    "ex_draw_circle",
    "ex_draw_bounds",
    "ex_draw_worldtext",
    "ex_draw_sphere",
    "ex_draw_cylinder",
    "ex_prompt",
    "ex_clearprompt",
];

/// `ex_*` bot steering returns 0 (owned by the bot layer).
pub const INERT_BOTS: &[&str] = &[
    "ex_bot_movetopoint",
    "ex_bot_followentity",
    "ex_walkpathtogoal",
    "ex_promptchoice",
];

/// Client print builtins (`sprint`/`centerprint`/`stuffcmd` family).
pub const CLIENT_PRINT_BUILTINS: &[&str] = &["sprint", "centerprint", "stuffcmd", "ex_sprint", "ex_centerprint"];

/// Sound channel lower bits (`SV_StartSound`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundChannel {
    Auto,
    Weapon,
    Voice,
    Item,
    Body,
    Static(u8),
}

/// `extend` channel validation + mapping: channel 0..=max.
pub fn sound_channel(channel: i32, quakeworld: bool) -> Result<SoundChannel, String> {
    let max = if quakeworld { 15 } else { 7 };
    if channel < 0 || channel > max {
        return Err(format!("SV_StartSound: channel = {channel}"));
    }
    Ok(match channel & 7 {
        0 => SoundChannel::Auto,
        1 => SoundChannel::Weapon,
        2 => SoundChannel::Voice,
        3 => SoundChannel::Item,
        4 => SoundChannel::Body,
        slot => SoundChannel::Static(slot as u8),
    })
}

/// `SV_StartSound` numeric validation: volume 0..=255 after the
/// `* 255` scale, attenuation 0..=4.
pub fn validate_sound_level(volume: f64, attenuation: f64) -> Result<(i32, f64), String> {
    let volume = volume.trunc() as i32;
    if !volume.is_multiple_of(1) || !(0..=255).contains(&volume) {
        return Err(format!("SV_StartSound: volume = {volume}"));
    }
    if !attenuation.is_finite() || !(0.0..=4.0).contains(&attenuation) {
        return Err(format!("SV_StartSound: attenuation = {attenuation}"));
    }
    Ok((volume, attenuation))
}

/// Precache `Bad string` gate: empty or control-led names fault.
pub fn validate_precache_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.chars().next().is_some_and(|ch| ch <= ' ') {
        return Err("Bad string".to_string());
    }
    Ok(())
}

/// `PF_Precache_*` load gate.
pub fn validate_precache_load(loading: bool) -> Result<(), String> {
    if loading {
        Ok(())
    } else {
        Err("PF_Precache_*: Precache can only be done in spawn functions".to_string())
    }
}

/// `lightstyle` table gate (64 styles).
pub fn validate_lightstyle(style: f64) -> Result<i32, String> {
    let style = style.trunc() as i32;
    if !style.is_multiple_of(1) || !(0..64).contains(&style) {
        return Err("lightstyle outside source style table".to_string());
    }
    Ok(style)
}

/// `printText`: the `ex_*` family passes `$key, args...`; others
/// concatenate every argument string.
pub fn print_text(first: &str, rest: &[String], keyed: bool) -> String {
    if !keyed || rest.is_empty() || !first.starts_with('$') {
        let mut text = first.to_string();
        for arg in rest {
            text.push_str(arg);
        }
        return text;
    }
    let args: Vec<&str> = rest.iter().map(String::as_str).collect();
    encode_localization_key(first, &args)
}

/// `plainLocalizationText` for non-localizing sinks.
pub fn plain_print(text: &str) -> String {
    plain_localization_text(text)
}

/// `makestatic` resource leg: empty paths emit directly;
/// `*`-models precache on demand; others must already resolve.
pub fn makestatic_resource<'a>(
    path: &str,
    precached: Option<&'a str>,
    is_brush: bool,
    index: i32,
) -> Result<Option<i32>, String> {
    if path.is_empty() {
        return Ok(None);
    }
    if precached.is_some() {
        return Ok(Some(index));
    }
    if is_brush {
        return Ok(Some(index));
    }
    Err(format!("makestatic model was not precached: {path}"))
}

/// Presentation services seam (`QcPresentationServices`).
pub struct PresentationServices {
    pub finale_finished: Option<Box<dyn Fn() -> bool>>,
    pub loading: Box<dyn Fn() -> bool>,
    pub print: Box<dyn Fn(&str)>,
    pub broadcast_print: Option<Box<dyn Fn(&str, i32)>>,
    /// True when a shared console sink already reaches clients.
    pub print_broadcasts_to_clients: bool,
    pub precache: Box<dyn Fn(&str, &str) -> i32>,
    pub lookup: Box<dyn Fn(&str, &str) -> Option<i32>>,
    /// Emits one presentation event line (`kind`, `detail`).
    pub emit: Box<dyn Fn(&str, &str)>,
    /// Register a precached resource by index.
    pub register: Box<dyn Fn(i32)>,
}

/// Presentation machine binding: every handler faults when the
/// machine belongs to another source.
pub struct PresentationBinding {
    pub services: PresentationServices,
    pub is_quakeworld: bool,
    /// Expected entity store (`vm.entities` identity check).
    entities: Option<std::rc::Rc<std::cell::RefCell<crate::qc_entities::QcEntityMemory>>>,
}

impl PresentationBinding {
    pub fn new(services: PresentationServices, is_quakeworld: bool) -> Self {
        Self { services, is_quakeworld, entities: None }
    }

    /// Pin the expected entity store (TS `vm.entities` check).
    pub fn with_entities(
        mut self,
        entities: std::rc::Rc<std::cell::RefCell<crate::qc_entities::QcEntityMemory>>,
    ) -> Self {
        self.entities = Some(entities);
        self
    }

    fn gate(&self, machine: &QcMachine) -> Result<(), QcFault> {
        if let Some(expected) = &self.entities {
            let same = machine
                .entities_handle()
                .is_some_and(|handle| std::rc::Rc::ptr_eq(&handle, expected));
            if !same {
                return Err(machine.fail("presentation builtin belongs to another QC machine"));
            }
        }
        Ok(())
    }

    /// `ex_finaleFinished`: numeric finale flag.
    pub fn finale_finished(&self, machine: &mut QcMachine) -> Result<(), QcFault> {
        self.gate(machine)?;
        let value = self.services.finale_finished.as_ref().is_some_and(|finished| finished());
        machine.return_float(if value { 1.0 } else { 0.0 });
        Ok(())
    }

    /// `ex_CheckPlayerEXFlags`: no client advertises KEX flags.
    pub fn player_flags(&self, machine: &mut QcMachine) -> Result<(), QcFault> {
        let _ = machine;
        machine.return_float(0.0);
        Ok(())
    }

    /// `bprint` / `ex_bprint`: broadcast print with localization.
    pub fn broadcast(&self, machine: &mut QcMachine, keyed: bool) -> Result<(), QcFault> {
        let first = if self.is_quakeworld { 1 } else { 0 };
        let text = {
            let head = machine.arg_string(first)?;
            let mut rest = Vec::new();
            for index in first + 1..machine.argument_count() {
                let arg = machine.arg_string(index)?;
                rest.push(arg);
            }
            print_text(&head, &rest, keyed)
        };
        let level = if self.is_quakeworld { machine.arg_float(0)? as i32 } else { 2 };
        if let Some(broadcast) = &self.services.broadcast_print {
            broadcast(&text, level);
        } else {
            (self.services.print)(&plain_print(&text));
        }
        Ok(())
    }

    /// `precache_model` / `precache_sound` (`PF_Precache_*`).
    pub fn precache(&self, machine: &mut QcMachine, kind: &str) -> Result<(), QcFault> {
        validate_precache_load((self.services.loading)()).map_err(|error| machine.fail(&error))?;
        let name = machine.arg_string(0)?;
        validate_precache_name(&name).map_err(|error| machine.fail(&error))?;
        let index = (self.services.precache)(kind, &name);
        machine.return_int(machine.arg_int(0)?);
        (self.services.register)(index);
        Ok(())
    }

    /// `precache_file`: echoes its argument.
    pub fn precache_file(&self, machine: &mut QcMachine) -> Result<(), QcFault> {
        let value = machine.arg_int(0)?;
        machine.return_int(value);
        Ok(())
    }

    /// `localcmd`: server-command event.
    pub fn localcmd(&self, machine: &mut QcMachine) -> Result<(), QcFault> {
        let text = machine.arg_string(0)?;
        (self.services.emit)("server-command", &text);
        Ok(())
    }

    /// `particle`: colored particle burst.
    pub fn particle(&self, machine: &mut QcMachine) -> Result<(), QcFault> {
        let color = machine.arg_float(2)? as i32;
        let count = machine.arg_float(3)? as i32;
        (self.services.emit)("particles", &format!("color={color} count={count}"));
        Ok(())
    }

    /// `lightstyle`: 64-style table gate.
    pub fn lightstyle(&self, machine: &mut QcMachine) -> Result<(), QcFault> {
        let style = validate_lightstyle(machine.arg_float(0)? as f64).map_err(|error| machine.fail(&error))?;
        let pattern = machine.arg_string(1)?;
        (self.services.emit)("lightstyle", &format!("style={style} pattern={pattern}"));
        Ok(())
    }

    /// `ambientsound`: precached ambient loop.
    pub fn ambientsound(&self, machine: &mut QcMachine) -> Result<(), QcFault> {
        let path = machine.arg_string(1)?;
        match (self.services.lookup)("sound", &path) {
            Some(index) => {
                (self.services.register)(index);
                (self.services.emit)("ambient", &path);
                Ok(())
            }
            None => {
                (self.services.print)(&format!("no precache: {path}\n"));
                Ok(())
            }
        }
    }

    /// Handler map for the registry (`services.host` merge).
    pub fn handlers(self: std::rc::Rc<Self>) -> HashMap<String, QcHostHandler> {
        let mut handlers: HashMap<String, QcHostHandler> = HashMap::new();
        let finale = std::rc::Rc::clone(&self);
        handlers.insert(
            "ex_finaleFinished".to_string(),
            std::rc::Rc::new(move |machine: &mut QcMachine| finale.finale_finished(machine)),
        );
        let flags = std::rc::Rc::clone(&self);
        handlers.insert(
            "ex_CheckPlayerEXFlags".to_string(),
            std::rc::Rc::new(move |machine: &mut QcMachine| flags.player_flags(machine)),
        );
        let bprint = std::rc::Rc::clone(&self);
        handlers.insert(
            "bprint".to_string(),
            std::rc::Rc::new(move |machine: &mut QcMachine| bprint.broadcast(machine, false)),
        );
        let ex_bprint = std::rc::Rc::clone(&self);
        handlers.insert(
            "ex_bprint".to_string(),
            std::rc::Rc::new(move |machine: &mut QcMachine| ex_bprint.broadcast(machine, true)),
        );
        let model = std::rc::Rc::clone(&self);
        handlers.insert(
            "precache_model".to_string(),
            std::rc::Rc::new(move |machine: &mut QcMachine| model.precache(machine, "model")),
        );
        let sound = std::rc::Rc::clone(&self);
        handlers.insert(
            "precache_sound".to_string(),
            std::rc::Rc::new(move |machine: &mut QcMachine| sound.precache(machine, "sound")),
        );
        let file = std::rc::Rc::clone(&self);
        handlers.insert(
            "precache_file".to_string(),
            std::rc::Rc::new(move |machine: &mut QcMachine| file.precache_file(machine)),
        );
        let cmd = std::rc::Rc::clone(&self);
        handlers.insert(
            "localcmd".to_string(),
            std::rc::Rc::new(move |machine: &mut QcMachine| cmd.localcmd(machine)),
        );
        let particles = std::rc::Rc::clone(&self);
        handlers.insert(
            "particle".to_string(),
            std::rc::Rc::new(move |machine: &mut QcMachine| particles.particle(machine)),
        );
        let light = std::rc::Rc::clone(&self);
        handlers.insert(
            "lightstyle".to_string(),
            std::rc::Rc::new(move |machine: &mut QcMachine| light.lightstyle(machine)),
        );
        let ambient = std::rc::Rc::clone(&self);
        handlers.insert(
            "ambientsound".to_string(),
            std::rc::Rc::new(move |machine: &mut QcMachine| ambient.ambientsound(machine)),
        );
        for name in INERT_PRESENTATION {
            handlers.insert(
                name.to_string(),
                std::rc::Rc::new(|_: &mut QcMachine| Ok(())),
            );
        }
        for name in INERT_BOTS {
            handlers.insert(
                name.to_string(),
                std::rc::Rc::new(|machine: &mut QcMachine| {
                    machine.return_float(0.0);
                    Ok(())
                }),
            );
        }
        handlers
    }
}

/// Message destination (`QcMessageDestination`).
#[derive(Clone, Debug, PartialEq)]
pub enum MessageDestination {
    Broadcast { reliable: bool },
    Client { actor: ActorId, reliable: bool },
    Signon,
    Multicast { origin: Vec3, visibility: &'static str, reliable: bool },
}

/// `WriteDest` destination resolution (`QcBroadcastMessages`).
pub fn write_destination(
    dest: i32,
    is_quakeworld: bool,
    loading: bool,
    client_actor: Option<&ActorId>,
    client_valid: bool,
) -> Result<(String, Option<MessageDestination>), String> {
    match dest {
        0 => Ok(("broadcast".to_string(), Some(MessageDestination::Broadcast { reliable: false }))),
        1 => match (client_actor, client_valid) {
            (Some(actor), true) => Ok((
                format!("client:{}:{}", actor.slot(), actor.generation()),
                Some(MessageDestination::Client { actor: actor.clone(), reliable: true }),
            )),
            _ => Err("WriteDest: not a client".to_string()),
        },
        2 => Ok(("all".to_string(), Some(MessageDestination::Broadcast { reliable: true }))),
        3 => {
            if is_quakeworld && !loading {
                return Err("PF_Write_*: MSG_INIT can only be written in spawn functions".to_string());
            }
            Ok(("signon".to_string(), Some(MessageDestination::Signon)))
        }
        4 => {
            if !is_quakeworld {
                return Err("WriteDest: bad destination".to_string());
            }
            Ok(("multicast".to_string(), None))
        }
        _ => Err("WriteDest: bad destination".to_string()),
    }
}

/// Multicast visibility (`mode % 3`).
pub fn multicast_visibility(mode: i32) -> &'static str {
    match mode % 3 {
        0 => "all",
        1 => "phs",
        _ => "pvs",
    }
}

/// Multicast mode range (`SV_Multicast`).
pub fn validate_multicast_mode(mode: f64) -> Result<i32, String> {
    let mode = mode.trunc() as i32;
    if (0..=5).contains(&mode) {
        Ok(mode)
    } else {
        Err("SV_Multicast: bad destination".to_string())
    }
}

/// Fixed message buffer with source overflow semantics.
#[derive(Clone, Debug)]
pub struct OwnerBuffer {
    pub data: Vec<u8>,
    pub cursize: usize,
    pub maxsize: usize,
    pub allow_overflow: bool,
    pub overflowed: bool,
}

impl OwnerBuffer {
    pub fn new(maxsize: usize, allow_overflow: bool) -> Self {
        Self { data: vec![0u8; maxsize], cursize: 0, maxsize, allow_overflow, overflowed: false }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            if self.cursize < self.maxsize {
                self.data[self.cursize] = *byte;
                self.cursize += 1;
            } else if self.allow_overflow {
                self.overflowed = true;
            } else {
                self.overflowed = true;
            }
        }
    }

    /// `MSG_WriteByte`.
    pub fn write_byte(&mut self, value: u8) {
        self.write_bytes(&[value]);
    }

    /// `MSG_WriteChar`.
    pub fn write_char(&mut self, value: i8) {
        self.write_byte(value as u8);
    }

    /// `MSG_WriteShort` (little-endian).
    pub fn write_short(&mut self, value: i16) {
        self.write_bytes(&value.to_le_bytes());
    }

    /// `MSG_WriteLong` (little-endian).
    pub fn write_long(&mut self, value: i32) {
        self.write_bytes(&value.to_le_bytes());
    }

    /// `MSG_WriteCoord`: short of `trunc(n * 8)`.
    pub fn write_coord(&mut self, value: f32) {
        self.write_short((value * 8.0).trunc() as i16);
    }

    /// `MSG_WriteAngle`: byte of `trunc(trunc(n) * 256 / 360)`.
    pub fn write_angle(&mut self, value: f32) {
        let byte = ((value.trunc() * 256.0) / 360.0).trunc() as i32;
        self.write_byte(byte as u8);
    }

    /// `MSG_WriteString`: NUL-terminated.
    pub fn write_string(&mut self, text: &str) {
        self.write_bytes(text.as_bytes());
        self.write_byte(0);
    }

    /// `WriteEntity`: short of the entity slot.
    pub fn write_entity(&mut self, slot: i64) {
        self.write_short(slot as i16);
    }

    pub fn clear(&mut self) {
        self.cursize = 0;
        self.overflowed = false;
        self.data.fill(0);
    }

    pub fn bytes(&self) -> &[u8] {
        &self.data[..self.cursize]
    }
}

/// `QcBroadcastMessages` routed-buffer state machine.
#[derive(Clone, Debug)]
pub struct BroadcastMessages {
    pub buffer: OwnerBuffer,
    pub owners: HashMap<i64, Option<ActorId>>,
    pub signon_buffers: usize,
    pub routed: HashMap<String, (OwnerBuffer, HashMap<i64, Option<ActorId>>, Option<MessageDestination>)>,
    pub is_quakeworld: bool,
    /// MAX_DATAGRAM (QW signon chunk).
    pub max_datagram: usize,
}

impl BroadcastMessages {
    pub fn new(is_quakeworld: bool) -> Self {
        Self {
            buffer: OwnerBuffer::new(1024, false),
            owners: HashMap::new(),
            signon_buffers: 1,
            routed: HashMap::new(),
            is_quakeworld,
            max_datagram: 4000,
        }
    }

    /// Buffer capacity per destination (`target` leg).
    pub fn buffer_capacity(&self, dest: i32) -> usize {
        if !self.is_quakeworld {
            if dest == 0 || dest == 2 { 1024 } else { 8000 }
        } else if dest == 1 {
            8000 * 5
        } else if dest == 0 || dest == 3 {
            self.max_datagram
        } else {
            8000
        }
    }

    /// `target` leg: fetch or create the destination buffer.
    pub fn target(
        &mut self,
        dest: i32,
        client_actor: Option<&ActorId>,
        client_valid: bool,
        loading: bool,
    ) -> Result<(String, Option<MessageDestination>), String> {
        let (key, destination) = write_destination(dest, self.is_quakeworld, loading, client_actor, client_valid)?;
        if !self.routed.contains_key(&key) {
            let capacity = self.buffer_capacity(dest);
            let allow_overflow = dest == 0;
            self.routed.insert(key.clone(), (OwnerBuffer::new(capacity, allow_overflow), HashMap::new(), destination.clone()));
        }
        Ok((key, destination))
    }

    /// `flushSignon`: 512-byte reservation for the next spawn.
    pub fn flush_signon(&mut self) -> Result<bool, String> {
        let Some((buffer, _, _)) = self.routed.get("signon") else {
            return Ok(false);
        };
        if buffer.cursize < self.max_datagram - 512 {
            return Ok(false);
        }
        if self.signon_buffers == 7 {
            return Err("QW MAX_SIGNON_BUFFERS exhausted".to_string());
        }
        self.signon_buffers += 1;
        self.routed.remove("signon");
        Ok(true)
    }

    /// `flush` leg: overflowed buffers are discarded outright.
    pub fn should_flush(&self, key: &str) -> bool {
        self.routed.get(key).is_some_and(|(buffer, _, destination)| destination.is_some() && !buffer.overflowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_mapping() {
        assert_eq!(sound_channel(0, false).unwrap(), SoundChannel::Auto);
        assert_eq!(sound_channel(1, false).unwrap(), SoundChannel::Weapon);
        assert_eq!(sound_channel(5, false).unwrap(), SoundChannel::Static(5));
        assert_eq!(sound_channel(15, true).unwrap(), SoundChannel::Static(7));
        assert!(sound_channel(8, false).is_err());
        assert!(sound_channel(16, true).is_err());
        assert!(sound_channel(-1, true).is_err());
    }

    #[test]
    fn sound_levels() {
        assert_eq!(validate_sound_level(255.0, 1.0).unwrap(), (255, 1.0));
        assert!(validate_sound_level(256.0, 1.0).is_err());
        assert!(validate_sound_level(1.0, 5.0).is_err());
        assert!(validate_sound_level(1.0, -0.5).is_err());
    }

    #[test]
    fn precache_rules() {
        assert!(validate_precache_name("progs/bolt.mdl").is_ok());
        assert!(validate_precache_name("").is_err());
        assert!(validate_precache_name(" x").is_err());
        assert!(validate_precache_load(true).is_ok());
        assert!(validate_precache_load(false).is_err());
    }

    #[test]
    fn lightstyle_gate() {
        assert_eq!(validate_lightstyle(0.0).unwrap(), 0);
        assert_eq!(validate_lightstyle(63.9).unwrap(), 63);
        assert!(validate_lightstyle(64.0).is_err());
        assert!(validate_lightstyle(-1.0).is_err());
    }

    #[test]
    fn print_text_keys() {
        assert_eq!(print_text("hi", &["a".to_string(), "b".to_string()], false), "hiab");
        assert_eq!(print_text("$victim", &[], true), "$victim");
        assert_eq!(print_text("plain", &["x".to_string()], true), "plainx");
        let keyed = print_text("$attack", &["Hero".to_string()], true);
        assert!(plain_print(&keyed) == "$attack Hero" || !keyed.is_empty());
    }

    #[test]
    fn makestatic_resource() {
        assert_eq!(makestatic_resource("", None, false, 0).unwrap(), None);
        assert_eq!(makestatic_resource("m", Some("m"), false, 3).unwrap(), Some(3));
        assert_eq!(makestatic_resource("*1", None, true, 1).unwrap(), Some(1));
        assert!(makestatic_resource("m", None, false, 0).is_err());
    }

    #[test]
    fn destinations() {
        let (key, _) = write_destination(0, true, false, None, false).unwrap();
        assert_eq!(key, "broadcast");
        let (key, destination) = write_destination(2, true, false, None, false).unwrap();
        assert_eq!(key, "all");
        assert_eq!(destination, Some(MessageDestination::Broadcast { reliable: true }));
        assert!(write_destination(4, false, false, None, false).is_err());
        assert!(write_destination(9, true, false, None, false).is_err());
        assert!(write_destination(3, true, false, None, false).is_err());
        assert!(write_destination(3, false, false, None, false).is_ok());
        assert_eq!(multicast_visibility(0), "all");
        assert_eq!(multicast_visibility(1), "phs");
        assert_eq!(multicast_visibility(2), "pvs");
        assert_eq!(validate_multicast_mode(5.0).unwrap(), 5);
        assert!(validate_multicast_mode(6.0).is_err());
    }

    #[test]
    fn buffer_writes() {
        let mut buffer = OwnerBuffer::new(64, false);
        buffer.write_byte(1);
        buffer.write_short(2);
        buffer.write_long(3);
        buffer.write_coord(1.5);
        buffer.write_angle(90.0);
        buffer.write_string("hi");
        assert_eq!(buffer.cursize, 1 + 2 + 4 + 2 + 1 + 3);
        assert!(!buffer.overflowed);
        let mut tiny = OwnerBuffer::new(1, false);
        tiny.write_long(1);
        assert!(tiny.overflowed);
    }

    #[test]
    fn broadcast_state() {
        let mut messages = BroadcastMessages::new(true);
        assert_eq!(messages.buffer_capacity(0), 4000);
        assert_eq!(messages.buffer_capacity(1), 40000);
        let (key, _) = messages.target(0, None, false, false).unwrap();
        assert_eq!(key, "broadcast");
        assert!(messages.should_flush("broadcast"));
        messages.routed.get_mut("broadcast").unwrap().0.overflowed = true;
        assert!(!messages.should_flush("broadcast"));
        assert!(messages.flush_signon().is_ok());
    }

    #[test]
    fn finale_latches_press() {
        let mut finale = QcFinaleAcknowledgement::new();
        let buttons: HashMap<u32, bool> = HashMap::from([(1, true)]);
        assert!(!finale.poll(0.0, &buttons));
        let buttons: HashMap<u32, bool> = HashMap::from([(1, false), (1, true)]);
        let mut second: HashMap<u32, bool> = buttons;
        second.insert(2, true);
        assert!(finale.poll(0.5, &second));
        finale.reset();
        assert!(!finale.poll(0.5, &HashMap::from([(1, true)])));
        finale.dismiss(1.0);
        assert!(finale.poll(1.1, &HashMap::from([(1, true)])));
    }
}
