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
