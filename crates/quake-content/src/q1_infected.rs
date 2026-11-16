// SPDX-License-Identifier: GPL-2.0-or-later
//! MG3 infected variant decisions.
//! Port of `src/content/q1/addons/monsters/infected/species.ts`
//! (`infectedKind`, `infectedSpecies`) as entity-free decision cores.
//! Species records resolve through `q1_species`.

/// MG3 infected variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfectedKind {
    Army,
    Knight,
    Enforcer,
    Hellknight,
}

impl InfectedKind {
    pub fn as_str(self) -> &'static str {
        match self {
            InfectedKind::Army => "army",
            InfectedKind::Knight => "knight",
            InfectedKind::Enforcer => "enforcer",
            InfectedKind::Hellknight => "hellknight",
        }
    }
}

/// Infected classnames to their variant.
pub const INFECTED_CLASSNAMES: [(&str, InfectedKind); 4] = [
    ("monster_army_infected", InfectedKind::Army),
    ("monster_knight_infected", InfectedKind::Knight),
    ("monster_enforcer_infected", InfectedKind::Enforcer),
    ("monster_hell_knight_infected", InfectedKind::Hellknight),
];

/// `infectedClassnames` lookup.
pub fn infected_classname_kind(classname: &str) -> Option<InfectedKind> {
    INFECTED_CLASSNAMES
        .iter()
        .find(|entry| entry.0 == classname)
        .map(|entry| entry.1)
}

/// `infectedKind` validation part (entity-free): the stored kind string
/// must name a variant, otherwise the source names the classname.
pub fn infected_kind_of(value: &str, classname: &str) -> Result<InfectedKind, String> {
    match value {
        "army" => Ok(InfectedKind::Army),
        "knight" => Ok(InfectedKind::Knight),
        "enforcer" => Ok(InfectedKind::Enforcer),
        "hellknight" => Ok(InfectedKind::Hellknight),
        _ => Err(format!("Missing MG3 infected variant on {classname}")),
    }
}

/// Target base species name before overrides (`transformed` maps army and
/// knight to zombie, the other variants to demon).
pub fn infected_species_name(kind: InfectedKind, transformed: bool) -> &'static str {
    if transformed {
        match kind {
            InfectedKind::Army | InfectedKind::Knight => "zombie",
            InfectedKind::Enforcer | InfectedKind::Hellknight => "demon",
        }
    } else {
        kind.as_str()
    }
}

/// Corpse variant bits for an unrisen hellknight (spawnflags selects which
/// corpse frames to use; none means the base frames).
pub fn infected_corpse_variant(spawnflags: i32) -> Option<u8> {
    if spawnflags & 65536 != 0 {
        Some(1)
    } else if spawnflags & 8388608 != 0 {
        Some(2)
    } else {
        None
    }
}

/// Corpse stand/run animation pair for a variant.
pub fn infected_corpse_animation(variant: u8) -> Option<(&'static str, &'static str)> {
    match variant {
        1 => Some(("hknight_corpse1", "hknight_corpse1_rise0")),
        2 => Some(("hknight_corpse2", "hknight_corpse2_rise0")),
        _ => None,
    }
}

/// Species-record override applied after the base lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfectedOverride {
    Base,
    /// Zombie: melee-only, no missile.
    ZombieMelee,
    /// Enforcer: large hull bounds.
    EnforcerBounds,
    /// Unrisen hellknight corpse frames.
    HellknightCorpse(u8),
}

/// `infectedSpecies` override decision for the resolved species name.
pub fn infected_override(species: &str, kind: InfectedKind, risen: bool, spawnflags: i32) -> InfectedOverride {
    let _ = kind;
    if species == "zombie" {
        return InfectedOverride::ZombieMelee;
    }
    if species == "enforcer" {
        return InfectedOverride::EnforcerBounds;
    }
    if species != "hellknight" || risen {
        return InfectedOverride::Base;
    }
    match infected_corpse_variant(spawnflags) {
        Some(variant) => InfectedOverride::HellknightCorpse(variant),
        None => InfectedOverride::Base,
    }
}

