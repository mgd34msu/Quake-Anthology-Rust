// NEEDS-LIB-REGISTRATION: pub mod app_q3_product_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 application product live layer.
//! Port of `src/app/bootstrap/q3-product.ts`
//! (`prepareQ3ApplicationProduct`): family gate, startup-cvar policy
//! registration, product-id restriction resolution, and restricted
//! catalog construction. Policy/restriction cores live in
//! `quake-core::q3_product_policy`; this module owns the app facts
//! (which startup cvars drive the policy, which families go
//! restricted) and the mount-verification seam.

use quake_core::q3_product_policy::{
    q3_mount_restriction, resolve_q3_mount_restriction, Q3MountRestriction, Q3ProductPolicy,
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
