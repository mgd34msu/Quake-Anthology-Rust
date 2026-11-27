// Registered in crates/quake-app/src/lib.rs as `pub mod app_q3_product_live;`.
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 application product live layer.
//! Port of `src/app/bootstrap/q3-product.ts`
//! (`prepareQ3ApplicationProduct`): family gate, startup-cvar policy
//! registration on a throwaway `q3-product-policy` registry,
//! product-id restriction resolution over the identification mount
//! plan, pre-supplied-product bypass, restricted catalog
//! construction from the `q3-demota` media product, and demo mount
//! verification. Policy/restriction cores live in
//! `quake-core::q3_product_policy`; this module owns the app facts
//! (which startup cvars drive the policy, which families go
//! restricted) and the mount-opening seam. The TS function is
//! async; opens here are synchronous host calls, and the
//! `productid.txt` read stays lazy: a forced demo restriction
//! never opens the identification plan.

use quake_content::catalog_index::{SyncCatalogProduct, SyncInstalledCatalog};
use quake_content::mount_gate::{Mount, MountOptions, MountPlan};
use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::content::create_mount_plan_id;
use quake_contracts::identity::create_identity_owner;
use quake_core::command_text::{ascii_fold, tokenize_command, CommandTextMode};
use quake_core::cvars::{CvarFlag, CvarRegistry};
use quake_core::q3_product_policy::{
    q3_mount_restriction, register_q3_product_policy, resolve_q3_mount_restriction,
    Q3MountRestriction, Q3ProductPolicy,
};

use crate::scores;

/// `productid.txt` (`PRODUCT_ID_FILE`).
pub const PRODUCT_ID_FILE: &str = scores::PRODUCT_ID_FILE;

/// `q3-product-identification` mount plan prefix.
pub const PRODUCT_PLAN_PREFIX: &str = scores::PRODUCT_PLAN_PREFIX;

/// `q3-restricted-product` mount plan prefix.
pub const RESTRICTED_PLAN_PREFIX: &str = "q3-restricted-product";

/// Restricted media product id (`q3-demota`).
pub const DEMOTA_PRODUCT: &str = "q3-demota";

/// One `Q3ApplicationProduct` payload (`{ policy, restriction }`).
/// `restriction` is the demo gate as a bool because
/// `Q3MountRestriction` carries no `Clone`/`PartialEq`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ApplicationProduct {
    pub policy: Q3ProductPolicy,
    pub restricted: bool,
}

/// Startup cvars that drive the product policy; all others are ignored
/// (`com_prereleasedemo`, `com_prereleaseteamarenademo`, `fs_restrict`
/// in `prepareQ3ApplicationProduct`).
pub fn is_product_cvar(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "com_prereleasedemo" | "com_prereleaseteamarenademo" | "fs_restrict"
    )
}

/// Non-Q3 families never carry a product (`family !== "q3"` null).
pub fn needs_product(family: &str) -> bool {
    !scores::product_null(family)
}

/// `fs_restrict != 0` forces a demo restriction.
pub fn restriction_forced(fs_restrict: i64) -> bool {
    scores::restriction_forced(fs_restrict)
}

/// Restricted catalog needed iff the restriction is a demo.
pub fn is_restricted(restriction: &Q3MountRestriction) -> bool {
    matches!(restriction, Q3MountRestriction::Demo { .. })
}

/// Resolve the mount restriction for a policy, mirroring
/// `resolveQ3MountRestriction`: forced demo short-circuits, a missing
/// product id falls back to demo, a present id must verify. The
/// caller supplies the `productid.txt` bytes (or `None`).
pub fn resolve_restriction(
    policy: Q3ProductPolicy,
    fs_restrict: bool,
    product_id: Option<&[u8]>,
) -> Result<Q3MountRestriction, String> {
    resolve_q3_mount_restriction(policy, fs_restrict, product_id)
}

/// Direct restriction without a product-id read.
pub fn restriction_for_policy(policy: Q3ProductPolicy, fs_restrict: bool) -> Q3MountRestriction {
    q3_mount_restriction(policy, fs_restrict)
}

