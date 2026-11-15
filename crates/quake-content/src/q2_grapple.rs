// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 grapple weapon slots. Port of the pure core of
//! `src/content/q2/equipment/grapple-weapon.ts` (CTF g_ctf.c, LMCTF p_weapon.c).
//! The core equipment adapters are host wiring; the frame/phase logic is exact.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrappleWeaponDef {
    pub name: &'static str,
    pub classname: &'static str,
    pub item: &'static str,
    pub view_model: &'static str,
    pub world_model: &'static str,
    pub player_model: i32,
    pub activate_last: i32,
    pub fire_last: i32,
    pub idle_last: i32,
    pub deactivate_last: i32,
    pub pauses: &'static [i32],
    pub fires: &'static [i32],
    pub repeating: bool,
}

/// CTF grapple (classic).
pub const Q2_CTF_GRAPPLE: GrappleWeaponDef = GrappleWeaponDef {
    name: "grapple",
    classname: "weapon_grapple",
    item: "q2:weapon_grapple",
    view_model: "models/weapons/grapple/tris.md2",
    world_model: "",
    player_model: 12,
    activate_last: 5,
    fire_last: 9,
    idle_last: 31,
    deactivate_last: 36,
    pauses: &[10, 18, 27],
    fires: &[6],
    repeating: false,
};

/// Rerelease CTF grapple: fireLast 10.
pub const Q2_RERELEASE_CTF_GRAPPLE: GrappleWeaponDef = GrappleWeaponDef {
    fire_last: 10,
    ..Q2_CTF_GRAPPLE
};

