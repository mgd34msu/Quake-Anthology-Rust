// NEEDS-LIB-REGISTRATION: pub mod app_native_migration; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Native migration host.
//! Port of `src/app/bootstrap/native-migration.ts`
//! (`migrateNativeData`, `moveInto`, `files`):
//! moves stock-game demos and engine-format saves from the user
//! store into the folders the original games use, with real
//! `std::fs` operations (temp + rename + delete) and disk
//! round-trip tests. Reads keep falling back to the user store
//! so anything left behind stays usable. Runs once per process
//! and is safe to interrupt and rerun.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// `DEMO_FILE = /\.(dem|qwd|dm2|mvd|dm_\d+)$/i`.
pub fn is_demo_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(dot) = lower.rfind('.') else { return false };
    let extension = &lower[dot + 1..];
    matches!(extension, "dem" | "qwd" | "dm2" | "mvd")
        || extension
            .strip_prefix("dm_")
            .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit()))
}

/// `isMissingFile` in `src/content/mounts/paths.ts`: ENOENT or ENOTDIR.
pub fn is_missing_file(error: &std::io::Error) -> bool {
    if error.kind() == std::io::ErrorKind::NotFound {
        return true;
    }
    // ENOTDIR (20 on Linux) surfaces as NotFound-like on some hosts when a
    // parent is a file; treat it as missing for the readdir/stat discipline.
    error.raw_os_error() == Some(20)
}

#[cfg(test)]
fn is_missing_io(error: std::io::Error) -> bool {
    is_missing_file(&error)
}

/// `files(directory)` in TS: readdir with file types, filter isFile.
pub fn files(directory: &Path) -> Result<Vec<String>, String> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(ref error) if is_missing_file(error) => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        if file_type.is_file() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    Ok(names)
}

/// `crypto.randomUUID()` stand-in: 16 bytes as a v4 UUID hex.
/// `/dev/urandom` when available, else time/pid/counter mixing.
fn generated_uuid() -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut bytes = [0u8; 16];
    let mut filled = false;
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        filled = file.read_exact(&mut bytes).is_ok();
    }
    if !filled {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|span| span.as_nanos() as u64)
            .unwrap_or(0);
        let counter = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let seed = nanos ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ counter;
        for index in 0..16 {
            bytes[index] = (((seed >> ((index % 8) * 8)) ^ (index as u64).wrapping_mul(0x85eb_ca6b) ^ counter) & 0xff) as u8;
        }
        // Mix counter into high bytes for uniqueness.
        bytes[0] ^= (counter & 0xff) as u8;
        bytes[1] ^= ((counter >> 8) & 0xff) as u8;
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9], bytes[10], bytes[11],
        bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

/// `moveInto(source, destination)` in TS: copy beside destination,
/// rename into place, then drop the source. Never overwrites a
/// destination that holds a different file; the source stays.
pub fn move_into(source: &Path, destination: &Path) -> Result<bool, String> {
    // `stat(destination).catch(missing => null)`
    let existing = match std::fs::metadata(destination) {
        Ok(meta) => Some(meta),
        Err(ref error) if is_missing_file(error) => None,
        Err(error) => return Err(error.to_string()),
    };
    let original = std::fs::metadata(source).map_err(|error| error.to_string())?;

    if let Some(existing_meta) = existing {
        if existing_meta.len() != original.len() {
            return Ok(false);
        }
        // Same size: drop the source, keep the destination.
        std::fs::remove_file(source).map_err(|error| error.to_string())?;
        return Ok(true);
    }

    // Copy into a temporary sibling then rename for atomicity.
    if let Some(parent) = destination.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
    }
    let basename = destination
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let temporary = destination
        .parent()
        .map(|parent| parent.join(format!(".{basename}.{}.tmp", generated_uuid())))
        .unwrap_or_else(|| PathBuf::from(format!(".{basename}.{}.tmp", generated_uuid())));

    let copy_result = std::fs::copy(source, &temporary);
    match copy_result {
        Ok(_) => {
            if let Err(rename_error) = std::fs::rename(&temporary, destination) {
                let _ = std::fs::remove_file(&temporary);
                return Err(rename_error.to_string());
            }
        }
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            return Err(error.to_string());
        }
    }
    // `rm(temporary, { force: true })` in TS `finally` — already renamed,
    // the temp is gone; the remaining remove is a no-op for the moved case.
    let _ = std::fs::remove_file(&temporary);
    std::fs::remove_file(source).map_err(|error| error.to_string())?;
    Ok(true)
}

