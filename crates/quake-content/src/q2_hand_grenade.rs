// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 hand grenade timing and action state machine. Port of
//! `src/content/q2/foundation/weapons/hand-grenade.ts` and `hand-action.ts`
//! (p_weapon.c / rerelease). The projectile projection is host-owned and
//! parameterized as a closure.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tempo {
    pub rerelease: bool,
    pub haste: bool,
    pub quad_fire: bool,
}

/// Recovery seconds: classic 1; rerelease (haste 0.5|1) * (quad 0.5|1).
pub fn hand_recovery_seconds(tempo: Tempo) -> f64 {
    if tempo.rerelease {
        (if tempo.haste { 0.5 } else { 1.0 }) * if tempo.quad_fire { 0.5 } else { 1.0 }
    } else {
        1.0
    }
}

/// Frame seconds: recovery truncated to centiseconds.
pub fn hand_frame_seconds(tempo: Tempo) -> f64 {
    (100.0 * hand_recovery_seconds(tempo)).trunc() / 1000.0
}

/// Deadline: classic plain add; rerelease rounded to milliseconds.
pub fn hand_deadline(now: f64, seconds: f64, rerelease: bool) -> f64 {
    if rerelease {
        ((now * 1000.0).round() + (seconds * 1000.0).round()) / 1000.0
    } else {
        now + seconds
    }
}