/// LMCTF hook.
pub const LMCTF_GRAPPLE: GrappleWeaponDef = GrappleWeaponDef {
    name: "lmctf:hook",
    classname: "weapon_hook",
    item: "q2:weapon_hook",
    view_model: "models/weapons/v_hook/tris.md2",
    world_model: "models/objects/debris2/tris.md2",
    player_model: 11,
    activate_last: 9,
    fire_last: 13,
    idle_last: 34,
    deactivate_last: 38,
    pauses: &[14, 18, 26, 30],
    fires: &[8, 9, 10, 11],
    repeating: true,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FramePhase {
    Activating,
    Ready,
    Firing,
    Dropping,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GenericFrameState {
    pub phase: FramePhase,
    pub frame: i32,
    pub latched_attack: bool,
    pub source_firing: bool,
}

impl Default for GenericFrameState {
    fn default() -> Self {
        GenericFrameState {
            phase: FramePhase::Activating,
            frame: 0,
            latched_attack: false,
            source_firing: false,
        }
    }
}

impl GenericFrameState {
    pub fn new() -> Self {
        Self::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrappleInput {
    pub attack: bool,
    pub change_requested: bool,
    pub holster: bool,
    pub latched_holster: bool,
}

/// Whether a CTF grapple still belongs to the slot core (should reset).
pub fn ctf_should_reset(phase: FramePhase, selected: bool, change_requested: bool) -> bool {
    selected && !change_requested && phase != FramePhase::Firing && phase != FramePhase::Activating
}

/// LMCTF release: firing drops back to ready.
pub fn lmctf_release(phase: FramePhase) -> FramePhase {
    if phase == FramePhase::Firing {
        FramePhase::Ready
    } else {
        phase
    }
}

/// CTF grapple frame stepping. `generic` is the host's generic frame step
/// (classic or rerelease); prepareDrop runs inside it. Returns
/// (reset_core, prepare_drop).
pub fn ctf_step(
    state: &mut GenericFrameState,
    grapple: bool,
    grapple_state_fly: bool,
    input: GrappleInput,
    rerelease: bool,
    generic: impl FnOnce(&mut GenericFrameState),
) -> (bool, bool) {
    let held = input.attack || (rerelease && input.holster);
    if held && state.phase == FramePhase::Firing && grapple {
        state.frame = if rerelease { 6 } else { 9 };
    }
    let mut reset_core = false;
    if !held && grapple {
        reset_core = true;
        if state.phase == FramePhase::Firing {
            state.phase = FramePhase::Ready;
        }
    }
    let mut prepare_drop = false;
    if (input.change_requested || (rerelease && (input.holster || input.latched_holster)))
        && !grapple_state_fly
        && state.phase == FramePhase::Firing
    {
        prepare_drop = true;
        state.phase = FramePhase::Dropping;
        state.frame = 32;
    }
    let before = state.phase;
    generic(state);
    if rerelease && held && state.phase == FramePhase::Firing && grapple {
        state.frame = 6;
    }
    if before == FramePhase::Activating && state.phase == FramePhase::Ready && !grapple_state_fly {
        state.frame = if held {
            5
        } else if rerelease {
            6
        } else {
            9
        };
        state.phase = FramePhase::Firing;
    }
    (reset_core, prepare_drop)
}

/// LMCTF grapple frame stepping. Returns (abort_core, generic_step).
pub fn lmctf_step(
    state: &mut GenericFrameState,
    hook_held: bool,
    input: GrappleInput,
) -> Option<(bool, bool)> {
    if state.phase == FramePhase::Activating {
        state.frame += 1;
    }
    if input.change_requested && state.phase != FramePhase::Dropping {
        state.phase = FramePhase::Dropping;
        state.frame = 36;
        return None;
    }
    let abort = !input.attack && !state.latched_attack && !hook_held;
    Some((abort, true))
}

/// CTF fire frame advance: classic only, and only when the hook is flying.
pub fn ctf_fire_advance(rerelease: bool, flying: bool) -> bool {
    !rerelease && flying
}

/// Handoff transitions: active -> holstering, resume -> active at frame 0.
pub fn handoff_holster(handoff: &str) -> &str {
    if handoff == "active" {
        "holstering"
    } else {
        handoff
    }
}

// ---------------------------------------------------------------------------
// Live slot adapter (`Q2GrappleWeapon` in
// `src/content/q2/equipment/grapple-weapon.ts`). The generic frame pump
// is the host's `stepQ2ClassicFrame` / `stepQ2RereleaseFrame`.
// ---------------------------------------------------------------------------

/// Weapon handoff (`GrappleWeaponState.handoff`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Handoff {
    Active,
    Holstering,
    #[default]
    Holstered,
}

impl Handoff {
    /// Source string form.
    pub fn as_str(&self) -> &'static str {
        match self {
            Handoff::Active => "active",
            Handoff::Holstering => "holstering",
            Handoff::Holstered => "holstered",
        }
    }
}

/// Actor-bound grapple weapon state (`GrappleWeaponState`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrappleWeaponState {
    pub animation: GenericFrameState,
    pub handoff: Handoff,
}

impl Default for GrappleWeaponState {
    fn default() -> Self {
        GrappleWeaponState {
            animation: GenericFrameState {
                phase: FramePhase::Activating,
                frame: 0,
                latched_attack: false,
                source_firing: false,
            },
            handoff: Handoff::Holstered,
        }
    }
}

/// `createGrappleWeaponState`.
pub fn create_grapple_weapon_state() -> GrappleWeaponState {
    GrappleWeaponState::default()
}

/// Grapple weapon source edition/kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleSource {
    CtfClassic,
    CtfRerelease,
    Lmctf,
}

impl GrappleSource {
    /// Weapon definition for the source.
    pub fn definition(&self) -> &'static GrappleWeaponDef {
        match self {
            GrappleSource::CtfClassic => &Q2_CTF_GRAPPLE,
            GrappleSource::CtfRerelease => &Q2_RERELEASE_CTF_GRAPPLE,
            GrappleSource::Lmctf => &LMCTF_GRAPPLE,
        }
    }

    /// Whether the edition is rerelease.
    pub fn rerelease(&self) -> bool {
        *self == GrappleSource::CtfRerelease
    }
}

/// `Q2GrappleWeapon` slot adapter decisions.
pub struct Q2GrappleWeapon;

impl Q2GrappleWeapon {
    /// `holster`: active → holstering.
    pub fn holster(state: &mut GrappleWeaponState) {
        if state.handoff == Handoff::Active {
            state.handoff = Handoff::Holstering;
        }
    }

    /// `isHolstered`.
    pub fn is_holstered(state: &GrappleWeaponState) -> bool {
        state.handoff == Handoff::Holstered
    }

