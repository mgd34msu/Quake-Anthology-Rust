// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 eel monster.
//! Port of `src/content/q1/missionpacks/monsters/eel.ts`
//! (`eelDefinition`): spec constants, pitch kernels, and the live
//! spawn/pain/melee/die plus attack-frame bodies (charge ladder,
//! trace-gated `eelZap`, gib throws).

/// `eelDefinition` spec constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EelSpec {
    pub species: &'static str,
    pub classnames: &'static [&'static str],
    pub model: &'static str,
    pub head: &'static str,
    pub health: i32,
    pub gib_health: i32,
    pub gibs: &'static [&'static str],
    pub bounds: ([f64; 3], [f64; 3]),
    pub stand: &'static str,
    pub walk: &'static str,
    pub run: &'static str,
    pub sight: &'static str,
    pub missile: Option<&'static str>,
    pub melee: bool,
    pub movement: &'static str,
}

pub const EEL_SPEC: EelSpec = EelSpec {
    species: "eel",
    classnames: &["monster_eel"],
    model: "eel2",
    head: "eelgib",
    health: 60,
    gib_health: -12,
    gibs: &["gib1", "gib1", "gib1"],
    bounds: ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]),
    stand: "eel_stand1",
    walk: "eel_walk1",
    run: "eel_run1",
    sight: "eel/eelc5.wav",
    missile: None,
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

/// `pitch`: out-of-water drop plus world damage, or the swim pitch
/// cycle. `in_water` is the caller's `host.contents(origin) ===
/// "water"` result; contents queries stay a world-host remainder in
/// this crate, so the live frame runner passes it in (the same seam
/// `eel_charge` forwards).
pub fn eel_pitch(game: &mut Q1EntityServices, token: u64, in_water: bool) -> Result<(), String> {
    if !in_water {
        eel_drop_to_floor_live(game, token);
        let world = game.world_token;
        game.damage(token, world.unwrap_or(token), world, OUT_OF_WATER_DAMAGE as f64, "direct")?;
        return Ok(());
    }
    if game.time < game.entity(token).map(|e| e.delay).unwrap_or(0.0) { return Ok(()); }
    let weapon = num_e(game, token, "weapon");
    let bounded = if weapon > 10.0 { -10.0 } else { weapon };
    if bounded != 0.0 {
        if let Some(a) = game.entity_mut(token) { a.angles[0] = f32(eel_pitch_change(a.angles[0], bounded as i32)); }
    }
    set_e(game, token, "weapon", f32(bounded + 1.0));
    Ok(())
}

/// `charge`: ai charge step then pitch.
pub fn eel_charge(game: &mut Q1EntityServices, token: u64, in_water: bool) -> Result<(), String> {
    emit_e(game, "ai-charge", "8", Some(token));
    eel_pitch(game, token, in_water)
}

/// `eelZap` (`helpers.ts`): shock every eligible actor in radius 85.
/// Eels and actors without movement flag 16 are skipped, as are actors
/// that cannot take damage; points fall off with distance to the
/// target's bounds center (halved against the eel itself) and only
/// land through `canDamage`.
pub fn eel_zap_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    use crate::q1_missionpack_helpers::{bounds_center, eel_zap_points, eel_zap_targets, radius_actors_live, EEL_ZAP_RADIUS};
    let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
    for target in radius_actors_live(game, origin, EEL_ZAP_RADIUS) {
        let (classname, flags) = game.entity(target).map(|e| (e.classname.clone(), e.movement_flags)).unwrap_or_default();
        if !eel_zap_targets(&classname, flags as u32) {
            continue;
        }
        if !game.can_take_damage(target) {
            continue;
        }
        let center = game
            .entity(target)
            .map(|e| {
                let c = bounds_center(e.bounds_min, e.bounds_max);
                [e.origin[0] + c[0], e.origin[1] + c[1], e.origin[2] + c[2]]
            })
            .unwrap_or([0.0; 3]);
        let distance = ((origin[0] - center[0]).powi(2) + (origin[1] - center[1]).powi(2) + (origin[2] - center[2]).powi(2)).sqrt();
        let points = eel_zap_points(distance, target == token);
        if points > 0.0 && game.can_damage(target, token) {
            game.damage(target, token, Some(token), points, "direct")?;
            emit_e(game, "eel-zap", &format!("{target}"), Some(token));
        }
    }
    Ok(())
}

/// `eel:eel_attack8`: bright skin/effects, charge, attack sound
/// (TS plays it on the `weapon` channel, which the crate sound seam
/// does not carry).
pub fn eel_attack8_live(game: &mut Q1EntityServices, token: u64, in_water: bool) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) { a.effects = 8; a.skin = 1; }
    eel_charge(game, token, in_water)?;
    emit_e(game, "sound", "eel/eatt1.wav", Some(token));
    Ok(())
}

/// `eel:eel_attack9`: skin step plus charge.
pub fn eel_attack9_live(game: &mut Q1EntityServices, token: u64, in_water: bool) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) { a.skin = 2; }
    eel_charge(game, token, in_water)
}

/// `eel:eel_attack10`: skin step plus charge.
pub fn eel_attack10_live(game: &mut Q1EntityServices, token: u64, in_water: bool) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) { a.skin = 3; }
    eel_charge(game, token, in_water)
}

