// SPDX-License-Identifier: GPL-2.0-or-later
//! CTF grapple core. Port of the pure core of
//! `src/content/q2/equipment/ctf-grapple.ts` (g_ctf.c, classic CTF 1.09b and
//! rerelease ctf/g_ctf.cpp). Attach/emit/trace host wiring stays out.

/// Grapple damage means of death (MOD_GRAPPLE = 34).
pub const MOD_GRAPPLE: i32 = 34;
/// Classic fire distance constants.
pub const CLASSIC_FIRE_DAMAGE: i32 = 10;
pub const CLASSIC_FLY_SPEED: f64 = 650.0;
/// Classic pull speed (rerelease uses settings).
pub const CLASSIC_PULL_SPEED: f64 = 650.0;
/// Pull damage pulse per frame.
pub const PULL_DAMAGE: i32 = 1;
/// Cable draw minimum: closer than 64 units emits nothing.
pub const CABLE_MIN_LENGTH: f64 = 64.0;
/// Fire spawn offset from the player muzzle projection.
pub const FIRE_OFFSET: [f64; 3] = [24.0, 8.0, -6.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CtfGrappleSettings {
    pub fly_speed: f64,
    pub pull_speed: f64,
    pub damage: i32,
    pub players_collide: bool,
}

impl Default for CtfGrappleSettings {
    fn default() -> Self {
        CtfGrappleSettings {
            fly_speed: 650.0,
            pull_speed: 650.0,
            damage: 10,
            players_collide: true,
        }
    }
}

/// Whether the death reaction is a crush (drops the hook); the cause kind is
/// one of q1/q2/q3/environment with a discriminator per family.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CrushCause {
    Q1 { crush: bool },
    Q2 { means: i32 },
    Q3 { means: i32 },
    Environment { crush: bool },
}

pub fn is_crush(cause: Option<CrushCause>) -> bool {
    match cause {
        None => false,
        Some(CrushCause::Q1 { crush }) => crush,
        Some(CrushCause::Q2 { means }) => means == 20,
        Some(CrushCause::Q3 { means }) => means == 17,
        Some(CrushCause::Environment { crush }) => crush,
    }
}

/// Grapple state machine: fly -> pull -> hang.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum CtfGrapplePhase {
    #[default]
    Fly,
    Pull,
    Hang,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CtfGrappleState {
    pub phase: CtfGrapplePhase,
    pub release_time: f64,
    pub no_knockback: Option<bool>,
}

impl Default for CtfGrappleState {
    fn default() -> Self {
        CtfGrappleState {
            phase: CtfGrapplePhase::Fly,
            release_time: 0.0,
            no_knockback: None,
        }
    }
}

/// Release grace after losing the hook: rerelease adds 1s.
pub fn release_grace(rerelease: bool, now: f64) -> f64 {
    now + if rerelease { 1.0 } else { 0.0 }
}

/// Pull-to-hang transition: direction shorter than 64 while pulling.
pub fn pull_to_hang(phase: CtfGrapplePhase, direction_length: f64) -> bool {
    phase == CtfGrapplePhase::Pull && direction_length < 64.0
}

/// Pull velocity: normalized direction at pull speed (classic fixed 650).
pub fn pull_velocity(direction: [f64; 3], rerelease: bool, pull_speed: f64) -> [f64; 3] {
    let speed = if rerelease {
        pull_speed
    } else {
        CLASSIC_PULL_SPEED
    };
    let length =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
            .sqrt();
    if length == 0.0 {
        return [0.0, 0.0, 0.0];
    }
    [
        direction[0] / length * speed,
        direction[1] / length * speed,
        direction[2] / length * speed,
    ]
}

/// Anchor follow policy: box/player/corpse follow the center, everything else
/// follows by translation.
pub fn anchor_centered(anchor: &str) -> bool {
    anchor == "box" || anchor == "player" || anchor == "corpse"
}

/// Classic cable hand offset: forward 16, right +-16 by hand, height view-8.
pub fn cable_hand_offset(hand: &str) -> f64 {
    match hand {
        "left" => -16.0,
        "center" => 0.0,
        _ => 16.0,
    }
}

/// Classic fire parameters from settings by edition.
pub fn fire_params(rerelease: bool, settings: CtfGrappleSettings) -> (i32, f64) {
    if rerelease {
        (settings.damage, settings.fly_speed)
    } else {
        (CLASSIC_FIRE_DAMAGE, CLASSIC_FLY_SPEED)
    }
}

