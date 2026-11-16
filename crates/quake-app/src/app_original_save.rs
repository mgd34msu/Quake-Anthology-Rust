// NEEDS-LIB-REGISTRATION: pub mod app_original_save; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Original-save preparation.
//! Port of `src/app/bootstrap/original-save.ts`
//! (`prepareApplicationSave`): route a save path, agree the engine
//! sidecar with the original files, select the product, derive the
//! restored options and Q2 settings. The throwaway native-module run
//! that produces the checkpoint image is a host seam
//! ([`OriginalSaveImportHost`]); the host owns content, simulation,
//! and guest loading.

use std::collections::HashMap;

use quake_contracts::content::GameFamily;
use quake_persistence::kex_q2_save::parse_kex_q2_save_archive;
use quake_persistence::q1_save::{decode_saved_game, Q1SaveData, SavedGame};
use quake_persistence::q2_rerelease_native_save::Q2RereleaseNativeImport;
use quake_persistence::save_image::SaveImage;
use quake_persistence::save_select::{
    q2_saved_settings, select_q1_save_product, select_q2_save_product, InstalledCatalog, Q2SavedSettings,
};
use quake_persistence::save_sidecar::{decode_save_sidecar, digest_bytes, q2_files_digest, SIDECAR_EXTENSION};
use quake_persistence::q2_save_folder::read_q2_classic_folder;

use crate::app_options::{ApplicationOptions, GameMode, MatchRules, NetworkConfig};
use crate::native_q2_rerelease_pak::read_q2_rerelease_pak;

/// What the engine writes beside the original files.
pub fn is_engine_save_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "qts.sav" || lower == format!("qts{SIDECAR_EXTENSION}")
}

/// Engine sidecar file name beside a save folder (`qts.qtsave`).
pub const ENGINE_SIDECAR_NAME: &str = "qts.qtsave";

fn basename(path: &str) -> String {
    match path.rfind('/') {
        Some(index) => path[index + 1..].to_string(),
        None => path.to_string(),
    }
}

fn dirname(path: &str) -> String {
    match path.rfind('/') {
        Some(0) => "/".to_string(),
        Some(index) => path[..index].to_string(),
        None => ".".to_string(),
    }
}

/// Routing of a save path (`prepareApplicationSave` branches).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveRoute {
    RereleasePak,
    ClassicFolder { folder: String },
    SavedGame,
}

/// Classify a save path. `server_sibling_exists` is whether
/// `<dirname>/server.ssv` exists (the `qts.sav` probe).
pub fn classify_save_path(path: &str, server_sibling_exists: bool) -> SaveRoute {
    if path.to_lowercase().ends_with(".pak.gz") {
        return SaveRoute::RereleasePak;
    }
    let base = basename(path).to_lowercase();
    if base == "server.ssv" {
        return SaveRoute::ClassicFolder {
            folder: dirname(path),
        };
    }
    if base == "qts.sav" && server_sibling_exists {
        return SaveRoute::ClassicFolder {
            folder: dirname(path),
        };
    }
    SaveRoute::SavedGame
}

/// `readSavedGame` in TS: agree the sidecar when it still matches
/// the original bytes, else decode the original file.
pub fn read_saved_game(bytes: &[u8], sidecar: Option<&[u8]>) -> Result<SavedGame, String> {
    let shared_signature = bytes.len() >= 2 && bytes[0] == 81 && bytes[1] == 84;
    if !shared_signature {
        if let Some(sidecar) = sidecar {
            if let Some(image) = decode_save_sidecar(sidecar, &digest_bytes(bytes)) {
                return Ok(SavedGame::Shared { image });
            }
        }
    }
    decode_saved_game(bytes).map_err(|error| error.message.clone())
}

