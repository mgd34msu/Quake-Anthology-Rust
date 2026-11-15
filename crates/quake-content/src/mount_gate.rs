
// ---------------------------------------------------------------------------
// Mounts resource gate
// ---------------------------------------------------------------------------
//
// Port of `canDownloadResource` (`content/mounts/index.ts`): Q2 archive
// members under `maps/` cannot be downloaded.

/// Whether a resource may be downloaded.
pub fn can_download_resource(content_identity: &str, provenance_kind: &str, requested_path: &str) -> bool {
    !(content_identity.starts_with("q2:")
        && provenance_kind == "archive"
        && requested_path.to_ascii_lowercase().starts_with("maps/"))
}

// ---------------------------------------------------------------------------
// Mounted content core (`content/mounts/index.ts` `MountedContent`)
// ---------------------------------------------------------------------------
//
// Synchronous core over in-memory archive members and loose filesystem
// roots: resolve/read/exists/list in mount order, with the pure-policy and
// demo gates. Archive payloads are held as bytes (the file-backed
// `OpenArchive` layer is `archive_open.rs`); loose reads go through the
// `crate::paths` helpers.

use quake_contracts::content::{
    create_content_digest, create_resource_id, MountIdentity, ResourceProvenance, ResourceResolution,
};

use crate::paths::{find_content_path, is_missing_file, normalize_resource_path};

/// `digestBytes` in `mounts/index.ts`: SHA-256 hex as a content digest.
pub fn digest_bytes(bytes: &[u8]) -> String {
    create_content_digest(&sha256_hex(bytes))
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90fffaa3, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_length = (bytes.len() as u64).wrapping_mul(8);
    let mut message = bytes.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_be_bytes());
    for chunk in message.chunks_exact(64) {
        let mut w = [0u32; 64];
        for index in 0..16 {
            w[index] = u32::from_be_bytes([
                chunk[4 * index],
                chunk[4 * index + 1],
                chunk[4 * index + 2],
                chunk[4 * index + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7) ^ w[index - 15].rotate_right(18) ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17) ^ w[index - 2].rotate_right(19) ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f_value, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f_value) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA256_K[index]).wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f_value;
            f_value = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f_value);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|value| format!("{value:08x}")).collect()
}

/// `\.(?:cfg|menu|game|dm_68|dat)$/i` in `mounts/index.ts`.
fn pure_loose_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".cfg", ".menu", ".game", ".dm_68", ".dat"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

/// An archive or loose mount (`ContentMount` in `contracts/content.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum MountKind {
    Archive {
        archive_path: String,
        archive_digest: String,
        format: String,
    },
    Loose {
        root_path: String,
    },
}

/// A mounted source with its identity (`user` marks a scoped overlay mount).
#[derive(Clone, Debug, PartialEq)]
pub struct Mount {
    pub identity: MountIdentity,
    pub kind: MountKind,
    pub user: bool,
}

/// A prefix-specific mount order (`prefixOrders` entries).
#[derive(Clone, Debug, PartialEq)]
pub struct PrefixOrder {
    pub prefix: String,
    pub mounts: Vec<String>,
}

/// A mount plan (`ResolvedMountPlan`).
#[derive(Clone, Debug, PartialEq)]
pub struct MountPlan {
    pub id: String,
    pub mounts: Vec<Mount>,
    pub default_order: Vec<String>,
    pub prefix_orders: Vec<PrefixOrder>,
}

/// A resource link: paths under `source_prefix` resolve in one loose mount.
#[derive(Clone, Debug, PartialEq)]
pub struct ResourceLink {
    pub source_prefix: String,
    pub mount: String,
    pub target_prefix: String,
}

/// Open options (`OpenMountOptions`): pure policy, demo restriction, links.
#[derive(Clone, Debug)]
pub struct MountOptions {
    pub pure_archives: Vec<String>,
    pub q3_demo: bool,
    pub links: Vec<ResourceLink>,
    /// Loose comparison (default case-insensitive, like the TS default).
    pub loose_case_insensitive: bool,
}

impl Default for MountOptions {
    fn default() -> Self {
        Self {
            pure_archives: Vec::new(),
            q3_demo: false,
            links: Vec::new(),
            loose_case_insensitive: true,
        }
    }
}

/// Content supplied for one mount at open time.
pub enum SourceInput {
    Archive {
        mount_index: usize,
        members: Vec<(String, Vec<u8>)>,
    },
    Loose {
        mount_index: usize,
    },
}

struct ArchiveMember {
    path: String,
    bytes: Vec<u8>,
    ordinal: usize,
}

enum MountSource {
    Archive {
        mount: usize,
        members: Vec<ArchiveMember>,
    },
    Loose {
        mount: usize,
    },
}

