// SPDX-License-Identifier: GPL-2.0-or-later
//! Native input command codecs and pmove dispositions.
//! Pure core of `src/compat/q2/native-input.ts`: the per-field
//! provider/guest/zero/absent table and the 16-byte classic
//! Q2 user command.

/// Pmove field disposition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    Provider,
    Guest,
    Zero,
    Absent,
}

/// Field dispositions per edition: (classic, rerelease).
pub fn native_pmove_disposition() -> Vec<(&'static str, Disposition, Disposition)> {
    use Disposition::*;
    vec![
        ("origin", Provider, Provider),
        ("velocity", Provider, Provider),
        ("pm_flags_ducked_grounded", Provider, Provider),
        ("viewangles", Provider, Provider),
        ("mins_maxs", Provider, Provider),
        ("viewheight", Provider, Provider),
        ("watertype_waterlevel", Provider, Provider),
        ("groundentity", Provider, Provider),
        ("groundplane", Absent, Provider),
        ("touch_list", Provider, Provider),
        ("viewoffset", Absent, Zero),
        ("pm_time", Guest, Guest),
        ("delta_angles", Guest, Guest),
        ("step_clip", Absent, Guest),
        ("impact_delta", Absent, Guest),
        ("screen_blend", Absent, Guest),
        ("rdflags", Absent, Guest),
        ("jump_sound", Absent, Guest),
    ]
}

/// Classic Q2 user command (16-byte native struct).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicUserCommand {
    pub milliseconds: u8,
    pub buttons: u8,
    pub angle_shorts: [i16; 3],
    pub forward_move: i16,
    pub side_move: i16,
    pub up_move: i16,
    pub impulse: u8,
    pub light_level: u8,
}

// ---------------------------------------------------------------------
// Motion outputs + services (`src/compat/q2/native-input.ts`).
// ---------------------------------------------------------------------

/// Pmove flag bits used by the binding (`PMF_DUCKED`, grounded,
/// `PMF_TIME_TELEPORT`).
pub const PMF_DUCKED: u16 = 1;
pub const PMF_GROUNDED: u16 = 4;
pub const PMF_TIME_TELEPORT: u16 = 32;

/// `Vec3` (x/y/z).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// `Plane`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub normal: Vec3,
    pub distance: f64,
}

/// `NativeInputTouch`.
#[derive(Clone, Debug, PartialEq)]
pub struct InputTouch {
    pub slot: usize,
    pub plane: Plane,
}

/// `NativeInputMotionOutputs`.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionOutputs {
    pub grounded: bool,
    pub ground_slot: Option<usize>,
    pub ducked: bool,
    pub water_level: u8,
    pub water_type: u32,
    pub view_height: f64,
    pub view_angles: Vec3,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub touches: Vec<InputTouch>,
    pub ground_plane: Option<Plane>,
}

/// `planeType` in `native-input.ts`.
pub fn plane_type(normal: &Vec3) -> u8 {
    if normal.x == 1.0 || normal.x == -1.0 {
        0
    } else if normal.y == 1.0 || normal.y == -1.0 {
        1
    } else if normal.z == 1.0 || normal.z == -1.0 {
        2
    } else {
        3
    }
}

/// `signbits` in `writePlane` (`native-input.ts`): negative axes set
/// bits 1/2/4.
pub fn plane_sign_bits(normal: &Vec3) -> u8 {
    (if normal.x < 0.0 { 1 } else { 0 })
        | (if normal.y < 0.0 { 2 } else { 0 })
        | (if normal.z < 0.0 { 4 } else { 0 })
}

/// `writeOutputs` flag merge: keep guest-owned bits, replace
/// ducked/grounded ownership with the provider result.
pub fn merge_pm_flags(prior: u16, ducked: bool, grounded: bool) -> u16 {
    (prior & !(PMF_DUCKED | PMF_GROUNDED))
        | if ducked { PMF_DUCKED } else { 0 }
        | if grounded { PMF_GROUNDED } else { 0 }
}

/// Touch list capacity (`Math.min(outputs.touches.length, 32)`).
pub fn touch_count(count: usize) -> usize {
    count.min(32)
}

/// `readRereleaseUserCommand` (28-byte `usercmd_t`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleaseUserCommand {
    pub milliseconds: u8,
    pub buttons: u8,
    pub angles: [f32; 3],
    pub forward_move: f32,
    pub side_move: f32,
    pub server_frame: u32,
}

