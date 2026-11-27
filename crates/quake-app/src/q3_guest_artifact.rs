// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest recipe validation and prepared-game handles.
//! Port of `src/app/bootstrap/simulation/q3/guest-artifact.ts`:
//! `assertQ3GuestRecipe`, the `Q3GameExecution` /
//! `Q3NativeGameExecution` execution filters, and the
//! `PreparedQ3Game` (`PreparedQ3Qvm` / `PreparedQ3NativeGame` over
//! `PreparedQ3GameBase`) handles.
//!
//! The QVM mount/declaration leg has no declaration-primary
//! counterpart in this slice and stays host-side: `prepareQ3Game`
//! needs `MountedContent::read`, `readQvmCompatibilityDeclaration`
//! and the `q3GuestWeapons` / `builtinQvmPrimaryProfile` /
//! `readQvmPrimaryProfile` resolution (the Rust declaration only
//! separates `has_primary`, so item-layout and primary-profile
//! derivation has no sibling yet). The artifact identity and
//! bytecode legs of that call (`q3_qvm_module_identity`,
//! `check_q3_qvm_artifact_bytecode`) are owned here against the
//! `quake_guest::qvm_artifacts` resolution. The native leg is unified
//! here: `prepareQ3Native`'s sync counterpart
//! `prepare_q3_native`) is bridged by `prepare_q3_native_image`,
//! and both legs converge on the `PreparedQ3Game` union through
//! `build_prepared_q3_game` (the TS `content.ts` dispatch). The
//! builders stay the sync assembly cores; live-module
//! construction stays on `quake_guest::qvm_module::QvmModule`.

use quake_contracts::content::ResourceProvenance;
use quake_contracts::mods::ModuleIdentity;
use quake_guest::q3_native_profile::Q3NativeProfile;
use quake_guest::qvm_artifacts::{Resolution, ResolutionKind};
use quake_guest::qvm_item_catalog::QvmItemLayout;
use quake_guest::qvm_primary_profile::QvmPrimaryProfile;
use quake_persistence::recipe::{
    ExecutableRecipe, ProviderReference, ResolvedExecutionModule, ResolvedResourceReference,
};

use crate::q3_guest_weapons::{base_q3_guest_weapons, Q3GuestQvmArtifact, Q3GuestWeapon};

fn same_owner(left: &ProviderReference, right: &ProviderReference) -> bool {
    left.provider == right.provider && left.content == right.content
}

/// `prepareQ3Game` artifact path: only `vm/qagame.qvm` (case-insensitive).
pub fn q3_qagame_artifact_path_valid(path: &str) -> bool {
    path.to_lowercase() == "vm/qagame.qvm"
}

/// `prepareQ3Game` QVM ABI version: modern profiles use 8, else 7.
pub fn q3_qvm_abi_version(profile: &str) -> i32 {
    if profile == "q3-modern" {
        8
    } else {
        7
    }
}

/// `prepareQ3NativeGame`: Quake Live table-interface modules are rejected.
pub fn q3_native_profile_supported(profile: &str) -> bool {
    profile != "quake-live-elf"
}

/// `assertQ3GuestRecipe`.
pub fn assert_q3_guest_recipe(
    recipe: &ExecutableRecipe,
    execution: &ResolvedExecutionModule,
) -> Result<(), String> {
    let owner = &recipe.map_entities;
    let (api, execution_owner, role) = match execution {
        ResolvedExecutionModule::TypeScript {
            owner, role, api, ..
        }
        | ResolvedExecutionModule::Artifact {
            owner, role, api, ..
        } => (api, owner, role),
        ResolvedExecutionModule::Native {
            owner, role, api, ..
        } => (api, owner, role),
    };

    let message = "Q3 bytecode requires one native Q3 server game, map-defined actors and supported source providers";
    if api != "q3-qagame"
        || role != "server-game"
        || !same_owner(execution_owner, owner)
        || recipe.execution.len() != 1
        || recipe.execution[0] != *execution
        || recipe.weapons.len() != 1
        || ![
            &recipe.engine_behavior,
            &recipe.combat,
            &recipe.inventory,
            &recipe.match_provider,
            &recipe.transition,
        ]
        .iter()
        .all(|reference| same_owner(reference, owner))
        || matches!(
            recipe.enemies,
            quake_persistence::recipe::EnemySelection::Players { .. }
        )
        || !recipe
            .timing
            .iter()
            .find(|(provider, _, _)| provider == &owner.provider)
            .is_some_and(|(_, clock, _)| clock.starts_with("Q3"))
    {
        return Err(message.to_string());
    }

    Ok(())
}