/// A resolved resource (`ResolvedResourceReference`).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedResource {
    pub id: String,
    pub requested_path: String,
    pub provenance: ResourceProvenance,
    pub digest: String,
    pub byte_length: i64,
    pub resolution: ResourceResolution,
}

/// An opened resource with its bytes (`OpenedResource`).
#[derive(Clone, Debug, PartialEq)]
pub struct OpenedResource {
    pub reference: ResolvedResource,
    pub bytes: Vec<u8>,
}

struct ReadOutput {
    bytes: Vec<u8>,
    member_path: String,
    member_index: Option<usize>,
}

/// `validateOrder` in `mounts/index.ts`.
fn validate_order(order: &[String], mounts: &std::collections::HashMap<String, usize>) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for id in order {
        if !mounts.contains_key(id) {
            return Err(format!("Mount order refers to unknown mount: {id}"));
        }
        if seen.contains(id) {
            return Err(format!("Mount order repeats mount: {id}"));
        }
        seen.insert(id.clone());
    }
    if seen.len() != mounts.len() {
        return Err("Mount order must include every fallback mount".to_string());
    }
    Ok(())
}

/// `pureOrder` in `mounts/index.ts`: verified pure archives front the order.
fn pure_order(order: &[String], mounts: &[Mount], pure: &[String]) -> Vec<String> {
    if pure.is_empty() {
        return order.to_vec();
    }
    let mut remaining = order.to_vec();
    let mut first = Vec::new();
    for digest in pure {
        let position = remaining.iter().position(|id| {
            mounts.iter().find(|mount| &mount.identity.id == id).is_some_and(|mount| match &mount.kind {
                MountKind::Archive { archive_digest, .. } => archive_digest == digest,
                MountKind::Loose { .. } => false,
            })
        });
        if let Some(at) = position {
            first.push(remaining.remove(at));
        }
    }
    first.extend(remaining);
    first
}

/// `resolveMountPlan` in `mounts/index.ts` (without archive opening).
pub fn resolve_mount_plan(plan: &MountPlan, options: &MountOptions) -> Result<MountPlan, String> {
    let mut index = std::collections::HashMap::new();
    for (at, mount) in plan.mounts.iter().enumerate() {
        if index.contains_key(&mount.identity.id) {
            return Err(format!("Repeated mount identity: {}", mount.identity.id));
        }
        index.insert(mount.identity.id.clone(), at);
    }
    validate_order(&plan.default_order, &index)?;
    for order in &plan.prefix_orders {
        normalize_resource_path(order.prefix.trim_end_matches('/'))?;
        validate_order(&order.mounts, &index)?;
    }
    for link in &options.links {
        let targets_loose = plan
            .mounts
            .iter()
            .find(|mount| mount.identity.id == link.mount)
            .map(|mount| matches!(mount.kind, MountKind::Loose { .. }))
            .unwrap_or(false);
        if !targets_loose {
            return Err(format!("Link must target a mounted loose root: {}", link.mount));
        }
        normalize_resource_path(link.source_prefix.trim_end_matches('/'))?;
        if !link.target_prefix.is_empty() {
            normalize_resource_path(link.target_prefix.trim_end_matches('/'))?;
        }
    }
    let available: Vec<&str> = plan
        .mounts
        .iter()
        .filter_map(|mount| match &mount.kind {
            MountKind::Archive { archive_digest, .. } => Some(archive_digest.as_str()),
            MountKind::Loose { .. } => None,
        })
        .collect();
    for digest in &options.pure_archives {
        if !available.contains(&digest.as_str()) {
            return Err(format!("Required pure archive is missing: {digest}"));
        }
    }
    Ok(MountPlan {
        id: plan.id.clone(),
        mounts: plan.mounts.clone(),
        default_order: pure_order(&plan.default_order, &plan.mounts, &options.pure_archives),
        prefix_orders: plan
            .prefix_orders
            .iter()
            .map(|order| PrefixOrder {
                prefix: order.prefix.clone(),
                mounts: pure_order(&order.mounts, &plan.mounts, &options.pure_archives),
            })
            .collect(),
    })
}

/// Mounted content (`MountedContent`): ordered resolution over archive
/// members and loose roots. A selected plan owns its sources; no
/// process-global search path is mutated.
pub struct MountedContent {
    plan_id: String,
    mounts: Vec<Mount>,
    default_order: Vec<String>,
    prefix_orders: Vec<PrefixOrder>,
    links: Vec<ResourceLink>,
    sources: Vec<MountSource>,
    pure_archives: Vec<String>,
    q3_demo: bool,
    loose_case_insensitive: bool,
    opened: Vec<ResolvedResource>,
}