// ---------------------------------------------------------------------------
// Live equipment spawn + touch dispatch (`Q2CtfGrappleEquipment` in
// `src/content/q2/equipment/ctf-grapple.ts`, weapon slot in
// `src/content/q2/equipment/grapple-weapon.ts`). Attach/emit/trace host
// wiring stays in the host; the spawn parameters and touch/lifecycle
// routing here are pure and fail-closed.

// ---------------------------------------------------------------------------

/// Grapple slot classname (`Q2_CTF_GRAPPLE`).
pub const GRAPPLE_CLASSNAME: &str = "weapon_grapple";
/// Grapple inventory item (`Q2_CTF_GRAPPLE.item`).
pub const GRAPPLE_ITEM: &str = "q2:weapon_grapple";
/// Touch callback (`CTFGrappleTouch`).
pub const GRAPPLE_TOUCH_CALLBACK: &str = "CTFGrappleTouch";
/// Die callback (`grapple_die`).
pub const GRAPPLE_DIE_CALLBACK: &str = "grapple_die";
/// Hook segment model (`models/ctf/segment/tris.md2`).
pub const GRAPPLE_HOOK_MODEL: &str = "models/ctf/segment/tris.md2";

/// Grapple spawn parameters (`fire`: damage/fly speed by edition).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrappleSpawn {
    pub classname: &'static str,
    pub item: &'static str,
    pub damage: i32,
    pub fly_speed: f64,
    pub offset: [f64; 3],
}

/// Spawn parameters for an edition and settings (`fire_params`).
pub fn grapple_spawn(rerelease: bool, settings: CtfGrappleSettings) -> GrappleSpawn {
    let (damage, fly_speed) = fire_params(rerelease, settings);
    GrappleSpawn {
        classname: GRAPPLE_CLASSNAME,
        item: GRAPPLE_ITEM,
        damage,
        fly_speed,
        offset: FIRE_OFFSET,
    }
}

/// Grapple touch/lifecycle dispatch outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleTouch {
    /// Hook in flight attaches to the anchor.
    Attach,
    /// Hook attached; the owner is pulled toward it.
    Pull,
    /// Hook exhausted; the owner hangs.
    Hang,
    /// Hook released (selection change, no crush).
    Release,
    /// The hook dies with its owner (crush).
    Drop,
}

/// Touch dispatch (`touch`): a crush death drops the hook regardless of
/// phase; flight attaches, pull advances (or hangs once short), hang
/// holds.
pub fn grapple_touch(
    phase: CtfGrapplePhase,
    direction_length: f64,
    cause: Option<CrushCause>,
) -> GrappleTouch {
    if is_crush(cause) {
        return GrappleTouch::Drop;
    }
    match phase {
        CtfGrapplePhase::Fly => GrappleTouch::Attach,
        CtfGrapplePhase::Pull => {
            if pull_to_hang(phase, direction_length) {
                GrappleTouch::Hang
            } else {
                GrappleTouch::Pull
            }
        }
        CtfGrapplePhase::Hang => GrappleTouch::Hang,
    }
}

/// Slot lifecycle dispatch ("deselected slot drops the hook"):
/// crushes drop, selection changes release, everything else holds.
pub fn grapple_lifecycle(
    phase: CtfGrapplePhase,
    direction_length: f64,
    selected: bool,
    change_requested: bool,
    cause: Option<CrushCause>,
) -> GrappleTouch {
    if is_crush(cause) {
        GrappleTouch::Drop
    } else if !selected || change_requested {
        GrappleTouch::Release
    } else {
        grapple_touch(phase, direction_length, None)
    }
}

/// Equipment registration guard: duplicates and unknown classnames
/// fail closed.
pub fn register_grapple(existing: &[&str]) -> Result<(), String> {
    if existing.contains(&GRAPPLE_CLASSNAME) {
        return Err(format!(
            "Q2 CTF grapple already registered: {}",
            GRAPPLE_CLASSNAME
        ));
    }
    Ok(())
}

#[cfg(test)]
mod grapple_live_tests {
    use super::*;

