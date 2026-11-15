
// ---------------------------------------------------------------------------
// Q3 command policy
// ---------------------------------------------------------------------------
//
// Port of `applyQ3CommandPolicy` (`app/bootstrap/simulation/q3/command-policy.ts`).
// The policy edits the translated fields of the converted foreign command
// while unchanged units keep their original precision. The dialect headers
// are scalar (netquake acknowledges server time, quakeworld/q2-classic/q2-
// rerelease carry milliseconds and q2-classic an angle short), so the
// per-dialect scalar rules are modeled directly; the shared movement, angle,
// and button rules live in the helpers (`policy_forward` and friends) used by
// `apply_q3_command_policy`.

/// Q3 command before/after: the values Q3 compares to decide precision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3Command {
    pub forwardmove: f64,
    pub rightmove: f64,
    pub upmove: f64,
    pub angles: (f64, f64, f64),
    pub server_time: f64,
}

/// Foreign command under policy: original plus converted views.
#[derive(Clone, Debug, PartialEq)]
pub struct PolicyCommand {
    pub dialect: &'static str,
    pub forward_move: f64,
    pub side_move: f64,
    pub up_move: f64,
    pub angles: (f64, f64, f64),
    pub buttons: i64,
    pub impulse: i64,
    pub acknowledged_server_time: f64,
    pub milliseconds: i64,
    pub arsenal_weapon: Option<String>,
    pub arsenal_holdable: bool,
}

/// Move axis under policy: frozen zeroes; unchanged keeps original; changed
/// takes the converted value.
pub fn policy_forward(original: f64, changed: f64, before: f64, after: f64, frozen: bool) -> f64 {
    if frozen {
        0.0
    } else if before == after {
        original
    } else {
        changed
    }
}

/// Angles under policy: each axis keeps the original when unchanged.
pub fn policy_angles(original: (f64, f64, f64), changed: (f64, f64, f64), before: (f64, f64, f64), after: (f64, f64, f64)) -> (f64, f64, f64) {
    (
        if before.0 == after.0 { original.0 } else { changed.0 },
        if before.1 == after.1 { original.1 } else { changed.1 },
        if before.2 == after.2 { original.2 } else { changed.2 },
    )
}

/// Buttons under policy: attack always follows; jump follows only when the
/// up move changed (jump mask differs per dialect); frozen zeroes.
pub fn policy_buttons(original: i64, changed: i64, before: f64, after: f64, jump_mask: i64, frozen: bool) -> i64 {
    if frozen {
        0
    } else {
        let mask = 1 | if before == after { 0 } else { jump_mask };
        (original & !mask) | (changed & mask)
    }
}

/// `applyQ3CommandPolicy`: apply the policy to a foreign command. The q3 kind
/// returns the converted command unchanged; every dialect keeps its header
/// scalar rules (netquake acknowledges server time, the others take
/// converted milliseconds).
pub fn apply_q3_command_policy(
    pending: PolicyCommand,
    before: Q3Command,
    after: Q3Command,
    converted: PolicyCommand,
    frozen: bool,
) -> PolicyCommand {
    let mut envelope = pending.clone();
    if frozen {
        envelope.arsenal_weapon = None;
        envelope.arsenal_holdable = false;
    }
    if pending.dialect == "q3" {
        return converted;
    }
    if converted.dialect != pending.dialect {
        panic!("Q3 policy changed the selected command dialect");
    }
    let mut out = envelope;
    match pending.dialect {
        "q1-netquake" => {
            out.acknowledged_server_time = if before.server_time == after.server_time {
                pending.acknowledged_server_time
            } else {
                converted.acknowledged_server_time
            };
            out.angles = policy_angles(pending.angles, converted.angles, before.angles, after.angles);
            out.buttons = policy_buttons(pending.buttons, converted.buttons, before.upmove, after.upmove, 2, frozen);
            out.impulse = if frozen { 0 } else { pending.impulse };
        }
        "q1-quakeworld" => {
            out.milliseconds = converted.milliseconds;
            out.angles = policy_angles(pending.angles, converted.angles, before.angles, after.angles);
            out.buttons = policy_buttons(pending.buttons, converted.buttons, before.upmove, after.upmove, 0, frozen);
            out.impulse = if frozen { 0 } else { pending.impulse };
        }
        "q2-classic" => {
            out.milliseconds = converted.milliseconds;
            out.angles = policy_angles(pending.angles, converted.angles, before.angles, after.angles);
            out.buttons = policy_buttons(pending.buttons, converted.buttons, before.upmove, after.upmove, 0, frozen);
            out.impulse = if frozen { 0 } else { pending.impulse };
        }
        "q2-rerelease" => {
            out.milliseconds = converted.milliseconds;
            out.angles = policy_angles(pending.angles, converted.angles, before.angles, after.angles);
            out.buttons = policy_buttons(pending.buttons, converted.buttons, before.upmove, after.upmove, 8 | 16, frozen);
        }
        _ => {}
    }
    out.forward_move = policy_forward(pending.forward_move, converted.forward_move, before.forwardmove, after.forwardmove, frozen);
    out.side_move = policy_forward(pending.side_move, converted.side_move, before.rightmove, after.rightmove, frozen);
    out.up_move = policy_forward(pending.up_move, converted.up_move, before.upmove, after.upmove, frozen);
    out
}

