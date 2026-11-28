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
pub fn policy_angles(
    original: (f64, f64, f64),
    changed: (f64, f64, f64),
    before: (f64, f64, f64),
    after: (f64, f64, f64),
) -> (f64, f64, f64) {
    (
        if before.0 == after.0 {
            original.0
        } else {
            changed.0
        },
        if before.1 == after.1 {
            original.1
        } else {
            changed.1
        },
        if before.2 == after.2 {
            original.2
        } else {
            changed.2
        },
    )
}

/// Buttons under policy: attack always follows; jump follows only when the
/// up move changed (jump mask differs per dialect); frozen zeroes.
pub fn policy_buttons(
    original: i64,
    changed: i64,
    before: f64,
    after: f64,
    jump_mask: i64,
    frozen: bool,
) -> i64 {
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
            out.angles = policy_angles(
                pending.angles,
                converted.angles,
                before.angles,
                after.angles,
            );
            out.buttons = policy_buttons(
                pending.buttons,
                converted.buttons,
                before.upmove,
                after.upmove,
                2,
                frozen,
            );
            out.impulse = if frozen { 0 } else { pending.impulse };
        }
        "q1-quakeworld" => {
            out.milliseconds = converted.milliseconds;
            out.angles = policy_angles(
                pending.angles,
                converted.angles,
                before.angles,
                after.angles,
            );
            out.buttons = policy_buttons(
                pending.buttons,
                converted.buttons,
                before.upmove,
                after.upmove,
                0,
                frozen,
            );
            out.impulse = if frozen { 0 } else { pending.impulse };
        }
        "q2-classic" => {
            out.milliseconds = converted.milliseconds;
            out.angles = policy_angles(
                pending.angles,
                converted.angles,
                before.angles,
                after.angles,
            );
            out.buttons = policy_buttons(
                pending.buttons,
                converted.buttons,
                before.upmove,
                after.upmove,
                0,
                frozen,
            );
            out.impulse = if frozen { 0 } else { pending.impulse };
        }
        "q2-rerelease" => {
            out.milliseconds = converted.milliseconds;
            out.angles = policy_angles(
                pending.angles,
                converted.angles,
                before.angles,
                after.angles,
            );
            out.buttons = policy_buttons(
                pending.buttons,
                converted.buttons,
                before.upmove,
                after.upmove,
                8 | 16,
                frozen,
            );
        }
        _ => {}
    }
    out.forward_move = policy_forward(
        pending.forward_move,
        converted.forward_move,
        before.forwardmove,
        after.forwardmove,
        frozen,
    );
    out.side_move = policy_forward(
        pending.side_move,
        converted.side_move,
        before.rightmove,
        after.rightmove,
        frozen,
    );
    out.up_move = policy_forward(
        pending.up_move,
        converted.up_move,
        before.upmove,
        after.upmove,
        frozen,
    );
    out
}