/// Strip launch-only fields and restore the singleplayer identity
/// shared by the Q1 and Q2 native imports.
fn base_restored(load_options: &ApplicationOptions) -> ApplicationOptions {
    let mut restored = load_options.clone();
    restored.map_product = None;
    restored.q2_game_library = None;
    restored.weapon_behavior = None;
    restored.team_arena_skirmish = None;
    restored.q3_map_launch = None;
    restored.q3_product = None;
    restored.bot_skill = None;
    restored.server_profile = None;
    restored.server_profile_path = None;
    restored.startup_commands = Vec::new();
    restored.explicit_rules = Default::default();
    restored.authored_campaign_start = false;
    restored.movement_product = None;
    restored.network = NetworkConfig::Offline;
    restored
}

/// Restored launch options for a Q1 original save.
pub fn restored_q1_options(
    load_options: &ApplicationOptions,
    product_id: &str,
    data: &Q1SaveData,
) -> Result<ApplicationOptions, String> {
    if !(0..=3).contains(&data.skill) {
        return Err("Original save skill must be 0..3".to_string());
    }
    let mut restored = base_restored(load_options);
    restored.product = product_id.to_string();
    restored.map = format!("maps/{}.bsp", data.map);
    restored.skill = data.skill as u8;
    restored.mode = GameMode::Singleplayer;
    restored.movement = GameFamily::Q1;
    restored.character = GameFamily::Q1;
    restored.character_model = "player".to_string();
    restored.seats = 1;
    restored.rules = Some(MatchRules::Standard);
    restored.quake_c_program = Some("progs.dat".to_string());
    Ok(restored)
}

/// Restored launch options for a Q2 native import. `map` is the
/// recorded map (`maps/<map>.bsp` when bare).
pub fn restored_q2_options(
    load_options: &ApplicationOptions,
    product_id: &str,
    library: &str,
    map: &str,
    settings: &Q2SavedSettings,
) -> ApplicationOptions {
    let mut restored = base_restored(load_options);
    restored.product = product_id.to_string();
    restored.q2_game_library = Some(library.to_string());
    restored.map = if map.ends_with(".bsp") {
        map.to_string()
    } else {
        format!("maps/{map}.bsp")
    };
    restored.skill = settings.skill as u8;
    restored.mode = GameMode::from_str(&settings.mode).unwrap_or(GameMode::Singleplayer);
    restored.movement = GameFamily::Q2;
    restored.character = GameFamily::Q2;
    restored.character_model = "male".to_string();
    restored.seats = 1;
    restored.rules = Some(MatchRules::Standard);
    restored
}

/// A prepared classic-folder save. When `image` is set the engine
/// sidecar already agreed; otherwise the host runs the native-module
/// import for `imported` under `product_id`/`settings`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicFolderPrepare {
    pub image: Option<SaveImage>,
    pub folder: Vec<(String, Vec<u8>)>,
    pub product_id: Option<String>,
    pub settings: Option<Q2SavedSettings>,
    pub imported: Option<quake_persistence::q2_save_folder::Q2ClassicFolderImport>,
}

/// `prepareClassicFolder` in TS (sidecar agreement + product and
/// settings derivation over `store.read` output).
pub fn prepare_classic_folder(
    all: &[(String, Vec<u8>)],
    folder: &str,
    catalog: &InstalledCatalog,
    source_product: Option<&str>,
    running_product: &str,
) -> Result<ClassicFolderPrepare, String> {
    let files: Vec<(String, Vec<u8>)> = all
        .iter()
        .filter(|(name, _)| !is_engine_save_file(name))
        .cloned()
        .collect();
    let sidecar = all
        .iter()
        .find(|(name, _)| name.to_lowercase() == ENGINE_SIDECAR_NAME)
        .map(|(_, bytes)| bytes.clone());
    if let Some(sidecar) = sidecar {
        if let Some(image) = decode_save_sidecar(&sidecar, &q2_files_digest(&files)) {
            return Ok(ClassicFolderPrepare {
                image: Some(image),
                folder: files,
                product_id: None,
                settings: None,
                imported: None,
            });
        }
    }
    let imported = read_q2_classic_folder(&files).map_err(|error| error.message.clone())?;
    let game_directory = basename(&dirname(&dirname(folder)));
    let product = select_q2_save_product(
        catalog,
        "classic",
        Some(&game_directory),
        source_product,
        Some(running_product),
    )?;
    let cvars: HashMap<String, String> = imported
        .latched
        .iter()
        .map(|cvar| (cvar.name.clone(), cvar.value.clone()))
        .collect();
    let settings = q2_saved_settings(&cvars)?;
    Ok(ClassicFolderPrepare {
        image: None,
        folder: files,
        product_id: Some(product.expectation.id.clone()),
        settings: Some(settings),
        imported: Some(imported),
    })
}