    #[test]
    fn spawn_cases() {
        let classic = grapple_spawn(false, CtfGrappleSettings::default());
        assert_eq!(classic.classname, "weapon_grapple");
        assert_eq!(classic.item, "q2:weapon_grapple");
        assert_eq!(classic.damage, 10);
        assert_eq!(classic.fly_speed, 650.0);
        assert_eq!(classic.offset, [24.0, 8.0, -6.0]);
        let custom = CtfGrappleSettings {
            fly_speed: 300.0,
            ..CtfGrappleSettings::default()
        };
        let rerelease = grapple_spawn(true, custom);
        assert_eq!(rerelease.fly_speed, 300.0);
        assert_eq!(GRAPPLE_HOOK_MODEL, "models/ctf/segment/tris.md2");
        assert_eq!(GRAPPLE_TOUCH_CALLBACK, "CTFGrappleTouch");
    }

    #[test]
    fn touch_cases() {
        assert_eq!(
            grapple_touch(CtfGrapplePhase::Fly, 0.0, None),
            GrappleTouch::Attach
        );
        assert_eq!(
            grapple_touch(CtfGrapplePhase::Pull, 100.0, None),
            GrappleTouch::Pull
        );
        assert_eq!(
            grapple_touch(CtfGrapplePhase::Pull, 63.0, None),
            GrappleTouch::Hang
        );
        assert_eq!(
            grapple_touch(CtfGrapplePhase::Hang, 0.0, None),
            GrappleTouch::Hang
        );
        assert_eq!(
            grapple_touch(
                CtfGrapplePhase::Pull,
                100.0,
                Some(CrushCause::Q2 { means: 20 })
            ),
            GrappleTouch::Drop
        );
        assert_eq!(
            grapple_lifecycle(CtfGrapplePhase::Pull, 100.0, false, false, None),
            GrappleTouch::Release
        );
        assert_eq!(
            grapple_lifecycle(CtfGrapplePhase::Pull, 100.0, true, true, None),
            GrappleTouch::Release
        );
        assert_eq!(
            grapple_lifecycle(
                CtfGrapplePhase::Fly,
                0.0,
                true,
                false,
                Some(CrushCause::Q3 { means: 17 })
            ),
            GrappleTouch::Drop
        );
        assert_eq!(
            grapple_lifecycle(CtfGrapplePhase::Fly, 0.0, true, false, None),
            GrappleTouch::Attach
        );
        assert_eq!(
            register_grapple(&["weapon_grapple"]),
            Err("Q2 CTF grapple already registered: weapon_grapple".to_string())
        );
        assert_eq!(register_grapple(&[]), Ok(()));
    }
}

#[cfg(test)]
mod ctf_tests {
    use super::*;

    #[test]
    fn crush_cases() {
        assert!(is_crush(Some(CrushCause::Q2 { means: 20 })));
        assert!(!is_crush(Some(CrushCause::Q2 { means: 19 })));
        assert!(is_crush(Some(CrushCause::Q3 { means: 17 })));
        assert!(is_crush(Some(CrushCause::Q1 { crush: true })));
        assert!(is_crush(Some(CrushCause::Environment { crush: true })));
        assert!(!is_crush(None));
    }

    #[test]
    fn phase_cases() {
        assert!(pull_to_hang(CtfGrapplePhase::Pull, 63.0));
        assert!(!pull_to_hang(CtfGrapplePhase::Pull, 64.0));
        assert!(!pull_to_hang(CtfGrapplePhase::Fly, 10.0));
        let v = pull_velocity([0.0, 0.0, 100.0], false, 1.0);
        assert!((v[2] - 650.0).abs() < 1e-9);
        let v = pull_velocity([0.0, 0.0, 100.0], true, 300.0);
        assert!((v[2] - 300.0).abs() < 1e-9);
        assert_eq!(pull_velocity([0.0, 0.0, 0.0], false, 1.0), [0.0, 0.0, 0.0]);
        assert!(release_grace(true, 5.0) == 6.0 && release_grace(false, 5.0) == 5.0);
        assert!(anchor_centered("player"));
        assert!(anchor_centered("corpse"));
        assert!(!anchor_centered("world"));
        assert_eq!(cable_hand_offset("left"), -16.0);
        assert_eq!(cable_hand_offset("center"), 0.0);
        assert_eq!(
            fire_params(false, CtfGrappleSettings::default()),
            (10, 650.0)
        );
        assert_eq!(MOD_GRAPPLE, 34);
        assert_eq!(FIRE_OFFSET, [24.0, 8.0, -6.0]);
    }
}