impl MountedContent {
    pub fn open_plan(
        plan: MountPlan,
        inputs: Vec<SourceInput>,
        options: MountOptions,
    ) -> Result<Self, String> {
        let resolved = resolve_mount_plan(&plan, &options)?;
        let mut sources = Vec::new();
        for input in inputs {
            match input {
                SourceInput::Archive { mount_index, members } => {
                    let members = members
                        .into_iter()
                        .enumerate()
                        .map(|(ordinal, (path, bytes))| ArchiveMember { path, bytes, ordinal })
                        .collect();
                    sources.push(MountSource::Archive { mount: mount_index, members });
                }
                SourceInput::Loose { mount_index } => sources.push(MountSource::Loose { mount: mount_index }),
            }
        }
        Ok(Self {
            plan_id: resolved.id.clone(),
            mounts: resolved.mounts,
            default_order: resolved.default_order,
            prefix_orders: resolved.prefix_orders,
            links: options.links.clone(),
            sources,
            pure_archives: options.pure_archives.clone(),
            q3_demo: options.q3_demo,
            loose_case_insensitive: options.loose_case_insensitive,
            opened: Vec::new(),
        })
    }

    pub fn opened_resources(&self) -> &[ResolvedResource] {
        &self.opened
    }

    /// Archive mounts referenced by successful reads (`referencedArchives`).
    pub fn referenced_archive_mounts(&self) -> Vec<&Mount> {
        let mut referenced = Vec::new();
        for resource in &self.opened {
            if let ResourceProvenance::Archive { mount, .. } = &resource.provenance {
                if let Some(found) = self.mounts.iter().find(|candidate| &candidate.identity == mount) {
                    if !referenced.iter().any(|seen: &&Mount| seen.identity == found.identity) {
                        referenced.push(found);
                    }
                }
            }
        }
        referenced
    }

    fn source_for(&self, mount_id: &str) -> Option<usize> {
        self.mounts
            .iter()
            .position(|mount| mount.identity.id == mount_id)
            .and_then(|at| self.sources.iter().position(|source| Self::source_mount(source) == Some(at)))
    }

    fn source_mount(source: &MountSource) -> Option<usize> {
        match source {
            MountSource::Archive { mount, .. } => Some(*mount),
            MountSource::Loose { mount } => Some(*mount),
        }
    }

    fn prefix_order(&self, requested: &str) -> Option<&PrefixOrder> {
        let lowered = requested.to_ascii_lowercase();
        self.prefix_orders
            .iter()
            .find(|order| lowered.starts_with(&order.prefix.to_ascii_lowercase()))
    }

    /// `#allowed` in `mounts/index.ts`.
    fn allowed(&self, source: &MountSource, member_path: &str) -> bool {
        let Some(mount_index) = Self::source_mount(source) else {
            return false;
        };
        let mount = &self.mounts[mount_index];
        if mount.user {
            return true;
        }
        if matches!(mount.kind, MountKind::Loose { .. }) && self.q3_demo && !pure_loose_path(member_path) {
            return false;
        }
        if self.pure_archives.is_empty() {
            return true;
        }
        match &mount.kind {
            MountKind::Archive { archive_digest, .. } => self.pure_archives.iter().any(|pure| pure == archive_digest),
            MountKind::Loose { .. } => pure_loose_path(member_path),
        }
    }