#[cfg(test)]
mod tests_q3cp {
    use super::*;

    fn cmd(dialect: &'static str) -> PolicyCommand {
        PolicyCommand {
            dialect,
            forward_move: 50.0,
            side_move: 20.0,
            up_move: 0.0,
            angles: (10.0, 20.0, 30.0),
            buttons: 1,
            impulse: 3,
            acknowledged_server_time: 1.5,
            milliseconds: 33,
            arsenal_weapon: Some("q3:weapon/rocketlauncher".to_string()),
            arsenal_holdable: true,
        }
    }
    fn q3(f: f64, r: f64, u: f64, a: (f64, f64, f64)) -> Q3Command {
        Q3Command { forwardmove: f, rightmove: r, upmove: u, angles: a, server_time: 2.0 }
    }

    #[test]
    fn policy_helpers() {
        assert_eq!(policy_forward(50.0, 80.0, 1.0, 1.0, false), 50.0);
        assert_eq!(policy_forward(50.0, 80.0, 1.0, 2.0, false), 80.0);
        assert_eq!(policy_forward(50.0, 80.0, 1.0, 2.0, true), 0.0);
        assert_eq!(
            policy_angles((1.0, 2.0, 3.0), (9.0, 8.0, 7.0), (1.0, 1.0, 1.0), (1.0, 2.0, 1.0)),
            (1.0, 8.0, 3.0)
        );
        assert_eq!(policy_buttons(1, 0, 0.0, 0.0, 2, false), 0);
        assert_eq!(policy_buttons(1, 2, 0.0, 1.0, 2, false), 2);
        assert_eq!(policy_buttons(5, 5, 0.0, 1.0, 2, true), 0);
    }

    #[test]
    fn q3_returns_converted() {
        let converted = PolicyCommand { forward_move: 99.0, ..cmd("q3") };
        let out = apply_q3_command_policy(cmd("q3"), q3(0.0, 0.0, 0.0, (0.0, 0.0, 0.0)), q3(0.0, 0.0, 0.0, (0.0, 0.0, 0.0)), converted.clone(), false);
        assert_eq!(out.forward_move, 99.0);
    }

    #[test]
    fn netquake_policy() {
        let mut converted = cmd("q1-netquake");
        converted.angles = (10.0, 45.0, 30.0);
        converted.acknowledged_server_time = 9.5;
        let out = apply_q3_command_policy(
            cmd("q1-netquake"),
            q3(0.0, 0.0, 0.0, (10.0, 20.0, 30.0)),
            q3(0.0, 0.0, 0.0, (10.0, 20.0, 30.0)),
            converted,
            false,
        );
        assert_eq!(out.acknowledged_server_time, 1.5);
        assert_eq!(out.angles, (10.0, 20.0, 30.0));
    }

    #[test]
    fn frozen_suppresses_arsenal() {
        let out = apply_q3_command_policy(
            cmd("q1-quakeworld"),
            q3(0.0, 0.0, 0.0, (0.0, 0.0, 0.0)),
            q3(0.0, 0.0, 0.0, (0.0, 0.0, 0.0)),
            cmd("q1-quakeworld"),
            true,
        );
        assert_eq!(out.arsenal_weapon, None);
        assert!(!out.arsenal_holdable);
        let out = apply_q3_command_policy(
            cmd("q1-quakeworld"),
            q3(0.0, 0.0, 0.0, (0.0, 0.0, 0.0)),
            q3(0.0, 0.0, 0.0, (0.0, 0.0, 0.0)),
            cmd("q1-quakeworld"),
            false,
        );
        assert_eq!(out.arsenal_weapon, Some("q3:weapon/rocketlauncher".to_string()));
        assert!(out.arsenal_holdable);
    }

    #[test]
    fn frozen_zeroes() {
        let out = apply_q3_command_policy(
            cmd("q1-quakeworld"),
            q3(0.0, 0.0, 0.0, (0.0, 0.0, 0.0)),
            q3(1.0, 2.0, 3.0, (4.0, 5.0, 6.0)),
            cmd("q1-quakeworld"),
            true,
        );
        assert_eq!(out.forward_move, 0.0);
        assert_eq!(out.buttons, 0);
        assert_eq!(out.impulse, 0);
    }
}
