// SPDX-License-Identifier: GPL-2.0-or-later
//! Catalog-backed [`SceneAssetReader`] for the scene texture loader:
//! serves texture (and shader-script) bytes from an installed
//! product's loose roots and mounted archives, base-product chain
//! included, exactly the search the map installer mounts content by.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use quake_content::archive_open::{open_archive_file, OpenArchive};
use quake_content::catalog_index::{
    discover_installed_content_sync, SyncCatalogArchive, SyncCatalogProduct, SyncInstalledCatalog,
};
use quake_content::catalog_products::EXPECTED_PRODUCTS;
use quake_formats::PakReader;
use quake_render::resources::{
    Palette, ResolvedResourceReference, ResourceProvenance, ResourceResolution,
};
use quake_render::textures::{SceneAsset, SceneAssetReader};

/// Zero-copy read-only memory-mapped file backed by `libc::mmap` on Unix (Item 11).
pub struct MmapFile {
    #[cfg(unix)]
    ptr: *mut libc::c_void,
    #[cfg(unix)]
    len: usize,
    #[cfg(not(unix))]
    bytes: Vec<u8>,
}

// Safety: `MmapFile` is strictly read-only (`PROT_READ`, `MAP_PRIVATE`) for its entire lifetime.
#[cfg(unix)]
unsafe impl Send for MmapFile {}
#[cfg(unix)]
unsafe impl Sync for MmapFile {}

impl MmapFile {
    pub fn open(path: &str) -> Result<Self, String> {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let file = std::fs::File::open(path).map_err(|e| format!("mmap open {path}: {e}"))?;
            let meta = file
                .metadata()
                .map_err(|e| format!("mmap stat {path}: {e}"))?;
            let len = usize::try_from(meta.len()).map_err(|_| format!("mmap too large: {path}"))?;
            if len == 0 {
                return Ok(Self {
                    ptr: std::ptr::null_mut(),
                    len: 0,
                });
            }
            let ptr = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    len,
                    libc::PROT_READ,
                    libc::MAP_PRIVATE,
                    file.as_raw_fd(),
                    0,
                )
            };
            if ptr == libc::MAP_FAILED {
                return Err(format!("mmap failed for {path}"));
            }
            Ok(Self { ptr, len })
        }
        #[cfg(not(unix))]
        {
            let bytes = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
            Ok(Self { bytes })
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        #[cfg(unix)]
        {
            if self.len == 0 || self.ptr.is_null() {
                &[]
            } else {
                // Safety: `ptr` is valid, read-only, and mapped for `len` bytes until `Drop`.
                unsafe { std::slice::from_raw_parts(self.ptr as *const u8, self.len) }
            }
        }
        #[cfg(not(unix))]
        {
            &self.bytes
        }
    }
}

#[cfg(unix)]
impl Drop for MmapFile {
    fn drop(&mut self) {
        if !self.ptr.is_null() && self.len > 0 {
            unsafe {
                let _ = libc::munmap(self.ptr, self.len);
            }
            self.ptr = std::ptr::null_mut();
            self.len = 0;
        }
    }
}

/// Process-wide zero-copy `mmap` PAK archive with `O(1)` case-insensitive lookup.
struct SharedMmapPak {
    mmap: MmapFile,
    /// `lowercase_path -> (ordinal, original_path, offset, length)`.
    index: HashMap<String, (usize, String, usize, usize)>,
    all_paths: Vec<String>,
}

impl SharedMmapPak {
    fn open(path: &str) -> Result<Self, String> {
        let mmap = MmapFile::open(path)?;
        let reader = PakReader::parse(mmap.as_slice())?;
        let mut index = HashMap::with_capacity(reader.entries.len());
        let mut all_paths = Vec::with_capacity(reader.entries.len());
        for (ordinal, entry) in reader.entries.iter().enumerate() {
            let norm = entry.name.replace('\\', "/");
            let lower = norm.to_ascii_lowercase();
            let start = entry.offset as usize;
            let len = entry.length as usize;
            if start.saturating_add(len) <= mmap.as_slice().len() {
                index
                    .entry(lower)
                    .or_insert((ordinal, norm.clone(), start, len));
                all_paths.push(norm);
            }
        }
        Ok(Self {
            mmap,
            index,
            all_paths,
        })
    }

