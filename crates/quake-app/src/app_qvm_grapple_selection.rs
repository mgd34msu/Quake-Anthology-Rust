// NEEDS-LIB-REGISTRATION: pub mod app_qvm_grapple_selection; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM grapple selection from installed executables.
//!
//! Port of `src/app/bootstrap/qvm-grapple-selection.ts`
//! (`PreparedQvmGrapple`, `QvmGrappleSelection`,
//! `applicationQvmGrappleSelection`, `prepareApplicationQvmGrapple`).
//! Only exact installed executables with grounded callback
//! declarations become choices: `vm/qagame.qvm` must carry one of the
//! pinned LRCTF / Threewave grapple digests, resolve as bytecode, and
//! admit a Q3 grapple profile. [`QvmGrappleSelection`] carries the
//! profile (the contracts [`GrappleSelection`] has no profile slot),
//! [`PreparedQvmGrapple`] bundles the resolved artifact with the
//! opened mounts, and the catalog / mount opener are host seams
//! behind [`QvmGrappleCatalog`] / [`QvmGrappleMountOpener`] with a
//! [`SyncInstalledCatalog`] implementation over
//! `mounts_for` / `product`.
//!
//! Adaptations: TS promises resolve inline (synchronous results),
//! the `using opened = await openPlan(...)` disposal becomes an owned
//! [`MountedContent`] returned inside [`PreparedQvmGrapple`],
//! `resolveQvmArtifact` splits into
//! `resolve_qvm_artifact` (identity/role guards) plus
//! `parse_qvm` (image decode), and
//! `qvmGrappleProfileDeclaration` deep-equality becomes
//! [`qvm_grapple_profile_declaration`] [`PartialEq`].
//!
//! [`QvmGrappleHost`] is the concrete host behind the seams: it
//! implements [`QvmGrappleMountOpener`] from on-disk archives and
//! backs the `forContent` closure
//! [`prepare_application_qvm_grapple`] takes.

use quake_content::archive_open::open_archive_file;
use quake_content::catalog_index::SyncInstalledCatalog;
use quake_content::mount_gate::{
    Mount, MountKind, MountOptions, MountPlan, MountedContent, OpenedResource, SourceInput,
};
use quake_contracts::content::{create_mount_plan_id, GrappleSelection, ProviderReference};
use quake_contracts::mods::ModuleIdentity;
use quake_guest::qvm_artifacts::{resolve_qvm_artifact, Resolution, ResolutionKind};
use quake_guest::qvm_grapple_profile::{
    q3_grapple_profile, GrappleArtifact, QvmGrappleProfile, LRCTF_GRAPPLE_DIGEST,
    THREEWAVE_GRAPPLE_DIGEST,
};
use quake_guest::qvm_image::{parse_qvm, QvmImage};
use quake_guest::qvm_user_command::QvmAbiProfile;

/// QVM role for the grapple server executable.
pub const QAGAME_ROLE: &str = "qagame";
/// Mechanic carried by every [`QvmGrappleSelection`] (`mechanic: "q3-qvm"`).
pub const QVM_GRAPPLE_MECHANIC: &str = "q3-qvm";
/// Edition carried by every [`QvmGrappleSelection`] (`edition: "classic"`).
pub const QVM_GRAPPLE_EDITION: &str = "classic";
/// Binding carried by every [`QvmGrappleSelection`] (`binding: "offhand"`).
pub const QVM_GRAPPLE_BINDING: &str = "offhand";
/// Mount-plan namespace for grapple selection.
pub const GRAPPLE_MOUNT_PLAN_NAMESPACE: &str = "qvm-grapple";
/// Resource opened for grapple selection.
pub const QAGAME_RESOURCE_PATH: &str = "vm/qagame.qvm";
/// Error raised when a prepared grapple no longer matches its source.
pub const GRAPPLE_SOURCE_MISMATCH: &str =
    "Selected grapple differs from its installed source executable or declaration";