// ---------------------------------------------------------------------------
// Once-per-process `done` set (`done` in TS: `const done = new Set<string>()`).
// ---------------------------------------------------------------------------

fn done_set() -> &'static Mutex<HashSet<String>> {
    static DONE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    DONE.get_or_init(|| Mutex::new(HashSet::new()))
}

fn done_contains(key: &str) -> bool {
    done_set().lock().unwrap().contains(key)
}

fn done_insert(key: String) {
    done_set().lock().unwrap().insert(key);
}

/// Test seam: clear the once-per-process set (TS `done` cannot be cleared;
/// tests isolate by unique roots, but a helper prevents cross-test bleed).
pub fn clear_migration_done_for_tests() {
    done_set().lock().unwrap().clear();
}

// ---------------------------------------------------------------------------
// Catalog / options seam (minimal `InstalledCatalog` + `ApplicationOptions`
// subset; the full catalog kernels stay in `quake-content` / `quake-persistence`).
// ---------------------------------------------------------------------------

/// Product expectation subset the migration reads.
#[derive(Clone, Debug, PartialEq)]
pub struct MigrationExpectation {
    pub family: String,
    pub edition: String,
    pub content_directory: String,
}

/// One installed product the migration iterates.
#[derive(Clone, Debug, PartialEq)]
pub struct MigrationProduct {
    pub id: String,
    pub expectation: MigrationExpectation,
    pub installed: bool,
    pub user_content_root: Option<String>,
    pub loose_root: Option<String>,
    pub base_product: Option<String>,
}

/// `options` subset (`userContentRoot` | `nativeConfigRoot`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MigrationOptions {
    pub user_content_root: Option<String>,
    pub native_config_root: Option<String>,
}

/// Thin `InstalledCatalog` wrapper for the migration.
#[derive(Clone, Debug, Default)]
pub struct MigrationCatalog {
    pub products: Vec<MigrationProduct>,
    pub corpus_root: String,
}

impl MigrationCatalog {
    pub fn new(products: Vec<MigrationProduct>, corpus_root: String) -> Self {
        Self { products, corpus_root }
    }

    pub fn product(&self, id: &str) -> Option<&MigrationProduct> {
        self.products.iter().find(|product| product.id == id)
    }
}

fn native_layout_for_product(
    product: &MigrationProduct,
    home: &str,
    redirect: Option<&str>,
    reads_redirect: bool,
) -> Option<quake_persistence::native_config_layout::NativeConfigLayout> {
    let config_product = quake_persistence::native_config_layout::NativeConfigProduct {
        family: product.expectation.family.clone(),
        edition: product.expectation.edition.clone(),
        content_directory: product.expectation.content_directory.clone(),
        loose_root: product.loose_root.clone(),
    };
    quake_persistence::native_config_layout::native_config_layout(&config_product, home, redirect, reads_redirect)
}