    /// `#readSource` in `mounts/index.ts`.
    fn read_source(&self, source: &MountSource, member_path: &str) -> Result<Option<ReadOutput>, String> {
        if !self.allowed(source, member_path) {
            return Ok(None);
        }
        match source {
            MountSource::Archive { mount, members } => {
                let mount = &self.mounts[*mount];
                let format = match &mount.kind {
                    MountKind::Archive { format, .. } => format,
                    MountKind::Loose { .. } => return Ok(None),
                };
                let matches: Vec<&ArchiveMember> = members
                    .iter()
                    .filter(|member| member.path.to_ascii_lowercase() == member_path.to_ascii_lowercase())
                    .collect();
                // PACK walks directory records forward; the Q3 ZIP index
                // replaces duplicate names.
                let member = if format == "pak" {
                    matches.first()
                } else {
                    matches.last()
                };
                match member {
                    Some(member) => Ok(Some(ReadOutput {
                        bytes: member.bytes.clone(),
                        member_path: member.path.clone(),
                        member_index: Some(member.ordinal),
                    })),
                    None => Ok(None),
                }
            }
            MountSource::Loose { mount } => {
                let root = match &self.mounts[*mount].kind {
                    MountKind::Loose { root_path } => root_path.clone(),
                    MountKind::Archive { .. } => return Ok(None),
                };
                let Some(path) = find_content_path(&root, member_path, self.loose_case_insensitive)? else {
                    return Ok(None);
                };
                let metadata = match std::fs::metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(error) if is_missing_file(&error) => return Ok(None),
                    Err(error) => return Err(error.to_string()),
                };
                if !metadata.is_file() {
                    return Ok(None);
                }
                let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
                let actual = path
                    .strip_prefix(std::path::Path::new(&root))
                    .map(|relative| {
                        relative
                            .to_str()
                            .unwrap_or(member_path)
                            .replace('\\', "/")
                    })
                    .unwrap_or_else(|_| member_path.to_string());
                Ok(Some(ReadOutput {
                    bytes,
                    member_path: actual,
                    member_index: None,
                }))
            }
        }
    }

    fn register(&mut self, resource: ResolvedResource) {
        let mount_id = match &resource.provenance {
            ResourceProvenance::Archive { mount, .. } => mount.id.clone(),
            ResourceProvenance::Loose { mount, .. } => mount.id.clone(),
        };
        let requested = resource.requested_path.clone();
        if let Some(existing) = self.opened.iter_mut().find(|entry| {
            let existing_id = match &entry.provenance {
                ResourceProvenance::Archive { mount, .. } => mount.id.clone(),
                ResourceProvenance::Loose { mount, .. } => mount.id.clone(),
            };
            existing_id == mount_id && entry.requested_path == requested
        }) {
            *existing = resource;
        } else {
            self.opened.push(resource);
        }
    }

    fn opened_resource(
        &mut self,
        requested: &str,
        read: ReadOutput,
        provenance: ResourceProvenance,
        resolution: ResourceResolution,
    ) -> OpenedResource {
        let digest = digest_bytes(&read.bytes);
        let byte_length = read.bytes.len() as i64;
        let id = create_resource_id(requested, &provenance, &digest, byte_length, &resolution);
        let reference = ResolvedResource {
            id,
            requested_path: requested.to_string(),
            provenance,
            digest,
            byte_length,
            resolution,
        };
        self.register(reference.clone());
        OpenedResource {
            reference,
            bytes: read.bytes,
        }
    }

    /// `open` in `mounts/index.ts`: user overlays first, then links, then
    /// prefix/default order. Unresolvable names are a miss (`None`).
    pub fn open(&mut self, path: &str) -> Result<Option<OpenedResource>, String> {
        let requested = match normalize_resource_path(path) {
            Ok(requested) => requested,
            Err(_) => return Ok(None),
        };
        for (rank, id) in self.default_order.iter().enumerate() {
            let Some(source_index) = self.source_for(id) else {
                continue;
            };
            if (!self.mounts[Self::source_mount(&self.sources[source_index]).unwrap()].user) {
                continue;
            }
            let read = self.read_source(&self.sources[source_index], &requested)?;
            if let Some(read) = read {
                let provenance = self.provenance_for(source_index, read.member_index, &read.member_path);
                let resolution = ResourceResolution::DefaultOrder {
                    plan: self.plan_id.clone(),
                    rank: rank as i64,
                };
                return Ok(Some(self.opened_resource(&requested, read, provenance, resolution)));
            }
        }
        for link in self.links.clone() {
            if !requested.starts_with(&link.source_prefix) {
                continue;
            }
            let Some(source_index) = self.source_for(&link.mount) else {
                return Err(format!("Unknown link mount: {}", link.mount));
            };
            let target = normalize_resource_path(&format!(
                "{}{}",
                link.target_prefix,
                &requested[link.source_prefix.len()..]
            ))?;
            let read = self.read_source(&self.sources[source_index], &target)?;
            return Ok(read.map(|read| {
                let provenance = self.provenance_for(source_index, read.member_index, &read.member_path);
                let resolution = ResourceResolution::Link {
                    plan: self.plan_id.clone(),
                    source_prefix: link.source_prefix.clone(),
                    target_path: target.clone(),
                };
                self.opened_resource(&requested, read, provenance, resolution)
            }));
        }
        let prefix = self.prefix_order(&requested).map(|order| (order.prefix.clone(), order.mounts.clone()));
        let order = match &prefix {
            Some((_, mounts)) => mounts.clone(),
            None => self.default_order.clone(),
        };
        for (rank, id) in order.iter().enumerate() {
            let Some(source_index) = self.source_for(id) else {
                return Err(format!("Unknown mounted source: {id}"));
            };
            if self.mounts[Self::source_mount(&self.sources[source_index]).unwrap()].user {
                continue;
            }
            let read = self.read_source(&self.sources[source_index], &requested)?;
            if let Some(read) = read {
                let provenance = self.provenance_for(source_index, read.member_index, &read.member_path);
                let resolution = match &prefix {
                    Some((prefix, _)) => ResourceResolution::PrefixOrder {
                        plan: self.plan_id.clone(),
                        rank: rank as i64,
                        prefix: prefix.clone(),
                    },
                    None => ResourceResolution::DefaultOrder {
                        plan: self.plan_id.clone(),
                        rank: rank as i64,
                    },
                };
                return Ok(Some(self.opened_resource(&requested, read, provenance, resolution)));
            }
        }
        Ok(None)
    }

    fn provenance_for(
        &self,
        source_index: usize,
        member_index: Option<usize>,
        member_path: &str,
    ) -> ResourceProvenance {
        let mount_index = Self::source_mount(&self.sources[source_index]).expect("source mount");
        let mount = &self.mounts[mount_index];
        match &mount.kind {
            MountKind::Archive {
                archive_path,
                archive_digest,
                ..
            } => ResourceProvenance::Archive {
                mount: mount.identity.clone(),
                archive_path: archive_path.clone(),
                archive_digest: archive_digest.clone(),
                member_index: member_index.unwrap_or(0) as i64,
                member_path: member_path.to_string(),
            },
            MountKind::Loose { root_path } => ResourceProvenance::Loose {
                mount: mount.identity.clone(),
                root_path: root_path.clone(),
                member_path: member_path.to_string(),
            },
        }
    }

    /// `resolve` in `mounts/index.ts`.
    pub fn resolve(&mut self, path: &str) -> Result<Option<ResolvedResource>, String> {
        Ok(self.open(path)?.map(|opened| opened.reference))
    }

    /// `read` by path in `mounts/index.ts`.
    pub fn read_path(&mut self, path: &str) -> Result<Vec<u8>, String> {
        match self.open(path)? {
            Some(opened) => Ok(opened.bytes),
            None => Err(format!("Resource not found: {path}")),
        }
    }

    /// `read` by reference in `mounts/index.ts`: re-reads by provenance and
    /// verifies the bytes still match the resolution digest.
    pub fn read(&mut self, resource: &ResolvedResource) -> Result<Vec<u8>, String> {
        let source_index = match &resource.provenance {
            ResourceProvenance::Archive { mount, .. } => {
                self.source_for(&mount.id).ok_or_else(|| format!("Stale resource mount: {}", resource.id))?
            }
            ResourceProvenance::Loose { mount, .. } => {
                self.source_for(&mount.id).ok_or_else(|| format!("Stale resource mount: {}", resource.id))?
            }
        };
        let mount_index = Self::source_mount(&self.sources[source_index]).unwrap();
        let mount = self.mounts[mount_index].clone();
        match (&resource.provenance, &self.sources[source_index]) {
            (ResourceProvenance::Archive { member_index, member_path, archive_digest, .. }, MountSource::Archive { members, .. }) => {
                match &mount.kind {
                    MountKind::Archive { archive_digest: current, .. } if current == archive_digest => {}
                    _ => return Err(format!("Archive identity changed: {}", resource.id)),
                }
                let member = members
                    .iter()
                    .find(|candidate| candidate.ordinal as i64 == *member_index)
                    .filter(|candidate| &candidate.path == member_path)
                    .ok_or_else(|| format!("Archive member identity changed: {}", resource.id))?;
                if !self.allowed(&self.sources[source_index], &member.path) {
                    return Err(format!("Resource excluded by pure policy: {}", resource.requested_path));
                }
                let bytes = member.bytes.clone();
                if bytes.len() as i64 != resource.byte_length || digest_bytes(&bytes) != resource.digest {
                    return Err(format!("Resource bytes changed since resolution: {}", resource.requested_path));
                }
                self.register(resource.clone());
                Ok(bytes)
            }
            (ResourceProvenance::Loose { member_path, root_path, .. }, MountSource::Loose { .. }) => {
                match &mount.kind {
                    MountKind::Loose { root_path: current } if current == root_path => {}
                    _ => return Err(format!("Loose root identity changed: {}", resource.id)),
                }
                let read = self
                    .read_source(&self.sources[source_index], member_path)?
                    .ok_or_else(|| format!("Resource is no longer available: {}", resource.requested_path))?;
                if read.bytes.len() as i64 != resource.byte_length || digest_bytes(&read.bytes) != resource.digest {
                    return Err(format!("Resource bytes changed since resolution: {}", resource.requested_path));
                }
                self.register(resource.clone());
                Ok(read.bytes)
            }
            _ => Err(format!("Stale resource mount: {}", resource.id)),
        }
    }

    /// `exists` in `mounts/index.ts`: mount-order existence without reading
    /// or digesting bytes. Unlike `open`, an invalid path is a fault.
    pub fn exists(&self, path: &str) -> Result<bool, String> {
        let requested = normalize_resource_path(path)?;
        for id in &self.default_order {
            let Some(source_index) = self.source_for(id) else {
                continue;
            };
            if !self.mounts[Self::source_mount(&self.sources[source_index]).unwrap()].user {
                continue;
            }
            if self.probe(&self.sources[source_index], &requested)? {
                return Ok(true);
            }
        }
        for link in &self.links {
            if !requested.starts_with(&link.source_prefix) {
                continue;
            }
            let Some(source_index) = self.source_for(&link.mount) else {
                return Err(format!("Unknown link mount: {}", link.mount));
            };
            let target = normalize_resource_path(&format!(
                "{}{}",
                link.target_prefix,
                &requested[link.source_prefix.len()..]
            ))?;
            return self.probe(&self.sources[source_index], &target);
        }
        let prefix = self.prefix_order(&requested).map(|order| order.mounts.clone());
        let order = prefix.unwrap_or_else(|| self.default_order.clone());
        for id in &order {
            let Some(source_index) = self.source_for(id) else {
                return Err(format!("Unknown mounted source: {id}"));
            };
            if self.mounts[Self::source_mount(&self.sources[source_index]).unwrap()].user {
                continue;
            }
            if self.probe(&self.sources[source_index], &requested)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn probe(&self, source: &MountSource, member_path: &str) -> Result<bool, String> {
        if !self.allowed(source, member_path) {
            return Ok(false);
        }
        match source {
            MountSource::Archive { members, .. } => Ok(members
                .iter()
                .any(|member| member.path.to_ascii_lowercase() == member_path.to_ascii_lowercase())),
            MountSource::Loose { mount } => {
                let root = match &self.mounts[*mount].kind {
                    MountKind::Loose { root_path } => root_path.clone(),
                    MountKind::Archive { .. } => return Ok(false),
                };
                match find_content_path(&root, member_path, self.loose_case_insensitive)? {
                    Some(path) => Ok(std::fs::metadata(&path)
                        .map(|metadata| metadata.is_file())
                        .unwrap_or(false)),
                    None => Ok(false),
                }
            }
        }
    }

    /// `listFiles` in `mounts/index.ts`: Q3 `FS_ListFilteredFiles` without a
    /// filter, in selected mount and archive-directory order.
    pub fn list_files(&self, path: &str, extension: &str) -> Result<Vec<String>, String> {
        if path.len() >= 256
            || path
                .chars()
                .any(|character| character as u32 > 255 || character == '\0')
        {
            return Err("Q3 file listing exceeds source path representation".to_string());
        }
        let directory = path.trim_end_matches(|character| character == '/' || character == '\\');
        if !directory.is_empty() {
            normalize_resource_path(directory)?;
        }
        let depth = |value: &str| value.chars().filter(|character| *character == '/' || *character == '\\').count();
        let suffix = |name: &str| name.to_ascii_lowercase().ends_with(&extension.to_ascii_lowercase());
        let prefix = self
            .prefix_orders
            .iter()
            .find(|order| format!("{directory}/").to_ascii_lowercase().starts_with(&order.prefix.to_ascii_lowercase()))
            .map(|order| order.mounts.clone());
        let order = prefix.unwrap_or_else(|| self.default_order.clone());
        let mut names = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for id in &order {
            let Some(source_index) = self.source_for(id) else {
                return Err(format!("Unknown mounted source: {id}"));
            };
            let source = &self.sources[source_index];
            match source {
                MountSource::Archive { members, .. } => {
                    for member in members {
                        let name = &member.path;
                        if !self.allowed(source, name)
                            || depth(name).saturating_sub(depth(path)) > 2
                            || directory.len() > name.rfind(|character| character == '/' || character == '\\').unwrap_or(0)
                            || !name
                                .get(..directory.len())
                                .map(|head| head.eq_ignore_ascii_case(directory))
                                .unwrap_or(false)
                            || !suffix(name)
                        {
                            continue;
                        }
                        let child = if directory.is_empty() {
                            name.clone()
                        } else {
                            name.get(directory.len() + 1..).unwrap_or("").to_string()
                        };
                        if names.len() < 4095 && seen.insert(child.to_ascii_lowercase()) {
                            names.push(child);
                        }
                    }
                }
                MountSource::Loose { mount } => {
                    let (root, user) = match &self.mounts[*mount].kind {
                        MountKind::Loose { root_path } => (root_path.clone(), self.mounts[*mount].user),
                        MountKind::Archive { .. } => continue,
                    };
                    if !user && (self.q3_demo || !self.pure_archives.is_empty()) {
                        continue;
                    }
                    let location = if directory.is_empty() {
                        std::path::PathBuf::from(&root)
                    } else {
                        match find_content_path(&root, directory, self.loose_case_insensitive)? {
                            Some(location) => location,
                            None => continue,
                        }
                    };
                    let entries = match std::fs::read_dir(&location) {
                        Ok(entries) => entries,
                        Err(error) if is_missing_file(&error) => continue,
                        Err(error) => return Err(error.to_string()),
                    };
                    for entry in entries {
                        let entry = entry.map_err(|error| error.to_string())?;
                        let file_type = entry.file_type().map_err(|error| error.to_string())?;
                        if file_type.is_symlink() {
                            continue;
                        }
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if (extension == "/") != file_type.is_dir() || (extension != "/" && !suffix(&name)) {
                            continue;
                        }
                        if names.len() < 4095 && seen.insert(name.to_ascii_lowercase()) {
                            names.push(name);
                        }
                    }
                }
            }
        }
        Ok(names)
    }
}

#[cfg(test)]
mod tests_cdl {
    use super::*;

    #[test]
    fn gate() {
        assert!(!can_download_resource("q2:base", "archive", "maps/e1m1.bsp"));
        assert!(!can_download_resource("q2:base", "archive", "Maps/E1M1.bsp"));
        assert!(can_download_resource("q2:base", "archive", "models/x.md2"));
        assert!(can_download_resource("q2:base", "loose", "maps/e1m1.bsp"));
        assert!(can_download_resource("q1:base", "archive", "maps/e1m1.bsp"));
        assert!(can_download_resource("q3:base", "archive", "maps/e1m1.bsp"));
    }
}

#[cfg(test)]
mod tests_mounted {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "quake-mount-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn identity(id: &str, generation: i64) -> MountIdentity {
        MountIdentity {
            id: id.to_string(),
            content: "q3:base:demo:1".to_string(),
            generation,
        }
    }

    fn archive_mount(id: &str, format: &str) -> Mount {
        Mount {
            identity: identity(id, 1),
            kind: MountKind::Archive {
                archive_path: format!("{id}.pk3"),
                archive_digest: digest_bytes(id.as_bytes()),
                format: format.to_string(),
            },
            user: false,
        }
    }

    fn loose_mount(id: &str, root: &str, user: bool) -> Mount {
        Mount {
            identity: identity(id, 1),
            kind: MountKind::Loose {
                root_path: root.to_string(),
            },
            user,
        }
    }

    #[test]
    fn sha256_vectors() {
        assert_eq!(
            digest_bytes(b""),
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            digest_bytes(b"abc"),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            digest_bytes(b"hello"),
            "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(
            digest_bytes(b"hello world"),
            "sha256:b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );
    }

    #[test]
    fn digest_pure_path() {
        assert!(pure_loose_path("x.cfg"));
        assert!(pure_loose_path("X/DAT.DAT"));
        assert!(pure_loose_path("a.menu"));
        assert!(pure_loose_path("a.game"));
        assert!(pure_loose_path("a.dm_68"));
        assert!(!pure_loose_path("a.bsp"));
        assert!(!pure_loose_path("a.cfgx"));
    }

    #[test]
    fn order_validation() {
        let mounts = vec![archive_mount("a", "zip"), loose_mount("l", "/tmp", false)];
        let plan = MountPlan {
            id: "p".to_string(),
            mounts: mounts.clone(),
            default_order: vec!["a".to_string(), "l".to_string()],
            prefix_orders: vec![],
        };
        assert!(resolve_mount_plan(&plan, &MountOptions::default()).is_ok());
        let bad = MountPlan {
            default_order: vec!["a".to_string()],
            ..plan.clone()
        };
        assert!(resolve_mount_plan(&bad, &MountOptions::default()).is_err());
        let dup = MountPlan {
            default_order: vec!["a".to_string(), "a".to_string(), "l".to_string()],
            ..plan.clone()
        };
        assert!(resolve_mount_plan(&dup, &MountOptions::default()).is_err());
        let missing_pure = MountOptions {
            pure_archives: vec![digest_bytes(b"absent")],
            ..MountOptions::default()
        };
        assert!(resolve_mount_plan(&plan, &missing_pure).is_err());
        let pure = MountOptions {
            pure_archives: vec![digest_bytes(b"a")],
            ..MountOptions::default()
        };
        let resolved = resolve_mount_plan(&plan, &pure).unwrap();
        assert_eq!(resolved.default_order, vec!["a".to_string(), "l".to_string()]);
    }

    #[test]
    fn resolve_read_exists_list() {
        let root = scratch("core");
        fs::create_dir_all(root.join("maps")).unwrap();
        fs::write(root.join("maps/loose.bsp"), b"loose-bytes").unwrap();
        fs::write(root.join("base.cfg"), b"cfg-bytes").unwrap();
        let root_str = root.to_str().unwrap().to_string();
        let plan = MountPlan {
            id: "plan".to_string(),
            mounts: vec![
                archive_mount("arch", "pak"),
                loose_mount("loose", &root_str, false),
            ],
            default_order: vec!["arch".to_string(), "loose".to_string()],
            prefix_orders: vec![],
        };
        let mut content = MountedContent::open_plan(
            plan,
            vec![
                SourceInput::Archive {
                    mount_index: 0,
                    members: vec![
                        ("maps/shared.bsp".to_string(), b"archive-bytes".to_vec()),
                        ("docs/readme.txt".to_string(), b"readme".to_vec()),
                    ],
                },
                SourceInput::Loose { mount_index: 1 },
            ],
            MountOptions::default(),
        )
        .unwrap();
        let reference = content.resolve("maps/shared.bsp").unwrap().unwrap();
        assert_eq!(reference.byte_length, 13);
        assert_eq!(content.read_path("maps/shared.bsp").unwrap(), b"archive-bytes");
        assert_eq!(content.read(&reference).unwrap(), b"archive-bytes");
        assert_eq!(content.read_path("maps/loose.bsp").unwrap(), b"loose-bytes");
        assert!(content.open("../escape").unwrap().is_none());
        assert!(content.exists("maps/shared.bsp").unwrap());
        assert!(content.exists("maps/loose.bsp").unwrap());
        assert!(!content.exists("maps/missing.bsp").unwrap());
        assert!(content.exists("MAPS/LOOSE.BSP").unwrap());
        let listing = content.list_files("maps", ".bsp").unwrap();
        assert!(listing.contains(&"shared.bsp".to_string()));
        assert!(listing.contains(&"loose.bsp".to_string()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn stale_read_fails() {
        let root = scratch("stale");
        fs::write(root.join("a.txt"), b"v1").unwrap();
        let root_str = root.to_str().unwrap().to_string();
        let plan = MountPlan {
            id: "plan".to_string(),
            mounts: vec![loose_mount("loose", &root_str, false)],
            default_order: vec!["loose".to_string()],
            prefix_orders: vec![],
        };
        let mut content = MountedContent::open_plan(
            plan,
            vec![SourceInput::Loose { mount_index: 0 }],
            MountOptions::default(),
        )
        .unwrap();
        let reference = content.resolve("a.txt").unwrap().unwrap();
        fs::write(root.join("a.txt"), b"v2-changed").unwrap();
        assert!(content.read(&reference).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn demo_and_pure_gates() {
        let root = scratch("gates");
        fs::write(root.join("a.cfg"), b"cfg").unwrap();
        fs::write(root.join("b.bsp"), b"bsp").unwrap();
        let root_str = root.to_str().unwrap().to_string();
        let plan = MountPlan {
            id: "plan".to_string(),
            mounts: vec![
                archive_mount("arch", "zip"),
                loose_mount("loose", &root_str, false),
            ],
            default_order: vec!["arch".to_string(), "loose".to_string()],
            prefix_orders: vec![],
        };
        let mut demo = MountedContent::open_plan(
            plan.clone(),
            vec![
                SourceInput::Archive {
                    mount_index: 0,
                    members: vec![("m/x.bsp".to_string(), b"x".to_vec())],
                },
                SourceInput::Loose { mount_index: 1 },
            ],
            MountOptions {
                q3_demo: true,
                ..MountOptions::default()
            },
        )
        .unwrap();
        assert!(demo.open("a.cfg").unwrap().is_some());
        assert!(demo.open("b.bsp").unwrap().is_none());
        assert!(demo.open("m/x.bsp").unwrap().is_some());
        let mut pure = MountedContent::open_plan(
            plan,
            vec![
                SourceInput::Archive {
                    mount_index: 0,
                    members: vec![("m/x.bsp".to_string(), b"x".to_vec())],
                },
                SourceInput::Loose { mount_index: 1 },
            ],
            MountOptions {
                pure_archives: vec![digest_bytes(b"arch")],
                ..MountOptions::default()
            },
        )
        .unwrap();
        assert!(pure.open("m/x.bsp").unwrap().is_some());
        assert!(pure.open("a.cfg").unwrap().is_some());
        assert!(pure.open("b.bsp").unwrap().is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn link_and_prefix_orders() {
        let root = scratch("link");
        fs::create_dir_all(root.join("data")).unwrap();
        fs::write(root.join("data/x.txt"), b"linked").unwrap();
        let root_str = root.to_str().unwrap().to_string();
        let plan = MountPlan {
            id: "plan".to_string(),
            mounts: vec![
                archive_mount("arch", "zip"),
                loose_mount("loose", &root_str, false),
            ],
            default_order: vec!["arch".to_string(), "loose".to_string()],
            prefix_orders: vec![PrefixOrder {
                prefix: "maps/".to_string(),
                mounts: vec!["loose".to_string(), "arch".to_string()],
            }],
        };
        let mut content = MountedContent::open_plan(
            plan,
            vec![
                SourceInput::Archive {
                    mount_index: 0,
                    members: vec![("maps/y.txt".to_string(), b"arch-y".to_vec())],
                },
                SourceInput::Loose { mount_index: 1 },
            ],
            MountOptions {
                links: vec![ResourceLink {
                    source_prefix: "linked/".to_string(),
                    mount: "loose".to_string(),
                    target_prefix: "data/".to_string(),
                }],
                ..MountOptions::default()
            },
        )
        .unwrap();
        assert_eq!(content.read_path("linked/x.txt").unwrap(), b"linked");
        assert_eq!(content.read_path("maps/y.txt").unwrap(), b"arch-y");
        let _ = fs::remove_dir_all(&root);
    }
}