/// `QvmGrappleSelection`: the `q3-qvm` extraction of
/// `GrappleSelection` plus its grounded profile. `module` is the
/// artifact identity the profile was admitted against; the TS
/// declaration derives `artifactDigest` / `artifactPath` from it.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGrappleSelection {
    pub source: ProviderReference,
    pub binding: String,
    pub mechanic: String,
    pub edition: String,
    pub module: ModuleIdentity,
    pub profile: QvmGrappleProfile,
}

impl QvmGrappleSelection {
    /// Build the enabled classic/offhand `q3-qvm` selection TS
    /// constructs in `fromMounts`.
    pub fn enabled(
        source: ProviderReference,
        module: ModuleIdentity,
        profile: QvmGrappleProfile,
    ) -> Self {
        Self {
            source,
            binding: QVM_GRAPPLE_BINDING.to_string(),
            mechanic: QVM_GRAPPLE_MECHANIC.to_string(),
            edition: QVM_GRAPPLE_EDITION.to_string(),
            module,
            profile,
        }
    }

    /// The profile declaration compared by `prepareApplicationQvmGrapple`.
    pub fn declaration(&self) -> QvmGrappleProfileDeclaration {
        qvm_grapple_profile_declaration(
            &self.profile,
            &self.module.digest,
            &self.module.artifact_path,
        )
    }

    /// The base contracts [`GrappleSelection`]: profile-free by design.
    pub fn as_grapple_selection(&self) -> GrappleSelection {
        GrappleSelection::Enabled {
            source: self.source.clone(),
            binding: self.binding.clone(),
            mechanic: self.mechanic.clone(),
            edition: self.edition.clone(),
        }
    }
}

/// `qvmGrappleProfileDeclaration` in
/// `src/compat/qvm/grapple-profile.ts`:
/// `{ ...profile, version: 1, artifactDigest, artifactPath }`.
/// The Rust profile carries no module of its own, so the digest and
/// path are supplied by the artifact identity it was admitted with.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGrappleProfileDeclaration {
    pub version: i64,
    pub artifact_digest: String,
    pub artifact_path: String,
    pub profile: QvmGrappleProfile,
}

/// Build the declaration of a profile against its artifact identity.
pub fn qvm_grapple_profile_declaration(
    profile: &QvmGrappleProfile,
    artifact_digest: &str,
    artifact_path: &str,
) -> QvmGrappleProfileDeclaration {
    QvmGrappleProfileDeclaration {
        version: 1,
        artifact_digest: artifact_digest.to_string(),
        artifact_path: artifact_path.to_string(),
        profile: profile.clone(),
    }
}

/// The resolved bytecode artifact (`QvmModuleOptions["artifact"]`
/// restricted to `kind: "bytecode"`). The Rust resolution guards
/// return only [`Resolution`], so the decoded [`QvmImage`] is bound
/// here with its module identity and ABI profile.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGrappleArtifact {
    pub module: ModuleIdentity,
    pub role: String,
    pub abi_profile: QvmAbiProfile,
    pub image: QvmImage,
    pub resolution: Resolution,
}

/// `PreparedQvmGrapple` in TS.
pub struct PreparedQvmGrapple {
    pub selection: QvmGrappleSelection,
    pub artifact: QvmGrappleArtifact,
    pub mounts: MountedContent,
}

/// Catalog seam: product family lookup and mount listing
/// (`InstalledCatalog.product` / `mountsFor`).
pub trait QvmGrappleCatalog {
    fn product_family(&self, content: &str) -> Result<String, String>;
    fn mounts_for(&self, content: &str) -> Result<Vec<Mount>, String>;
}

impl QvmGrappleCatalog for SyncInstalledCatalog {
    fn product_family(&self, content: &str) -> Result<String, String> {
        Ok(self.product(content)?.family.clone())
    }

    fn mounts_for(&self, content: &str) -> Result<Vec<Mount>, String> {
        self.mounts_for(content)
    }
}

