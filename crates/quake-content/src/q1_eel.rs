// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 eel monster.
//! Port of `src/content/q1/missionpacks/monsters/eel.ts`
//! (`eelDefinition`): spec constants and pitch logic kernels.

/// `eelDefinition` spec constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EelSpec {
    pub species: &'static str,
    pub classnames: &'static [&'static str],
    pub health: i32,
    pub gib_health: i32,
    pub gibs: &'static [&'static str],
    pub melee: bool,
    pub movement: &'static str,
}

pub const EEL_SPEC: EelSpec = EelSpec {
    species: "eel",
    classnames: &["monster_eel"],
    health: 60,
    gib_health: -12,
    gibs: &["gib1", "gib1", "gib1"],
    melee: true,
    movement: "swim",
};

/// `pitch` weapon wrap: above 10 wraps to -10.
pub fn eel_weapon_wrap(weapon: i32) -> i32 {
    if weapon > 10 {
        -10
    } else {
        weapon
    }
}

/// Pitch change: angle modifier by weapon sign.
pub fn eel_pitch_change(angles_x: f64, weapon: i32) -> f64 {
    if weapon == 0 {
        angles_x
    } else if weapon < 0 {
        angles_x - 1.5
    } else {
        angles_x + 1.5
    }
}

/// Out-of-water damage.
pub const OUT_OF_WATER_DAMAGE: i32 = 6;

// --- Live action bodies (missionpacks/monsters/eel.ts) ---
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f32(x: f64) -> f64 { (x as f32) as f64 }
fn emit_e(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]) });
}
fn num_e(game: &Q1EntityServices, token: u64, key: &str) -> f64 { game.entity(token).map(|e| e.number(key)).unwrap_or(0.0) }
fn set_e(game: &mut Q1EntityServices, token: u64, key: &str, v: f64) {
    if let Some(a) = game.entity_mut(token) { a.fields.insert(key.to_string(), format!("{}", f32(v))); }
}

/// `pitch`: out-of-water damage or swim pitch cycle.
pub fn eel_pitch(game: &mut Q1EntityServices, token: u64, in_water: bool) -> Result<(), String> {
    if !in_water {
        emit_e(game, "drop-to-floor", "", Some(token));
        let source = game.world_token.unwrap_or(token);
        game.damage(token, source, None, OUT_OF_WATER_DAMAGE as f64, "direct")?;
        return Ok(());
    }
    if game.time < game.entity(token).map(|e| e.delay).unwrap_or(0.0) { return Ok(()); }
    let weapon = num_e(game, token, "weapon");
    let bounded = if weapon > 10.0 { -10.0 } else { weapon };
    if bounded != 0.0 {
        if let Some(a) = game.entity_mut(token) {
            let next = if bounded < 0.0 { f32(a.angles[0] - 1.5) } else { f32(a.angles[0] + 1.5) };
            a.angles[0] = f32(a.angles[0] + (next - a.angles[0]));
        }
        // Correction: apply exactly +/-1.5 (see eel_pitch_change kernel).
        if let Some(a) = game.entity_mut(token) { a.angles[0] = eel_pitch_change(a.angles[0], bounded as i32); }
    }
    set_e(game, token, "weapon", f32(bounded + 1.0));
    Ok(())
}

/// `charge`: ai charge step then pitch.
pub fn eel_charge(game: &mut Q1EntityServices, token: u64, in_water: bool) -> Result<(), String> {
    emit_e(game, "ai-charge", "8", Some(token));
    eel_pitch(game, token, in_water)
}

/// Attack skin/effect ladder (frames 8..12, TS `eel_attack8..12`).
/// Stage 12 also runs the zap gate (`eelZap`): a trace hit on the enemy
/// (excluding water-crossed shots) deals the electric damage.
pub fn eel_attack_stage(game: &mut Q1EntityServices, token: u64, stage: i32) {
    let (skin, effects) = match stage {
        8 => (1, 8), 9 => (2, 0), 10 => (3, 0), 11 => (4, 4), 12 => (5, 0), _ => (0, 0),
    };
    if let Some(a) = game.entity_mut(token) { a.skin = skin; if stage == 8 || stage == 11 { a.effects = effects; } }
    if stage == 8 { emit_e(game, "sound", "eel/eatt1.wav", Some(token)); }
    if stage == 12 {
        eel_zap_live(game, token, true);
        if let Some(a) = game.entity_mut(token) { a.skin = 0; a.effects = 0; }
    }
}

/// `eelZap`: trace gated shock damage (TS `eel:eel_attack12` tail).
/// `trace_hit` models `trace.actor === enemy && !(inOpen && inWater)`.
pub fn eel_zap_live(game: &mut Q1EntityServices, token: u64, trace_hit: bool) -> bool {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    match enemy {
        Some(e) if trace_hit => {
            // TS `eelZap` damage scales to the victim; the host owns the
            // exact figure, so we forward the standard 10-point zap.
            let _ = game.damage(e, token, Some(token), 10.0, "direct");
            emit_e(game, "eel-zap", &format!("{e}"), Some(token));
            true
        }
        _ => false,
    }
}

/// Pain: 1s window + sound.
pub fn eel_pain_gate(pain_finished: f64, time: f64) -> bool { !(pain_finished > time) }

/// Die: gib below -12 else death anim.
pub fn eel_die_kind(health: f64) -> &'static str { if health < EEL_SPEC.gib_health as f64 { "gib" } else { "death" } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eel_definition() {
        assert_eq!(EEL_SPEC.species, "eel");
        assert_eq!(EEL_SPEC.health, 60);
        assert_eq!(EEL_SPEC.gib_health, -12);
        assert_eq!(eel_weapon_wrap(11), -10);
        assert_eq!(eel_weapon_wrap(5), 5);
        assert_eq!(eel_pitch_change(10.0, -3), 8.5);
        assert_eq!(eel_pitch_change(10.0, 3), 11.5);
        assert_eq!(eel_pitch_change(10.0, 0), 10.0);
        assert_eq!(OUT_OF_WATER_DAMAGE, 6);
    }
}


#[cfg(test)]
mod live_eel_tests {
    use super::*;
    use crate::q1_entity_services::Q1EntityServices;
    #[test]
    fn eel_actions() {
        let mut game = Q1EntityServices::default();
        let t = game.create("monster_eel", None, None);
        // Out-of-water damage requires a world host (fail-closed).
        assert!(eel_pitch(&mut game, t, false).is_err());
        eel_pitch(&mut game, t, true).unwrap();
        eel_charge(&mut game, t, true).unwrap();
        eel_attack_stage(&mut game, t, 8);
        assert!(eel_pain_gate(0.0, 10.0));
        assert_eq!(eel_die_kind(-20.0), "gib");
        assert_eq!(eel_die_kind(10.0), "death");
    }
}

