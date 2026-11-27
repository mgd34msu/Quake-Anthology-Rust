// SPDX-License-Identifier: GPL-2.0-or-later
//! Senses model. Port of `bots/behavior/rerelease/senses.ts` (pure).

use super::math::{angle_between, clamp};

pub struct BotSensesSettings {
    pub sight_time: f64,
    pub sight_decay_time: f64,
    pub invis_enemy_sight_scalar: f64,
    pub max_invis_enemy_sight_dist: f64,
    pub fov_angle: f64,
    pub forget_non_vis_enemy_time: f64,
    pub sound_range: f64,
    pub sound_time: f64,
    pub sound_decay_time: f64,
    pub sound_persist_time: f64,
}

pub struct BotWeaponSenseSettings {
    pub fov_scalar: f64,
    pub decay_time: f64,
    pub fov_angle: f64,
    pub sight_time: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BotAwareness {
    pub id: i32,
    pub sight: f64,
    pub weapon: f64,
    pub last_contact: f64,
    pub last_seen: f64,
    pub last_heard: f64,
    pub last_known_origin: (f64, f64, f64),
}

impl BotAwareness {
    pub fn new(id: i32, now: f64, origin: (f64, f64, f64)) -> Self {
        BotAwareness {
            id,
            sight: 0.0,
            weapon: 0.0,
            last_contact: now,
            last_seen: -1.0,
            last_heard: -1.0,
            last_known_origin: origin,
        }
    }
}

pub struct BotContact {
    pub line_of_sight: bool,
    pub in_sight_fov: bool,
    pub in_weapon_fov: bool,
    pub audible: bool,
    pub invisible: bool,
    pub distance: f64,
    pub origin: (f64, f64, f64),
}

pub struct SightGeometry {
    pub in_sight_fov: bool,
    pub in_weapon_fov: bool,
    pub distance: f64,
    pub within_invis_range: bool,
}

pub fn evaluate_sight_geometry(
    eye: (f64, f64, f64),
    pitch: f64,
    yaw: f64,
    target: (f64, f64, f64),
    invisible: bool,
    senses: &BotSensesSettings,
    weapons: &BotWeaponSenseSettings,
) -> SightGeometry {
    let dir = (target.0 - eye.0, target.1 - eye.1, target.2 - eye.2);
    let distance =
        ((target.0 - eye.0).powi(2) + (target.1 - eye.1).powi(2) + (target.2 - eye.2).powi(2))
            .sqrt();
    let angle = angle_between(pitch, yaw, dir);
    SightGeometry {
        in_sight_fov: angle <= senses.fov_angle / 2.0,
        in_weapon_fov: angle <= weapons.fov_angle / 2.0,
        distance,
        within_invis_range: !invisible
            || senses.max_invis_enemy_sight_dist <= 0.0
            || distance <= senses.max_invis_enemy_sight_dist,
    }
}

pub fn sense_step(
    aw: &mut BotAwareness,
    contact: &BotContact,
    senses: &BotSensesSettings,
    weapons: &BotWeaponSenseSettings,
    dt: f64,
    now: f64,
) {
    let visible = contact.line_of_sight && contact.in_sight_fov;
    let mut fill_time = senses.sight_time;
    if contact.invisible && senses.invis_enemy_sight_scalar > 0.0 {
        fill_time *= senses.invis_enemy_sight_scalar;
    }
    if visible {
        aw.sight = if fill_time > 0.0 {
            clamp(aw.sight + dt / fill_time, 0.0, 1.0)
        } else {
            1.0
        };
        aw.last_seen = now;
        aw.last_contact = now;
        aw.last_known_origin = contact.origin;
    } else if contact.audible {
        aw.sight = if senses.sound_time > 0.0 {
            clamp(aw.sight + dt / senses.sound_time, 0.0, 1.0)
        } else {
            1.0
        };
        aw.last_heard = now;
        aw.last_contact = now;
        aw.last_known_origin = contact.origin;
    } else {
        let decay = if aw.last_seen >= aw.last_heard {
            senses.sight_decay_time
        } else {
            senses.sound_decay_time
        };
        aw.sight = if decay > 0.0 {
            clamp(aw.sight - dt / decay, 0.0, 1.0)
        } else {
            0.0
        };
    }
    if contact.line_of_sight && contact.in_weapon_fov {
        aw.weapon = if weapons.sight_time > 0.0 {
            clamp(aw.weapon + dt / weapons.sight_time, 0.0, 1.0)
        } else {
            1.0
        };
    } else {
        aw.weapon = if weapons.decay_time > 0.0 {
            clamp(aw.weapon - dt / weapons.decay_time, 0.0, 1.0)
        } else {
            0.0
        };
    }
}

pub fn is_aware(aw: &BotAwareness) -> bool {
    aw.sight >= 1.0
}

pub fn can_fire(aw: &BotAwareness) -> bool {
    aw.weapon >= 1.0
}

pub fn should_forget(aw: &BotAwareness, senses: &BotSensesSettings, now: f64) -> bool {
    if aw.sight > 0.0 {
        return false;
    }
    now - aw.last_contact >= senses.forget_non_vis_enemy_time
}

pub fn sound_audible(
    sound_origin: (f64, f64, f64),
    sound_time: f64,
    loudness: f64,
    listener: (f64, f64, f64),
    senses: &BotSensesSettings,
    now: f64,
) -> bool {
    if now - sound_time > senses.sound_persist_time {
        return false;
    }
    let range = senses.sound_range * if loudness > 0.0 { loudness } else { 1.0 };
    let dist = ((sound_origin.0 - listener.0).powi(2)
        + (sound_origin.1 - listener.1).powi(2)
        + (sound_origin.2 - listener.2).powi(2))
    .sqrt();
    dist <= range
}
