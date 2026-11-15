// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 equipment command presentation.
//! Port of `src/app/bootstrap/q3-client/equipment.ts`
//! (`q3EquipmentCommand`).

use crate::q3_message::WireUserCommand;

/// Equipment presentation: the predicted held weapon while the selected
/// arsenal owns attack input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3EquipmentPresentation {
    pub primary_weapon: i32,
}

/// Keep the original predicted held weapon while the selected arsenal owns
/// attack input.
pub fn q3_equipment_command(
    command: WireUserCommand,
    equipment: Option<Q3EquipmentPresentation>,
) -> WireUserCommand {
    match equipment {
        None => command,
        Some(equipment) => WireUserCommand {
            weapon: equipment.primary_weapon,
            buttons: command.buttons & !1,
            ..command
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command() -> WireUserCommand {
        WireUserCommand {
            server_time: 100,
            angles: [1, 2, 3],
            forwardmove: 4,
            rightmove: 5,
            upmove: 6,
            buttons: 7,
            weapon: 8,
        }
    }

    #[test]
    fn null_equipment_passes_through() {
        assert_eq!(q3_equipment_command(command(), None), command());
    }

    #[test]
    fn equipment_sets_weapon_and_clears_attack() {
        let result = q3_equipment_command(
            command(),
            Some(Q3EquipmentPresentation { primary_weapon: 9 }),
        );
        assert_eq!(result.weapon, 9);
        // 7 & !1 == 6: attack bit cleared, other bits kept.
        assert_eq!(result.buttons, 6);
        assert_eq!(result.server_time, 100);
        assert_eq!(result.angles, [1, 2, 3]);
        assert_eq!(result.forwardmove, 4);
    }
}
