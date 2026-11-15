// SPDX-License-Identifier: GPL-2.0-or-later
//! Grapple runtime checkpoint.
//! Port of `readGrappleRuntimeCheckpoint` from
//! `src/app/bootstrap/simulation/grapple-checkpoint.ts`.

use crate::execution::{read_guest, GuestCheckpoint};
use crate::q1_foundation::{read_q1_foundation_checkpoint, read_saved_actor};
use crate::q2_foundation::read_q2_foundation_checkpoint;
use crate::save_image::SavedActorId;
use crate::save_profiles::read_random;
use crate::save_value::{vector, SaveFormatError, SaveReader};
use crate::weapon_slot_checkpoints::{read_grapple_weapon_state, GrappleWeaponState};

/// Grapple control entry.
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleControl {
    pub actor: SavedActorId,
    pub held: bool,
    pub jump: bool,
    pub teleport_bit: Option<i64>,
    pub pressed: bool,
    pub released: bool,
    pub previous_velocity: (f64, f64, f64),
    pub prediction_suppressed: bool,
}

/// Weapon animation entry.
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleWeaponAnimation {
    pub actor: SavedActorId,
    pub state: GrappleWeaponState,
    pub next_frame_at: f64,
    pub kick_origin: (f64, f64, f64),
    pub kick_pitch: f64,
}

/// Q2 grapple state (CTF).
#[derive(Clone, Debug, PartialEq)]
pub struct CtfGrappleState {
    pub grapple: Option<SavedActorId>,
    pub grapple_state: String,
    pub grapple_release_time: f64,
    pub grapple_no_knockback: Option<bool>,
}

/// Q2 LMCTF hook state.
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfHookState {
    pub hook: Option<SavedActorId>,
    pub hook_state: i64,
    pub hook_length: f64,
    pub hook_held: bool,
}

/// Grapple source.
#[derive(Clone, Debug)]
pub enum GrappleSource {
    Q1Threewave { entities: crate::q1_foundation::Q1FoundationCheckpoint },
    Q2Ctf {
        entities: crate::q2_foundation::Q2FoundationCheckpoint,
        states: Vec<(SavedActorId, CtfGrappleState)>,
    },
    Q2Lmctf {
        entities: crate::q2_foundation::Q2FoundationCheckpoint,
        states: Vec<(SavedActorId, LmctfHookState)>,
    },
    Q3Qvm { component: QvmGrappleSourceCheckpoint, holstered: Vec<SavedActorId> },
}

/// QVM grapple source continuation.
#[derive(Clone, Debug)]
pub struct QvmGrappleSourceCheckpoint {
    pub version: i64,
    pub module: Option<GuestCheckpoint>,
    pub profile: String,
    pub owners: Vec<SavedActorId>,
    pub bindings: Vec<(SavedActorId, i64, bool, (f64, f64, f64))>,
    pub tethers: Vec<(SavedActorId, SavedActorId)>,
}

/// `GrappleRuntimeCheckpoint`.
#[derive(Clone, Debug)]
pub struct GrappleRuntimeCheckpoint {
    pub version: i64,
    pub random: String,
    pub weapon_animations: Vec<GrappleWeaponAnimation>,
    pub controls: Vec<GrappleControl>,
    pub source: GrappleSource,
}

/// `readQvmGrappleSourceCheckpoint` in `src/app/bootstrap/simulation/qvm-grapple-source.ts`.
pub fn read_qvm_grapple_source_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<QvmGrappleSourceCheckpoint, SaveFormatError> {
    let grapple = reader.field("grapple")?;
    let module_reader = grapple.field("module")?;
    let module = read_guest(&module_reader)?;
    let (module, profile) = match module {
        GuestCheckpoint::Qvm { .. } => {
            let profile = grapple.field("profile")?.string()?;
            (Some(module), profile)
        }
        _ => {
            return SaveReader::with_path(&serde_json::Value::Null, "module")
                .fail("Expected QVM grapple continuation");
        }
    };
    Ok(QvmGrappleSourceCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        module,
        profile,
        owners: grapple.field("owners")?.list(|entry| read_saved_actor(&entry))?,
        bindings: reader.field("bindings")?.list(|entry| {
            Ok((
                read_saved_actor(&entry.field("actor")?)?,
                entry.field("pointer")?.integer(1)?,
                entry.field("client")?.boolean()?,
                vector(&entry.field("origin")?)?,
            ))
        })?,
        tethers: reader.field("tethers")?.list(|entry| {
            Ok((read_saved_actor(&entry.field("owner")?)?, read_saved_actor(&entry.field("actor")?)?))
        })?,
    })
}