    fn read_entry(&self, lower_path: &str) -> Option<(usize, &str, &[u8])> {
        let (ordinal, orig, start, len) = self.index.get(lower_path)?;
        let slice = &self.mmap.as_slice()[*start..*start + *len];
        Some((*ordinal, orig.as_str(), slice))
    }
}

/// Process-wide cached ZIP/PK3/KPF archive with `O(1)` case-insensitive entry lookup.
struct SharedZipArchive {
    archive: Mutex<OpenArchive>,
    index: HashMap<String, (usize, String)>,
    all_paths: Vec<String>,
}

impl SharedZipArchive {
    fn open(path: &str, format: &str) -> Result<Self, String> {
        let decoded = open_archive_file(path, Some(format)).map_err(|e| e.message)?;
        let mut index = HashMap::new();
        let mut all_paths = Vec::new();
        for entry in decoded.entries() {
            if !entry.is_directory {
                let norm = entry.path.replace('\\', "/");
                let lower = norm.to_ascii_lowercase();
                index.entry(lower).or_insert((entry.ordinal, norm.clone()));
                all_paths.push(norm);
            }
        }
        Ok(Self {
            archive: Mutex::new(decoded),
            index,
            all_paths,
        })
    }

    fn read_entry(&self, lower_path: &str) -> Result<Option<(usize, String, Vec<u8>)>, String> {
        let Some((ordinal, orig)) = self.index.get(lower_path) else {
            return Ok(None);
        };
        let guard = self
            .archive
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let bytes = guard
            .read_entry(*ordinal)
            .map_err(|error| error.message.clone())?;
        Ok(Some((*ordinal, orig.clone(), bytes)))
    }
}

enum CachedArchiveEntry {
    Pak(Arc<SharedMmapPak>),
    Zip(Arc<SharedZipArchive>),
    Failed,
}

fn global_archive_cache() -> &'static Mutex<HashMap<String, CachedArchiveEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CachedArchiveEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get_or_open_cached_archive(archive_path: &str, format: &str) -> Option<CachedArchiveEntry> {
    let mut cache = global_archive_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = cache.get(archive_path) {
        return match existing {
            CachedArchiveEntry::Pak(p) => Some(CachedArchiveEntry::Pak(Arc::clone(p))),
            CachedArchiveEntry::Zip(z) => Some(CachedArchiveEntry::Zip(Arc::clone(z))),
            CachedArchiveEntry::Failed => None,
        };
    }
    let is_pak =
        format.eq_ignore_ascii_case("pak") || archive_path.to_ascii_lowercase().ends_with(".pak");
    let opened = if is_pak {
        match SharedMmapPak::open(archive_path) {
            Ok(pak) => CachedArchiveEntry::Pak(Arc::new(pak)),
            Err(_) => match SharedZipArchive::open(archive_path, format) {
                Ok(zip) => CachedArchiveEntry::Zip(Arc::new(zip)),
                Err(_) => CachedArchiveEntry::Failed,
            },
        }
    } else {
        match SharedZipArchive::open(archive_path, format) {
            Ok(zip) => CachedArchiveEntry::Zip(Arc::new(zip)),
            Err(_) => CachedArchiveEntry::Failed,
        }
    };
    let ret = match &opened {
        CachedArchiveEntry::Pak(p) => Some(CachedArchiveEntry::Pak(Arc::clone(p))),
        CachedArchiveEntry::Zip(z) => Some(CachedArchiveEntry::Zip(Arc::clone(z))),
        CachedArchiveEntry::Failed => None,
    };
    cache.insert(archive_path.to_string(), opened);
    ret
}

/// Scene asset reader over one catalog product chain backed by process-wide zero-copy `mmap`
/// PAK caches and `Arc`-shared PK3/KPF indices (Item 11).
#[derive(Clone)]
pub struct CatalogSceneAssetReader {
    chain: Vec<SyncCatalogProduct>,
    root_archives: Vec<SyncCatalogArchive>,
}

impl CatalogSceneAssetReader {
    /// Primary product ID at the head of this mount chain.
    pub fn product_id(&self) -> &str {
        self.chain
            .first()
            .map(|p| p.expectation_id.as_str())
            .unwrap_or("")
    }