/// `Q3GameExecution` in `guest-artifact.ts` (`Extract` of the recipe
/// execution kinds `{ kind: "qvm", role: "server-game" }`): the Rust
/// recipe reader maps the `qvm` kind to `Artifact` and the `quakec`
/// kind to `Artifact` with a Q1 API, so the `q3-qagame` API plus
/// the `server-game` role filter is the exact equivalent.
pub fn is_q3_qvm_execution(execution: &ResolvedExecutionModule) -> bool {
    matches!(execution, ResolvedExecutionModule::Artifact { role, api, .. } if role == "server-game" && api == "q3-qagame")
}

/// `Q3NativeGameExecution` in `guest-artifact.ts` (`Extract` of the
/// resolved modules `{ kind: "native", role: "server-game" }`).
pub fn is_q3_native_execution(execution: &ResolvedExecutionModule) -> bool {
    matches!(execution, ResolvedExecutionModule::Native { role, api, .. } if role == "server-game" && api == "q3-qagame")
}

/// `prepareQ3Game` entry gate: the QVM execution must select
/// `vm/qagame.qvm`. The ABI-version leg (`api.version` against
/// `q3_qvm_abi_version`) has no version field on the Rust
/// `ResolvedExecutionModule` and stays with the declaration read
/// on the host.
pub fn validate_q3_qvm_execution(execution: &ResolvedExecutionModule) -> Result<(), String> {
    let message = "Selected Q3 server artifact must provide a supported qagame ABI";
    if !is_q3_qvm_execution(execution) {
        return Err(message.to_string());
    }
    let ResolvedExecutionModule::Artifact { artifact, .. } = execution else {
        return Err(message.to_string());
    };
    if !q3_qagame_artifact_path_valid(&artifact.requested_path) {
        return Err(message.to_string());
    }
    Ok(())
}

/// `prepareQ3Game` ABI-version leg: modern profiles use 8, else 7.
/// Exact TS message for a mismatch.
pub fn check_q3_qvm_abi_version(profile: &str, version: i32) -> Result<(), String> {
    if version != q3_qvm_abi_version(profile) {
        return Err("Selected QVM ABI differs from its saved or resolved recipe".to_string());
    }
    Ok(())
}

/// `prepareQ3Game` module identity (TS lines 70-75 in the
/// `resolveQvmArtifact` call): the execution owner provider, the
/// artifact path and digest, and the provenance mount
/// `<id>:<generation>` revision.
pub fn q3_qvm_module_identity(
    execution: &ResolvedExecutionModule,
) -> Result<ModuleIdentity, String> {
    let message = "Selected Q3 server artifact must provide a supported qagame ABI";
    let ResolvedExecutionModule::Artifact {
        owner, artifact, ..
    } = execution
    else {
        return Err(message.to_string());
    };
    let mount = match &artifact.provenance {
        ResourceProvenance::Archive { mount, .. } | ResourceProvenance::Loose { mount, .. } => {
            mount
        }
    };
    Ok(ModuleIdentity {
        id: owner.provider.clone(),
        artifact_path: artifact.requested_path.clone(),
        digest: artifact.digest.clone(),
        revision: format!("{}:{}", mount.id, mount.generation),
    })
}

/// `prepareQ3Game` bytecode leg (TS line 77): the resolved
/// artifact must be bytecode, not a TypeScript replacement.
/// Exact TS message for a mismatch.
pub fn check_q3_qvm_artifact_bytecode(resolution: &Resolution) -> Result<(), String> {
    if resolution.kind != ResolutionKind::Bytecode {
        return Err("Selected Q3 guest artifact did not resolve to bytecode".to_string());
    }
    Ok(())
}

