// SPDX-License-Identifier: GPL-2.0-or-later
//! QC message effects.
//! Port of `src/compat/qc/message-effects.ts` (`quakeTemporaryEvent`).
//!
//! The decoded QW blood opcodes differ from NetQuake explosion2/beam
//! opcodes.

use quake_contracts::math::Vec3;

/// A temporary entity record.
#[derive(Clone, Debug, PartialEq)]
pub struct TemporaryEntity {
    pub kind: String,
    pub entity: i64,
    pub origin: Vec3,
    pub start: Vec3,
    pub end: Vec3,
    pub color_start: i64,
    pub color_length: i64,
    pub count: i64,
}

/// A QC Q1 event.
#[derive(Clone, Debug, PartialEq)]
pub enum QuakeTemporaryEvent {
    Effect {
        effect: &'static str,
        origin: Vec3,
        amount: i64,
    },
    Beam {
        style: &'static str,
        start: Vec3,
        end: Vec3,
    },
    ColoredExplosion {
        origin: Vec3,
        color_start: i64,
        color_length: i64,
    },
    Particles {
        origin: Vec3,
        color: i64,
        count: i64,
    },
}

/// `quakeTemporaryEvent`.
pub fn quake_temporary_event(
    effect: &TemporaryEntity,
    effect_type: i64,
    actor_present: bool,
    quakeworld: bool,
) -> Result<QuakeTemporaryEvent, String> {
    if effect.kind == "explosion-colors" {
        return Ok(QuakeTemporaryEvent::ColoredExplosion {
            origin: effect.origin,
            color_start: effect.color_start,
            color_length: effect.color_length,
        });
    }
    if effect.kind == "beam" {
        if !actor_present {
            return Err(format!(
                "QC beam entity {} had no owned actor when written",
                effect.entity
            ));
        }
        let style = if effect_type == 5 {
            "lightning1"
        } else if effect_type == 6 {
            "lightning2"
        } else if effect_type == 9 {
            "lightning3"
        } else if effect_type == 13 && !quakeworld {
            "grapple"
        } else {
            return Err(format!("Unsupported QC beam {effect_type}"));
        };
        return Ok(QuakeTemporaryEvent::Beam {
            style,
            start: effect.start,
            end: effect.end,
        });
    }
    if quakeworld && matches!(effect_type, 2 | 12 | 13) {
        return Ok(QuakeTemporaryEvent::Particles {
            origin: effect.origin,
            color: match effect_type {
                2 => 0,
                12 => 73,
                _ => 225,
            },
            count: if effect_type == 13 {
                50
            } else {
                20 * effect.count
            },
        });
    }
    let name = match effect_type {
        0 => "spike",
        1 => "superspike",
        2 => "gunshot",
        3 => "explosion",
        4 => "tar-explosion",
        7 => "wizard-spike",
        8 => "knight-spike",
        10 => "lava-splash",
        11 => "teleport",
        _ => return Err(format!("Unsupported QC point effect {effect_type}")),
    };
    Ok(QuakeTemporaryEvent::Effect {
        effect: name,
        origin: effect.origin,
        amount: effect.count,
    })
}