/// Host seam: mount opening and restricted-catalog verification.
/// Pixel/content loading stays host-bound; this trait owns the
/// `productid.txt` read and the demo-mount verification.
pub trait Q3ProductHost {
    /// `productid.txt` bytes below the selected product, if present.
    fn product_id_bytes(&self, product: &str) -> Option<Vec<u8>>;
    /// Verify the restricted demo mount for the selected product.
    fn verify_restricted_mount(&self, product: &str) -> Result<(), String>;
}

/// `prepareQ3ApplicationProduct` decision core: `None` for non-Q3,
/// otherwise the product derived from the host read.
pub fn prepare_product(
    family: &str,
    product: &str,
    policy: Q3ProductPolicy,
    fs_restrict: bool,
    host: &impl Q3ProductHost,
) -> Result<Option<Q3ApplicationProduct>, String> {
    if !needs_product(family) {
        return Ok(None);
    }
    let product_id = host.product_id_bytes(product);
    let product_id_ref = product_id.as_deref();
    let restriction = resolve_restriction(policy, fs_restrict, product_id_ref)?;
    let restricted = is_restricted(&restriction);
    if restricted {
        host.verify_restricted_mount(product)?;
    }
    Ok(Some(Q3ApplicationProduct { policy, restricted }))
}

/// Throwaway policy-registry identity (`createIdentityOwner` name).
pub const POLICY_IDENTITY: &str = "q3-product-policy";

/// One startup `set` variable (`{ name, value }` in
/// `startupCommandPhases(...).variables`).
#[derive(Clone, Debug, PartialEq)]
pub struct StartupVariable {
    pub name: String,
    pub value: String,
}

/// `sourceCommandText` validation as an error: text past the first
/// NUL is ignored, every earlier unit must be a source byte. Keeps
/// `tokenize_command` (which panics on non-source text) unreachable
/// for such input, mirroring the TS `RangeError`.
fn validate_source_text(text: &str) -> Result<(), String> {
    let prefix = text.split('\0').next().unwrap_or("");
    if prefix.chars().any(|ch| ch as u32 > 255) {
        return Err("Command text requires source bytes".to_string());
    }
    Ok(())
}

/// `startupCommandPhases(lines, "q3").variables`: every `set` line
/// in order (`argv[1]`/`argv[2]`, missing operands as `""`), with
/// the first `safe`/`cvar_restart` line skipped. The `scores`
/// phases port drops `variables`, so extraction stays here. Only
/// the exact lowercase `set` counts, as in TS.
pub fn startup_q3_variables(lines: &[&str]) -> Result<Vec<StartupVariable>, String> {
    let mut tokenized: Vec<Vec<String>> = Vec::with_capacity(lines.len());
    for line in lines {
        validate_source_text(line)?;
        tokenized.push(tokenize_command(line, CommandDialect::Q3, CommandTextMode::Source).argv);
    }
    let safe_index = tokenized.iter().position(|argv| {
        ["safe", "cvar_restart"]
            .contains(&ascii_fold(argv.first().map(String::as_str).unwrap_or("")).as_str())
    });
    let mut variables = Vec::new();
    for (index, argv) in tokenized.iter().enumerate() {
        if Some(index) == safe_index {
            continue;
        }
        if argv.first().map(String::as_str) == Some("set") {
            variables.push(StartupVariable {
                name: argv.get(1).cloned().unwrap_or_default(),
                value: argv.get(2).cloned().unwrap_or_default(),
            });
        }
    }
    Ok(variables)
}

/// Startup variables that drive the product policy, in order
/// (duplicates kept; the registry applies them in sequence).
pub fn startup_product_variables(lines: &[&str]) -> Result<Vec<StartupVariable>, String> {
    Ok(startup_q3_variables(lines)?
        .into_iter()
        .filter(|variable| is_product_cvar(&variable.name))
        .collect())
}

/// Policy plus `fs_restrict` force derived from startup commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProductPolicyDerivation {
    pub policy: Q3ProductPolicy,
    pub forced: bool,
}

