// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot view and command conversion. Port of `bots/behavior/q3/ai-input.ts`.

use quake_contracts::math::Vec3;
use quake_core::math::{dot3, qvm_angle_vectors};
use quake_core::numeric::qvm_float_to_int;

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn f32_value(value: f64) -> f64 {
    value as f32 as f64
}

fn qvm_angle_mod_full(angle: f64) -> f64 {
    let scaled = f32_value(f32_value(angle) * f32_value(65536.0 / 360.0));
    let masked = qvm_float_to_int(scaled) & 65535;
    f32_value(masked as f64 * f32_value(360.0 / 65536.0))
}

pub const ATTACK: i32 = 1;
pub const TALK: i32 = 2;
pub const USE_HOLDABLE: i32 = 4;
pub const GESTURE: i32 = 8;
pub const WALKING: i32 = 16;
pub const AFFIRMATIVE: i32 = 32;
pub const NEGATIVE: i32 = 64;
pub const GETFLAG: i32 = 128;
pub const GUARDBASE: i32 = 256;
pub const PATROL: i32 = 512;
pub const FOLLOWME: i32 = 1024;

pub fn bot_angle_difference(first: f64, second: f64) -> f64 {
    let mut difference = f(first - second);
    if first > second {
        if difference > 180.0 {
            difference = f(difference - 360.0);
        }
    } else if difference < -180.0 {
        difference = f(difference + 360.0);
    }
    difference
}

pub fn bot_change_view_angle(angle: f64, ideal: f64, speed: f64) -> f64 {
    let angle = qvm_angle_mod_full(angle);
    let ideal = qvm_angle_mod_full(ideal);
    if angle == ideal {
        return angle;
    }
    let mut move_amount = f(ideal - angle);
    if ideal > angle {
        if move_amount > 180.0 {
            move_amount = f(move_amount - 360.0);
        }
    } else if move_amount < -180.0 {
        move_amount = f(move_amount + 360.0);
    }
    if move_amount > 0.0 {
        if move_amount > speed {
            move_amount = speed;
        }
    } else if move_amount < -speed {
        move_amount = -speed;
    }
    qvm_angle_mod_full(f(angle + move_amount))
}

pub fn bot_add_delta_angles(viewangles: &mut Vec3, delta: Vec3) {
    let scale = f32_value(360.0 / 65536.0);
    viewangles.x =
        qvm_angle_mod_full(f(viewangles.x as f64 + f32_value(delta.x as f64) * scale)) as f32;
    viewangles.y =
        qvm_angle_mod_full(f(viewangles.y as f64 + f32_value(delta.y as f64) * scale)) as f32;
    viewangles.z =
        qvm_angle_mod_full(f(viewangles.z as f64 + f32_value(delta.z as f64) * scale)) as f32;
}

pub fn bot_subtract_delta_angles(viewangles: &mut Vec3, delta: Vec3) {
    let scale = f32_value(360.0 / 65536.0);
    viewangles.x =
        qvm_angle_mod_full(f(viewangles.x as f64 - f32_value(delta.x as f64) * scale)) as f32;
    viewangles.y =
        qvm_angle_mod_full(f(viewangles.y as f64 - f32_value(delta.y as f64) * scale)) as f32;
    viewangles.z =
        qvm_angle_mod_full(f(viewangles.z as f64 - f32_value(delta.z as f64) * scale)) as f32;
}

fn source_abs(value: i32) -> i32 {
    if value < 0 {
        value.wrapping_neg()
    } else {
        value
    }
}

fn signed_byte(value: i32) -> i32 {
    ((value << 24) >> 24) as i32
}

fn command_angle(angle: f64, delta: f64) -> f64 {
    let encoded = ((f32_value(f(f(angle * 65536.0) / 360.0)) as i32) & 65535) as f64;
    // ((encoded - delta) << 16) >> 16  in source
    let shifted = ((encoded - delta).trunc() as i64) << 16;
    (shifted >> 16) as f64
}

pub struct BotInput {
    pub action_flags: i32,
    pub weapon: i32,
    pub view_angles: Vec3,
    pub direction: Vec3,
    pub speed: f64,
}

pub struct InputUserCommand {
    pub server_time: i32,
    pub buttons: i32,
    pub weapon: i32,
    pub angles: Vec3,
    pub forward_move: i32,
    pub right_move: i32,
    pub up_move: i32,
}