/// Cook fuse deadline: +3.2s.
pub fn hand_fuse_deadline(now: f64, rerelease: bool) -> f64 {
    hand_deadline(now, 3.2, rerelease)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThrowSpec {
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub fuse: f64,
    pub radius: f64,
    pub held: bool,
    pub gravity: f64,
}

/// Port of `calculateHandThrow`. `project(angles, offset)` returns
/// (start, direction); the host owns the weapon-frame projection.
/// The rerelease pitch clamp (-62.5) is applied to angles[0] here.
#[allow(clippy::too_many_arguments)]
pub fn calculate_hand_throw(
    angles: [f64; 3],
    alive: bool,
    now: f64,
    fuse_deadline: f64,
    damage_multiplier: f64,
    gravity: f64,
    held: bool,
    rerelease: bool,
    project: impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
) -> ThrowSpec {
    let angles = if rerelease {
        [angles[0].max(-62.5), angles[1], angles[2]]
    } else {
        angles
    };
    let (start, direction) = if rerelease {
        project(angles, [2.0, 0.0, -14.0])
    } else {
        project(angles, [8.0, 8.0, -8.0])
    };
    let fuse = fuse_deadline - now;
    let charged_speed = 400.0 + (3.0 - fuse) * (400.0 / 3.0);
    let speed = if rerelease {
        if alive {
            charged_speed.min(800.0).trunc()
        } else {
            400.0
        }
    } else {
        charged_speed.trunc()
    };
    ThrowSpec {
        start,
        direction,
        damage: 125.0 * damage_multiplier,
        speed,
        fuse,
        radius: 165.0,
        held,
        gravity,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HandAction {
    Idle,
    Disarmed,
    Preparing {
        frame: i32,
        next_at: f64,
        release_queued: bool,
    },
    Cooking {
        expires_at: f64,
    },
    Releasing {
        expires_at: f64,
        throw_at: f64,
    },
    Recovering {
        ready_at: f64,
        require_release: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HandSound {
    Cock,
    CookStart,
    CookStop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lifecycle {
    Alive,
    Dead,
    Removing,
    Removed,
}

/// Hand action input (tempo embedded).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandInput {
    pub tempo: Tempo,
    pub now: f64,
    pub pressed: bool,
    pub held: bool,
    pub released: bool,
    pub lifecycle: Lifecycle,
    pub enabled: bool,
    pub throw_angles: [f64; 3],
    pub gravity: f64,
    pub damage_multiplier: f64,
}

pub trait HandHost {
    fn firing_interval(&self, seconds: f64) -> f64 {
        seconds
    }
    fn reserve(&mut self) -> bool;
    fn consume(&mut self);
    fn refund(&mut self);
    fn emit(&mut self, spec: ThrowSpec);
    fn sound(&mut self, event: HandSound);
}

/// Grenade accounting for equipment loadouts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandGrenadeLoadout {
    pub enabled: bool,
    pub initial_ammo: i32,
    pub capacity: i32,
    pub infinite_ammo: bool,
}

/// Loadout validation: whole ammunition within capacity.
pub fn check_loadout(config: HandGrenadeLoadout) -> Result<(), String> {
    if config.capacity < 0 || config.initial_ammo < 0 || config.initial_ammo > config.capacity {
        return Err("Hand grenade allowance must be whole ammunition within capacity".to_string());
    }
    Ok(())
}

/// Whether the action owns a live reservation (preparing/cooking/releasing).
pub fn action_reserved(action: HandAction) -> bool {
    matches!(
        action,
        HandAction::Preparing { .. } | HandAction::Cooking { .. } | HandAction::Releasing { .. }
    )
}

fn firing_interval(host: &impl HandHost, seconds: f64) -> f64 {
    let result = host.firing_interval(seconds);
    if !result.is_finite() || result < 0.0 {
        panic!("Original hand grenade cadence must produce a finite nonnegative interval");
    }
    result
}

fn hand_frame_deadline(host: &impl HandHost, input: &HandInput, from: f64) -> f64 {
    // Source frames land on the simulation clock. Round frame deadlines to
    // milliseconds so binary64 0.2 + 0.1 does not skip the classic turn at 0.3.
    ((from * 1000.0).round()
        + (firing_interval(host, hand_frame_seconds(input.tempo)) * 1000.0).round())
        / 1000.0
}

fn emit(
    state: HandAction,
    input: &HandInput,
    host: &mut impl HandHost,
    held: bool,
    project: &impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
) -> HandAction {
    host.sound(HandSound::CookStop);
    host.consume();
    let fuse_deadline = if input.lifecycle == Lifecycle::Dead && !input.tempo.rerelease {
        input.now
    } else {
        match state {
            HandAction::Cooking { expires_at } => expires_at,
            HandAction::Releasing { expires_at, .. } => expires_at,
            _ => 0.0,
        }
    };
    host.emit(calculate_hand_throw(
        input.throw_angles,
        input.lifecycle == Lifecycle::Alive || input.lifecycle == Lifecycle::Removing,
        input.now,
        fuse_deadline,
        input.damage_multiplier,
        input.gravity,
        held,
        input.tempo.rerelease,
        project,
    ));
    HandAction::Recovering {
        ready_at: hand_deadline(
            input.now,
            firing_interval(host, hand_recovery_seconds(input.tempo)),
            input.tempo.rerelease,
        ),
        require_release: held && input.held,
    }
}

fn release(
    state: HandAction,
    input: &HandInput,
    host: &mut impl HandHost,
    released_at: f64,
    project: &impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
) -> HandAction {
    if input.tempo.rerelease {
        return emit(state, input, host, false, project);
    }
    let throw_at = hand_frame_deadline(host, input, released_at);
    if input.now < throw_at {
        let expires_at = match state {
            HandAction::Cooking { expires_at } => expires_at,
            HandAction::Releasing { expires_at, .. } => expires_at,
            _ => 0.0,
        };
        HandAction::Releasing {
            expires_at,
            throw_at,
        }
    } else {
        emit(state, input, host, false, project)
    }
}

fn cook(
    state: HandAction,
    input: &HandInput,
    host: &mut impl HandHost,
    project: &impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
) -> HandAction {
    let expires_at = match state {
        HandAction::Cooking { expires_at } => expires_at,
        _ => 0.0,
    };
    if input.now >= expires_at {
        return emit(state, input, host, true, project);
    }
    if !input.released && input.held {
        state
    } else {
        release(state, input, host, input.now, project)
    }
}

/// Port of `stepHandAction`. Advance once per source simulation turn.
pub fn step_hand_action(
    state: HandAction,
    input: &HandInput,
    host: &mut impl HandHost,
    project: &impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
) -> HandAction {
    if input.lifecycle == Lifecycle::Removed {
        if action_reserved(state) {
            host.consume();
        }
        return HandAction::Disarmed;
    }
    if input.lifecycle == Lifecycle::Dead
        || input.lifecycle == Lifecycle::Removing
        || !input.enabled
    {
        if matches!(state, HandAction::Preparing { .. }) {
            host.refund();
        }
        if action_reserved(state) {
            let held = input.lifecycle == Lifecycle::Dead && input.tempo.rerelease;
            let _ = emit(state, input, host, held, project);
        }
        return HandAction::Disarmed;
    }
    match state {
        HandAction::Disarmed => {
            if input.held {
                state
            } else {
                HandAction::Idle
            }
        }
        HandAction::Idle => {
            if !input.pressed || !host.reserve() {
                return state;
            }
            HandAction::Preparing {
                frame: if input.tempo.rerelease { 2 } else { 1 },
                next_at: hand_frame_deadline(host, input, input.now),
                release_queued: input.released || !input.held,
            }
        }
        HandAction::Preparing {
            frame,
            next_at,
            release_queued,
        } => {
            let mut frame = frame;
            let mut next_at = next_at;
            while input.now >= next_at && frame < 11 {
                if frame == 5 {
                    host.sound(HandSound::Cock);
                }
                frame += 1;
                next_at = hand_frame_deadline(host, input, next_at);
            }
            if input.now < next_at {
                return HandAction::Preparing {
                    frame,
                    next_at,
                    release_queued: release_queued || input.released || !input.held,
                };
            }
            host.sound(HandSound::CookStart);
            let cooking = HandAction::Cooking {
                expires_at: hand_fuse_deadline(next_at, input.tempo.rerelease),
            };
            // A previously observed tap can complete its throw animation during
            // catch-up. A release first observed on this turn belongs to now.
            if release_queued {
                release(cooking, input, host, next_at, project)
            } else {
                cook(cooking, input, host, project)
            }
        }
        HandAction::Cooking { .. } => cook(state, input, host, project),
        HandAction::Releasing { throw_at, .. } => {
            if input.now < throw_at {
                state
            } else {
                emit(state, input, host, false, project)
            }
        }
        HandAction::Recovering {
            ready_at,
            require_release,
        } => {
            let require_release = require_release && input.held && !input.released;
            if input.now < ready_at {
                HandAction::Recovering {
                    ready_at,
                    require_release,
                }
            } else if require_release {
                HandAction::Disarmed
            } else {
                HandAction::Idle
            }
        }
    }
}

#[cfg(test)]
mod grenade_tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Rec {
        sounds: Vec<HandSound>,
        emitted: Vec<ThrowSpec>,
        consumed: bool,
        refunded: bool,
        reserve_ok: bool,
    }

    impl HandHost for Rec {
        fn reserve(&mut self) -> bool {
            self.reserve_ok
        }
        fn consume(&mut self) {
            self.consumed = true;
        }
        fn refund(&mut self) {
            self.refunded = true;
        }
        fn emit(&mut self, spec: ThrowSpec) {
            self.emitted.push(spec);
        }
        fn sound(&mut self, event: HandSound) {
            self.sounds.push(event);
        }
    }

    fn input(now: f64, tempo: Tempo, pressed: bool, held: bool, released: bool) -> HandInput {
        HandInput {
            tempo,
            now,
            pressed,
            held,
            released,
            lifecycle: Lifecycle::Alive,
            enabled: true,
            throw_angles: [0.0, 0.0, 0.0],
            gravity: 800.0,
            damage_multiplier: 1.0,
        }
    }

    fn project(_a: [f64; 3], _o: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0])
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn tempo_cases() {
        let classic = Tempo {
            rerelease: false,
            haste: false,
            quad_fire: false,
        };
        assert!(near(hand_recovery_seconds(classic), 1.0));
        assert!(near(hand_frame_seconds(classic), 0.1));
        let rr = Tempo {
            rerelease: true,
            haste: false,
            quad_fire: false,
        };
        assert!(near(hand_recovery_seconds(rr), 1.0));
        assert!(near(hand_frame_seconds(rr), 0.1));
        let rr2 = Tempo {
            rerelease: true,
            haste: true,
            quad_fire: true,
        };
        assert!(near(hand_recovery_seconds(rr2), 0.25));
        assert!(near(hand_frame_seconds(rr2), 0.025));
        assert!(near(hand_deadline(0.0, 0.3, true), 0.3));
        assert!(near(hand_fuse_deadline(1.0, false), 4.2));
    }

    #[test]
    fn throw_cases() {
        // classic full-charge (fuse 0): speed 800, damage 125
        let spec = calculate_hand_throw(
            [0.0, 0.0, 0.0],
            true,
            0.0,
            0.0,
            1.0,
            800.0,
            false,
            false,
            &project,
        );
        assert!(near(spec.speed, 800.0) && near(spec.damage, 125.0) && near(spec.radius, 165.0));
        // rerelease dead: fixed 400
        let spec = calculate_hand_throw(
            [0.0, 0.0, 0.0],
            false,
            0.0,
            3.2,
            1.0,
            800.0,
            false,
            true,
            &project,
        );
        assert!(near(spec.speed, 400.0));
        // rerelease pitch clamp applied to projection angles: project the
        // clamped angles and verify via the start offset echo
        let spec = calculate_hand_throw(
            [-90.0, 0.0, 0.0],
            true,
            5.0,
            5.0,
            2.0,
            800.0,
            true,
            true,
            |a, _o| (a, [1.0, 0.0, 0.0]),
        );
        assert!(near(spec.start[0], -62.5) && near(spec.damage, 250.0) && spec.held);
    }

    #[test]
    fn state_machine_cases() {
        let classic = Tempo {
            rerelease: false,
            haste: false,
            quad_fire: false,
        };
        // idle + press -> preparing frame 1
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let next = step_hand_action(
            HandAction::Idle,
            &input(0.0, classic, true, true, false),
            &mut host,
            &project,
        );
        assert!(matches!(next, HandAction::Preparing { frame: 1, .. }));
        // reserve refused: stays idle
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: false,
        };
        let next = step_hand_action(
            HandAction::Idle,
            &input(0.0, classic, true, true, false),
            &mut host,
            &project,
        );
        assert_eq!(next, HandAction::Idle);
        // preparing advances to frame 11 (0.1s steps from 0.1) then cooks
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let state = HandAction::Preparing {
            frame: 1,
            next_at: 0.1,
            release_queued: false,
        };
        let next = step_hand_action(
            state,
            &input(1.15, classic, false, true, false),
            &mut host,
            &project,
        );
        assert!(matches!(next, HandAction::Cooking { .. }), "got {next:?}");
        assert!(host.sounds.contains(&HandSound::Cock));
        assert!(host.sounds.contains(&HandSound::CookStart));
        // cooking held stays cooking
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let next = step_hand_action(
            HandAction::Cooking { expires_at: 20.0 },
            &input(10.0, classic, false, true, false),
            &mut host,
            &project,
        );
        assert!(matches!(next, HandAction::Cooking { .. }));
        // released classic: releasing -> recovering with an emit
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let next = step_hand_action(
            HandAction::Cooking { expires_at: 20.0 },
            &input(10.0, classic, false, true, true),
            &mut host,
            &project,
        );
        assert!(matches!(next, HandAction::Releasing { .. }), "got {next:?}");
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let next = step_hand_action(
            next,
            &input(20.0, classic, false, false, false),
            &mut host,
            &project,
        );
        assert!(
            matches!(next, HandAction::Recovering { .. }),
            "got {next:?}"
        );
        assert_eq!(host.emitted.len(), 1);
        assert!(host.consumed);
        // removed discards the reservation
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let mut inp = input(0.0, classic, false, false, false);
        inp.lifecycle = Lifecycle::Removed;
        let next = step_hand_action(
            HandAction::Preparing {
                frame: 1,
                next_at: 0.1,
                release_queued: false,
            },
            &inp,
            &mut host,
            &project,
        );
        assert_eq!(next, HandAction::Disarmed);
        assert!(host.consumed);
        // dead while preparing refunds
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let mut inp = input(0.0, classic, false, false, false);
        inp.lifecycle = Lifecycle::Dead;
        let next = step_hand_action(
            HandAction::Preparing {
                frame: 1,
                next_at: 0.1,
                release_queued: false,
            },
            &inp,
            &mut host,
            &project,
        );
        assert_eq!(next, HandAction::Disarmed);
        assert!(host.refunded);
        // loadout validation
        assert!(check_loadout(HandGrenadeLoadout {
            enabled: true,
            initial_ammo: 5,
            capacity: 10,
            infinite_ammo: false
        })
        .is_ok());
        assert!(check_loadout(HandGrenadeLoadout {
            enabled: true,
            initial_ammo: 11,
            capacity: 10,
            infinite_ammo: false
        })
        .is_err());
        assert!(check_loadout(HandGrenadeLoadout {
            enabled: true,
            initial_ammo: 0,
            capacity: -1,
            infinite_ammo: false
        })
        .is_err());
        assert!(action_reserved(HandAction::Cooking { expires_at: 1.0 }));
        assert!(!action_reserved(HandAction::Idle));
    }
}