    /// Discover the catalog under `corpus_root`/`user_root` and keep
    /// `product_id`'s mount chain (product first, then base products).
    pub fn new(
        corpus_root: &str,
        user_root: Option<&str>,
        product_id: &str,
    ) -> Result<Self, String> {
        let catalog =
            discover_installed_content_sync(corpus_root, user_root, EXPECTED_PRODUCTS, 0)?;
        Self::from_catalog(&catalog, product_id)
    }

    /// Build a reader from an already-discovered catalog without rescanning disk.
    pub fn from_catalog(catalog: &SyncInstalledCatalog, product_id: &str) -> Result<Self, String> {
        let mut chain = Vec::new();
        let mut visited_products = HashSet::new();
        let mut cursor = catalog
            .products
            .iter()
            .find(|product| product.expectation_id == product_id || product.id == product_id);
        while let Some(product) = cursor {
            if !visited_products.insert(product.id.clone()) {
                break;
            }
            chain.push(product.clone());
            cursor = product.base_product.as_deref().and_then(|base| {
                catalog
                    .products
                    .iter()
                    .find(|candidate| candidate.expectation_id == base || candidate.id == base)
            });
        }
        if chain.is_empty() {
            return Err(format!("Unknown catalog product: {product_id}"));
        }
        // Attach edition root archives (`QuakeEX.kpf` / `Q2Game.kpf`) for rerelease products
        // so enhanced rerelease fonts, models, textures, and sounds resolve automatically.
        let mut root_archives = Vec::new();
        let mut seen_root = HashSet::new();
        for product in &chain {
            if product.edition == "rerelease"
                || product.content_directory.split('/').nth(1) == Some("rerelease")
            {
                let kpf = if product.family == "q1" {
                    "quakeex.kpf"
                } else if product.family == "q2" {
                    "q2game.kpf"
                } else {
                    continue;
                };
                for archive in &catalog.root_archives {
                    let base = std::path::Path::new(&archive.path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if base == kpf && seen_root.insert(archive.path.clone()) {
                        root_archives.push(archive.clone());
                    }
                }
            }
        }
        Ok(Self {
            chain,
            root_archives,
        })
    }

    /// Decoded palette for a game family from this chain
    /// (`gfx/palette.lmp` for Q1, `pics/colormap.pcx` for Q2).
    pub fn palette(
        &self,
        family: quake_contracts::content::GameFamily,
    ) -> Result<Option<std::rc::Rc<Palette>>, String> {
        let Some(path) = quake_app::app_assets::palette_path(family) else {
            return Ok(None);
        };
        let Some(asset) = self.read(path)? else {
            return Err(quake_app::app_assets::palette_missing(family));
        };
        let provider = quake_app::app_assets::palette_for(
            family,
            Some(&quake_app::app_assets::PaletteAsset {
                bytes: asset.bytes,
                reference_id: path.to_string(),
            }),
        )?;
        Ok(provider.map(|provider| {
            std::rc::Rc::new(Palette {
                colors: provider.colors,
                source: reference(
                    path,
                    path,
                    ResourceProvenance::Loose {
                        mount: String::new(),
                        member_path: path.to_string(),
                    },
                    768,
                ),
            })
        }))
    }

    fn read_from_archive(
        &self,
        archive_path: &str,
        format: &str,
        path: &str,
    ) -> Result<Option<SceneAsset>, String> {
        let Some(cached) = get_or_open_cached_archive(archive_path, format) else {
            return Ok(None);
        };
        let lower = path.to_ascii_lowercase();
        let (ordinal, member_path, bytes) = match cached {
            CachedArchiveEntry::Pak(pak) => {
                let Some((ord, orig, slice)) = pak.read_entry(&lower) else {
                    return Ok(None);
                };
                (ord, orig.to_string(), slice.to_vec())
            }
            CachedArchiveEntry::Zip(zip) => {
                let Some((ord, orig, bytes)) = zip.read_entry(&lower)? else {
                    return Ok(None);
                };
                (ord, orig, bytes)
            }
            CachedArchiveEntry::Failed => return Ok(None),
        };
        Ok(Some(SceneAsset {
            source: quake_render::resources::RendererImageSource::Resource {
                resource: reference(
                    path,
                    path,
                    ResourceProvenance::Archive {
                        mount: archive_path.to_string(),
                        member_path,
                        member_index: ordinal as u64,
                    },
                    bytes.len() as u64,
                ),
            },
            bytes,
        }))
    }

    /// Parallel multi-core asset prefetch (Item 11): reads a batch of paths concurrently
    /// across CPU cores using `std::thread::scope` and returns all found byte payloads.
    pub fn prefetch_paths(&self, paths: &[String]) -> HashMap<String, Vec<u8>> {
        if paths.is_empty() {
            return HashMap::new();
        }
        if paths.len() <= 2 {
            let mut out = HashMap::with_capacity(paths.len());
            for p in paths {
                if let Ok(Some(asset)) = self.read(p) {
                    out.insert(p.clone(), asset.bytes);
                }
            }
            return out;
        }
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(2, 8)
            .min(paths.len());
        let chunk_len = paths.len().div_ceil(threads);
        let parts: Vec<Vec<(String, Vec<u8>)>> = std::thread::scope(|scope| {
            let handles: Vec<_> = paths
                .chunks(chunk_len)
                .map(|chunk| {
                    scope.spawn(move || {
                        let mut local = Vec::with_capacity(chunk.len());
                        for p in chunk {
                            if let Ok(Some(asset)) = self.read(p) {
                                local.push((p.clone(), asset.bytes));
                            }
                        }
                        local
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        let mut out = HashMap::with_capacity(paths.len());
        for part in parts {
            for (k, v) in part {
                out.insert(k, v);
            }
        }
        out
    }
}

fn reference(
    id: &str,
    requested_path: &str,
    provenance: ResourceProvenance,
    byte_length: u64,
) -> ResolvedResourceReference {
    ResolvedResourceReference {
        id: id.to_string(),
        requested_path: requested_path.to_string(),
        provenance,
        digest: String::new(),
        byte_length,
        resolution: ResourceResolution::DefaultOrder {
            plan: "catalog".to_string(),
            rank: 0,
        },
    }
}

impl CatalogSceneAssetReader {
    /// Read all matching occurrences of `path` across `root_archives` and `chain`
    /// from lowest precedence (`QuakeEX.kpf` / `Q2Game.kpf` root archives, then base
    /// product `pak0..pakN` + loose files) to highest precedence (active product + user
    /// overrides), so callers like KEX localization can merge base and override tables.
    pub fn read_all_layered(&self, path: &str) -> Vec<Vec<u8>> {
        let normalized = path.replace('\\', "/");
        if normalized.is_empty()
            || normalized.contains('\0')
            || normalized.starts_with('/')
            || normalized
                .split('/')
                .any(|part| part == ".." || part == ".")
            || (normalized.len() >= 2
                && normalized.as_bytes()[0].is_ascii_alphabetic()
                && normalized.as_bytes()[1] == b':')
        {
            return Vec::new();
        }
        let mut out = Vec::new();
        for archive in self.root_archives.iter().rev() {
            if let Ok(Some(asset)) =
                self.read_from_archive(&archive.path, &archive.format, &normalized)
            {
                out.push(asset.bytes);
            }
        }
        for product in self.chain.iter().rev() {
            for archive in product.archives.iter().rev() {
                if let Ok(Some(asset)) =
                    self.read_from_archive(&archive.path, &archive.format, &normalized)
                {
                    out.push(asset.bytes);
                }
            }
            if let Some(root) = product.loose_root.as_deref() {
                let loose = std::path::Path::new(root).join(&normalized);
                if let Ok(bytes) = std::fs::read(&loose) {
                    out.push(bytes);
                }
            }
            for archive in product.user_archives.iter().rev() {
                if let Ok(Some(asset)) =
                    self.read_from_archive(&archive.path, &archive.format, &normalized)
                {
                    out.push(asset.bytes);
                }
            }
            if let Some(root) = product.user_root.as_deref() {
                let loose = std::path::Path::new(root).join(&normalized);
                if let Ok(bytes) = std::fs::read(&loose) {
                    out.push(bytes);
                }
            }
        }
        out
    }

    fn list_chain(&self, prefix: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut push_unique = |path: String| {
            if seen.insert(path.clone()) {
                out.push(path);
            }
        };
        let norm_prefix = prefix
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_ascii_lowercase();
        fn walk_loose_dir(
            base_root: &std::path::Path,
            dir: &std::path::Path,
            norm_prefix: &str,
            push: &mut dyn FnMut(String),
        ) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_dir() {
                    walk_loose_dir(base_root, &path, norm_prefix, push);
                } else if ft.is_file() {
                    if let Ok(rel) = path.strip_prefix(base_root) {
                        let rel_str = rel
                            .to_string_lossy()
                            .replace('\\', "/")
                            .trim_start_matches('/')
                            .to_string();
                        if rel_str.to_ascii_lowercase().starts_with(norm_prefix) {
                            push(rel_str);
                        }
                    }
                }
            }
        }
        for product in &self.chain {
            for root in [product.loose_root.as_deref(), product.user_root.as_deref()]
                .into_iter()
                .flatten()
            {
                let base_root = std::path::Path::new(root);
                let start_dir = if norm_prefix.is_empty() {
                    base_root.to_path_buf()
                } else if norm_prefix.ends_with('/') {
                    base_root.join(norm_prefix.trim_end_matches('/'))
                } else {
                    match norm_prefix.rfind('/') {
                        Some(idx) => base_root.join(&norm_prefix[..idx]),
                        None => base_root.to_path_buf(),
                    }
                };
                walk_loose_dir(base_root, &start_dir, &norm_prefix, &mut push_unique);
            }
            for archive_mount in product.archives.iter().chain(product.user_archives.iter()) {
                let Some(cached) =
                    get_or_open_cached_archive(&archive_mount.path, &archive_mount.format)
                else {
                    continue;
                };
                let paths: &[String] = match &cached {
                    CachedArchiveEntry::Pak(p) => &p.all_paths,
                    CachedArchiveEntry::Zip(z) => &z.all_paths,
                    CachedArchiveEntry::Failed => continue,
                };
                for path in paths {
                    if path.to_ascii_lowercase().starts_with(&norm_prefix) {
                        push_unique(path.clone());
                    }
                }
            }
        }
        for archive_mount in &self.root_archives {
            let Some(cached) =
                get_or_open_cached_archive(&archive_mount.path, &archive_mount.format)
            else {
                continue;
            };
            let paths: &[String] = match &cached {
                CachedArchiveEntry::Pak(p) => &p.all_paths,
                CachedArchiveEntry::Zip(z) => &z.all_paths,
                CachedArchiveEntry::Failed => continue,
            };
            for path in paths {
                if path.to_ascii_lowercase().starts_with(&norm_prefix) {
                    push_unique(path.clone());
                }
            }
        }
        out.sort();
        out
    }
}

impl SceneAssetReader for CatalogSceneAssetReader {
    fn read(&self, path: &str) -> Result<Option<SceneAsset>, String> {
        let normalized = path.replace('\\', "/");
        if normalized.is_empty()
            || normalized.contains('\0')
            || normalized.starts_with('/')
            || normalized
                .split('/')
                .any(|part| part == ".." || part == ".")
            || (normalized.len() >= 2
                && normalized.as_bytes()[0].is_ascii_alphabetic()
                && normalized.as_bytes()[1] == b':')
        {
            return Ok(None);
        }
        for product in &self.chain {
            // User overrides take precedence over base loose content.
            for root in [product.user_root.as_deref(), product.loose_root.as_deref()]
                .into_iter()
                .flatten()
            {
                let loose = std::path::Path::new(root).join(&normalized);
                if loose.is_file() {
                    let bytes =
                        std::fs::read(&loose).map_err(|error| format!("{path}: {error}"))?;
                    return Ok(Some(SceneAsset {
                        source: quake_render::resources::RendererImageSource::Resource {
                            resource: reference(
                                path,
                                path,
                                ResourceProvenance::Loose {
                                    mount: root.to_string(),
                                    member_path: normalized.clone(),
                                },
                                bytes.len() as u64,
                            ),
                        },
                        bytes,
                    }));
                }
            }
            // User archives take precedence over base archives (already ordered highest-first).
            for archive in product.user_archives.iter().chain(product.archives.iter()) {
                if let Some(asset) =
                    self.read_from_archive(&archive.path, &archive.format, &normalized)?
                {
                    return Ok(Some(asset));
                }
            }
        }
        for archive in &self.root_archives {
            if let Some(asset) =
                self.read_from_archive(&archive.path, &archive.format, &normalized)?
            {
                return Ok(Some(asset));
            }
        }
        Ok(None)
    }

    fn list(&self, prefix: &str) -> Vec<String> {
        self.list_chain(prefix)
    }
}
