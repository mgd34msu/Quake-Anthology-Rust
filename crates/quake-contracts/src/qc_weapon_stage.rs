// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC weapon stage declarations.
//! Port of `src/contracts/qc-weapon-stage.ts`.

use crate::mod_callbacks::{ModSourceCall, QcStatement};

/// `QcWeaponStageDeclaration` in `src/contracts/qc-weapon-stage.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QcWeaponStageDeclaration {
    pub dispatcher: String,
    pub continuations: Vec<String>,
    pub repeats: Vec<QcWeaponRepeat>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QcWeaponRepeat {
    pub function: String,
    pub entry: u32,
    pub exit: u32,
    pub result_word: u32,
    pub result_value: u8,
    pub statements: Vec<QcStatement>,
}

/// `QcPrimaryWeaponStageDeclaration` in `src/contracts/qc-weapon-stage.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QcPrimaryWeaponStageDeclaration {
    pub stage: QcWeaponStageDeclaration,
    pub client_spawn: QcPrimarySpawn,
    pub client_select_spawn: QcPrimarySpawn,
    pub objectives: QcPrimaryObjectives,
}

#[derive(Clone, Debug, PartialEq)]
pub enum QcPrimarySpawn {
    Name(String),
    Call(ModSourceCall),
}

#[derive(Clone, Debug, PartialEq)]
pub enum QcPrimaryObjectives {
    None,
    Function(String),
    Call(ModSourceCall),
}