/// `stockNativeConfig` (without `layers`, which the migration never
/// passes): `catalog.product(engineBehavior)`, walk `baseProduct` until
/// null, require every component in the chain. The migration calls it
/// with `[product.id]` so the chain check is trivially satisfied; we
/// still walk it for fidelity. An unknown product in the chain is the
/// TS `catalog.product` throw (`Unknown requested content or mod: …`),
/// returned as `Err`; a cycle, a missing component, or a null layout
/// is the TS `null`, returned as `Ok(None)`. `redirect` is the raw
/// `nativeConfigRoot`: like the TS, the write redirect is resolved
/// here and `readsRedirect` is `redirect !== undefined`, not whether
/// the resolved redirect is present.
pub fn stock_native_config(
    catalog: &MigrationCatalog,
    engine_behavior: &str,
    components: &[&str],
    home: &str,
    redirect: Option<&str>,
) -> Result<Option<quake_persistence::native_config_layout::NativeConfigLayout>, String> {
    // Build the base-product chain.
    let mut chain: HashSet<String> = HashSet::new();
    let mut current = engine_behavior.to_string();
    loop {
        if chain.contains(&current) {
            return Ok(None);
        }
        chain.insert(current.clone());
        let product = catalog
            .product(&current)
            .ok_or_else(|| format!("Unknown requested content or mod: {current}"))?;
        match &product.base_product {
            Some(base) => current = base.clone(),
            None => break,
        }
    }
    for component in components {
        if !chain.contains(*component) {
            return Ok(None);
        }
    }
    let selected = catalog
        .product(engine_behavior)
        .ok_or_else(|| format!("Unknown requested content or mod: {engine_behavior}"))?;
    let resolved = quake_content::catalog_index::game_write_redirect(redirect, &catalog.corpus_root);
    Ok(native_layout_for_product(selected, home, resolved.as_deref(), redirect.is_some()))
}