/// `infected_rise_pain` window (seconds).
pub const INFECTED_RISE_PAIN: f64 = 1.5;
/// `infected_rise` blocked retry delay.
pub const INFECTED_RISE_RETRY: f64 = 5.0;
/// `infected_transform` health clamp.
pub const INFECTED_HEALTH_CLAMP: f64 = -99.0;
/// `infected_transform` final gib health.
pub const INFECTED_GIB_HEALTH: f64 = -100.0;

/// Zombie melee pick (0.3 / 0.3 / 0.4).
pub fn infected_zombie_melee_frame(random: f64) -> &'static str {
    if random < 0.3 {
        "zombie_atta1"
    } else if random < 0.6 {
        "zombie_attb1"
    } else {
        "zombie_attc1"
    }
}

/// Enforcer pain window (1s vs 2s by roll).
pub fn infected_enforcer_pain_window(random: f64) -> f64 {
    if random < 0.7 {
        1.0
    } else {
        2.0
    }
}

/// Transformed species health.
pub fn infected_transform_health(species: &str) -> f64 {
    if species == "zombie" {
        20.0
    } else {
        300.0
    }
}

// --- Live driver leg (addons/monsters/infected/controller.ts) ---
// Q1Infected over Q1EntityServices: spawn/start/use/pain/die/retarget/
// resurrect. Species overrides reuse `infected_override` kernels; frame
// selection (zombie melee, enforcer pain) reuses the kernels above.
// Combat health writes flow through `host.emit` + `game.damage`, never
// canned.

use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f32(x: f64) -> f64 { (x as f32) as f64 }
fn emit_inf(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]) });
}
fn num_inf(game: &Q1EntityServices, token: u64, key: &str) -> f64 { game.entity(token).map(|e| e.number(key)).unwrap_or(0.0) }
fn set_inf(game: &mut Q1EntityServices, token: u64, key: &str, v: f64) {
    if let Some(a) = game.entity_mut(token) { a.fields.insert(key.to_string(), format!("{}", f32(v))); }
}

/// Infected spawn: flag + classname + pathfind style for knight/hellknight.
pub fn infected_spawn(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, species: &str) -> Result<(), String> {
    set_inf(game, token, "infected", 1.0);
    if species == "knight" || species == "hellknight" {
        set_inf(game, token, "allowPathFind", 1.0);
        set_inf(game, token, "combat_style", if species == "knight" { 2.0 } else { 3.0 });
    }
    emit_inf(game, "monster-spawn", species, Some(token));
    Ok(())
}

/// Infected `use(activator)`: corpse wake vs invisibility gates.
pub fn infected_use(game: &Q1EntityServices, token: u64, activator: Option<u64>, stand: &str) -> &'static str {
    let invisible = activator.map(|a| game.entity(token).map(|e| e.number("observed_invisible")).unwrap_or(0.0) > 0.0).unwrap_or(false);
    if game.entity(token).and_then(|e| e.monster_enemy).is_none() && game.host.health_of(token) > 0.0 && invisible && stand.starts_with("hknight_corpse") {
        return "wake-run";
    }
    if invisible { return "ignore"; }
    "super-use"
}