/// The `options.q3Product === undefined` registry half: filtered
/// startup variables forced into a throwaway Q3 server-console
/// registry, then `registerQ3ProductPolicy`, then `fs_restrict`
/// (registered `"0"`/`Init`) read as the demo force.
pub fn derive_product_policy(startup_commands: &[&str]) -> Result<ProductPolicyDerivation, String> {
    let identity = create_identity_owner(POLICY_IDENTITY);
    let mut cvars = CvarRegistry::new(
        CommandDialect::Q3,
        CommandContext {
            session: identity.session().clone(),
            origin: CommandOrigin::ServerConsole,
            producer: None,
        },
    );
    for variable in startup_product_variables(startup_commands)? {
        if cvars
            .set_with_force(&variable.name, &variable.value, true)
            .is_none()
        {
            // TS `set` creates an unregistered cvar with the value;
            // the Rust registry reports a miss instead.
            let _ = cvars.register(&variable.name, &variable.value, 0);
        }
    }
    let policy = register_q3_product_policy(&mut cvars);
    let forced = cvars
        .register("fs_restrict", "0", CvarFlag::Init.as_u32())
        .integer_value
        != 0;
    Ok(ProductPolicyDerivation { policy, forced })
}

/// `Buffer.from(value).toString("hex")`.
pub fn hex_encode(value: &str) -> String {
    value.bytes().map(|byte| format!("{byte:02x}")).collect()
}

/// Identification plan id for a selected product.
pub fn identification_plan_id(selected_id: &str) -> String {
    create_mount_plan_id(PRODUCT_PLAN_PREFIX, &hex_encode(selected_id))
}

/// Restricted-verification plan id for a selected product.
pub fn restricted_plan_id(selected_id: &str) -> String {
    create_mount_plan_id(RESTRICTED_PLAN_PREFIX, &hex_encode(selected_id))
}

fn product_plan(prefix: &str, selected_id: &str, mounts: Vec<Mount>) -> MountPlan {
    MountPlan {
        id: create_mount_plan_id(prefix, &hex_encode(selected_id)),
        default_order: mounts
            .iter()
            .map(|mount| mount.identity.id.clone())
            .collect(),
        mounts,
        prefix_orders: Vec::new(),
    }
}

/// Plan opened to read `productid.txt` below the selected product:
/// mounts in catalog order as the default order, no prefix orders.
pub fn identification_plan(selected_id: &str, mounts: Vec<Mount>) -> MountPlan {
    product_plan(PRODUCT_PLAN_PREFIX, selected_id, mounts)
}

/// Plan opened to verify the restricted catalog's demo mount.
pub fn restricted_plan(selected_id: &str, mounts: Vec<Mount>) -> MountPlan {
    product_plan(RESTRICTED_PLAN_PREFIX, selected_id, mounts)
}

/// Open options for the restricted verification (`{ q3Restriction:
/// "demo" }`); the identification open takes default options.
pub fn restricted_mount_options() -> MountOptions {
    MountOptions {
        q3_demo: true,
        ..MountOptions::default()
    }
}

/// Restriction discriminant (`"none"` / `"demo"`).
pub fn restriction_kind(restriction: &Q3MountRestriction) -> &'static str {
    match restriction {
        Q3MountRestriction::None => "none",
        Q3MountRestriction::Demo { .. } => "demo",
    }
}

/// Full `Q3ApplicationProduct` payload (`{ policy, restriction }`),
/// as supplied via `options.q3Product` or derived here. Unlike
/// [`Q3ApplicationProduct`] it keeps the restriction payload
/// (directory/checksum); `Q3MountRestriction` is move-only.
pub struct ResolvedQ3ApplicationProduct {
    pub policy: Q3ProductPolicy,
    pub restriction: Q3MountRestriction,
}

impl ResolvedQ3ApplicationProduct {
    /// Lossy gate summary for callers that only need the bool.
    pub fn summary(&self) -> Q3ApplicationProduct {
        Q3ApplicationProduct {
            policy: self.policy,
            restricted: is_restricted(&self.restriction),
        }
    }
}

/// One Q3 product rewritten onto the restricted media product:
/// base link cut, availability/archives/loose root/user content/
/// maps taken from `media`; every other field (identity,
/// expectation facts, diagnostics) stays the source's. The TS
/// `userContent { root, archives }` pair is the flattened
/// `user_root`/`user_archives` here.
pub fn restricted_product(
    source: &SyncCatalogProduct,
    media: &SyncCatalogProduct,
) -> SyncCatalogProduct {
    let mut product = source.clone();
    product.base_product = None;
    product.availability = media.availability.clone();
    product.archives = media.archives.clone();
    product.loose_root = media.loose_root.clone();
    product.user_root = media.user_root.clone();
    product.user_archives = media.user_archives.clone();
    product.maps = media.maps.clone();
    product
}