/// Mount-plan opener seam (`MountPlanOpener` in TS): opens the given
/// plan into owned mounts the caller supplies bytes for.
pub trait QvmGrappleMountOpener {
    fn open_plan(&self, plan: MountPlan) -> Result<MountedContent, String>;
}

/// Concrete host behind the grapple seams: opens mount plans from
/// installed archives on disk.
///
/// [`QvmGrappleMountOpener`] materializes each archive mount's
/// members into [`SourceInput`] inputs — verifying every archive's
/// bytes against its mount digest first, like `openMountPlan` in
/// TS — and opens them as [`MountedContent`]. [`QvmGrappleHost::mounted_for`]
/// is the `forContent` backing for
/// [`prepare_application_qvm_grapple`].
pub struct QvmGrappleHost;

impl QvmGrappleHost {
    /// Build the on-disk grapple host.
    pub fn new() -> Self {
        Self
    }

    /// `forContent` in `content.ts`: catalog mounts opened under a
    /// provider mount plan for one content id.
    pub fn mounted_for<C: QvmGrappleCatalog>(
        &self,
        catalog: &C,
        content: &str,
    ) -> Result<MountedContent, String> {
        let mounts = catalog.mounts_for(content)?;
        let default_order: Vec<String> = mounts
            .iter()
            .map(|mount| mount.identity.id.clone())
            .collect();
        let plan = MountPlan {
            id: provider_mount_plan_id(content),
            mounts,
            default_order,
            prefix_orders: Vec::new(),
        };
        self.open_plan(plan)
    }
}

impl Default for QvmGrappleHost {
    fn default() -> Self {
        Self::new()
    }
}

impl QvmGrappleMountOpener for QvmGrappleHost {
    fn open_plan(&self, plan: MountPlan) -> Result<MountedContent, String> {
        let mut inputs = Vec::new();
        for (mount_index, mount) in plan.mounts.iter().enumerate() {
            match &mount.kind {
                MountKind::Archive {
                    archive_path,
                    archive_digest,
                    format,
                } => {
                    let actual_digest = quake_content::mount_gate::digest_file(archive_path)?;
                    if actual_digest != *archive_digest {
                        return Err(format!(
                            "Archive bytes changed before mount: {archive_path}"
                        ));
                    }
                    let mut archive =
                        open_archive_file(archive_path, Some(format)).map_err(|error| {
                            format!(
                                "Open archive {archive_path}: {}:{}: {}",
                                error.source, error.offset, error.message
                            )
                        })?;
                    let mut members = Vec::new();
                    for entry in archive.entries() {
                        if entry.is_directory {
                            continue;
                        }
                        let bytes = archive.read_entry(entry.ordinal).map_err(|error| {
                            format!(
                                "Read archive entry {}: {}:{}: {}",
                                entry.path, error.source, error.offset, error.message
                            )
                        })?;
                        members.push((entry.path.clone(), bytes));
                    }
                    archive.close();
                    inputs.push(SourceInput::Archive {
                        mount_index,
                        members,
                    });
                }
                MountKind::Loose { .. } => inputs.push(SourceInput::Loose { mount_index }),
            }
        }
        MountedContent::open_plan(plan, inputs, MountOptions::default())
    }
}