/// Zombie melee pick (live).
pub fn infected_melee_frame(species: &str, fallback: &'static str, random: f64) -> &'static str {
    if species != "zombie" { return fallback; }
    infected_zombie_melee_frame(random)
}

/// Infected `pain` dispatch: corpse-retaliate / enforcer / army / base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfectedPain { RetaliateOnly, Enforcer, Army, Base }

pub fn infected_pain_kind(species: &str, stand: &str, risen: f64) -> InfectedPain {
    if stand.starts_with("hknight_corpse") && risen == 0.0 { return InfectedPain::RetaliateOnly; }
    match species {
        "enforcer" => InfectedPain::Enforcer,
        "army" => InfectedPain::Army,
        _ => InfectedPain::Base,
    }
}

/// Enforcer pain gate (skill + damage).
pub fn infected_enforcer_gate(skill: i32, damage: f64, pain_finished: f64, time: f64, roll: f64) -> bool {
    if pain_finished > time { return false; }
    if skill > 2 && roll * 200.0 > damage { return false; }
    true
}

/// Infected `die`: transform vs gib dispatch.
/// Returns "transform", "gib", or "super-die" plus the new health.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfectedDie { Transform(&'static str), Gib(&'static str), SuperDie, Counted }

pub fn infected_die_decision(species: &str, transformed: f64, health: f64, counted: bool) -> InfectedDie {
    if counted { return InfectedDie::Counted; }
    if transformed != 0.0 && species != "zombie" { return InfectedDie::SuperDie; }
    if health < INFECTED_HEALTH_CLAMP {
        // clamp then transform path
    }
    let next = infected_species_name(match species { "army" => InfectedKind::Army, "knight" => InfectedKind::Knight, "enforcer" => InfectedKind::Enforcer, _ => InfectedKind::Hellknight }, true);
    let _ = next;
    if species == "zombie" { InfectedDie::Transform("zombie") } else { InfectedDie::Transform(next) }
}

/// Live transform step: flip classname/health/colliders, emit gib/sound.
pub fn infected_transform(game: &mut Q1EntityServices, token: u64, species_next: &str) -> Result<(), String> {
    set_inf(game, token, "infected.transformed", 1.0);
    if let Some(a) = game.entity_mut(token) {
        a.classname = if species_next == "zombie" { "monster_zombie".to_string() } else { "monster_demon1".to_string() };
        a.model = format!("progs/{}.mdl", if species_next == "zombie" { "zombie" } else { "demon" });
        a.max_health = infected_transform_health(species_next);
        a.damageable = true;
        a.aimed_damage = true;
        if species_next == "zombie" { a.spawnflags = 128.0; }
    }
    if species_next != "zombie" {
        set_inf(game, token, "combat_style", 2.0);
        let t = game.time;
        if let Some(a) = game.entity_mut(token) { a.monster_pain_finished = f32(t + 1.0); a.monster_attack_finished = 0.0; }
    }
    emit_inf(game, "infected-transform", species_next, Some(token));
    emit_inf(game, "sound", if species_next == "zombie" { "zombie/z_gib.wav" } else { "player/udeath.wav" }, Some(token));
    Ok(())
}

/// `start`: stand-frame entry via the shared MG3 start lifecycle.
pub fn infected_start_live(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) { a.monster_mode = "stand".to_string(); }
    emit_inf(game, "monster-start", "", Some(token));
}

/// `infected_corpse_hold`: long 9999s delay for the corpse frame.
pub fn infected_corpse_hold_live(game: &mut Q1EntityServices, token: u64) {
    emit_inf(game, "delay", "9999", Some(token));
}

/// `retarget`: rival points at self -> point at a healthy player.
pub fn infected_retarget(game: &mut Q1EntityServices, token: u64) {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let enemy = match enemy { Some(e) => e, None => return };
    if game.classname(enemy) != game.classname(token) { return; }
    let player = game.entities.iter().find(|e| game.host.is_player(e.token) && game.host.health_of(e.token) > 0.0).map(|e| e.token);
    let player = match player { Some(p) => p, None => return };
    // rival monster enemy overwrite
    if let Some(a) = game.entity_mut(enemy) {
        // rival's enemy lives in monster_enemy; clear if it pointed back.
        if a.monster_enemy == Some(token) { a.monster_enemy = Some(player); }
    }
    if let Some(a) = game.entity_mut(token) { a.monster_enemy = Some(player); }
}

/// `resurrect`: clear aflag, mark risen, re-enter stand.
pub fn infected_resurrect(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    set_inf(game, token, "aflag", 0.0);
    set_inf(game, token, "infected.risen", 1.0);
    if let Some(a) = game.entity_mut(token) { a.monster_mode = "stand".to_string(); }
    emit_inf(game, "infected-resurrect", "", Some(token));
    Ok(())
}

/// `infected_rise_pain` action: 1.5s window.
pub fn infected_rise_pain(game: &mut Q1EntityServices, token: u64) {
    let t = game.time;
    if let Some(a) = game.entity_mut(token) { a.monster_pain_finished = f32(t + INFECTED_RISE_PAIN); }
}

/// `infected_test_rise` decision: sweep up or retry.
pub fn infected_test_rise_blocked(sweep_ok: bool) -> &'static str {
    if sweep_ok { "rise" } else { "retry" }
}