/// A prepared rerelease-pak save.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleasePakPrepare {
    pub image: Option<SaveImage>,
    pub product_id: Option<String>,
    pub settings: Option<Q2SavedSettings>,
    pub imported: Option<Q2RereleaseNativeImport>,
}

/// `prepareRereleasePak` in TS (sidecar agreement + product and
/// settings derivation over `parseKexQ2SaveArchive` output).
pub fn prepare_rerelease_pak(
    compressed: &[u8],
    sidecar: Option<&[u8]>,
    pak_path: &str,
    catalog: &InstalledCatalog,
    source_product: Option<&str>,
    running_product: &str,
) -> Result<RereleasePakPrepare, String> {
    let archive = parse_kex_q2_save_archive(compressed).map_err(|error| error.message.clone())?;
    if let Some(sidecar) = sidecar {
        if let Some(image) = decode_save_sidecar(sidecar, &q2_files_digest(&archive.entries)) {
            return Ok(RereleasePakPrepare {
                image: Some(image),
                product_id: None,
                settings: None,
                imported: None,
            });
        }
    }
    let imported =
        read_q2_rerelease_pak(compressed).map_err(|error| error.message.clone())?;
    let game_directory = archive
        .info
        .game_directory
        .clone()
        .unwrap_or_else(|| basename(&dirname(&dirname(pak_path))));
    let product = select_q2_save_product(
        catalog,
        "rerelease",
        Some(&game_directory),
        source_product,
        Some(running_product),
    )?;
    let cvars: HashMap<String, String> = imported
        .latched_cvars
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let settings = q2_saved_settings(&cvars)?;
    Ok(RereleasePakPrepare {
        image: None,
        product_id: Some(product.expectation.id.clone()),
        settings: Some(settings),
        imported: Some(imported),
    })
}

/// The prepared save (`PreparedSave` in TS): the image plus the
/// restored launch options. `folder` carries the original files of
/// a Quake II save folder, which become the working `current`
/// folder once the load succeeds.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedSave {
    pub image: SaveImage,
    pub options: ApplicationOptions,
    pub folder: Option<Vec<(String, Vec<u8>)>>,
}

/// Host seam for the throwaway native-module run that produces the
/// checkpoint image (`loadApplicationContent` + simulation in TS).
/// The host owns content loading, guest callbacks, and the
/// simulation lifecycle.
pub trait OriginalSaveImportHost {
    /// Run the original QuakeC `progs.dat` on the Q1 save and return
    /// the checkpoint image.
    fn import_q1(
        &self,
        catalog: &InstalledCatalog,
        restored: &ApplicationOptions,
        data: &Q1SaveData,
    ) -> Result<SaveImage, String>;

    /// Run the original Quake II game module on the imported files
    /// and return the checkpoint image.
    fn import_q2(
        &self,
        catalog: &InstalledCatalog,
        load_options: &ApplicationOptions,
        product_id: &str,
        library: &str,
        imported: &Q2RereleaseNativeImport,
        settings: &Q2SavedSettings,
    ) -> Result<SaveImage, String>;

    /// Run the original Quake II game module on a classic folder
    /// import and return the checkpoint image.
    fn import_q2_classic(
        &self,
        catalog: &InstalledCatalog,
        load_options: &ApplicationOptions,
        product_id: &str,
        library: &str,
        imported: &quake_persistence::q2_save_folder::Q2ClassicFolderImport,
        settings: &Q2SavedSettings,
    ) -> Result<SaveImage, String>;
}

