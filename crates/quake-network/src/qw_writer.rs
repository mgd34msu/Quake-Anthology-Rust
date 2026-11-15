// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld reliable-message writers (word arms).
//! Port of the scalar arms of `writeQuakeWorldMessage` in
//! `src/network/q1/quakeworld.ts` (op-byte + fixed payload form).
//! Codec-dependent arms (sound/baseline/entity/player/download) live in
//! their own modules.

use crate::coord::SizeBuf;
use crate::prfl::{write_angle_flags, write_coord_flags};

fn coord(buf: &mut SizeBuf, value: [f64; 3], flags: u32) {
    for n in value {
        write_coord_flags(buf, n, flags as i32);
    }
}

fn angle(buf: &mut SizeBuf, value: [f64; 3], flags: u32) {
    for n in value {
        write_angle_flags(buf, n, flags as i32);
    }
}

fn text(buf: &mut SizeBuf, op: u8, value: &str) {
    buf.write_byte(op);
    buf.write_string(Some(value));
}

/// `writeQuakeWorldMessage` stat arm.
pub fn write_stat(buf: &mut SizeBuf, index: u8, value: i32) {
    if (0..=255).contains(&value) {
        buf.write_byte(3);
        buf.write_byte(index);
        buf.write_byte(value as u8);
    } else {
        buf.write_byte(38);
        buf.write_byte(index);
        buf.write_long(value);
    }
}

/// `writeQuakeWorldMessage` set-view arm.
pub fn write_set_view(buf: &mut SizeBuf, entity: i16) {
    buf.write_byte(5);
    buf.write_short(entity);
}

/// `writeQuakeWorldMessage` print arm.
pub fn write_print(buf: &mut SizeBuf, level: u8, value: &str) {
    buf.write_byte(8);
    buf.write_byte(level);
    buf.write_string(Some(value));
}

/// `writeQuakeWorldMessage` set-angle arm (with flags).
pub fn write_set_angle(buf: &mut SizeBuf, angles: [f64; 3], flags: u32) {
    buf.write_byte(10);
    angle(buf, angles, flags);
}

/// `writeQuakeWorldMessage` light-style arm.
pub fn write_light_style(buf: &mut SizeBuf, index: u8, value: &str) {
    buf.write_byte(12);
    buf.write_byte(index);
    buf.write_string(Some(value));
}

/// `writeQuakeWorldMessage` frags arm.
pub fn write_frags(buf: &mut SizeBuf, slot: u8, value: i16) {
    buf.write_byte(14);
    buf.write_byte(slot);
    buf.write_short(value);
}

/// `writeQuakeWorldMessage` stop-sound arm.
pub fn write_stop_sound(buf: &mut SizeBuf, entity: i32, channel: i32) {
    buf.write_byte(16);
    buf.write_short((entity * 8 + channel) as i16);
}

/// `writeQuakeWorldMessage` damage arm.
pub fn write_damage(buf: &mut SizeBuf, armor: u8, blood: u8, source: [f64; 3], flags: u32) {
    buf.write_byte(19);
    buf.write_byte(armor);
    buf.write_byte(blood);
    coord(buf, source, flags);
}

/// `writeQuakeWorldMessage` temporary-entity arm (non-beam).
pub fn write_temporary_entity(buf: &mut SizeBuf, kind: u8, count: u8, origin: [f64; 3], flags: u32) {
    buf.write_byte(23);
    buf.write_byte(kind);
    if kind == 2 || kind == 12 {
        buf.write_byte(count);
    }
    coord(buf, origin, flags);
}

/// `writeQuakeWorldMessage` pause arm.
pub fn write_pause(buf: &mut SizeBuf, paused: bool) {
    buf.write_byte(24);
    buf.write_byte(if paused { 1 } else { 0 });
}

/// `writeQuakeWorldMessage` static-sound arm.
pub fn write_static_sound(
    buf: &mut SizeBuf,
    origin: [f64; 3],
    index: i32,
    volume: u8,
    attenuation: f64,
    flags: u32,
    wide: bool,
) {
    buf.write_byte(29);
    coord(buf, origin, flags);
    crate::qw_indexes::write_sound_index(buf, index, wide);
    buf.write_byte(volume);
    buf.write_byte((attenuation * 64.0).trunc() as u8);
}

/// `writeQuakeWorldMessage` intermission arm.
pub fn write_intermission(buf: &mut SizeBuf, origin: [f64; 3], angles: [f64; 3], flags: u32) {
    buf.write_byte(30);
    coord(buf, origin, flags);
    angle(buf, angles, flags);
}

/// `writeQuakeWorldMessage` cd-track arm.
pub fn write_cd_track(buf: &mut SizeBuf, track: u8) {
    buf.write_byte(32);
    buf.write_byte(track);
}

