// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 multiplayer CTF tables. Pure core of
//! `src/content/q2/multiplayer/ctf/types.ts`, `lmctf/types.ts`.

/// CTF flag entry: (team, classname, item, model, icon, effect).
pub const CTF_FLAGS: [(i32, &str, &str, &str, &str, i32); 2] = [
    (
        1,
        "item_flag_team1",
        "q2:item_flag_team1",
        "players/male/flag1.md2",
        "i_ctf1",
        0x40000,
    ),
    (
        2,
        "item_flag_team2",
        "q2:item_flag_team2",
        "players/male/flag2.md2",
        "i_ctf2",
        0x80000,
    ),
];
/// LMCTF runes: (kind, bit, classname, item, model, icon, name).
pub const LMCTF_RUNES: [(&str, i32, &str, &str, &str, &str, &str); 5] = [
    (
        "damage",
        1,
        "damage_rune",
        "q2:damage_rune",
        "models/ctf/damage/tris.md2",
        "a_strength",
        "Damage Artifact",
    ),
    (
        "haste",
        4,
        "haste_rune",
        "q2:haste_rune",
        "models/ctf/haste/tris.md2",
        "a_haste",
        "Haste Artifact",
    ),
    (
        "resist",
        2,
        "resist_rune",
        "q2:resist_rune",
        "models/ctf/resist/tris.md2",
        "a_resist",
        "Resist Artifact",
    ),
    (
        "regen",
        8,
        "regen_rune",
        "q2:regen_rune",
        "models/ctf/regen/tris.md2",
        "a_regen",
        "Regen Artifact",
    ),
    (
        "vampire",
        16,
        "vampire_rune",
        "q2:vampire_rune",
        "models/ctf/resist/tris.md2",
        "k_redkey",
        "Vampire Artifact",
    ),
];
/// LMCTF default rune mask.
pub const LMCTF_DEFAULT_RUNES: i32 = 15;
/// Other CTF team.
pub fn other_team(team: i32) -> i32 {
    if team == 1 {
        2
    } else {
        1
    }
}
/// CTF team name.
pub fn team_name(team: i32) -> &'static str {
    match team {
        1 => "RED",
        2 => "BLUE",
        _ => "UNKNOWN",
    }
}
/// Carried flag by inventory counts.
pub fn carried_flag(team1: usize, team2: usize) -> Option<i32> {
    if team1 > 0 {
        Some(1)
    } else if team2 > 0 {
        Some(2)
    } else {
        None
    }
}
/// Rune by kind.
pub fn rune_by_kind(
    kind: &str,
) -> Option<(
    &'static str,
    i32,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
)> {
    LMCTF_RUNES.iter().find(|rune| rune.0 == kind).copied()
}
/// Rune bit mask of a kind set.
pub fn rune_mask(kinds: &[&str]) -> i32 {
    kinds
        .iter()
        .filter_map(|kind| rune_by_kind(kind).map(|rune| rune.1))
        .sum()
}

// ---------------------------------------------------------------------------
// Live multiplayer rules dispatch. `Q2CtfFlags` in
// `src/content/q2/multiplayer/ctf/flags.ts` (spawn/touch/reset/drop)
// and `LmctfRunes` in `src/content/q2/multiplayer/lmctf/runes.ts`
// (spawn/touch/drop) over the `CTF_FLAGS` / `LMCTF_RUNES` tables above.
// Match scores and inventory writes stay host-owned; routing, gating
// and spawn parameters here are pure and fail-closed.

// ---------------------------------------------------------------------------

/// Flag team by classname (`ctfFlagTeam`).
pub fn flag_team_for(classname: &str) -> Option<i32> {
    if classname == CTF_FLAGS[0].1 {
        Some(1)
    } else if classname == CTF_FLAGS[1].1 {
        Some(2)
    } else {
        None
    }
}

/// Flag spawn parameters (`Q2CtfFlags::spawn`: team model, team effect,
/// render 512, frame 173; setup two frames later, animate every 0.1s).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlagSpawn {
    pub team: i32,
    pub model: &'static str,
    pub effect: i32,
    pub render: i32,
    pub frame: i32,
    pub setup_delay_frames: i32,
    pub animate_period: f64,
}