/// `eel:eel_attack11`: dimmer effects, skin step, charge.
pub fn eel_attack11_live(game: &mut Q1EntityServices, token: u64, in_water: bool) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) { a.effects = 4; a.skin = 4; }
    eel_charge(game, token, in_water)
}

/// `eel:eel_attack12`: peak skin, then the zap when the point trace
/// from the eel origin reaches the enemy. The TS `inOpen && inWater`
/// contents leg has no `Q1Trace` field in this crate and stays a
/// world-host remainder, so a trace hit on the enemy always zaps.
/// Skin and effects reset either way.
pub fn eel_attack12_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) { a.skin = 5; }
    let mut zapped = Ok(());
    if let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) {
        if let Some(target) = game.entity(enemy).map(|e| e.origin) {
            let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
            if game.trace(origin, target, Some(token), true).actor == Some(enemy) {
                zapped = eel_zap_live(game, token);
            }
        }
    }
    if let Some(a) = game.entity_mut(token) { a.skin = 0; a.effects = 0; }
    zapped
}

/// Attack skin/effect ladder (frames 8..12, TS `eel_attack8..12`):
/// dispatches to the per-frame bodies above; unknown stages no-op.
pub fn eel_attack_stage(game: &mut Q1EntityServices, token: u64, stage: i32, in_water: bool) -> Result<(), String> {
    match stage {
        8 => eel_attack8_live(game, token, in_water),
        9 => eel_attack9_live(game, token, in_water),
        10 => eel_attack10_live(game, token, in_water),
        11 => eel_attack11_live(game, token, in_water),
        12 => eel_attack12_live(game, token),
        _ => Ok(()),
    }
}

/// Pain: 1s window + sound.
pub fn eel_pain_gate(pain_finished: f64, time: f64) -> bool { !(pain_finished > time) }

/// Die: gib below -12 else death anim.
pub fn eel_die_kind(health: f64) -> &'static str { if health < EEL_SPEC.gib_health as f64 { "gib" } else { "death" } }

/// `eel.ts` spawn: randomized think delay plus weapon word, then the
/// swim framework body (`spawnDefault` for `EEL_SPEC`). The body lives
/// in the species spawns so the two eel entries cannot drift.
pub fn eel_spawn_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    crate::q1_missionpack_species_live::spawn_eel(game, token)
}

/// `eel.ts` melee wrapper: play `eel_attack1`.
pub fn eel_melee_live(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("pack.frame".to_string(), "eel_attack1".to_string());
    }
    emit_e(game, "frame", "eel_attack1", Some(token));
}

/// `eel.ts` pain wrapper: play `eel_pain1`.
pub fn eel_pain_live(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("pack.frame".to_string(), "eel_pain1".to_string());
    }
    emit_e(game, "frame", "eel_pain1", Some(token));
}

/// `eel:eel_pain1` body: 1s gate, pain sound, skin reset.
pub fn eel_pain1_live(game: &mut Q1EntityServices, token: u64) {
    let finished = game.entity(token).map(|e| e.monster_pain_finished).unwrap_or(0.0);
    if finished > game.time {
        return;
    }
    let now = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.monster_pain_finished = f32(now + 1.0);
        a.skin = 0;
    }
    emit_e(game, "sound", "eel/epain3.wav", Some(token));
}

/// `eel:eel_death1` body: skin/effect reset plus death sound.
pub fn eel_death1_live(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) {
        a.skin = 0;
        a.effects = 0;
    }
    emit_e(game, "sound", "eel/edie3r.wav", Some(token));
}

/// `eel:eel_death11` body: sink flag clear.
pub fn eel_death11_live(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) {
        a.movement_flags -= 2;
    }
}

/// `droptofloor` action: ground trace via the host seam.
pub fn eel_drop_to_floor_live(game: &mut Q1EntityServices, token: u64) -> bool {
    crate::q1_missionpack_species_live::drop_to_floor(game, token)
}

/// `eel.ts` die: swim flag, POINT bounds, gib below -12 else death anim.
pub fn eel_die_live(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) {
        a.movement_flags += 2;
        a.bounds_min = [0.0, 0.0, 0.0];
        a.bounds_max = [0.0, 0.0, 0.0];
    }
    let health = game.health(token);
    if eel_die_kind(health) == "gib" {
        if let Some(a) = game.entity_mut(token) {
            a.skin = 0;
            a.effects = 0;
        }
        // `gib(..., "")`: silent head throw first (TS reads the gib
        // origin from the thrown head), then the three gib chunks,
        // each scaled by the death health.
        let _ = crate::q1_base_live::throw_head(game, token, EEL_SPEC.head, health);
        let at = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
        for model in EEL_SPEC.gibs {
            let _ = crate::q1_base_live::throw_gib(game, at, model, health);
        }
    } else {
        if let Some(a) = game.entity_mut(token) {
            a.fields.insert("pack.frame".to_string(), "eel_death1".to_string());
        }
        emit_e(game, "frame", "eel_death1", Some(token));
        eel_death1_live(game, token);
    }
}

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
        eel_attack_stage(&mut game, t, 8, true).unwrap();
        assert!(eel_pain_gate(0.0, 10.0));
        assert_eq!(eel_die_kind(-20.0), "gib");
        assert_eq!(eel_die_kind(10.0), "death");
    }
}