pub fn bot_input_to_user_command(
    input: &BotInput,
    delta_angles: Vec3,
    time: i32,
) -> InputUserCommand {
    let mut flags = input.action_flags;
    if (flags & crate::behavior::library::actions::flags::DELAYED_JUMP) != 0 {
        flags = (flags | crate::behavior::library::actions::flags::JUMP)
            & !crate::behavior::library::actions::flags::DELAYED_JUMP;
    }
    let mut buttons: i32 = 0;
    if (flags
        & (crate::behavior::library::actions::flags::RESPAWN
            | crate::behavior::library::actions::flags::ATTACK))
        != 0
    {
        buttons = ATTACK;
    }
    let pairs: &[(i32, i32)] = &[
        (crate::behavior::library::actions::flags::TALK, TALK),
        (crate::behavior::library::actions::flags::GESTURE, GESTURE),
        (crate::behavior::library::actions::flags::USE, USE_HOLDABLE),
        (crate::behavior::library::actions::flags::WALK, WALKING),
        (
            crate::behavior::library::actions::flags::AFFIRMATIVE,
            AFFIRMATIVE,
        ),
        (crate::behavior::library::actions::flags::NEGATIVE, NEGATIVE),
        (crate::behavior::library::actions::flags::GET_FLAG, GETFLAG),
        (
            crate::behavior::library::actions::flags::GUARD_BASE,
            GUARDBASE,
        ),
        (crate::behavior::library::actions::flags::PATROL, PATROL),
        (
            crate::behavior::library::actions::flags::FOLLOW_ME,
            FOLLOWME,
        ),
    ];
    for (action, button) in pairs {
        if (flags & *action) != 0 {
            buttons |= *button;
        }
    }
    let angles = Vec3 {
        x: command_angle(input.view_angles.x as f64, delta_angles.x as f64) as f32,
        y: command_angle(input.view_angles.y as f64, delta_angles.y as f64) as f32,
        z: command_angle(input.view_angles.z as f64, delta_angles.z as f64) as f32,
    };
    let motion_angles = Vec3 {
        x: if input.direction.z != 0.0 {
            input.view_angles.x
        } else {
            0.0
        },
        y: input.view_angles.y,
        z: 0.0,
    };
    let vectors = qvm_angle_vectors(motion_angles);
    let speed = f(f(input.speed * 127.0) / 400.0);
    let mut forward_move =
        signed_byte(quake_core::numeric::qvm_float_to_int(f(
            dot3(vectors.forward, input.direction) as f64 * speed,
        )));
    let mut right_move =
        signed_byte(quake_core::numeric::qvm_float_to_int(f(
            dot3(vectors.right, input.direction) as f64 * speed,
        )));
    let mut up_move = signed_byte(quake_core::numeric::qvm_float_to_int(f(f(f(source_abs(
        quake_core::numeric::qvm_float_to_int(vectors.forward.z as f64),
    ) as f64)
        * input.direction.z as f64)
        * speed)));
    if (flags & crate::behavior::library::actions::flags::MOVE_FORWARD) != 0 {
        forward_move = signed_byte(forward_move + 127);
    }
    if (flags & crate::behavior::library::actions::flags::MOVE_BACK) != 0 {
        forward_move = signed_byte(forward_move - 127);
    }
    if (flags & crate::behavior::library::actions::flags::MOVE_LEFT) != 0 {
        right_move = signed_byte(right_move - 127);
    }
    if (flags & crate::behavior::library::actions::flags::MOVE_RIGHT) != 0 {
        right_move = signed_byte(right_move + 127);
    }
    if (flags & crate::behavior::library::actions::flags::JUMP) != 0 {
        up_move = signed_byte(up_move + 127);
    }
    if (flags & crate::behavior::library::actions::flags::CROUCH) != 0 {
        up_move = signed_byte(up_move - 127);
    }
    InputUserCommand {
        server_time: time,
        buttons,
        weapon: input.weapon & 255,
        angles,
        forward_move,
        right_move,
        up_move,
    }
}

#[cfg(test)]
mod tests;