/// Restricted catalog: non-Q3 products pass through unchanged, Q3
/// products are rewritten onto `catalog.require("q3-demota")`;
/// corpus root, root archives, and generation are preserved.
/// Re-validates identities like the TS `InstalledCatalog`
/// constructor. The sync catalog carries no user-content/add-on
/// roots, so the TS `userContentRoot` preservation (and
/// `addonContentRoots` reset) has no field to land on yet.
pub fn restricted_catalog(catalog: &SyncInstalledCatalog) -> Result<SyncInstalledCatalog, String> {
    let media = catalog.require(DEMOTA_PRODUCT)?.clone();
    let restricted = SyncInstalledCatalog {
        corpus_root: catalog.corpus_root.clone(),
        products: catalog
            .products
            .iter()
            .map(|source| {
                if needs_product(&source.family) {
                    restricted_product(source, &media)
                } else {
                    source.clone()
                }
            })
            .collect(),
        root_archives: catalog.root_archives.clone(),
        generation: catalog.generation,
    };
    restricted.validate()?;
    Ok(restricted)
}

/// Host seam: `openMountPlan` over a prepared plan. Implementors
/// own archive opening/digest verification (including the demo
/// PK3 checksum gate) and close the mounted content before
/// returning, mirroring the TS `using` disposal / `close()`.
pub trait Q3ProductMountHost {
    /// Open the plan, open `path` in it (`bytes`, or `None` on a
    /// miss), then close. Errors are the TS open failures.
    fn open_mounted_file(
        &mut self,
        plan: MountPlan,
        options: MountOptions,
        path: &str,
    ) -> Result<Option<Vec<u8>>, String>;
    /// Open the plan and close it immediately; success is the
    /// verification (a corrupt or non-PK3 demo mount fails here).
    fn verify_mounted_plan(&mut self, plan: MountPlan, options: MountOptions)
        -> Result<(), String>;
}

/// `prepareQ3ApplicationProduct` result (`{ catalog, q3Product }`).
pub struct PreparedQ3ApplicationProduct {
    pub catalog: SyncInstalledCatalog,
    pub q3_product: Option<ResolvedQ3ApplicationProduct>,
}

/// `prepareQ3ApplicationProduct`: resolve the selected product,
/// return the catalog untouched with no product for non-Q3
/// families, derive the product from startup commands unless one
/// is supplied, and swap in the verified restricted catalog when
/// the restriction is a demo. `startup_commands` is
/// `options.startupCommands ?? []`; `supplied` is
/// `options.q3Product` (used verbatim, restricted swap included).
pub fn prepare_q3_application_product(
    catalog: SyncInstalledCatalog,
    content: &str,
    startup_commands: &[&str],
    supplied: Option<ResolvedQ3ApplicationProduct>,
    host: &mut impl Q3ProductMountHost,
) -> Result<PreparedQ3ApplicationProduct, String> {
    let selected = catalog.product(content)?.clone();
    if !needs_product(&selected.family) {
        return Ok(PreparedQ3ApplicationProduct {
            catalog,
            q3_product: None,
        });
    }
    let product = match supplied {
        Some(product) => product,
        None => {
            let derived = derive_product_policy(startup_commands)?;
            let forced_restriction = restriction_for_policy(derived.policy, derived.forced);
            let restriction = if is_restricted(&forced_restriction) {
                forced_restriction
            } else {
                let mounts = catalog.mounts_for(&selected.id)?;
                let plan = identification_plan(&selected.id, mounts);
                let product_id =
                    host.open_mounted_file(plan, MountOptions::default(), PRODUCT_ID_FILE)?;
                resolve_restriction(derived.policy, derived.forced, product_id.as_deref())?
            };
            ResolvedQ3ApplicationProduct {
                policy: derived.policy,
                restriction,
            }
        }
    };
    if !is_restricted(&product.restriction) {
        return Ok(PreparedQ3ApplicationProduct {
            catalog,
            q3_product: Some(product),
        });
    }
    let restricted = restricted_catalog(&catalog)?;
    let mounts = restricted.mounts_for(&selected.id)?;
    host.verify_mounted_plan(
        restricted_plan(&selected.id, mounts),
        restricted_mount_options(),
    )?;
    Ok(PreparedQ3ApplicationProduct {
        catalog: restricted,
        q3_product: Some(product),
    })
}
