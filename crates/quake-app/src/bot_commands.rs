// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease bot command conversion.
//! Pure core of `rereleaseBotCommand` from `src/app/bootstrap/simulation/bot-commands.ts`:
//! bot movement arrives in source velocity units; only Q3 re-scales
//! into signed command bytes.

/// Bot button attack bit.
pub const BOT_BUTTON_ATTACK: i64 = 1;
/// Bot button jump bit.
pub const BOT_BUTTON_JUMP: i64 = 2;
/// Bot button use bit.
pub const BOT_BUTTON_USE: i64 = 4;

/// Bot user command source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotUsercmd {
    pub buttons: i64,
    pub forwardmove: f64,
    pub sidemove: f64,
    pub upmove: f64,
    pub view_angles: (f64, f64, f64),
}

/// Converted user command.
#[derive(Clone, Debug, PartialEq)]
pub struct UserCommand {
    pub kind: &'static str,
    pub buttons: i64,
    pub forward_move: f64,
    pub side_move: f64,
    pub up_move: f64,
    pub angle: Option<(i64, i64, i64)>,
    pub view_angles: Option<(f64, f64, f64)>,
    pub impulse: Option<i64>,
    pub light_level: Option<i64>,
    pub server_frame: Option<i64>,
    pub acknowledged_server_time: Option<f64>,
    pub server_time_milliseconds: Option<i64>,
    pub right_move: Option<i64>,
    pub weapon: Option<i64>,
    pub milliseconds: Option<i64>,
}

/// `rereleaseBotCommand`.
pub fn rerelease_bot_command(source: &BotUsercmd, dialect: &str, milliseconds: i64, server_time: i64) -> UserCommand {
    let attack = source.buttons & BOT_BUTTON_ATTACK;
    let jump = (source.buttons & BOT_BUTTON_JUMP) != 0;
    let use_ = (source.buttons & BOT_BUTTON_USE) != 0;
    let up_move = if jump { source.upmove.max(200.0) } else { source.upmove };
    let angle = |value: f64| ((value * 65536.0 / 360.0).trunc() as i64) & 65535;
    let scale_move = |value: f64| ((value * 127.0 / 320.0).trunc() as i64).clamp(-127, 127);
    match dialect {
        "q1-netquake" => UserCommand {
            kind: "q1-netquake",
            buttons: attack | if jump { 2 } else { 0 },
            forward_move: source.forwardmove,
            side_move: source.sidemove,
            up_move,
            angle: None,
            view_angles: Some(source.view_angles),
            impulse: Some(0),
            light_level: None,
            server_frame: None,
            acknowledged_server_time: Some(server_time as f64 / 1000.0),
            server_time_milliseconds: None,
            right_move: None,
            weapon: None,
            milliseconds: None,
        },
        "q1-quakeworld" => UserCommand {
            kind: "q1-quakeworld",
            buttons: attack,
            forward_move: source.forwardmove,
            side_move: source.sidemove,
            up_move,
            angle: None,
            view_angles: Some(source.view_angles),
            impulse: Some(0),
            light_level: None,
            server_frame: None,
            acknowledged_server_time: None,
            server_time_milliseconds: None,
            right_move: None,
            weapon: None,
            milliseconds: Some(milliseconds),
        },
        "q2-classic" => UserCommand {
            kind: "q2-classic",
            buttons: attack | if use_ { 2 } else { 0 },
            forward_move: source.forwardmove,
            side_move: source.sidemove,
            up_move,
            angle: Some((angle(source.view_angles.0), angle(source.view_angles.1), angle(source.view_angles.2))),
            view_angles: None,
            impulse: Some(0),
            light_level: Some(0),
            server_frame: None,
            acknowledged_server_time: None,
            server_time_milliseconds: None,
            right_move: None,
            weapon: None,
            milliseconds: Some(milliseconds),
        },
        "q2-rerelease" => UserCommand {
            kind: "q2-rerelease",
            buttons: attack | if use_ { 2 } else { 0 } | if up_move > 0.0 { 8 } else if up_move < 0.0 { 16 } else { 0 },
            forward_move: source.forwardmove,
            side_move: source.sidemove,
            up_move,
            angle: None,
            view_angles: Some(source.view_angles),
            impulse: None,
            light_level: None,
            server_frame: Some(0),
            acknowledged_server_time: None,
            server_time_milliseconds: None,
            right_move: None,
            weapon: None,
            milliseconds: Some(milliseconds),
        },
        "q3" => UserCommand {
            kind: "q3",
            buttons: attack,
            forward_move: scale_move(source.forwardmove) as f64,
            side_move: source.sidemove,
            up_move: if jump { 127.0 } else { up_move },
            angle: Some((angle(source.view_angles.0), angle(source.view_angles.1), angle(source.view_angles.2))),
            view_angles: None,
            impulse: None,
            light_level: None,
            server_frame: None,
            acknowledged_server_time: None,
            server_time_milliseconds: Some(server_time),
            right_move: Some(scale_move(source.sidemove)),
            weapon: Some(0),
            milliseconds: None,
        },
        _ => panic!("unknown movement dialect {dialect}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_source() -> BotUsercmd {
        BotUsercmd { buttons: 7, forwardmove: 320.0, sidemove: 160.0, upmove: 100.0, view_angles: (90.0, 180.0, 0.0) }
    }

    #[test]
    fn netquake_keeps_velocity_units() {
        let command = rerelease_bot_command(&make_source(), "q1-netquake", 16, 5000);
        assert_eq!(command.buttons, 1 | 2);
        assert_eq!(command.forward_move, 320.0);
        assert_eq!(command.up_move, 200.0); // jump raises the floor
        assert_eq!(command.acknowledged_server_time, Some(5.0));
    }

    #[test]
    fn q2_classic_encodes_angle_shorts() {
        let command = rerelease_bot_command(&make_source(), "q2-classic", 16, 5000);
        assert_eq!(command.buttons, 1 | 2);
        // 90 degrees -> 16384
        assert_eq!(command.angle, Some((16384, 32768, 0)));
        assert_eq!(command.light_level, Some(0));
    }

    #[test]
    fn q3_rescales_to_signed_bytes() {
        let command = rerelease_bot_command(&make_source(), "q3", 16, 5000);
        assert_eq!(command.buttons, 1);
        assert_eq!(command.forward_move, 127.0);
        assert_eq!(command.right_move, Some(63));
        assert_eq!(command.up_move, 127.0); // jump forces full up
        assert_eq!(command.weapon, Some(0));
    }

    #[test]
    fn rerelease_up_move_buttons() {
        let mut source = make_source();
        source.buttons = 0;
        let command = rerelease_bot_command(&source, "q2-rerelease", 16, 5000);
        assert_eq!(command.buttons, 8);
        let mut downward = make_source();
        downward.buttons = 0;
        downward.upmove = -50.0;
        let command = rerelease_bot_command(&downward, "q2-rerelease", 16, 5000);
        assert_eq!(command.buttons, 16);
    }
}