fn content_hex(content: &str) -> String {
    content
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// `createMountPlanId("qvm-grapple", Buffer.from(content).toString("hex"))`.
pub fn qvm_grapple_mount_plan_id(content: &str) -> String {
    create_mount_plan_id(GRAPPLE_MOUNT_PLAN_NAMESPACE, &content_hex(content))
}

/// `createMountPlanId("provider", Buffer.from(content).toString("hex"))`
/// (`forContent` in `content.ts`).
pub fn provider_mount_plan_id(content: &str) -> String {
    create_mount_plan_id("provider", &content_hex(content))
}

/// `fromMounts` in TS: read `vm/qagame.qvm` from `mounts` and admit
/// it as a QVM grapple iff its digest is pinned, it resolves as
/// bytecode, and a grapple profile grounds it. Misses return
/// `Ok(None)`; identity and parse faults propagate as `Err` like the
/// TS throws.
fn from_mounts(
    content: &str,
    mut mounts: MountedContent,
) -> Result<Option<PreparedQvmGrapple>, String> {
    let opened: Option<OpenedResource> = mounts.open(QAGAME_RESOURCE_PATH)?;
    let Some(resource) = opened else {
        return Ok(None);
    };
    if resource.reference.digest != LRCTF_GRAPPLE_DIGEST
        && resource.reference.digest != THREEWAVE_GRAPPLE_DIGEST
    {
        return Ok(None);
    }
    let module = ModuleIdentity {
        id: format!("q3:grapple/{content}"),
        artifact_path: resource.reference.requested_path.clone(),
        digest: resource.reference.digest.clone(),
        revision: resource.reference.digest.clone(),
    };
    let resolution = resolve_qvm_artifact(&module.digest, QAGAME_ROLE, &resource.bytes, &[])?;
    if resolution.kind != ResolutionKind::Bytecode {
        return Ok(None);
    }
    let image = parse_qvm(&resource.bytes)?;
    let abi_profile = QvmAbiProfile::Modern;
    let artifact = GrappleArtifact {
        digest: module.digest.clone(),
        artifact_path: module.artifact_path.clone(),
        abi_profile,
        role: QAGAME_ROLE.to_string(),
        image: image.clone(),
    };
    let Some(profile) = q3_grapple_profile(&artifact)? else {
        return Ok(None);
    };
    let source = ProviderReference {
        provider: module.id.clone(),
        content: content.to_string(),
    };
    let selection = QvmGrappleSelection::enabled(source, module.clone(), profile);
    Ok(Some(PreparedQvmGrapple {
        selection,
        artifact: QvmGrappleArtifact {
            module,
            role: QAGAME_ROLE.to_string(),
            abi_profile,
            image,
            resolution,
        },
        mounts,
    }))
}

/// `applicationQvmGrappleSelection`: only `q3` content with an exact
/// installed executable becomes a choice.
pub fn application_qvm_grapple_selection<C, O>(
    catalog: &C,
    content: &str,
    open_plan: &O,
) -> Result<Option<QvmGrappleSelection>, String>
where
    C: QvmGrappleCatalog,
    O: QvmGrappleMountOpener,
{
    if catalog.product_family(content)? != "q3" {
        return Ok(None);
    }
    let mounts = catalog.mounts_for(content)?;
    let default_order: Vec<String> = mounts
        .iter()
        .map(|mount| mount.identity.id.clone())
        .collect();
    let plan = MountPlan {
        id: qvm_grapple_mount_plan_id(content),
        mounts,
        default_order,
        prefix_orders: Vec::new(),
    };
    let opened = open_plan.open_plan(plan)?;
    Ok(from_mounts(content, opened)?.map(|prepared| prepared.selection))
}

/// `prepareApplicationQvmGrapple`: re-read the installed executable
/// and require the same provider and declaration before handing back
/// the caller's selection.
pub fn prepare_application_qvm_grapple<F>(
    selection: &QvmGrappleSelection,
    mut for_content: F,
) -> Result<PreparedQvmGrapple, String>
where
    F: FnMut(&str) -> Result<MountedContent, String>,
{
    let mounted = from_mounts(
        &selection.source.content,
        for_content(&selection.source.content)?,
    )?;
    match mounted {
        Some(prepared)
            if prepared.selection.source.provider == selection.source.provider
                && prepared.selection.declaration() == selection.declaration() =>
        {
            Ok(PreparedQvmGrapple {
                selection: selection.clone(),
                artifact: prepared.artifact,
                mounts: prepared.mounts,
            })
        }
        _ => Err(GRAPPLE_SOURCE_MISMATCH.to_string()),
    }
}