/// `botChangeViewAngles`: steer view toward ideal within the
/// bot's challenge and think-time budget.
pub fn bot_change_view_angles(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    think_time: f64,
) {
    if state.ideal_viewangles.x > 180.0 {
        state.ideal_viewangles.x = (state.ideal_viewangles.x - 360.0) as f32;
    }
    let view_factor = if state.enemy >= 0 {
        use crate::behavior::library::character::Characteristic;
        context.library.characters.bounded_float(
            state.character as usize,
            Characteristic::ViewFactor as usize,
            f(0.01),
            1.0,
        )
    } else {
        f(0.05)
    };
    let mut maximum = if state.enemy >= 0 {
        use crate::behavior::library::character::Characteristic;
        context.library.characters.bounded_float(
            state.character as usize,
            Characteristic::ViewMaxChange as usize,
            1.0,
            1800.0,
        )
    } else {
        360.0
    };
    if maximum < 240.0 {
        maximum = 240.0;
    }
    maximum = f(maximum * think_time);
    for axis in 0..2 {
        let mut angle = if axis == 0 {
            state.viewangles.x as f64
        } else {
            state.viewangles.y as f64
        };
        let mut ideal = if axis == 0 {
            state.ideal_viewangles.x as f64
        } else {
            state.ideal_viewangles.y as f64
        };
        let mut angular_velocity = if axis == 0 {
            state.viewangle_speed.x as f64
        } else {
            state.viewangle_speed.y as f64
        };
        let challenge = context
            .cvars
            .get("bot_challenge")
            .map(|c| c.integer_value)
            .unwrap_or(0)
            != 0;
        if challenge {
            let difference = bot_angle_difference(angle, ideal).abs();
            let mut speed = f(difference * view_factor);
            if speed > maximum {
                speed = maximum;
            }
            angle = bot_change_view_angle_full(angle, ideal, speed);
        } else {
            angle = qvm_angle_mod_full(angle);
            ideal = qvm_angle_mod_full(ideal);
            let desired = f(bot_angle_difference(angle, ideal) * view_factor);
            angular_velocity = f(angular_velocity + f(angular_velocity - desired));
            if angular_velocity > 180.0 {
                angular_velocity = maximum;
            }
            if angular_velocity < -180.0 {
                angular_velocity = -maximum;
            }
            let mut speed = angular_velocity;
            if speed > maximum {
                speed = maximum;
            }
            if speed < -maximum {
                speed = -maximum;
            }
            angle = qvm_angle_mod_full(f(angle + speed));
            angular_velocity = f(angular_velocity * f(f(0.45) * f(1.0 - view_factor)));
        }
        if axis == 0 {
            state.viewangles.x = angle as f32;
            state.ideal_viewangles.x = ideal as f32;
            state.viewangle_speed.x = angular_velocity as f32;
        } else {
            state.viewangles.y = angle as f32;
            state.ideal_viewangles.y = ideal as f32;
            state.viewangle_speed.y = angular_velocity as f32;
        }
    }
    if state.viewangles.x > 180.0 {
        state.viewangles.x = (state.viewangles.x - 360.0) as f32;
    }
    context
        .library
        .actions
        .view(state.client as usize, state.viewangles);
}

fn bot_change_view_angle_full(angle: f64, ideal: f64, speed: f64) -> f64 {
    let angle = qvm_angle_mod_full(angle);
    let ideal = qvm_angle_mod_full(ideal);
    if angle == ideal {
        return angle;
    }
    let mut move_ = f(ideal - angle);
    if ideal > angle {
        if move_ > 180.0 {
            move_ = f(move_ - 360.0);
        }
    } else if move_ < -180.0 {
        move_ = f(move_ + 360.0);
    }
    if move_ > 0.0 {
        if move_ > speed {
            move_ = speed;
        }
    } else if move_ < -speed {
        move_ = -speed;
    }
    qvm_angle_mod_full(f(angle + move_))
}

/// `botUpdateInput`: delta-angles + view steer + user command.
pub fn bot_update_input(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    time: f64,
    elapsed_time: f64,
) {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    // No curPs/delta-angles cell on the brain yet (world-host
    // mirror staged); viewed as identity until it lands.
    let delta = quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    bot_add_delta_angles(&mut state.viewangles, delta);
    bot_change_view_angles(context, state, f(f(elapsed_time) / 1000.0));
    let action_input = context
        .library
        .actions
        .get_input(state.client as usize, f(f(time) / 1000.0) as f32);
    let attack = crate::behavior::library::actions::flags::ATTACK;
    let respawn = crate::behavior::library::actions::flags::RESPAWN;
    let action_flags = action_input.action_flags;
    // `lastUcmd` buttons live in the world-host usercmd mirror
    // (staged): the respawn-vs-attack strip cannot read them
    // here, so it stays inert until the mirror lands.
    let _ = attack;
    let _ = respawn;
    let input = BotInput {
        view_angles: state.viewangles,
        direction: action_input.direction,
        speed: action_input.speed as f64,
        action_flags,
        weapon: state.weapon_num,
    };
    let _command = bot_input_to_user_command(&input, delta, f(time) as i32);
    // The usercmd itself is written back by the world host.
    bot_subtract_delta_angles(&mut state.viewangles, delta);
}