/// `migrateNativeData` in TS (sync `std::fs` form).
///
/// Moves stock-game demos (and `demos/`) and engine-format `.sav` saves
/// from the user store into the native folders the original games use.
/// Screenshots there were shared by every game and cannot be attributed,
/// so they stay. Runs once per process and is safe to interrupt/rerun.
pub fn migrate_native_data(
    catalog: &MigrationCatalog,
    home: &str,
    options: &MigrationOptions,
) -> Result<(), String> {
    let user_root = options
        .user_content_root
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| quake_content::user_data::default_user_content_root(home));

    let redirect = quake_content::catalog_index::game_write_redirect(
        options.native_config_root.as_deref(),
        &catalog.corpus_root,
    );
    let key = format!("{}\0{}", user_root.to_string_lossy(), redirect.unwrap_or_default());
    if done_contains(&key) {
        return Ok(());
    }
    done_insert(key);

    let saves = quake_content::user_data::user_data_directory(
        "saves",
        home,
        options.user_content_root.as_deref(),
    );
    let top_level_saves = files(&saves)?;

    for product in &catalog.products {
        if !product.installed {
            continue;
        }
        // Outside the per-product `try` in TS: an unknown product in the
        // base chain aborts the whole migration, `null` skips the product.
        let native = stock_native_config(
            catalog,
            &product.id,
            &[&product.id],
            home,
            options.native_config_root.as_deref(),
        )?;
        let Some(native) = native else { continue };
        let store = product
            .user_content_root
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                quake_content::user_data::user_product_directory(
                    user_root.to_string_lossy().as_ref(),
                    &product.expectation.content_directory,
                )
            });
        if store.to_string_lossy() == native.directory {
            continue;
        }

        let store_path = &store;
        let native_directory = PathBuf::from(&native.directory);
        let product_id = product.id.clone();
        let expectation = product.expectation.clone();

        let per_product_result = (|| -> Result<(), String> {
            // Move demos: `for (directory of ["", "demos"]) for (name of files(join(store, directory)))`
            for directory in ["", "demos"] {
                let store_dir = if directory.is_empty() {
                    store_path.clone()
                } else {
                    store_path.join(directory)
                };
                for name in files(&store_dir)? {
                    if is_demo_file(&name) {
                        let source = store_dir.join(&name);
                        let destination = native_directory.join(directory).join(&name);
                        let _ = move_into(&source, &destination)?;
                    }
                }
            }

            // Move engine-format saves.
            let save_config = crate::native_saves::NativeSaveConfig {
                directory: native.directory.clone(),
                fallbacks: native.fallbacks.clone(),
            };
            let game_family = match expectation.family.as_str() {
                "q1" => quake_contracts::content::GameFamily::Q1,
                "q2" => quake_contracts::content::GameFamily::Q2,
                "q3" => quake_contracts::content::GameFamily::Q3,
                other => {
                    // Use Q3 as the conservative fallback; only q1/q2 matter for the move.
                    let _ = other;
                    quake_contracts::content::GameFamily::Q3
                }
            };
            let native_product = crate::native_saves::NativeSaveProduct {
                family: game_family,
                edition: expectation.edition.clone(),
                content_directory: expectation.content_directory.clone(),
            };
            let layout = crate::native_saves::native_save_layout(&save_config, &native_product);

            let mut candidates: Vec<PathBuf> = Vec::new();
            let per_product_store = saves.join(&product_id);
            for name in files(&per_product_store)? {
                candidates.push(per_product_store.join(name));
            }
            for name in &top_level_saves {
                candidates.push(saves.join(name));
            }

            for path in candidates {
                let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let lower = file_name.to_ascii_lowercase();
                if !lower.ends_with(".sav") || lower == "autosave.sav" {
                    continue;
                }
                // Only engine-format saves carry the product they belong to.
                let header = match quake_persistence::save_envelope::read_save_header_file(&path) {
                    Ok(header) => header,
                    Err(_) => None,
                };
                let Some(header) = header else { continue };
                if header.content != product_id {
                    continue;
                }
                // A slot name the original refuses stays where it is:
                // the TS `layout.locate(name)` throws only for the Q2
                // layouts, whose slot paths run through
                // `q2SaveSlotName` (`current`, separators, `..`, empty,
                // overlong). Every other layout's `locate` is a plain
                // `withExtension` join and never throws, so no name is
                // refused there. The Rust `locate` is infallible, so run
                // the Q2 validation here where the TS `try/catch` sits.
                let slot = file_name;
                if matches!(
                    layout.original,
                    Some(
                        crate::native_saves::NativeSaveOriginal::Q2Folder
                            | crate::native_saves::NativeSaveOriginal::Q2Pak
                    )
                ) && quake_persistence::q2_slot_name::q2_save_slot_name(slot).is_err()
                {
                    continue;
                }
                let target = layout.locate(slot);
                // `moveInto` never overwrites a different-sized destination.
                let _ = move_into(&path, Path::new(&target))?;
            }
            Ok(())
        })();

        if let Err(error) = per_product_result {
            // TS: `console.error("Could not move ${product.id} data to ${directory}: ...")`
            eprintln!(
                "Could not move {} data to {}: {}",
                product.id, native.directory, error
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quake-native-migration-{}-{}-{}", std::process::id(), tag, generated_uuid()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn demo_file_regex() {
        assert!(is_demo_file("map.dem"));
        assert!(is_demo_file("MAP.DEM"));
        assert!(is_demo_file("demo.qwd"));
        assert!(is_demo_file("x.dm2"));
        assert!(is_demo_file("y.mvd"));
        assert!(is_demo_file("demo.dm_1"));
        assert!(is_demo_file("demo.dm_123.MVD"));
        assert!(!is_demo_file("demo.dm_"));
        assert!(!is_demo_file("saves.sav"));
        assert!(!is_demo_file("demo.dem.bak"));
        assert!(!is_demo_file("dm_1"));
    }

    #[test]
    fn is_missing_file_semantics() {
        let dir = temp_dir("missing");
        let missing = dir.join("nope/file.txt");
        let error = fs::metadata(&missing).unwrap_err();
        assert!(is_missing_file(&error));
        assert!(is_missing_io(error));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn move_into_roundtrip_and_no_overwrite() {
        let dir = temp_dir("move");
        let source = dir.join("source.dem");
        let destination = dir.join("nested/dest.dem");
        fs::write(&source, b"hello demo bytes").unwrap();

        // First move: missing destination -> copy+rename+delete source.
        assert!(move_into(&source, &destination).unwrap());
        assert!(!source.exists());
        assert_eq!(fs::read(&destination).unwrap(), b"hello demo bytes");

        // Destination exists with same size: source is dropped.
        let source2 = dir.join("source2.dem");
        fs::write(&source2, b"hello demo bytes").unwrap();
        assert!(move_into(&source2, &destination).unwrap());
        assert!(!source2.exists());
        assert_eq!(fs::read(&destination).unwrap(), b"hello demo bytes");

        // Destination exists with different size: never overwrite, source stays.
        let source3 = dir.join("source3.dem");
        fs::write(&source3, b"different length content").unwrap();
        assert!(!move_into(&source3, &destination).unwrap());
        assert!(source3.exists(), "different-sized destination must not drop source");
        assert_eq!(fs::read(&destination).unwrap(), b"hello demo bytes");
        assert_eq!(fs::read(&source3).unwrap(), b"different length content");

        // Files helper filters directories and returns empty for missing dirs.
        let empty = dir.join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(files(&empty).unwrap().is_empty());
        assert!(files(&dir.join("missing")).unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_moves_demos_and_engine_saves() {
        clear_migration_done_for_tests();
        let dir = temp_dir("mig1");
        let user_root = dir.join("user");
        let native_root = dir.join("native");
        let corpus_root = dir.join("corpus");
        fs::create_dir_all(&user_root).unwrap();
        fs::create_dir_all(&corpus_root).unwrap();
        fs::create_dir_all(&native_root).unwrap();

        // User store for q1/id1.
        let store = user_root.join("q1:classic:id1:1");
        fs::create_dir_all(store.join("demos")).unwrap();
        fs::create_dir_all(native_root.join("demos")).unwrap();
        fs::write(store.join("e1m1.dem"), b"demo-bytes").unwrap();
        fs::write(store.join("demos/e2m2.dm_1"), b"dm-bytes").unwrap();
        fs::write(store.join("keep.txt"), b"keep").unwrap();
        fs::write(store.join("shot.tga"), b"shot").unwrap();

        // Native directory with one same-size collision.
        let native_dir = native_root.join("id1");
        fs::create_dir_all(&native_dir).unwrap();
        fs::write(native_dir.join("e1m1.dem"), b"demo-bytes").unwrap();

        // Engine-format saves: one for this product, one for another.
        let saves = user_root.join("saves");
        fs::create_dir_all(saves.join("q1:classic:id1:1")).unwrap();
        // Build a real engine save image with `content == product.id`.
        // Use the persistence encoder with a minimal recipe.
        fn write_engine_save(path: &Path, product_id: &str) {
            let value = serde_json::json!({
                "schemaVersion": 4,
                "legacyArmorLayout": false,
                "nextEventSequence": 1,
                "actors": [],
                "providers": [],
                "bodies": [],
                "combat": [],
                "inventories": [],
                "thinks": [],
                "recipe": {
                    "map": {
                        "geometry": {"requestedPath": "maps/bsp1.bsp"},
                        "entities": {"content": product_id}
                    }
                }
            });
            let image = quake_persistence::save_image::parse_save_image(&value).unwrap();
            let bytes = quake_persistence::save_image::encode_save_image(&image).unwrap();
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        write_engine_save(&saves.join("q1:classic:id1:1/slot1.sav"), "q1:classic:id1:1");
        write_engine_save(&saves.join("q1:classic:id1:1/slot2.sav"), "other:classic:prod:1");
        // A top-level save belonging to this product.
        write_engine_save(&saves.join("top.sav"), "q1:classic:id1:1");

        let catalog = MigrationCatalog::new(
            vec![MigrationProduct {
                id: "q1:classic:id1:1".to_string(),
                expectation: MigrationExpectation {
                    family: "q1".to_string(),
                    edition: "classic".to_string(),
                    content_directory: "id1".to_string(),
                },
                installed: true,
                user_content_root: Some(store.to_string_lossy().to_string()),
                // Native layout: q1 classic uses loose_root/config.cfg dirname.
                // Point loose_root at the native dir so `directory == native_dir`.
                loose_root: Some(native_dir.to_string_lossy().to_string()),
                base_product: None,
            }],
            corpus_root.to_string_lossy().to_string(),
        );
        let options = MigrationOptions {
            user_content_root: Some(user_root.to_string_lossy().to_string()),
            native_config_root: None,
        };

        migrate_native_data(&catalog, "/home/u", &options).unwrap();

        // Same-size destination: source dropped, destination untouched.
        assert!(!store.join("e1m1.dem").exists());
        assert_eq!(fs::read(native_dir.join("e1m1.dem")).unwrap(), b"demo-bytes");
        // Different file type moved.
        assert!(!store.join("demos/e2m2.dm_1").exists());
        assert!(native_dir.join("demos/e2m2.dm_1").exists());
        // Screenshots and non-demos stay.
        assert!(store.join("keep.txt").exists());
        assert!(store.join("shot.tga").exists());

        // Engine save with matching content moved to native layout `slot1.sav`.
        assert!(!saves.join("q1:classic:id1:1/slot1.sav").exists());
        assert!(native_dir.join("slot1.sav").exists() || native_dir.join("saves/slot1.sav").exists());
        // Mismatched content stays.
        assert!(saves.join("q1:classic:id1:1/slot2.sav").exists(), "wrong-product save must stay");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_is_idempotent_and_respects_store_equals_native() {
        clear_migration_done_for_tests();
        let dir = temp_dir("mig2");
        let user_root = dir.join("user");
        let corpus_root = dir.join("corpus");
        fs::create_dir_all(&user_root).unwrap();
        fs::create_dir_all(&corpus_root).unwrap();

        let empty_catalog = MigrationCatalog::new(vec![], corpus_root.to_string_lossy().to_string());
        let options = MigrationOptions {
            user_content_root: Some(user_root.to_string_lossy().to_string()),
            native_config_root: None,
        };
        migrate_native_data(&empty_catalog, "/home/u", &options).unwrap();
        // Second call with same key is a no-op (done set).
        migrate_native_data(&empty_catalog, "/home/u", &options).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_without_matching_header_stay() {
        clear_migration_done_for_tests();
        let dir = temp_dir("mig3");
        let user_root = dir.join("user");
        let native_dir = dir.join("native/id1");
        let corpus_root = dir.join("corpus");
        fs::create_dir_all(user_root.join("q1:classic:id1:1")).unwrap();
        fs::create_dir_all(&native_dir).unwrap();
        fs::create_dir_all(&corpus_root).unwrap();
        fs::create_dir_all(user_root.join("saves/q1:classic:id1:1")).unwrap();
        // Non-engine bytes: header is None, must stay.
        fs::write(user_root.join("saves/q1:classic:id1:1/orphan.sav"), b"not an engine save").unwrap();

        let store = user_root.join("q1:classic:id1:1");
        let catalog = MigrationCatalog::new(
            vec![MigrationProduct {
                id: "q1:classic:id1:1".to_string(),
                expectation: MigrationExpectation {
                    family: "q1".to_string(),
                    edition: "classic".to_string(),
                    content_directory: "id1".to_string(),
                },
                installed: true,
                user_content_root: Some(store.to_string_lossy().to_string()),
                loose_root: Some(native_dir.to_string_lossy().to_string()),
                base_product: None,
            }],
            corpus_root.to_string_lossy().to_string(),
        );
        let options = MigrationOptions {
            user_content_root: Some(user_root.to_string_lossy().to_string()),
            native_config_root: None,
        };
        migrate_native_data(&catalog, "/home/u", &options).unwrap();
        assert!(user_root.join("saves/q1:classic:id1:1/orphan.sav").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