/// `writeQuakeWorldMessage` kick arm.
pub fn write_kick(buf: &mut SizeBuf, degrees: i32) -> Result<(), String> {
    match degrees {
        -2 => buf.write_byte(34),
        -4 => buf.write_byte(35),
        _ => return Err("QuakeWorld kick must be -2 or -4".to_string()),
    }
    Ok(())
}

/// `writeQuakeWorldMessage` ping arm.
pub fn write_ping(buf: &mut SizeBuf, slot: u8, value: i16) {
    buf.write_byte(36);
    buf.write_byte(slot);
    buf.write_short(value);
}

/// `writeQuakeWorldMessage` enter-time arm.
pub fn write_enter_time(buf: &mut SizeBuf, slot: u8, value: f32) {
    buf.write_byte(37);
    buf.write_byte(slot);
    buf.write_float(value);
}

/// `writeQuakeWorldMessage` muzzle-flash arm.
pub fn write_muzzle_flash(buf: &mut SizeBuf, entity: i16) {
    buf.write_byte(39);
    buf.write_short(entity);
}

/// `writeQuakeWorldMessage` userinfo arm.
pub fn write_userinfo(buf: &mut SizeBuf, slot: u8, user_id: i64, value: &str) {
    buf.write_byte(40);
    buf.write_byte(slot);
    buf.write_long(user_id as i32);
    buf.write_string(Some(value));
}

/// `writeQuakeWorldMessage` nails arm.
pub fn write_nails(
    buf: &mut SizeBuf,
    projectiles: &[crate::qw_nails::NailProjectile],
) -> Result<(), String> {
    if projectiles.len() > 255 {
        return Err("Too many nail projectiles".to_string());
    }
    buf.write_byte(43);
    buf.write_byte(projectiles.len() as u8);
    for projectile in projectiles {
        for byte in crate::qw_nails::encode_nail(projectile) {
            buf.write_byte(byte);
        }
    }
    Ok(())
}

/// `writeQuakeWorldMessage` choke-count arm.
pub fn write_choke_count(buf: &mut SizeBuf, count: u8) {
    buf.write_byte(44);
    buf.write_byte(count);
}

/// `writeQuakeWorldMessage` model-list / sound-list arms.
pub fn write_list(
    buf: &mut SizeBuf,
    models: bool,
    first: i32,
    names: &[&str],
    next: i32,
    wide: bool,
) {
    buf.write_byte(if models { 45 } else { 46 });
    crate::qw_indexes::write_precache_count(buf, first, wide);
    for name in names {
        buf.write_string(Some(name));
    }
    buf.write_byte(0);
    crate::qw_indexes::write_precache_count(buf, next, wide);
}

/// `writeQuakeWorldMessage` max-speed / entity-gravity arms.
pub fn write_float_value(buf: &mut SizeBuf, gravity: bool, value: f32) {
    buf.write_byte(if gravity { 50 } else { 49 });
    buf.write_float(value);
}

/// `writeQuakeWorldMessage` set-info arm.
pub fn write_set_info(buf: &mut SizeBuf, slot: u8, key: &str, value: &str) {
    buf.write_byte(51);
    buf.write_byte(slot);
    buf.write_string(Some(key));
    buf.write_string(Some(value));
}

/// `writeQuakeWorldMessage` server-info arm.
pub fn write_server_info(buf: &mut SizeBuf, key: &str, value: &str) {
    buf.write_byte(52);
    buf.write_string(Some(key));
    buf.write_string(Some(value));
}

/// `writeQuakeWorldMessage` packet-loss arm.
pub fn write_packet_loss(buf: &mut SizeBuf, slot: u8, value: u8) {
    buf.write_byte(53);
    buf.write_byte(slot);
    buf.write_byte(value);
}

/// `writeQuakeWorldMessage` message-byte arm for text ops.
pub fn write_text_op(buf: &mut SizeBuf, op: u8, value: &str) {
    text(buf, op, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arms() {
        let mut buf = SizeBuf::new(1024);
        write_stat(&mut buf, 1, 200);
        assert_eq!(buf.data[0], 3);
        let mut buf = SizeBuf::new(1024);
        write_stat(&mut buf, 1, 4000);
        assert_eq!(buf.data[0], 38);
        let mut buf = SizeBuf::new(1024);
        write_kick(&mut buf, -2).unwrap();
        assert_eq!(buf.data[0], 34);
        assert!(write_kick(&mut buf, 5).is_err());
        let mut buf = SizeBuf::new(1024);
        write_nails(
            &mut buf,
            &[crate::qw_nails::NailProjectile {
                origin: [0.0, 0.0, 0.0],
                pitch: 180.0,
                yaw: 90.0,
            }],
        )
        .unwrap();
        assert_eq!(buf.data[0], 43);
        assert_eq!(buf.data[1], 1);
    }
}