/// `prepareApplicationSave` in TS: route the path, shortcut shared
/// and sidecar-agreed saves, and run the native import through the
/// host otherwise. `file_bytes` supplies the save file for the
/// shared/Q1 branches; `folder_files` supplies `store.read` output
/// for the classic branch; `pak_bytes`/`pak_sidecar` supply the
/// rerelease pak bytes and its sidecar.
#[allow(clippy::too_many_arguments)]
pub fn prepare_application_save(
    load_options: &ApplicationOptions,
    catalog: &InstalledCatalog,
    host: &impl OriginalSaveImportHost,
    path: &str,
    source_product: Option<&str>,
    file_bytes: Option<&[u8]>,
    file_sidecar: Option<&[u8]>,
    folder_files: Option<&[(String, Vec<u8>)]>,
    pak_bytes: Option<&[u8]>,
    pak_sidecar: Option<&[u8]>,
    server_sibling_exists: bool,
) -> Result<PreparedSave, String> {
    let _ = source_product;
    match classify_save_path(path, server_sibling_exists) {
        SaveRoute::SavedGame => {
            let bytes = file_bytes.ok_or("Save file bytes are missing".to_string())?;
            let saved = read_saved_game(bytes, file_sidecar)?;
            match saved {
                SavedGame::Shared { image } => {
                    let mut options = load_options.clone();
                    options.authored_campaign_start = false;
                    Ok(PreparedSave {
                        image,
                        options,
                        folder: None,
                    })
                }
                SavedGame::Q1Source { data } => {
                    let product =
                        select_q1_save_product(catalog, &data, path, source_product)?;
                    let restored =
                        restored_q1_options(load_options, &product.expectation.id, &data)?;
                    let image = host.import_q1(catalog, &restored, &data)?;
                    Ok(PreparedSave {
                        image,
                        options: restored,
                        folder: None,
                    })
                }
            }
        }
        SaveRoute::ClassicFolder { folder } => {
            let all = folder_files.ok_or("Save folder files are missing".to_string())?;
            let prepared = prepare_classic_folder(
                all,
                &folder,
                catalog,
                source_product,
                &load_options.product,
            )?;
            if let Some(image) = prepared.image {
                let mut options = load_options.clone();
                options.authored_campaign_start = false;
                return Ok(PreparedSave {
                    image,
                    options,
                    folder: Some(prepared.folder),
                });
            }
            let product_id = prepared.product_id.expect("classic import has a product");
            let imported = prepared.imported.expect("classic import is present");
            let settings = prepared.settings.expect("classic settings are present");
            let restored = restored_q2_options(
                load_options,
                &product_id,
                "gamex86.dll",
                &imported.map,
                &settings,
            );
            let image = host.import_q2_classic(catalog, load_options, &product_id, "gamex86.dll", &imported, &settings)?;
            Ok(PreparedSave {
                image,
                options: restored,
                folder: Some(prepared.folder),
            })
        }
        SaveRoute::RereleasePak => {
            let compressed = pak_bytes.ok_or("Rerelease pak bytes are missing".to_string())?;
            let prepared = prepare_rerelease_pak(
                compressed,
                pak_sidecar,
                path,
                catalog,
                source_product,
                &load_options.product,
            )?;
            if let Some(image) = prepared.image {
                let mut options = load_options.clone();
                options.authored_campaign_start = false;
                return Ok(PreparedSave {
                    image,
                    options,
                    folder: None,
                });
            }
            let product_id = prepared.product_id.expect("pak import has a product");
            let imported = prepared.imported.expect("pak import is present");
            let settings = prepared.settings.expect("pak settings are present");
            let restored = restored_q2_options(
                load_options,
                &product_id,
                "game_x64.dll",
                &imported.map,
                &settings,
            );
            let image = host.import_q2(catalog, load_options, &product_id, "game_x64.dll", &imported, &settings)?;
            Ok(PreparedSave {
                image,
                options: restored,
                folder: None,
            })
        }
    }
}