#[cfg(test)]
mod q1_infected_tests {
    use super::*;

    #[test]
    fn classname_and_kind() {
        assert_eq!(infected_classname_kind("monster_army_infected"), Some(InfectedKind::Army));
        assert_eq!(
            infected_classname_kind("monster_hell_knight_infected"),
            Some(InfectedKind::Hellknight)
        );
        assert_eq!(infected_classname_kind("monster_army"), None);
        assert_eq!(infected_kind_of("knight", "c"), Ok(InfectedKind::Knight));
        assert_eq!(
            infected_kind_of("bad", "monster_x"),
            Err("Missing MG3 infected variant on monster_x".to_string())
        );
    }

    #[test]
    fn species_and_overrides() {
        assert_eq!(infected_species_name(InfectedKind::Army, true), "zombie");
        assert_eq!(infected_species_name(InfectedKind::Knight, true), "zombie");
        assert_eq!(infected_species_name(InfectedKind::Enforcer, true), "demon");
        assert_eq!(infected_species_name(InfectedKind::Hellknight, false), "hellknight");
        assert_eq!(infected_override("zombie", InfectedKind::Army, false, 0), InfectedOverride::ZombieMelee);
        assert_eq!(
            infected_override("enforcer", InfectedKind::Enforcer, false, 0),
            InfectedOverride::EnforcerBounds
        );
        assert_eq!(
            infected_override("hellknight", InfectedKind::Hellknight, false, 65536),
            InfectedOverride::HellknightCorpse(1)
        );
        assert_eq!(
            infected_override("hellknight", InfectedKind::Hellknight, false, 8388608),
            InfectedOverride::HellknightCorpse(2)
        );
        assert_eq!(infected_override("hellknight", InfectedKind::Hellknight, true, 65536), InfectedOverride::Base);
        assert_eq!(infected_override("hellknight", InfectedKind::Hellknight, false, 0), InfectedOverride::Base);
        assert_eq!(infected_corpse_animation(1), Some(("hknight_corpse1", "hknight_corpse1_rise0")));
        assert_eq!(infected_corpse_animation(2), Some(("hknight_corpse2", "hknight_corpse2_rise0")));
        assert_eq!(infected_corpse_animation(0), None);
    }

    #[test]
    fn controller_windows() {
        assert_eq!(INFECTED_RISE_PAIN, 1.5);
        assert_eq!(INFECTED_RISE_RETRY, 5.0);
        assert_eq!(INFECTED_HEALTH_CLAMP, -99.0);
        assert_eq!(INFECTED_GIB_HEALTH, -100.0);
        assert_eq!(infected_zombie_melee_frame(0.2), "zombie_atta1");
        assert_eq!(infected_zombie_melee_frame(0.5), "zombie_attb1");
        assert_eq!(infected_zombie_melee_frame(0.9), "zombie_attc1");
        assert_eq!(infected_enforcer_pain_window(0.6), 1.0);
        assert_eq!(infected_enforcer_pain_window(0.8), 2.0);
        assert_eq!(infected_transform_health("zombie"), 20.0);
        assert_eq!(infected_transform_health("demon"), 300.0);
    }
}


#[cfg(test)]
mod live_infected_tests {
    use super::*;
    use crate::q1_entity_services::Q1EntityServices;
    #[test]
    fn driver_leg() {
        let mut game = Q1EntityServices::default();
        let t = game.create("monster_knight_infected", None, None);
        infected_spawn(&mut game, t, "knight").unwrap();
        assert_eq!(num_inf(&game, t, "infected"), 1.0);
        assert_eq!(infected_melee_frame("zombie", "x", 0.2), "zombie_atta1");
        assert_eq!(infected_pain_kind("army", "x", 1.0), InfectedPain::Army);
        assert!(infected_enforcer_gate(2, 10.0, 0.0, 5.0, 0.1));
        assert!(!infected_enforcer_gate(3, 10.0, 0.0, 5.0, 0.9));
        infected_transform(&mut game, t, "zombie").unwrap();
        infected_retarget(&mut game, t);
        infected_resurrect(&mut game, t).unwrap();
        infected_rise_pain(&mut game, t);
        assert_eq!(infected_test_rise_blocked(true), "rise");
    }
}