/// Flag spawn parameters for a flag classname.
pub fn flag_spawn(classname: &str) -> Option<FlagSpawn> {
    let team = flag_team_for(classname)?;
    let row = CTF_FLAGS.iter().find(|entry| entry.0 == team)?;
    Some(FlagSpawn {
        team,
        model: row.3,
        effect: row.5,
        render: 512,
        frame: 173,
        setup_delay_frames: 2,
        animate_period: 0.1,
    })
}

/// Flag location state (`Q2CtfFlags::state`): a dropped body wins over
/// the base check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagState {
    Base,
    Dropped,
    Taken,
}

/// Flag state from host-observable inputs.
pub fn flag_state(has_dropped: bool, solid_trigger: bool) -> FlagState {
    if has_dropped {
        FlagState::Dropped
    } else if solid_trigger {
        FlagState::Base
    } else {
        FlagState::Taken
    }
}

/// CTF scoring (`pickup` branches): return +1, capture +15.
pub const FLAG_RETURN_SCORE: i32 = 1;
/// CTF scoring: capture.
pub const FLAG_CAPTURE_SCORE: i32 = 15;
/// CTF assist: teammate returned the flag within ten seconds.
pub const FLAG_ASSIST_RETURN_SCORE: i32 = 1;
/// CTF assist: teammate fragged the carrier within ten seconds.
pub const FLAG_ASSIST_FRAG_SCORE: i32 = 2;
/// CTF assist: teammate score on a capture.
pub const FLAG_TEAMMATE_ASSIST_SCORE: i32 = 10;
/// Assist window (ten seconds after a return/frag).
pub const FLAG_ASSIST_WINDOW: f64 = 10.0;
/// Dropped-flag owner grace (`dropTouch`: owner ignored for 2s).
pub const FLAG_DROP_GRACE: f64 = 2.0;
/// Spawnflags bit marking a dropped flag (`drop` sets 0x10000; the
/// dropped check masks 0x30000).
pub const FLAG_DROPPED_SPAWNFLAGS: i32 = 0x10000;
/// Spawnflags bit firing map targets after a pickup (`targets`).
pub const FLAG_TARGET_SPAWNFLAGS: i32 = 0x40000;

/// Flag touch dispatch (`Q2CtfFlags::pickup` branch order): own-team
/// touches return a dropped flag or capture, enemy touches pick up,
/// and repeat touches are ignored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagTouchOutcome {
    Ignore,
    Return,
    Capture,
    Targets,
    Pickup,
}

/// Route a flag touch. `phase_gated` covers setup/pregame, `dropped`
/// marks a loose flag body, and `carrying` carries the enemy flag item.
pub fn flag_touch(
    flag_team: i32,
    player_team: i32,
    dropped: bool,
    carrying: bool,
    solid_trigger: bool,
    phase_gated: bool,
    spectator: bool,
) -> FlagTouchOutcome {
    if phase_gated || player_team == 0 || spectator {
        return FlagTouchOutcome::Ignore;
    }
    if !solid_trigger {
        return FlagTouchOutcome::Ignore;
    }
    if player_team == flag_team {
        if dropped {
            FlagTouchOutcome::Return
        } else if !carrying {
            FlagTouchOutcome::Targets
        } else {
            FlagTouchOutcome::Capture
        }
    } else if carrying {
        FlagTouchOutcome::Ignore
    } else {
        FlagTouchOutcome::Pickup
    }
}

/// Dropped-flag touch gate (`CTFDropFlagTouch`): the drop owner cannot
/// re-touch inside the grace window.
pub fn flag_drop_touch_allowed(is_owner: bool, now: f64, timestamp: f64) -> bool {
    !(is_owner && now < timestamp + FLAG_DROP_GRACE)
}

/// Every flag classname the CTF item module registers.
pub fn flag_classnames() -> Vec<&'static str> {
    CTF_FLAGS.iter().map(|entry| entry.1).collect()
}

/// `register` guard: duplicates and unknown classnames fail closed.
pub fn register_flag(existing: &[&str], classname: &str) -> Result<(), String> {
    if existing.contains(&classname) {
        return Err(format!("Q2 CTF flag already registered: {}", classname));
    }
    if flag_team_for(classname).is_none() {
        return Err(format!("Q2 CTF flag is not registered: {}", classname));
    }
    Ok(())
}

