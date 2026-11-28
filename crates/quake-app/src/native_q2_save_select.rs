// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Q2 save selection (app facade).
//! Delegates to `persistence::simulation_save::native_q2_save_kind`; this
//! module adapts app-level provider lists into the boolean schema flags.

use quake_persistence::save_image::ProviderCheckpoint;
use quake_persistence::simulation_save::NativeSaveExecution;

/// Native Q2 save selection for a set of providers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeQ2Save {
    None,
    Original,
    Rerelease,
}

/// `nativeQ2OriginalSave` / `nativeQ2RereleaseSave` gating over the
/// provider list.
pub fn select_native_q2_save(
    execution: &NativeSaveExecution,
    providers: &[ProviderCheckpoint],
) -> Result<NativeQ2Save, String> {
    let has = |schema: &str| providers.iter().any(|record| record.schema == schema);
    match quake_persistence::simulation_save::native_q2_save_kind(
        execution,
        has("q2:classic-native-original"),
        has("q2:rerelease-native-original"),
    )? {
        quake_persistence::simulation_save::NativeQ2SaveKind::Classic => Ok(NativeQ2Save::Original),
        quake_persistence::simulation_save::NativeQ2SaveKind::Rerelease => {
            Ok(NativeQ2Save::Rerelease)
        }
        quake_persistence::simulation_save::NativeQ2SaveKind::None => Ok(NativeQ2Save::None),
    }
}