/// Native Q3 prepared image (`PreparedQ3Native` in
/// `native-guest-source.ts`, minimal): the image bytes stay
/// host-side; this slice owns the module identity and profile gate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedQ3Native {
    pub profile: Q3NativeProfile,
    pub module: ModuleIdentity,
}

/// `PreparedQ3GameBase` in `guest-artifact.ts`: the module every
/// guest call and save is attributed to, the resolved resource,
/// the guest weapons, the optional declared item layout, the
/// primary profile, and the retail product when its bytes are
/// known.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedQ3GameBase {
    pub module: ModuleIdentity,
    pub resource: ResolvedResourceReference,
    pub weapons: Vec<Q3GuestWeapon>,
    pub items: Option<QvmItemLayout>,
    pub primary: QvmPrimaryProfile,
    pub product: Option<String>,
}

/// `PreparedQ3Qvm` in `guest-artifact.ts`: a qagame bytecode
/// artifact, run by the interpreter. The artifact data form is
/// reused from `crate::q3_guest_weapons` (already the
/// `QvmModuleOptions["artifact"]` bytecode form); the live
/// `QvmModule` instance stays host-side.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedQ3Qvm {
    pub base: PreparedQ3GameBase,
    pub execution: ResolvedExecutionModule,
    pub artifact: Q3GuestQvmArtifact,
}

impl PreparedQ3Qvm {
    pub fn base(&self) -> &PreparedQ3GameBase {
        &self.base
    }
}

/// `PreparedQ3NativeGame` in `guest-artifact.ts`: a native qagame
/// (Windows PE or Linux ELF), run as a guest process the way id's
/// engine does with `vm_game` 0.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedQ3NativeGame {
    pub base: PreparedQ3GameBase,
    pub execution: ResolvedExecutionModule,
    pub image: PreparedQ3Native,
}

impl PreparedQ3NativeGame {
    pub fn base(&self) -> &PreparedQ3GameBase {
        &self.base
    }
}

/// `PreparedQ3Game` in `guest-artifact.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum PreparedQ3Game {
    Qvm(PreparedQ3Qvm),
    Native(PreparedQ3NativeGame),
}

impl PreparedQ3Game {
    pub fn base(&self) -> &PreparedQ3GameBase {
        match self {
            PreparedQ3Game::Qvm(prepared) => prepared.base(),
            PreparedQ3Game::Native(prepared) => prepared.base(),
        }
    }
}

/// Empty primary profile for native games (`primary` in
/// `prepareQ3NativeGame`: a native qagame is a black box to the
/// original-source bindings, so the shared providers own weapons,
/// items and combat around it).
pub fn native_q3_primary_profile() -> QvmPrimaryProfile {
    QvmPrimaryProfile {
        has_declaration: false,
        input: None,
        weapons: None,
        has_inventory: false,
        pickups: None,
        combat: None,
    }
}

/// Sync part of `prepareQ3Game`: validates the execution and
/// assembles the prepared handle. The host remainder (mount read,
/// compatibility declaration, `resolveQvmArtifact`, weapons and
/// primary-profile resolution) supplies `artifact`, `weapons`,
/// `items` and `primary`. `module` comes from the artifact, the
/// resource from the execution, and the product from the artifact
/// (`artifact.known?.product` in the TS).
pub fn build_prepared_q3_qvm(
    execution: ResolvedExecutionModule,
    artifact: Q3GuestQvmArtifact,
    weapons: Vec<Q3GuestWeapon>,
    items: Option<QvmItemLayout>,
    primary: QvmPrimaryProfile,
) -> Result<PreparedQ3Qvm, String> {
    validate_q3_qvm_execution(&execution)?;
    let ResolvedExecutionModule::Artifact {
        artifact: resource, ..
    } = &execution
    else {
        return Err("Selected Q3 server artifact must provide a supported qagame ABI".to_string());
    };
    Ok(PreparedQ3Qvm {
        base: PreparedQ3GameBase {
            module: artifact.module.clone(),
            resource: resource.clone(),
            weapons,
            items,
            primary,
            product: artifact.product.clone(),
        },
        execution,
        artifact,
    })
}