/// LMCTF rune spawn row (`LmctfRunes::spawn`: count = bit, vampire adds
/// effect 0x400 and render 1024; `toss` sets spawnflags 0x10000).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RuneSpawn {
    pub kind: &'static str,
    pub bit: i32,
    pub classname: &'static str,
    pub item: &'static str,
    pub model: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
    pub count: i32,
    pub effects: i32,
    pub render: i32,
    pub spawnflags: i32,
}

/// Rune spawn row for a rune classname, None for unknown classnames.
pub fn rune_spawn(classname: &str) -> Option<RuneSpawn> {
    LMCTF_RUNES
        .iter()
        .find(|entry| entry.2 == classname)
        .map(|entry| RuneSpawn {
            kind: entry.0,
            bit: entry.1,
            classname: entry.2,
            item: entry.3,
            model: entry.4,
            icon: entry.5,
            name: entry.6,
            count: entry.1,
            effects: if entry.0 == "vampire" { 0x400 } else { 0 },
            render: if entry.0 == "vampire" { 1024 } else { 0 },
            spawnflags: FLAG_DROPPED_SPAWNFLAGS,
        })
}

/// Damage multiplier while the damage rune is held (`damage`: 1.75x,
/// truncated); every other held kind passes damage through.
pub const RUNE_DAMAGE_MULTIPLIER: f64 = 1.75;

/// Rune damage dispatch (`LmctfRunes::damage`).
pub fn rune_damage(held_kind: Option<&str>, amount: f64) -> f64 {
    if held_kind == Some("damage") {
        (amount * RUNE_DAMAGE_MULTIPLIER) as i32 as f64
    } else {
        amount
    }
}

/// Rune touch gate: base touches (`lmctf:Rune_Touch`) are ungated,
/// dropped touches (`lmctf:Rune_DropTouch`) refuse their drop owner.
pub fn rune_touch_allowed(is_dropped: bool, is_owner: bool) -> bool {
    if is_dropped {
        !is_owner
    } else {
        true
    }
}

/// Every LMCTF rune classname.
pub fn rune_classnames() -> Vec<&'static str> {
    LMCTF_RUNES.iter().map(|entry| entry.2).collect()
}

/// Rune `register` guard: duplicates and unknown classnames fail closed.
pub fn register_rune(existing: &[&str], classname: &str) -> Result<(), String> {
    if existing.contains(&classname) {
        return Err(format!("Q2 LMCTF rune already registered: {}", classname));
    }
    if rune_spawn(classname).is_none() {
        return Err(format!("Q2 LMCTF rune is not registered: {}", classname));
    }
    Ok(())
}

#[cfg(test)]
mod q2_mp_ctf_live_tests {
    use super::*;

    #[test]
    fn flag_spawns() {
        assert_eq!(flag_team_for("item_flag_team1"), Some(1));
        assert_eq!(flag_team_for("item_flag_team2"), Some(2));
        assert_eq!(flag_team_for("item_nope"), None);
        let red = flag_spawn("item_flag_team1").unwrap();
        assert_eq!(red.team, 1);
        assert_eq!(red.model, "players/male/flag1.md2");
        assert_eq!(red.effect, 0x40000);
        assert_eq!(red.frame, 173);
        assert_eq!(red.render, 512);
        assert_eq!(red.setup_delay_frames, 2);
        assert_eq!(red.animate_period, 0.1);
        assert_eq!(flag_state(true, true), FlagState::Dropped);
        assert_eq!(flag_state(false, true), FlagState::Base);
        assert_eq!(flag_state(false, false), FlagState::Taken);
        assert_eq!(flag_classnames().len(), 2);
    }

