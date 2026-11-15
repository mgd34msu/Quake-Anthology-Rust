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

/// `readClassicUserCommand`.
pub fn read_classic_user_command(view: &[u8]) -> Result<ClassicUserCommand, String> {
    if view.len() < 16 {
        return Err(format!("classic user command requires 16 bytes, received {}", view.len()));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disposition_table_covers_all_fields() {
        let table = native_pmove_disposition();
        assert_eq!(table.len(), 18);
        // classic lacks groundplane/viewoffset; rerelease zeroes viewoffset
        let groundplane = table.iter().find(|(name, _, _)| *name == "groundplane").unwrap();
        assert_eq!((groundplane.1, groundplane.2), (Disposition::Absent, Disposition::Provider));
        let viewoffset = table.iter().find(|(name, _, _)| *name == "viewoffset").unwrap();
        assert_eq!((viewoffset.1, viewoffset.2), (Disposition::Absent, Disposition::Zero));
        let pm_time = table.iter().find(|(name, _, _)| *name == "pm_time").unwrap();
        assert_eq!((pm_time.1, pm_time.2), (Disposition::Guest, Disposition::Guest));
    }

    #[test]
    fn classic_command_decodes() {
        let mut view = vec![0u8; 16];
        view[0] = 100; // milliseconds
        view[1] = 3; // buttons
        view[2..4].copy_from_slice(&(-1000i16).to_le_bytes());
        view[4..6].copy_from_slice(&2000i16.to_le_bytes());
        view[6..8].copy_from_slice(&3000i16.to_le_bytes());
        view[8..10].copy_from_slice(&127i16.to_le_bytes());
        view[10..12].copy_from_slice(&(-127i16).to_le_bytes());
        view[12..14].copy_from_slice(&0i16.to_le_bytes());
        view[14] = 5; // impulse
        view[15] = 255; // light level
        let command = read_classic_user_command(&view).unwrap();
        assert_eq!(command.milliseconds, 100);
        assert_eq!(command.buttons, 3);
        assert_eq!(command.angle_shorts, [-1000, 2000, 3000]);
        assert_eq!(command.forward_move, 127);
        assert_eq!(command.side_move, -127);
        assert_eq!(command.impulse, 5);
        assert_eq!(command.light_level, 255);
    }

    #[test]
    fn short_command_rejected() {
        assert!(read_classic_user_command(&vec![0u8; 15]).is_err());
    }
}