/// Sync counterpart of `prepareQ3Native` (`native-guest-source.ts`):
/// the async mount read stays host-side, so the caller passes the
/// image bytes; admission, profile classification, and module
/// identity come from the sibling guest preparation
/// (`quake_guest::q3_native_profile::prepare_q3_native`, which
/// also enforces the Windows/ELF profile pairing and the API
/// version). The resulting `{ profile, module }` feeds
/// [`build_prepared_q3_native_game`]; the bytes themselves stay
/// host-side for the guest process.
pub fn prepare_q3_native_image(
    execution: &ResolvedExecutionModule,
    bytes: Vec<u8>,
    api_version: i64,
) -> Result<PreparedQ3Native, String> {
    let prepared =
        quake_guest::q3_native_profile::prepare_q3_native(execution, bytes, api_version)?;
    Ok(PreparedQ3Native {
        profile: prepared.profile,
        module: prepared.module,
    })
}

/// Sync part of `prepareQ3NativeGame`: validates the execution
/// and the image profile, then assembles the prepared handle with
/// the base weapons, no item layout, no product, and the empty
/// primary profile. Quake Live table-interface modules are
/// rejected with the exact TS message.
pub fn build_prepared_q3_native_game(
    execution: ResolvedExecutionModule,
    image: PreparedQ3Native,
) -> Result<PreparedQ3NativeGame, String> {
    if image.profile == Q3NativeProfile::QuakeLiveElf {
        return Err(
            "Quake Live table-interface modules are not served by the server game: their 64-bit entity and client records are not located through G_LOCATE_GAME_DATA, and no Quake Live binary exists here to verify the layouts"
                .to_string(),
        );
    }
    if !is_q3_native_execution(&execution) {
        return Err("Selected Q3 server artifact must provide a supported qagame ABI".to_string());
    }
    let ResolvedExecutionModule::Native {
        artifact: resource, ..
    } = &execution
    else {
        return Err("Selected Q3 server artifact must provide a supported qagame ABI".to_string());
    };
    Ok(PreparedQ3NativeGame {
        base: PreparedQ3GameBase {
            module: image.module.clone(),
            resource: resource.clone(),
            weapons: base_q3_guest_weapons(),
            items: None,
            primary: native_q3_primary_profile(),
            product: None,
        },
        execution,
        image,
    })
}

/// Unified `prepareQ3Game` / `prepareQ3NativeGame` inputs: the
/// execution plus the per-leg payload the host assembled (the
/// async mount and declaration reads stay host-side). Mirrors the
/// TS `content.ts` dispatch, where one prepared game is either
/// the QVM (`q3Execution`) or the native (`q3NativeExecution`)
/// result.
pub enum Q3GameInputs {
    Qvm {
        execution: ResolvedExecutionModule,
        artifact: Q3GuestQvmArtifact,
        weapons: Vec<Q3GuestWeapon>,
        items: Option<QvmItemLayout>,
        primary: QvmPrimaryProfile,
    },
    Native {
        execution: ResolvedExecutionModule,
        image: PreparedQ3Native,
    },
}

/// Unified sync entry for the two shapes: validates through the
/// per-leg builder and returns the `PreparedQ3Game` union. The
/// QVM leg assembles from the host-resolved artifact, weapons,
/// item layout, and primary profile; the native leg assembles
/// base weapons and the empty primary profile around the
/// prepared image.
pub fn build_prepared_q3_game(inputs: Q3GameInputs) -> Result<PreparedQ3Game, String> {
    match inputs {
        Q3GameInputs::Qvm {
            execution,
            artifact,
            weapons,
            items,
            primary,
        } => build_prepared_q3_qvm(execution, artifact, weapons, items, primary)
            .map(PreparedQ3Game::Qvm),
        Q3GameInputs::Native { execution, image } => {
            build_prepared_q3_native_game(execution, image).map(PreparedQ3Game::Native)
        }
    }
}