    #[test]
    fn flag_touch_branches() {
        // Gated phases and spectators never resolve.
        assert_eq!(flag_touch(1, 1, true, false, true, true, false), FlagTouchOutcome::Ignore);
        assert_eq!(flag_touch(1, 2, false, false, true, false, true), FlagTouchOutcome::Ignore);
        assert_eq!(flag_touch(1, 0, false, false, true, false, false), FlagTouchOutcome::Ignore);
        assert_eq!(flag_touch(1, 2, false, false, false, false, false), FlagTouchOutcome::Ignore);
        // Own team: return a loose flag, touch targets, or capture.
        assert_eq!(flag_touch(1, 1, true, false, true, false, false), FlagTouchOutcome::Return);
        assert_eq!(flag_touch(1, 1, false, false, true, false, false), FlagTouchOutcome::Targets);
        assert_eq!(flag_touch(1, 1, false, true, true, false, false), FlagTouchOutcome::Capture);
        // Enemy team: pick up once, then carry.
        assert_eq!(flag_touch(1, 2, false, false, true, false, false), FlagTouchOutcome::Pickup);
        assert_eq!(flag_touch(1, 2, false, true, true, false, false), FlagTouchOutcome::Ignore);
        assert_eq!(FLAG_RETURN_SCORE, 1);
        assert_eq!(FLAG_CAPTURE_SCORE, 15);
        assert_eq!(FLAG_TEAMMATE_ASSIST_SCORE, 10);
        assert!(!flag_drop_touch_allowed(true, 100.0, 98.5));
        assert!(!flag_drop_touch_allowed(true, 101.0, 100.0));
        assert!(flag_drop_touch_allowed(false, 100.0, 100.0));
        assert_eq!(
            register_flag(&["item_flag_team1"], "item_flag_team1"),
            Err("Q2 CTF flag already registered: item_flag_team1".to_string())
        );
        assert_eq!(register_flag(&[], "item_flag_team1"), Ok(()));
        assert_eq!(
            register_flag(&[], "item_nope"),
            Err("Q2 CTF flag is not registered: item_nope".to_string())
        );
    }

    #[test]
    fn rune_dispatch() {
        let haste = rune_spawn("haste_rune").unwrap();
        assert_eq!(haste.bit, 4);
        assert_eq!(haste.name, "Haste Artifact");
        assert_eq!(rune_spawn("item_nope"), None);
        assert_eq!(rune_classnames().len(), 5);
        let vampire = rune_spawn("vampire_rune").unwrap();
        assert_eq!(vampire.count, 16);
        assert_eq!(vampire.effects, 0x400);
        assert_eq!(vampire.render, 1024);
        assert_eq!(vampire.spawnflags, 0x10000);
        assert_eq!(rune_spawn("damage_rune").unwrap().effects, 0);
        assert_eq!(rune_damage(Some("damage"), 10.0), 17.0);
        assert_eq!(rune_damage(Some("haste"), 10.0), 10.0);
        assert_eq!(rune_damage(None, 10.0), 10.0);
        assert!(rune_touch_allowed(false, true));
        assert!(rune_touch_allowed(false, false));
        assert!(!rune_touch_allowed(true, true));
        assert!(rune_touch_allowed(true, false));
        assert_eq!(
            register_rune(&["haste_rune"], "haste_rune"),
            Err("Q2 LMCTF rune already registered: haste_rune".to_string())
        );
        assert_eq!(register_rune(&[], "haste_rune"), Ok(()));
    }
}

#[cfg(test)]
mod q2_mp_ctf_tests {
    use super::*;

    #[test]
    fn flags() {
        assert_eq!(CTF_FLAGS.len(), 2);
        assert_eq!(CTF_FLAGS[0].3, "players/male/flag1.md2");
        assert_eq!(CTF_FLAGS[1].5, 0x80000);
        assert_eq!(other_team(1), 2);
        assert_eq!(other_team(2), 1);
        assert_eq!(team_name(1), "RED");
        assert_eq!(team_name(2), "BLUE");
        assert_eq!(team_name(9), "UNKNOWN");
        assert_eq!(carried_flag(1, 0), Some(1));
        assert_eq!(carried_flag(0, 2), Some(2));
        assert_eq!(carried_flag(0, 0), None);
    }

    #[test]
    fn runes() {
        assert_eq!(LMCTF_RUNES.len(), 5);
        assert_eq!(LMCTF_DEFAULT_RUNES, 15);
        assert_eq!(rune_by_kind("damage").map(|rune| rune.1), Some(1));
        assert_eq!(rune_by_kind("vampire").map(|rune| rune.1), Some(16));
        assert_eq!(rune_by_kind("nope"), None);
        assert_eq!(rune_mask(&["damage", "haste", "regen"]), 13);
        assert_eq!(rune_mask(&[]), 0);
    }
}