    /// `released`: LM cores release firing → ready; CTF cores no-op.
    pub fn released(source: GrappleSource, state: &mut GrappleWeaponState) {
        if source == GrappleSource::Lmctf {
            state.animation.phase = lmctf_release(state.animation.phase);
        }
    }

    /// `resume`: active at frame 0.
    pub fn resume(state: &mut GrappleWeaponState) {
        state.handoff = Handoff::Active;
        state.animation.phase = FramePhase::Activating;
        state.animation.frame = 0;
    }

    /// `playerFrame`: CTF resets when the slot is active but not firing;
    /// LM cores re-fire while attached.
    pub fn player_frame_reset(
        source: GrappleSource,
        state: &GrappleWeaponState,
        hook_state: i32,
    ) -> bool {
        match source {
            GrappleSource::Lmctf => hook_state != 0,
            _ => ctf_should_reset(
                state.animation.phase,
                state.handoff == Handoff::Active,
                state.handoff == Handoff::Holstering,
            ),
        }
    }

    /// `fire` cadence: CTF advances the frame only on classic while
    /// flying; LM sets `sourceFiring` while idle.
    pub fn fire_advances(source: GrappleSource, flying: bool) -> bool {
        match source {
            GrappleSource::CtfClassic => flying,
            GrappleSource::CtfRerelease => false,
            GrappleSource::Lmctf => flying,
        }
    }
}

/// CTF fire kick pitch (`fireCtfGrappleWeapon`): classic -1.
pub const CTF_FIRE_PITCH: f64 = -1.0;
/// LM fire kick pitch (`fireLmctfGrappleWeapon`): -1.
pub const LMCTF_FIRE_PITCH: f64 = -1.0;

#[cfg(test)]
mod grapple_tests {
    use super::*;

    #[test]
    fn def_cases() {
        assert_eq!(Q2_CTF_GRAPPLE.fire_last, 9);
        assert_eq!(Q2_RERELEASE_CTF_GRAPPLE.fire_last, 10);
        assert_eq!(Q2_RERELEASE_CTF_GRAPPLE.name, "grapple");
        assert_eq!(LMCTF_GRAPPLE.pauses.len(), 4);
        assert_eq!(LMCTF_GRAPPLE.fires, [8, 9, 10, 11]);
        assert!(LMCTF_GRAPPLE.repeating);
    }

    #[test]
    fn step_cases() {
        // activating that becomes ready (host generic) auto-fires
        let mut state = GenericFrameState {
            phase: FramePhase::Activating,
            frame: 0,
            latched_attack: false,
            source_firing: false,
        };
        let (reset, drop) = ctf_step(
            &mut state,
            false,
            false,
            GrappleInput {
                attack: true,
                change_requested: false,
                holster: false,
                latched_holster: false,
            },
            false,
            |s| {
                if s.phase == FramePhase::Activating && s.frame >= 5 {
                    s.phase = FramePhase::Ready;
                }
            },
        );
        // generic saw frame 0 < 5: still activating, no auto-fire yet
        assert!(!reset && !drop && state.phase == FramePhase::Activating);
        let mut state = GenericFrameState {
            phase: FramePhase::Activating,
            frame: 5,
            latched_attack: false,
            source_firing: false,
        };
        ctf_step(
            &mut state,
            false,
            false,
            GrappleInput {
                attack: true,
                change_requested: false,
                holster: false,
                latched_holster: false,
            },
            false,
            |s| {
                if s.phase == FramePhase::Activating && s.frame >= 5 {
                    s.phase = FramePhase::Ready;
                }
            },
        );
        assert_eq!(state.phase, FramePhase::Firing);
        assert_eq!(state.frame, 5);
        // change requested while firing: dropping at frame 32
        let mut state = GenericFrameState {
            phase: FramePhase::Firing,
            frame: 6,
            latched_attack: false,
            source_firing: false,
        };
        let (_, drop) = ctf_step(
            &mut state,
            true,
            false,
            GrappleInput {
                attack: true,
                change_requested: true,
                holster: false,
                latched_holster: false,
            },
            false,
            |_| {},
        );
        assert!(drop && state.phase == FramePhase::Dropping && state.frame == 32);
        // held firing re-pins the frame
        let mut state = GenericFrameState {
            phase: FramePhase::Firing,
            frame: 7,
            latched_attack: false,
            source_firing: false,
        };
        ctf_step(
            &mut state,
            true,
            false,
            GrappleInput {
                attack: true,
                change_requested: false,
                holster: false,
                latched_holster: false,
            },
            false,
            |_| {},
        );
        assert_eq!(state.frame, 9);
        // released with grapple resets the core
        let mut state = GenericFrameState {
            phase: FramePhase::Firing,
            frame: 7,
            latched_attack: false,
            source_firing: false,
        };
        let (reset, _) = ctf_step(
            &mut state,
            true,
            false,
            GrappleInput {
                attack: false,
                change_requested: false,
                holster: false,
                latched_holster: false,
            },
            false,
            |_| {},
        );
        assert!(reset && state.phase == FramePhase::Ready);
        assert!(ctf_should_reset(FramePhase::Ready, true, false));
        assert!(!ctf_should_reset(FramePhase::Firing, true, false));
        assert!(!ctf_should_reset(FramePhase::Ready, true, true));
        assert_eq!(lmctf_release(FramePhase::Firing), FramePhase::Ready);
        assert_eq!(handoff_holster("active"), "holstering");
        assert_eq!(handoff_holster("holstered"), "holstered");
    }