/// `readGrappleRuntimeCheckpoint`.
pub fn read_grapple_runtime_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<GrappleRuntimeCheckpoint, SaveFormatError> {
    let random_reader = reader.field("random")?;
    let random = read_random(&random_reader)?;
    let random_kind = random_reader.field("kind")?.string()?;
    let _ = random;
    if random_kind != "glibc-random" && random_kind != "q2-rerelease-mt19937" {
        return random_reader.fail("Unsupported grapple random stream");
    }
    let weapon_animations = reader.field("weaponAnimations")?.list(|entry| {
        Ok(GrappleWeaponAnimation {
            actor: read_saved_actor(&entry.field("actor")?)?,
            state: read_grapple_weapon_state(&entry.field("state")?)?,
            next_frame_at: entry.field("nextFrameAt")?.finite()?,
            kick_origin: vector(&entry.field("kickOrigin")?)?,
            kick_pitch: entry.field("kickPitch")?.finite()?,
        })
    })?;
    let controls = reader.field("controls")?.list(|entry| {
        Ok(GrappleControl {
            actor: read_saved_actor(&entry.field("actor")?)?,
            held: entry.field("held")?.boolean()?,
            jump: entry.field("jump")?.boolean()?,
            teleport_bit: entry.field("teleportBit")?.nullable(|value| value.choice_i64(&[0, 4]))?,
            pressed: entry.field("pressed")?.boolean()?,
            released: entry.field("released")?.boolean()?,
            previous_velocity: vector(&entry.field("previousVelocity")?)?,
            prediction_suppressed: entry.field("predictionSuppressed")?.boolean()?,
        })
    })?;
    let source = reader.field("source")?;
    let kind = source.field("kind")?.choice(&["q1-threewave", "q2-ctf", "q2-lmctf", "q3-qvm"])?;
    let source = match kind.as_str() {
        "q3-qvm" => GrappleSource::Q3Qvm {
            component: read_qvm_grapple_source_checkpoint(&source.field("component")?)?,
            holstered: source.field("holstered")?.list(|entry| read_saved_actor(&entry))?,
        },
        "q1-threewave" => GrappleSource::Q1Threewave {
            entities: read_q1_foundation_checkpoint(&source.field("entities")?)?,
        },
        "q2-ctf" => GrappleSource::Q2Ctf {
            entities: read_q2_foundation_checkpoint(&source.field("entities")?)?,
            states: source.field("states")?.list(|entry| {
                let state = entry.field("state")?;
                Ok((
                    read_saved_actor(&entry.field("actor")?)?,
                    CtfGrappleState {
                        grapple: state.field("grapple")?.nullable(|value| read_saved_actor(&value))?,
                        grapple_state: state.field("grappleState")?.choice(&["fly", "pull", "hang"])?,
                        grapple_release_time: state.field("grappleReleaseTime")?.finite()?,
                        grapple_no_knockback: match state.field("grappleNoKnockback")?.raw() {
                            None => None,
                            Some(_) => state.field("grappleNoKnockback")?.nullable(|value| value.boolean())?,
                        },
                    },
                ))
            })?,
        },
        _ => GrappleSource::Q2Lmctf {
            entities: read_q2_foundation_checkpoint(&source.field("entities")?)?,
            states: source.field("states")?.list(|entry| {
                let state = entry.field("state")?;
                Ok((
                    read_saved_actor(&entry.field("actor")?)?,
                    LmctfHookState {
                        hook: state.field("hook")?.nullable(|value| read_saved_actor(&value))?,
                        hook_state: state.field("hookState")?.choice_i64(&[0, 1, 2])?,
                        hook_length: state.field("hookLength")?.finite()?,
                        hook_held: state.field("hookHeld")?.boolean()?,
                    },
                ))
            })?,
        },
    };
    Ok(GrappleRuntimeCheckpoint {
        version: reader.field("version")?.literal_i64(2)?,
        random: random_kind,
        weapon_animations,
        controls,
        source,
    })
}

#[cfg(test)]
mod grapple_checkpoint_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_unknown_kind() {
        let value = json!({
            "version": 1,
            "random": {"kind": "glibc-random", "seed": 1, "state": 1},
            "weaponAnimations": [],
            "controls": [],
            "source": {"kind": "q3-qvm", "component": {
                "version": 1,
                "grapple": {"version": 1, "profile": "p", "module": {"kind": "typescript", "module": {"id": "q3:game", "artifactPath": "p.pk3", "digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "revision": "1"}, "random": [], "callbacks": []}, "owners": []},
                "bindings": [],
                "tethers": []
            }, "holstered": []}
        });
        assert!(read_grapple_runtime_checkpoint(&SaveReader::new(&value)).is_err());
    }
}