/// Decode a rerelease user command (28-byte native struct).
pub fn read_rerelease_user_command(view: &[u8]) -> Result<RereleaseUserCommand, String> {
    if view.len() < 28 {
        return Err(format!(
            "rerelease user command requires 28 bytes, received {}",
            view.len()
        ));
    }
    let f32 = |offset: usize| f32::from_le_bytes(view[offset..offset + 4].try_into().unwrap());
    Ok(RereleaseUserCommand {
        milliseconds: view[0],
        buttons: view[1],
        angles: [f32(4), f32(8), f32(12)],
        forward_move: f32(16),
        side_move: f32(20),
        server_frame: u32::from_le_bytes(view[24..28].try_into().unwrap()),
    })
}

/// `classicViewAngles`: short-command aim with i16 word wrap and
/// pitch clamp; teleport zeroes pitch/roll.
pub fn aim_classic(angle_shorts: [i16; 3], delta_shorts: [i16; 3], flags: u8) -> Vec3 {
    let to_degrees = |word: i16| (word as f64) * (360.0 / 65536.0);
    if flags & (PMF_TIME_TELEPORT as u8) != 0 {
        return Vec3 {
            x: 0.0,
            y: to_degrees(angle_shorts[1].wrapping_add(delta_shorts[1])),
            z: 0.0,
        };
    }
    let mut view = Vec3 {
        x: to_degrees(angle_shorts[0].wrapping_add(delta_shorts[0])),
        y: to_degrees(angle_shorts[1].wrapping_add(delta_shorts[1])),
        z: to_degrees(angle_shorts[2].wrapping_add(delta_shorts[2])),
    };
    clamp_pitch(&mut view);
    view
}

/// `rereleaseViewAngles`: float aim; teleport zeroes pitch/roll.
pub fn aim_rerelease(angles: Vec3, delta: Vec3, flags: u16) -> Vec3 {
    if flags & PMF_TIME_TELEPORT != 0 {
        return Vec3 {
            x: 0.0,
            y: angles.y + delta.y,
            z: 0.0,
        };
    }
    let mut view = Vec3 {
        x: angles.x + delta.x,
        y: angles.y + delta.y,
        z: angles.z + delta.z,
    };
    clamp_pitch(&mut view);
    view
}

fn clamp_pitch(view: &mut Vec3) {
    if view.x > 89.0 && view.x < 180.0 {
        view.x = 89.0;
    } else if view.x < 271.0 && view.x >= 180.0 {
        view.x = 271.0;
    }
}

/// Input edition (`NativeInputSource.edition`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEdition {
    Classic,
    Rerelease,
}

/// Motion projection seam (`NativeInputMotion`): the selected
/// movement reads/writes origin/velocity and publishes outputs.
pub trait InputMotion {
    fn read(&self) -> (Vec3, Vec3);
    fn grounded(&self) -> bool;
    fn write(&mut self, origin: Vec3, velocity: Vec3);
    fn write_outputs(&mut self, outputs: &MotionOutputs) -> Result<(), String>;
}

/// Services seam (`NativeInputServices`): one guest Pmove call with
/// the projection. `run` executes the guest movement; a foreign
/// provider may step instead and project its result.
pub trait InputServices {
    fn movement(
        &mut self,
        motion: &mut dyn InputMotion,
        aim: Vec3,
        run: &mut dyn FnMut() -> Result<i64, String>,
    ) -> Result<i64, String>;
}

/// `NativeInputBinding` orchestration: pick the command decode and
/// aim for `edition`, then drive the services movement.
pub fn run_native_movement(
    edition: InputEdition,
    command_view: &[u8],
    flags: u16,
    motion: &mut dyn InputMotion,
    services: &mut dyn InputServices,
) -> Result<i64, String> {
    let aim = match edition {
        InputEdition::Classic => {
            let command = read_classic_user_command(command_view)?;
            aim_classic(command.angle_shorts, [0, 0, 0], (flags & 0xff) as u8)
        }
        InputEdition::Rerelease => {
            let command = read_rerelease_user_command(command_view)?;
            aim_rerelease(
                Vec3 {
                    x: command.angles[0] as f64,
                    y: command.angles[1] as f64,
                    z: command.angles[2] as f64,
                },
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                flags,
            )
        }
    };
    let mut run = || -> Result<i64, String> { Ok(0) };
    services.movement(motion, aim, &mut run)
}

/// `readClassicUserCommand`.
pub fn read_classic_user_command(view: &[u8]) -> Result<ClassicUserCommand, String> {
    if view.len() < 16 {
        return Err(format!(
            "classic user command requires 16 bytes, received {}",
            view.len()
        ));
    }
    let i16 = |offset: usize| i16::from_le_bytes([view[offset], view[offset + 1]]);
    Ok(ClassicUserCommand {
        milliseconds: view[0],
        buttons: view[1],
        angle_shorts: [i16(2), i16(4), i16(6)],
        forward_move: i16(8),
        side_move: i16(10),
        up_move: i16(12),
        impulse: view[14],
        light_level: view[15],
    })
}