    #[test]
    fn lmctf_cases() {
        let mut state = GenericFrameState::new();
        let out = lmctf_step(
            &mut state,
            false,
            GrappleInput {
                attack: false,
                change_requested: true,
                holster: false,
                latched_holster: false,
            },
        );
        assert_eq!(out, None);
        assert_eq!((state.phase, state.frame), (FramePhase::Dropping, 36));
        let mut state = GenericFrameState {
            phase: FramePhase::Firing,
            frame: 9,
            latched_attack: false,
            source_firing: false,
        };
        let out = lmctf_step(
            &mut state,
            false,
            GrappleInput {
                attack: false,
                change_requested: false,
                holster: false,
                latched_holster: false,
            },
        );
        assert_eq!(out, Some((true, true)));
        assert!(ctf_fire_advance(false, true));
        assert!(!ctf_fire_advance(true, true));
        assert!(!ctf_fire_advance(false, false));
    }

    #[test]
    fn slot_adapter_cases() {
        assert_eq!(GrappleSource::Lmctf.definition().name, "lmctf:hook");
        assert_eq!(GrappleSource::CtfRerelease.definition().fire_last, 10);
        assert!(GrappleSource::CtfRerelease.rerelease());
        assert!(!GrappleSource::Lmctf.rerelease());
        let mut state = create_grapple_weapon_state();
        assert!(Q2GrappleWeapon::is_holstered(&state));
        Q2GrappleWeapon::resume(&mut state);
        assert_eq!(state.handoff, Handoff::Active);
        assert_eq!(state.animation.frame, 0);
        Q2GrappleWeapon::holster(&mut state);
        assert_eq!(state.handoff, Handoff::Holstering);
        assert_eq!(state.handoff.as_str(), "holstering");
        // playerFrame: CTF active+ready resets; LM follows hook state.
        state.handoff = Handoff::Active;
        state.animation.phase = FramePhase::Ready;
        assert!(Q2GrappleWeapon::player_frame_reset(
            GrappleSource::CtfClassic,
            &state,
            0
        ));
        assert!(!Q2GrappleWeapon::player_frame_reset(
            GrappleSource::Lmctf,
            &state,
            0
        ));
        assert!(Q2GrappleWeapon::player_frame_reset(
            GrappleSource::Lmctf,
            &state,
            2
        ));
        // Released only fires for LM.
        state.animation.phase = FramePhase::Firing;
        Q2GrappleWeapon::released(GrappleSource::CtfClassic, &mut state);
        assert_eq!(state.animation.phase, FramePhase::Firing);
        Q2GrappleWeapon::released(GrappleSource::Lmctf, &mut state);
        assert_eq!(state.animation.phase, FramePhase::Ready);
        assert!(Q2GrappleWeapon::fire_advances(
            GrappleSource::CtfClassic,
            true
        ));
        assert!(!Q2GrappleWeapon::fire_advances(
            GrappleSource::CtfRerelease,
            true
        ));
        assert_eq!((CTF_FIRE_PITCH, LMCTF_FIRE_PITCH), (-1.0, -1.0));
    }
}
