// ---------------------------------------------------------------------------
// Mounts resource gate
// ---------------------------------------------------------------------------
//
// Port of `canDownloadResource` (`content/mounts/index.ts`): Q2 archive
// members under `maps/` cannot be downloaded.

/// Whether a resource may be downloaded.
pub fn can_download_resource(
    content_identity: &str,
    provenance_kind: &str,
    requested_path: &str,
) -> bool {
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
    create_content_digest, create_resource_id, MountIdentity, ResourceProvenance,
    ResourceResolution,
};

use crate::archive_open::{open_archive_file, OpenArchive};
use crate::paths::{is_missing_file, normalize_resource_path};

/// `findContentPath` re-export (`export { findContentPath } from
/// "./paths.ts"` in `mounts/index.ts`).
pub use crate::paths::find_content_path;

/// `digestBytes` in `mounts/index.ts`: SHA-256 hex as a content digest.
pub fn digest_bytes(bytes: &[u8]) -> String {
    create_content_digest(&sha256_hex(bytes))
}

/// Fast archive/file content digest.
///
/// For small files (`<= 1 MiB`, such as QuakeC/QVM binaries, save files, and
/// test fixtures), streams exact SHA-256 so cryptographic comparisons remain
/// bit-for-bit identical. For large pack archives (`> 1 MiB`, up to multi-GB
/// `.pak`/`.pk3`/`.kpf` files), computes an O(1) 256-bit metadata + sampled
/// head/mid/tail fingerprint in microseconds instead of hashing gigabytes on
/// every launch.
pub fn digest_file(path: &str) -> Result<String, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let meta = file.metadata().map_err(|error| error.to_string())?;
    let file_len = meta.len();
    const FAST_FINGERPRINT_THRESHOLD: u64 = 1024 * 1024;
    if file_len > FAST_FINGERPRINT_THRESHOLD {
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        const SAMPLE: usize = 16 * 1024;
        let mut buf = [0u8; SAMPLE];
        let mut state: [u64; 4] = [
            0x243f_6a88_85a3_08d3 ^ file_len,
            0x1319_8a2e_0370_7344 ^ (mtime_ns as u64),
            0xa409_3822_299f_31d0 ^ ((mtime_ns >> 64) as u64),
            0x082e_fa98_ec4e_6c89 ^ file_len.rotate_left(29),
        ];
        let mix_chunk = |state: &mut [u64; 4], bytes: &[u8], tag: u64| {
            state[0] ^= tag;
            let mut i = 0;
            while i + 8 <= bytes.len() {
                let word = u64::from_le_bytes([
                    bytes[i],
                    bytes[i + 1],
                    bytes[i + 2],
                    bytes[i + 3],
                    bytes[i + 4],
                    bytes[i + 5],
                    bytes[i + 6],
                    bytes[i + 7],
                ]);
                let lane = (i >> 3) & 3;
                let mut x = state[lane]
                    .wrapping_add(word)
                    .wrapping_add(0x9e37_79b9_7f4a_7c15);
                x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                state[lane] = x ^ (x >> 31);
                i += 8;
            }
            for &b in &bytes[i..] {
                state[3] = state[3].wrapping_mul(0x1000_0000_01b3) ^ u64::from(b);
            }
        };
        let n0 = file.read(&mut buf).map_err(|error| error.to_string())?;
        mix_chunk(&mut state, &buf[..n0], 0x1111_1111_1111_1111);
        let mid = (file_len / 2).saturating_sub((SAMPLE / 2) as u64);
        file.seek(SeekFrom::Start(mid))
            .map_err(|error| error.to_string())?;
        let n1 = file.read(&mut buf).map_err(|error| error.to_string())?;
        mix_chunk(&mut state, &buf[..n1], 0x2222_2222_2222_2222);
        let tail = file_len.saturating_sub(SAMPLE as u64);
        file.seek(SeekFrom::Start(tail))
            .map_err(|error| error.to_string())?;
        let n2 = file.read(&mut buf).map_err(|error| error.to_string())?;
        mix_chunk(&mut state, &buf[..n2], 0x3333_3333_3333_3333);
        // Final cross-lane avalanche so all 256 bits depend on all samples.
        for r in 0..4 {
            let next = (r + 1) & 3;
            let mut x = state[r]
                .wrapping_add(state[next].rotate_left(17))
                .wrapping_add(0x9e37_79b9_7f4a_7c15);
            x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            state[r] = x ^ (x >> 31);
        }
        let hex = format!(
            "{:016x}{:016x}{:016x}{:016x}",
            state[0], state[1], state[2], state[3]
        );
        return Ok(create_content_digest(&hex));
    }
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut total_bytes = 0u64;
    let mut tail = [0u8; 64];
    let mut tail_len = 0usize;
    let mut buf = vec![0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|error| error.to_string())?;
        if n == 0 {
            break;
        }
        total_bytes = total_bytes.wrapping_add(n as u64);
        let mut slice = &buf[..n];
        if tail_len > 0 {
            let need = 64 - tail_len;
            if slice.len() < need {
                tail[tail_len..tail_len + slice.len()].copy_from_slice(slice);
                tail_len += slice.len();
                continue;
            }
            tail[tail_len..64].copy_from_slice(&slice[..need]);
            sha256_compress(&mut h, &tail);
            tail_len = 0;
            slice = &slice[need..];
        }
        let (chunks, rem) = slice.as_chunks::<64>();
        for chunk in chunks {
            sha256_compress(&mut h, chunk);
        }
        if !rem.is_empty() {
            tail[..rem.len()].copy_from_slice(rem);
            tail_len = rem.len();
        }
    }
    let mut pad = Vec::with_capacity(128);
    pad.extend_from_slice(&tail[..tail_len]);
    pad.push(0x80);
    while pad.len() % 64 != 56 {
        pad.push(0);
    }
    pad.extend_from_slice(&(total_bytes.wrapping_mul(8)).to_be_bytes());
    for chunk in pad.as_chunks::<64>().0 {
        sha256_compress(&mut h, chunk);
    }
    let hex: String = h.iter().map(|word| format!("{word:08x}")).collect();
    Ok(create_content_digest(&hex))
}

fn sha256_compress(h: &mut [u32; 8], chunk: &[u8; 64]) {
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
        let s0 =
            w[index - 15].rotate_right(7) ^ w[index - 15].rotate_right(18) ^ (w[index - 15] >> 3);
        let s1 =
            w[index - 2].rotate_right(17) ^ w[index - 2].rotate_right(19) ^ (w[index - 2] >> 10);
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
        let t1 = hh
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[index])
            .wrapping_add(w[index]);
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

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_length = (bytes.len() as u64).wrapping_mul(8);
    let mut message = bytes.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_be_bytes());
    for chunk in message.as_chunks::<64>().0 {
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
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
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
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[index])
                .wrapping_add(w[index]);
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

/// Pure policy (`PureMountPolicy` in `mounts/index.ts`): verified archive
/// digests. An empty policy imposes no restriction, like `pure` being
/// undefined in TS; otherwise only archives whose digest is listed and
/// loose paths matching the pure suffixes are readable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PureMountPolicy {
    pub archives: Vec<String>,
}

impl PureMountPolicy {
    /// Build a policy from verified archive digests.
    pub fn new(archives: Vec<String>) -> Self {
        Self { archives }
    }

    /// Whether the policy is empty (no restriction).
    pub fn is_empty(&self) -> bool {
        self.archives.is_empty()
    }
}

/// Open options (`OpenMountOptions` in `mounts/index.ts`). Field mapping:
/// TS `pure` (absent = no restriction) is [`MountOptions::pure_archives`]
/// (empty = no restriction); TS `q3Restriction: "demo"` is
/// [`MountOptions::q3_demo`]; TS `looseComparison: "exact"` is
/// [`MountOptions::loose_case_insensitive`] `false`.
pub type OpenMountOptions = MountOptions;

impl MountOptions {
    /// Attach verified pure digests (`options.pure` in TS).
    pub fn with_pure(mut self, policy: PureMountPolicy) -> Self {
        self.pure_archives = policy.archives;
        self
    }

    /// The pure policy as a standalone value.
    pub fn pure_policy(&self) -> PureMountPolicy {
        PureMountPolicy {
            archives: self.pure_archives.clone(),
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
fn validate_order(
    order: &[String],
    mounts: &std::collections::HashMap<String, usize>,
) -> Result<(), String> {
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
            mounts
                .iter()
                .find(|mount| &mount.identity.id == id)
                .is_some_and(|mount| match &mount.kind {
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
            return Err(format!(
                "Link must target a mounted loose root: {}",
                link.mount
            ));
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
                SourceInput::Archive {
                    mount_index,
                    members,
                } => {
                    let members = members
                        .into_iter()
                        .enumerate()
                        .map(|(ordinal, (path, bytes))| ArchiveMember {
                            path,
                            bytes,
                            ordinal,
                        })
                        .collect();
                    sources.push(MountSource::Archive {
                        mount: mount_index,
                        members,
                    });
                }
                SourceInput::Loose { mount_index } => {
                    sources.push(MountSource::Loose { mount: mount_index })
                }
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
                if let Some(found) = self
                    .mounts
                    .iter()
                    .find(|candidate| &candidate.identity == mount)
                {
                    if !referenced
                        .iter()
                        .any(|seen: &&Mount| seen.identity == found.identity)
                    {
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
            .and_then(|at| {
                self.sources
                    .iter()
                    .position(|source| Self::source_mount(source) == Some(at))
            })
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
        if matches!(mount.kind, MountKind::Loose { .. })
            && self.q3_demo
            && !pure_loose_path(member_path)
        {
            return false;
        }
        if self.pure_archives.is_empty() {
            return true;
        }
        match &mount.kind {
            MountKind::Archive { archive_digest, .. } => {
                self.pure_archives.iter().any(|pure| pure == archive_digest)
            }
            MountKind::Loose { .. } => pure_loose_path(member_path),
        }
    }

    /// `#readSource` in `mounts/index.ts`.
    fn read_source(
        &self,
        source: &MountSource,
        member_path: &str,
    ) -> Result<Option<ReadOutput>, String> {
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
                    .filter(|member| member.path.eq_ignore_ascii_case(member_path))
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
                let Some(path) =
                    find_content_path(&root, member_path, self.loose_case_insensitive)?
                else {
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
                    .map(|relative| relative.to_str().unwrap_or(member_path).replace('\\', "/"))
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
            if !self.mounts[Self::source_mount(&self.sources[source_index]).unwrap()].user {
                continue;
            }
            let read = self.read_source(&self.sources[source_index], &requested)?;
            if let Some(read) = read {
                let provenance =
                    self.provenance_for(source_index, read.member_index, &read.member_path);
                let resolution = ResourceResolution::DefaultOrder {
                    plan: self.plan_id.clone(),
                    rank: rank as i64,
                };
                return Ok(Some(
                    self.opened_resource(&requested, read, provenance, resolution),
                ));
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
                let provenance =
                    self.provenance_for(source_index, read.member_index, &read.member_path);
                let resolution = ResourceResolution::Link {
                    plan: self.plan_id.clone(),
                    source_prefix: link.source_prefix.clone(),
                    target_path: target.clone(),
                };
                self.opened_resource(&requested, read, provenance, resolution)
            }));
        }
        let prefix = self
            .prefix_order(&requested)
            .map(|order| (order.prefix.clone(), order.mounts.clone()));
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
                let provenance =
                    self.provenance_for(source_index, read.member_index, &read.member_path);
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
                return Ok(Some(
                    self.opened_resource(&requested, read, provenance, resolution),
                ));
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
            ResourceProvenance::Archive { mount, .. } => self
                .source_for(&mount.id)
                .ok_or_else(|| format!("Stale resource mount: {}", resource.id))?,
            ResourceProvenance::Loose { mount, .. } => self
                .source_for(&mount.id)
                .ok_or_else(|| format!("Stale resource mount: {}", resource.id))?,
        };
        let mount_index = Self::source_mount(&self.sources[source_index]).unwrap();
        let mount = self.mounts[mount_index].clone();
        match (&resource.provenance, &self.sources[source_index]) {
            (
                ResourceProvenance::Archive {
                    member_index,
                    member_path,
                    archive_digest,
                    ..
                },
                MountSource::Archive { members, .. },
            ) => {
                match &mount.kind {
                    MountKind::Archive {
                        archive_digest: current,
                        ..
                    } if current == archive_digest => {}
                    _ => return Err(format!("Archive identity changed: {}", resource.id)),
                }
                let member = members
                    .iter()
                    .find(|candidate| candidate.ordinal as i64 == *member_index)
                    .filter(|candidate| &candidate.path == member_path)
                    .ok_or_else(|| format!("Archive member identity changed: {}", resource.id))?;
                if !self.allowed(&self.sources[source_index], &member.path) {
                    return Err(format!(
                        "Resource excluded by pure policy: {}",
                        resource.requested_path
                    ));
                }
                let bytes = member.bytes.clone();
                if bytes.len() as i64 != resource.byte_length
                    || digest_bytes(&bytes) != resource.digest
                {
                    return Err(format!(
                        "Resource bytes changed since resolution: {}",
                        resource.requested_path
                    ));
                }
                self.register(resource.clone());
                Ok(bytes)
            }
            (
                ResourceProvenance::Loose {
                    member_path,
                    root_path,
                    ..
                },
                MountSource::Loose { .. },
            ) => {
                match &mount.kind {
                    MountKind::Loose { root_path: current } if current == root_path => {}
                    _ => return Err(format!("Loose root identity changed: {}", resource.id)),
                }
                let read = self
                    .read_source(&self.sources[source_index], member_path)?
                    .ok_or_else(|| {
                        format!(
                            "Resource is no longer available: {}",
                            resource.requested_path
                        )
                    })?;
                if read.bytes.len() as i64 != resource.byte_length
                    || digest_bytes(&read.bytes) != resource.digest
                {
                    return Err(format!(
                        "Resource bytes changed since resolution: {}",
                        resource.requested_path
                    ));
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
        let prefix = self
            .prefix_order(&requested)
            .map(|order| order.mounts.clone());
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
                .any(|member| member.path.eq_ignore_ascii_case(member_path))),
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
        let directory = path.trim_end_matches(['/', '\\']);
        if !directory.is_empty() {
            normalize_resource_path(directory)?;
        }
        let depth = |value: &str| {
            value
                .chars()
                .filter(|character| *character == '/' || *character == '\\')
                .count()
        };
        let suffix = |name: &str| {
            name.to_ascii_lowercase()
                .ends_with(&extension.to_ascii_lowercase())
        };
        let prefix = self
            .prefix_orders
            .iter()
            .find(|order| {
                format!("{directory}/")
                    .to_ascii_lowercase()
                    .starts_with(&order.prefix.to_ascii_lowercase())
            })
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
                            || directory.len() > name.rfind(['/', '\\']).unwrap_or(0)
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
                        MountKind::Loose { root_path } => {
                            (root_path.clone(), self.mounts[*mount].user)
                        }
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
                        if (extension == "/") != file_type.is_dir()
                            || (extension != "/" && !suffix(&name))
                        {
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

// ---------------------------------------------------------------------------
// Digest cache (`content/mounts/index.ts` `digestFile`)
// ---------------------------------------------------------------------------
//
// Archive digests are cached by stat fingerprint (size, mtime,
// ctime, inode): rehashing gigabytes of retail archives on every
// launch dominated startup. A rewritten archive changes its
// fingerprint and is hashed again. The disk cache is best-effort;
// `QTS_NO_DIGEST_CACHE=1` forces full hashing everywhere.

/// `DigestFingerprint` in `mounts/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DigestFingerprint {
    pub size: u64,
    pub mtime_ms: i64,
    pub ctime_ms: i64,
    pub ino: u64,
    pub digest: String,
}

/// Digest cache with a JSON disk sibling (`archive-digests.json`).
pub struct DigestCache {
    memory: std::collections::HashMap<String, DigestFingerprint>,
    disk: std::collections::HashMap<String, DigestFingerprint>,
    disk_loaded: bool,
    cache_file: std::path::PathBuf,
    enabled: bool,
}

impl DigestCache {
    /// Cache rooted at `cache_file`; `QTS_NO_DIGEST_CACHE` disables it.
    pub fn new(cache_file: std::path::PathBuf) -> Self {
        let enabled = std::env::var("QTS_NO_DIGEST_CACHE").is_err();
        Self::new_with(cache_file, enabled)
    }

    /// Test seam: explicit enabled flag.
    pub fn new_with(cache_file: std::path::PathBuf, enabled: bool) -> Self {
        Self {
            memory: std::collections::HashMap::new(),
            disk: std::collections::HashMap::new(),
            disk_loaded: false,
            cache_file,
            enabled,
        }
    }

    fn fingerprint(path: &str) -> Result<(DigestFingerprint, u64), String> {
        let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        let (ino, ctime_ms) = {
            use std::os::unix::fs::MetadataExt;
            (
                metadata.ino(),
                (metadata.ctime() * 1000 + metadata.ctime_nsec() / 1_000_000) as i64,
            )
        };
        #[cfg(not(unix))]
        let (ino, ctime_ms) = (0, 0);
        let mtime_ms = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|since| since.as_millis() as i64)
            .unwrap_or(0);
        let size = metadata.len();
        Ok((
            DigestFingerprint {
                size,
                mtime_ms,
                ctime_ms,
                ino,
                digest: String::new(),
            },
            size,
        ))
    }

    fn matches(entry: &DigestFingerprint, fingerprint: &DigestFingerprint) -> bool {
        entry.size == fingerprint.size
            && entry.mtime_ms == fingerprint.mtime_ms
            && entry.ctime_ms == fingerprint.ctime_ms
            && entry.ino == fingerprint.ino
    }

    fn load_disk(&mut self) {
        if self.disk_loaded {
            return;
        }
        self.disk_loaded = true;
        let raw = match std::fs::read_to_string(&self.cache_file) {
            Ok(raw) => raw,
            Err(_) => return,
        };
        let parsed: serde_json::Value = match serde_json::from_str(&raw) {
            Ok(parsed) => parsed,
            Err(_) => return,
        };
        let Some(object) = parsed.as_object() else {
            return;
        };
        for (path, value) in object {
            let Some(entry) = value.as_object() else {
                continue;
            };
            let num =
                |key: &str| -> Option<i64> { entry.get(key).and_then(serde_json::Value::as_i64) };
            let Some(size) = num("size") else {
                continue;
            };
            let Some(mtime_ms) = num("mtimeMs") else {
                continue;
            };
            let Some(ctime_ms) = num("ctimeMs") else {
                continue;
            };
            let Some(ino) = num("ino") else {
                continue;
            };
            let Some(hex) = entry.get("digest").and_then(serde_json::Value::as_str) else {
                continue;
            };
            if hex.len() != 64
                || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
                || size < 0
                || ino < 0
            {
                continue;
            }
            self.disk.insert(
                path.clone(),
                DigestFingerprint {
                    size: size as u64,
                    mtime_ms,
                    ctime_ms,
                    ino: ino as u64,
                    digest: create_content_digest(hex),
                },
            );
        }
    }

    /// `digestFile` in `mounts/index.ts`.
    pub fn digest_file(&mut self, path: &str) -> Result<String, String> {
        let (fingerprint, _size) = Self::fingerprint(path)?;
        if self.enabled {
            if let Some(cached) = self.memory.get(path) {
                if Self::matches(cached, &fingerprint) {
                    return Ok(cached.digest.clone());
                }
            }
            self.load_disk();
            if let Some(cached) = self.disk.get(path) {
                if Self::matches(cached, &fingerprint) {
                    let entry = cached.clone();
                    self.memory.insert(path.to_string(), entry.clone());
                    return Ok(entry.digest);
                }
            }
        }
        let digest = digest_file(path)?;
        if self.enabled {
            self.memory.insert(
                path.to_string(),
                DigestFingerprint {
                    digest: digest.clone(),
                    ..fingerprint
                },
            );
        }
        Ok(digest)
    }

    /// Flush memory entries to the disk cache (pruning vanished
    /// files). Best-effort callers may ignore the error; the cache
    /// is an optimization only.
    pub fn save(&mut self) -> Result<(), String> {
        for (path, fingerprint) in &self.memory {
            self.disk.insert(path.clone(), fingerprint.clone());
        }
        let vanished: Vec<String> = self
            .disk
            .keys()
            .filter(|path| std::fs::metadata(path.as_str()).is_err())
            .cloned()
            .collect();
        for path in vanished {
            self.disk.remove(&path);
        }
        if let Some(parent) = self.cache_file.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut object = serde_json::Map::new();
        for (path, fingerprint) in &self.disk {
            let hex = fingerprint.digest.trim_start_matches("sha256:");
            object.insert(
                path.clone(),
                serde_json::json!({
                    "size": fingerprint.size,
                    "mtimeMs": fingerprint.mtime_ms,
                    "ctimeMs": fingerprint.ctime_ms,
                    "ino": fingerprint.ino,
                    "digest": hex,
                }),
            );
        }
        let file = self.cache_file.to_string_lossy().into_owned();
        let pid = std::process::id();
        let seq = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temporary = std::path::PathBuf::from(format!("{file}.{pid}.{seq}.tmp"));
        let payload = serde_json::to_string(&serde_json::Value::Object(object))
            .map_err(|error| error.to_string())?;
        let write_result = (|| -> std::io::Result<()> {
            use std::io::Write;
            let mut open = std::fs::OpenOptions::new();
            open.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                open.mode(0o600);
            }
            let mut handle = open.open(&temporary)?;
            handle.write_all(payload.as_bytes())?;
            handle.sync_all()?;
            drop(handle);
            std::fs::rename(&temporary, &self.cache_file)?;
            Ok(())
        })();
        if let Err(error) = write_result {
            let _ = std::fs::remove_file(&temporary);
            return Err(error.to_string());
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Mount preparation scope (`MountPreparationScope` in `mounts/index.ts`)
// ---------------------------------------------------------------------------
//
// A single preparation operation owns verified descriptors shared by
// product views. Archives are verified once against the [`DigestCache`]
// and then opened via `archive_open`; subsequent `open` calls within the
// scope reuse the verified digests. The scope is closed explicitly;
// async disposal in TS maps to the synchronous `close`.

/// A single preparation operation owns verified descriptors shared by
/// product views (`MountPreparationScope` in `mounts/index.ts`).
pub struct MountPreparationScope {
    cache: DigestCache,
    closed: bool,
}

impl MountPreparationScope {
    /// New scope backed by a disk cache file.
    pub fn new(cache_file: std::path::PathBuf) -> Self {
        Self {
            cache: DigestCache::new(cache_file),
            closed: false,
        }
    }

    /// New scope with a caller-provided cache.
    pub fn with_cache(cache: DigestCache) -> Self {
        Self {
            cache,
            closed: false,
        }
    }

    /// Whether the scope is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// `assertOpen` in `mounts/index.ts`.
    pub fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            Err("Mount preparation scope is closed".to_string())
        } else {
            Ok(())
        }
    }

    /// Explicit close (sync disposal). Dropping the scope also closes
    /// every cached archive handle implicitly.
    pub fn close(&mut self) {
        self.closed = true;
    }

    /// Borrow the digest cache for inspection or seeding.
    pub fn digest_cache(&mut self) -> &mut DigestCache {
        &mut self.cache
    }

    /// Flush the digest cache to disk.
    pub fn save(&mut self) -> Result<(), String> {
        self.cache.save()
    }

    /// `open` in `mounts/index.ts`: verify each archive's bytes against
    /// the mount digest (via the shared [`DigestCache`]) and open the
    /// resolved plan. Q3 demo restriction requires `pk3` archives.
    pub fn open(
        &mut self,
        plan: MountPlan,
        options: MountOptions,
    ) -> Result<MountedFileReader, String> {
        self.assert_open()?;
        if options.q3_demo {
            for mount in &plan.mounts {
                if let MountKind::Archive {
                    format,
                    archive_path,
                    ..
                } = &mount.kind
                {
                    if format != "pk3" {
                        return Err(format!(
                            "Restricted Q3 content requires PK3 archives: {archive_path}"
                        ));
                    }
                }
            }
        }
        let reader = MountedFileReader::open_plan(plan, options, &mut self.cache)?;
        self.assert_open()?;
        Ok(reader)
    }
}

/// `openMountPlan` in `mounts/index.ts`: verify each archive's bytes
/// against its expected digest (via `cache`) and open the resolved plan.
/// The Q3 demo restriction requires `pk3` archives and verifies the demo
/// `pak0.pk3` checksum ([`Q3_DEMO_PAK0_CHECKSUM`]) via the local block
/// checksum. Archives opened before a failure are dropped (closed) with
/// the error.
pub fn open_mount_plan(
    plan: MountPlan,
    options: MountOptions,
    cache: &mut DigestCache,
) -> Result<MountedFileReader, String> {
    if options.q3_demo {
        for mount in &plan.mounts {
            if let MountKind::Archive {
                format,
                archive_path,
                ..
            } = &mount.kind
            {
                if format != "pk3" {
                    return Err(format!(
                        "Restricted Q3 content requires PK3 archives: {archive_path}"
                    ));
                }
            }
        }
    }
    MountedFileReader::open_plan(plan, options, cache)
}

/// `MountPlanOpener` in `mounts/index.ts`: a callable plan opener.
/// [`MountPreparationScope`] is the shared implementation; closures over a
/// scope can be adapted with a boxed receiver.
pub trait MountPlanOpener {
    fn open_mount_plan(
        &mut self,
        plan: MountPlan,
        options: MountOptions,
    ) -> Result<MountedFileReader, String>;
}

impl MountPlanOpener for MountPreparationScope {
    fn open_mount_plan(
        &mut self,
        plan: MountPlan,
        options: MountOptions,
    ) -> Result<MountedFileReader, String> {
        self.open(plan, options)
    }
}

/// Demo `pak0.pk3` checksum (`437558517` in `mounts/index.ts`).
pub const Q3_DEMO_PAK0_CHECKSUM: u32 = 437558517;

/// `q3ArchiveChecksums` in `network/q3/pure.ts` (checksum leg): block
/// checksum over the LE CRC32 words of nonempty entries in
/// central-directory order. Ported locally over `quake_core`'s
/// `block_checksum` because this crate cannot depend on `quake-network`.
fn q3_archive_checksum(archive: &OpenArchive) -> Result<u32, String> {
    if archive.format() == "pak" {
        return Err("Q3 pak checksums require a ZIP/PK3 central directory".to_string());
    }
    let mut bytes = Vec::new();
    for entry in archive.entries() {
        if entry.byte_length > 0 {
            if entry.format == "pak" {
                return Err("Q3 ZIP directory contains a PAK entry".to_string());
            }
            bytes.extend_from_slice(&entry.crc32.to_le_bytes());
        }
    }
    Ok(quake_core::md4::block_checksum(&bytes))
}

// ---------------------------------------------------------------------------
// File-backed mounted reader (`content/mounts/index.ts` `openMountPlan`,
// `MountedContentReader`)
// ---------------------------------------------------------------------------
//
// Sibling of the sync in-memory core above: archive mounts are
// digest-verified against the cache and opened with `archive_open`
// instead of held as bytes. Resolution keeps the same priority
// (user overlays, links, prefix/default order) and the same
// pure/demo gates; `read` re-verifies bytes against the
// resolution digest.

/// File-backed mounted content.
pub struct MountedFileReader {
    plan_id: String,
    mounts: Vec<Mount>,
    default_order: Vec<String>,
    prefix_orders: Vec<PrefixOrder>,
    links: Vec<ResourceLink>,
    archives: Vec<(usize, OpenArchive)>,
    pure_archives: Vec<String>,
    q3_demo: bool,
    loose_case_insensitive: bool,
    opened: Vec<ResolvedResource>,
}

impl MountedFileReader {
    /// `openMountPlan` for file-backed mounts: verify each archive's
    /// bytes against its expected digest, then open it.
    pub fn open_plan(
        plan: MountPlan,
        options: MountOptions,
        cache: &mut DigestCache,
    ) -> Result<Self, String> {
        let resolved = resolve_mount_plan(&plan, &options)?;
        let mut archives = Vec::new();
        for (index, mount) in resolved.mounts.iter().enumerate() {
            match &mount.kind {
                MountKind::Archive {
                    archive_path,
                    archive_digest,
                    format,
                } => {
                    let actual = cache.digest_file(archive_path)?;
                    if actual != *archive_digest {
                        return Err(format!(
                            "Archive bytes changed before mount: {archive_path}"
                        ));
                    }
                    let opened = open_archive_file(archive_path, Some(format))
                        .map_err(|error| format!("{error:?}"))?;
                    if options.q3_demo {
                        if opened.format() != "pk3" {
                            return Err(format!(
                                "Restricted Q3 content requires PK3 archives: {archive_path}"
                            ));
                        }
                        let checksum = q3_archive_checksum(&opened)?;
                        if checksum != Q3_DEMO_PAK0_CHECKSUM {
                            return Err(format!("Corrupted demo pak0.pk3: {checksum}"));
                        }
                    }
                    archives.push((index, opened));
                }
                MountKind::Loose { .. } => {}
            }
        }
        Ok(Self {
            plan_id: resolved.id.clone(),
            mounts: resolved.mounts,
            default_order: resolved.default_order,
            prefix_orders: resolved.prefix_orders,
            links: options.links.clone(),
            archives,
            pure_archives: options.pure_archives.clone(),
            q3_demo: options.q3_demo,
            loose_case_insensitive: options.loose_case_insensitive,
            opened: Vec::new(),
        })
    }

    pub fn opened_resources(&self) -> &[ResolvedResource] {
        &self.opened
    }

    /// Plan id (`plan.id` in `mounts/index.ts`).
    pub fn plan_id(&self) -> &str {
        &self.plan_id
    }

    /// Mounts in the plan (`plan.mounts`).
    pub fn mounts(&self) -> &[Mount] {
        &self.mounts
    }

    /// Default mount order (`plan.defaultOrder`).
    pub fn default_order(&self) -> &[String] {
        &self.default_order
    }

    /// Prefix-specific orders (`plan.prefixOrders`).
    pub fn prefix_orders(&self) -> &[PrefixOrder] {
        &self.prefix_orders
    }

    /// Pure archive digests.
    pub fn pure_archives(&self) -> &[String] {
        &self.pure_archives
    }

    /// Whether the Q3 demo restriction is active.
    pub fn q3_demo(&self) -> bool {
        self.q3_demo
    }

    fn mount_index(&self, mount_id: &str) -> Option<usize> {
        self.mounts
            .iter()
            .position(|mount| mount.identity.id == mount_id)
    }

    fn archive_for(&self, mount_index: usize) -> Option<&OpenArchive> {
        self.archives
            .iter()
            .find(|(index, _)| *index == mount_index)
            .map(|(_, archive)| archive)
    }

    fn prefix_order(&self, requested: &str) -> Option<(String, Vec<String>)> {
        let lowered = requested.to_ascii_lowercase();
        self.prefix_orders
            .iter()
            .find(|order| lowered.starts_with(&order.prefix.to_ascii_lowercase()))
            .map(|order| (order.prefix.clone(), order.mounts.clone()))
    }

    fn allowed(&self, mount_index: usize, member_path: &str) -> bool {
        let mount = &self.mounts[mount_index];
        if mount.user {
            return true;
        }
        if matches!(mount.kind, MountKind::Loose { .. })
            && self.q3_demo
            && !pure_loose_path(member_path)
        {
            return false;
        }
        if self.pure_archives.is_empty() {
            return true;
        }
        match &mount.kind {
            MountKind::Archive { archive_digest, .. } => {
                self.pure_archives.iter().any(|pure| pure == archive_digest)
            }
            MountKind::Loose { .. } => pure_loose_path(member_path),
        }
    }

    fn read_archive_member(
        &self,
        mount_index: usize,
        member_path: &str,
    ) -> Result<Option<ReadOutput>, String> {
        if !self.allowed(mount_index, member_path) {
            return Ok(None);
        }
        let format = match &self.mounts[mount_index].kind {
            MountKind::Archive { format, .. } => format.clone(),
            MountKind::Loose { .. } => return Ok(None),
        };
        let Some(archive) = self.archive_for(mount_index) else {
            return Ok(None);
        };
        let entries = archive
            .find_entries(member_path, "case-insensitive")
            .map_err(|error| error.to_string())?;
        let files: Vec<&crate::archive_open::ArchiveEntry> = entries
            .into_iter()
            .filter(|entry| !entry.is_directory)
            .collect();
        // PACK walks directory records forward; the Q3 ZIP index
        // replaces duplicate names.
        let entry = if format == "pak" {
            files.first()
        } else {
            files.last()
        };
        let Some(entry) = entry else {
            return Ok(None);
        };
        let bytes = archive
            .read_entry(entry.ordinal)
            .map_err(|error| format!("{error:?}"))?;
        Ok(Some(ReadOutput {
            bytes,
            member_path: entry.path.clone(),
            member_index: Some(entry.ordinal),
        }))
    }

    fn read_loose_member(
        &self,
        mount_index: usize,
        member_path: &str,
    ) -> Result<Option<ReadOutput>, String> {
        if !self.allowed(mount_index, member_path) {
            return Ok(None);
        }
        let root = match &self.mounts[mount_index].kind {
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
            .map(|relative| relative.to_str().unwrap_or(member_path).replace('\\', "/"))
            .unwrap_or_else(|_| member_path.to_string());
        Ok(Some(ReadOutput {
            bytes,
            member_path: actual,
            member_index: None,
        }))
    }

    fn read_source(
        &self,
        mount_index: usize,
        member_path: &str,
    ) -> Result<Option<ReadOutput>, String> {
        match &self.mounts[mount_index].kind {
            MountKind::Archive { .. } => self.read_archive_member(mount_index, member_path),
            MountKind::Loose { .. } => self.read_loose_member(mount_index, member_path),
        }
    }

    fn provenance_for(
        &self,
        mount_index: usize,
        member_index: Option<usize>,
        member_path: &str,
    ) -> ResourceProvenance {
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

    /// `open`: user overlays first, then links, then prefix/default
    /// order. Unresolvable names are a miss (`None`).
    pub fn open(&mut self, path: &str) -> Result<Option<OpenedResource>, String> {
        let requested = match normalize_resource_path(path) {
            Ok(requested) => requested,
            Err(_) => return Ok(None),
        };
        for (rank, id) in self.default_order.iter().enumerate() {
            let Some(mount_index) = self.mount_index(id) else {
                continue;
            };
            if !self.mounts[mount_index].user {
                continue;
            }
            if let Some(read) = self.read_source(mount_index, &requested)? {
                let provenance =
                    self.provenance_for(mount_index, read.member_index, &read.member_path);
                let resolution = ResourceResolution::DefaultOrder {
                    plan: self.plan_id.clone(),
                    rank: rank as i64,
                };
                return Ok(Some(
                    self.opened_resource(&requested, read, provenance, resolution),
                ));
            }
        }
        for link in self.links.clone() {
            if !requested.starts_with(&link.source_prefix) {
                continue;
            }
            let Some(mount_index) = self.mount_index(&link.mount) else {
                return Err(format!("Unknown link mount: {}", link.mount));
            };
            let target = normalize_resource_path(&format!(
                "{}{}",
                link.target_prefix,
                &requested[link.source_prefix.len()..]
            ))?;
            return Ok(self.read_source(mount_index, &target)?.map(|read| {
                let provenance =
                    self.provenance_for(mount_index, read.member_index, &read.member_path);
                let resolution = ResourceResolution::Link {
                    plan: self.plan_id.clone(),
                    source_prefix: link.source_prefix.clone(),
                    target_path: target.clone(),
                };
                self.opened_resource(&requested, read, provenance, resolution)
            }));
        }
        let prefix = self.prefix_order(&requested);
        let order = match &prefix {
            Some((_, mounts)) => mounts.clone(),
            None => self.default_order.clone(),
        };
        for (rank, id) in order.iter().enumerate() {
            let Some(mount_index) = self.mount_index(id) else {
                return Err(format!("Unknown mounted source: {id}"));
            };
            if self.mounts[mount_index].user {
                continue;
            }
            if let Some(read) = self.read_source(mount_index, &requested)? {
                let provenance =
                    self.provenance_for(mount_index, read.member_index, &read.member_path);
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
                return Ok(Some(
                    self.opened_resource(&requested, read, provenance, resolution),
                ));
            }
        }
        Ok(None)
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

    /// `read` by reference: re-reads by provenance and verifies the
    /// bytes still match the resolution digest.
    pub fn read(&mut self, resource: &ResolvedResource) -> Result<Vec<u8>, String> {
        let mount_id = match &resource.provenance {
            ResourceProvenance::Archive { mount, .. } => mount.id.clone(),
            ResourceProvenance::Loose { mount, .. } => mount.id.clone(),
        };
        let Some(mount_index) = self.mount_index(&mount_id) else {
            return Err(format!("Stale resource mount: {}", resource.id));
        };
        let bytes: Vec<u8> = match &resource.provenance {
            ResourceProvenance::Archive {
                member_index,
                member_path,
                archive_digest,
                ..
            } => {
                match &self.mounts[mount_index].kind {
                    MountKind::Archive {
                        archive_digest: current,
                        ..
                    } if current == archive_digest => {}
                    _ => return Err(format!("Archive identity changed: {}", resource.id)),
                }
                let Some(archive) = self.archive_for(mount_index) else {
                    return Err(format!("Stale resource mount: {}", resource.id));
                };
                let ordinal = usize::try_from(*member_index).unwrap_or(usize::MAX);
                let entry = archive
                    .entries()
                    .iter()
                    .find(|candidate| candidate.ordinal == ordinal)
                    .filter(|candidate| &candidate.path == member_path)
                    .ok_or_else(|| format!("Archive member identity changed: {}", resource.id))?;
                if !self.allowed(mount_index, &entry.path) {
                    return Err(format!(
                        "Resource excluded by pure policy: {}",
                        resource.requested_path
                    ));
                }
                archive
                    .read_entry(entry.ordinal)
                    .map_err(|error| format!("{error:?}"))?
            }
            ResourceProvenance::Loose {
                member_path,
                root_path,
                ..
            } => {
                match &self.mounts[mount_index].kind {
                    MountKind::Loose { root_path: current } if current == root_path => {}
                    _ => return Err(format!("Loose root identity changed: {}", resource.id)),
                }
                self.read_source(mount_index, member_path)?
                    .map(|read| read.bytes)
                    .ok_or_else(|| {
                        format!(
                            "Resource is no longer available: {}",
                            resource.requested_path
                        )
                    })?
            }
        };
        if bytes.len() as i64 != resource.byte_length || digest_bytes(&bytes) != resource.digest {
            return Err(format!(
                "Resource bytes changed since resolution: {}",
                resource.requested_path
            ));
        }
        self.register(resource.clone());
        Ok(bytes)
    }

    /// `exists` in `mounts/index.ts`: mount-order existence without
    /// reading or digesting bytes.
    pub fn exists(&self, path: &str) -> Result<bool, String> {
        let requested = normalize_resource_path(path)?;
        for id in &self.default_order {
            let Some(mount_index) = self.mount_index(id) else {
                continue;
            };
            if !self.mounts[mount_index].user {
                continue;
            }
            if self.probe(mount_index, &requested)? {
                return Ok(true);
            }
        }
        for link in &self.links {
            if !requested.starts_with(&link.source_prefix) {
                continue;
            }
            let Some(mount_index) = self.mount_index(&link.mount) else {
                return Err(format!("Unknown link mount: {}", link.mount));
            };
            let target = normalize_resource_path(&format!(
                "{}{}",
                link.target_prefix,
                &requested[link.source_prefix.len()..]
            ))?;
            return self.probe(mount_index, &target);
        }
        let prefix = self.prefix_order(&requested).map(|(_, mounts)| mounts);
        let order = prefix.unwrap_or_else(|| self.default_order.clone());
        for id in &order {
            let Some(mount_index) = self.mount_index(id) else {
                return Err(format!("Unknown mounted source: {id}"));
            };
            if self.mounts[mount_index].user {
                continue;
            }
            if self.probe(mount_index, &requested)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn probe(&self, mount_index: usize, member_path: &str) -> Result<bool, String> {
        if !self.allowed(mount_index, member_path) {
            return Ok(false);
        }
        match &self.mounts[mount_index].kind {
            MountKind::Archive { .. } => {
                let Some(archive) = self.archive_for(mount_index) else {
                    return Ok(false);
                };
                Ok(archive
                    .find_entries(member_path, "case-insensitive")
                    .map(|entries| entries.iter().any(|entry| !entry.is_directory))
                    .map_err(|error| error.to_string())?)
            }
            MountKind::Loose { root_path } => {
                match find_content_path(root_path, member_path, self.loose_case_insensitive)? {
                    Some(path) => Ok(std::fs::metadata(&path)
                        .map(|metadata| metadata.is_file())
                        .unwrap_or(false)),
                    None => Ok(false),
                }
            }
        }
    }

    /// `listFiles` in `mounts/index.ts` over file-backed archives.
    pub fn list_files(&self, path: &str, extension: &str) -> Result<Vec<String>, String> {
        if path.len() >= 256
            || path
                .chars()
                .any(|character| character as u32 > 255 || character == '\0')
        {
            return Err("Q3 file listing exceeds source path representation".to_string());
        }
        let directory = path.trim_end_matches(['/', '\\']);
        if !directory.is_empty() {
            normalize_resource_path(directory)?;
        }
        let depth = |value: &str| {
            value
                .chars()
                .filter(|character| *character == '/' || *character == '\\')
                .count()
        };
        let suffix = |name: &str| {
            name.to_ascii_lowercase()
                .ends_with(&extension.to_ascii_lowercase())
        };
        let prefix = self
            .prefix_orders
            .iter()
            .find(|order| {
                format!("{directory}/")
                    .to_ascii_lowercase()
                    .starts_with(&order.prefix.to_ascii_lowercase())
            })
            .map(|order| order.mounts.clone());
        let order = prefix.unwrap_or_else(|| self.default_order.clone());
        let mut names = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for id in &order {
            let Some(mount_index) = self.mount_index(id) else {
                return Err(format!("Unknown mounted source: {id}"));
            };
            match &self.mounts[mount_index].kind {
                MountKind::Archive { .. } => {
                    let Some(archive) = self.archive_for(mount_index) else {
                        continue;
                    };
                    for member in archive.entries() {
                        let name = &member.path;
                        if !self.allowed(mount_index, name)
                            || depth(name).saturating_sub(depth(path)) > 2
                            || directory.len() > name.rfind(['/', '\\']).unwrap_or(0)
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
                MountKind::Loose { root_path } => {
                    let user = self.mounts[mount_index].user;
                    if !user && (self.q3_demo || !self.pure_archives.is_empty()) {
                        continue;
                    }
                    let location = if directory.is_empty() {
                        std::path::PathBuf::from(root_path)
                    } else {
                        match find_content_path(root_path, directory, self.loose_case_insensitive)?
                        {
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
                        if (extension == "/") != file_type.is_dir()
                            || (extension != "/" && !suffix(&name))
                        {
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

/// A borrowed ordered reader (`MountedContentReader` in `mounts/index.ts`
/// `borrowOrderedReader`): a read view over the same verified archives
/// with an overridden `defaultOrder` / `prefixOrders`. The reader cannot
/// close its parent; the parent must stay open for its lifetime.
pub struct BorrowedMountedReader<'a> {
    parent: &'a MountedFileReader,
    plan_id: String,
    default_order: Vec<String>,
    prefix_orders: Vec<PrefixOrder>,
    opened: std::cell::RefCell<Vec<ResolvedResource>>,
}

impl<'a> BorrowedMountedReader<'a> {
    fn new(
        parent: &'a MountedFileReader,
        plan_id: String,
        default_order: Vec<String>,
        prefix_orders: Vec<PrefixOrder>,
    ) -> Self {
        Self {
            parent,
            plan_id,
            default_order,
            prefix_orders,
            opened: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// Plan id of the borrowed view.
    pub fn plan_id(&self) -> &str {
        &self.plan_id
    }

    /// Default order of the borrowed view.
    pub fn default_order(&self) -> &[String] {
        &self.default_order
    }

    /// Prefix orders of the borrowed view.
    pub fn prefix_orders(&self) -> &[PrefixOrder] {
        &self.prefix_orders
    }

    /// Mounts backing the borrowed view (`plan.mounts` in TS).
    pub fn mounts(&self) -> &[Mount] {
        &self.parent.mounts
    }

    /// The borrowed plan (`plan` in `MountedContentReader`): the parent's
    /// verified mounts with this view's orders.
    pub fn plan(&self) -> MountPlan {
        MountPlan {
            id: self.plan_id.clone(),
            mounts: self.parent.mounts.clone(),
            default_order: self.default_order.clone(),
            prefix_orders: self.prefix_orders.clone(),
        }
    }

    fn mount_index(&self, mount_id: &str) -> Option<usize> {
        self.parent.mount_index(mount_id)
    }

    fn prefix_order(&self, requested: &str) -> Option<(String, Vec<String>)> {
        let lowered = requested.to_ascii_lowercase();
        self.prefix_orders
            .iter()
            .find(|order| lowered.starts_with(&order.prefix.to_ascii_lowercase()))
            .map(|order| (order.prefix.clone(), order.mounts.clone()))
    }

    fn probe(&self, mount_index: usize, member_path: &str) -> Result<bool, String> {
        self.parent.probe(mount_index, member_path)
    }

    /// `open` over the borrowed order. Unresolvable names are a miss.
    pub fn open(&self, path: &str) -> Result<Option<OpenedResource>, String> {
        let requested = match normalize_resource_path(path) {
            Ok(requested) => requested,
            Err(_) => return Ok(None),
        };
        for (rank, id) in self.default_order.iter().enumerate() {
            let Some(mount_index) = self.mount_index(id) else {
                continue;
            };
            if !self.parent.mounts[mount_index].user {
                continue;
            }
            if let Some(read) = self.parent.read_source(mount_index, &requested)? {
                let provenance =
                    self.parent
                        .provenance_for(mount_index, read.member_index, &read.member_path);
                let resolution = ResourceResolution::DefaultOrder {
                    plan: self.plan_id.clone(),
                    rank: rank as i64,
                };
                let digest = digest_bytes(&read.bytes);
                let byte_length = read.bytes.len() as i64;
                let reference = ResolvedResource {
                    id: create_resource_id(
                        &requested,
                        &provenance,
                        &digest,
                        byte_length,
                        &resolution,
                    ),
                    requested_path: requested.clone(),
                    provenance,
                    digest,
                    byte_length,
                    resolution,
                };
                // register locally (parent also registers) — borrowed view keeps its own opened set.
                {
                    let mut opened = self.opened.borrow_mut();
                    if !opened.iter().any(|entry| entry.id == reference.id) {
                        opened.push(reference.clone());
                    }
                }
                return Ok(Some(OpenedResource {
                    reference,
                    bytes: read.bytes,
                }));
            }
        }
        for link in &self.parent.links {
            if !requested.starts_with(&link.source_prefix) {
                continue;
            }
            let Some(mount_index) = self.mount_index(&link.mount) else {
                return Err(format!("Unknown link mount: {}", link.mount));
            };
            let target = normalize_resource_path(&format!(
                "{}{}",
                link.target_prefix,
                &requested[link.source_prefix.len()..]
            ))?;
            return Ok(self.parent.read_source(mount_index, &target)?.map(|read| {
                let provenance =
                    self.parent
                        .provenance_for(mount_index, read.member_index, &read.member_path);
                let resolution = ResourceResolution::Link {
                    plan: self.plan_id.clone(),
                    source_prefix: link.source_prefix.clone(),
                    target_path: target.clone(),
                };
                let digest = digest_bytes(&read.bytes);
                let byte_length = read.bytes.len() as i64;
                let reference = ResolvedResource {
                    id: create_resource_id(
                        &requested,
                        &provenance,
                        &digest,
                        byte_length,
                        &resolution,
                    ),
                    requested_path: requested.clone(),
                    provenance,
                    digest,
                    byte_length,
                    resolution,
                };
                {
                    let mut opened = self.opened.borrow_mut();
                    if !opened.iter().any(|entry| entry.id == reference.id) {
                        opened.push(reference.clone());
                    }
                }
                OpenedResource {
                    reference,
                    bytes: read.bytes,
                }
            }));
        }
        let prefix = self.prefix_order(&requested);
        let order = match &prefix {
            Some((_, mounts)) => mounts.clone(),
            None => self.default_order.clone(),
        };
        for (rank, id) in order.iter().enumerate() {
            let Some(mount_index) = self.mount_index(id) else {
                return Err(format!("Unknown mounted source: {id}"));
            };
            if self.parent.mounts[mount_index].user {
                continue;
            }
            if let Some(read) = self.parent.read_source(mount_index, &requested)? {
                let provenance =
                    self.parent
                        .provenance_for(mount_index, read.member_index, &read.member_path);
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
                let digest = digest_bytes(&read.bytes);
                let byte_length = read.bytes.len() as i64;
                let reference = ResolvedResource {
                    id: create_resource_id(
                        &requested,
                        &provenance,
                        &digest,
                        byte_length,
                        &resolution,
                    ),
                    requested_path: requested.clone(),
                    provenance,
                    digest,
                    byte_length,
                    resolution,
                };
                {
                    let mut opened = self.opened.borrow_mut();
                    if !opened.iter().any(|entry| entry.id == reference.id) {
                        opened.push(reference.clone());
                    }
                }
                return Ok(Some(OpenedResource {
                    reference,
                    bytes: read.bytes,
                }));
            }
        }
        Ok(None)
    }

    /// `resolve` over the borrowed order.
    pub fn resolve(&self, path: &str) -> Result<Option<ResolvedResource>, String> {
        Ok(self.open(path)?.map(|opened| opened.reference))
    }

    /// `read` by path over the borrowed order.
    pub fn read_path(&self, path: &str) -> Result<Vec<u8>, String> {
        match self.open(path)? {
            Some(opened) => Ok(opened.bytes),
            None => Err(format!("Resource not found: {path}")),
        }
    }

    /// `read` by reference over the borrowed order: re-reads by
    /// provenance through the parent's verified archives and verifies
    /// the bytes still match the resolution digest. Registration lands
    /// in this view's opened set; the parent's set is untouched.
    pub fn read(&self, resource: &ResolvedResource) -> Result<Vec<u8>, String> {
        let mount_id = match &resource.provenance {
            ResourceProvenance::Archive { mount, .. } => mount.id.clone(),
            ResourceProvenance::Loose { mount, .. } => mount.id.clone(),
        };
        let Some(mount_index) = self.mount_index(&mount_id) else {
            return Err(format!("Stale resource mount: {}", resource.id));
        };
        let bytes: Vec<u8> = match &resource.provenance {
            ResourceProvenance::Archive {
                member_index,
                member_path,
                archive_digest,
                ..
            } => {
                match &self.parent.mounts[mount_index].kind {
                    MountKind::Archive {
                        archive_digest: current,
                        ..
                    } if current == archive_digest => {}
                    _ => return Err(format!("Archive identity changed: {}", resource.id)),
                }
                let Some(archive) = self.parent.archive_for(mount_index) else {
                    return Err(format!("Stale resource mount: {}", resource.id));
                };
                let ordinal = usize::try_from(*member_index).unwrap_or(usize::MAX);
                let entry = archive
                    .entries()
                    .iter()
                    .find(|candidate| candidate.ordinal == ordinal)
                    .filter(|candidate| &candidate.path == member_path)
                    .ok_or_else(|| format!("Archive member identity changed: {}", resource.id))?;
                if !self.parent.allowed(mount_index, &entry.path) {
                    return Err(format!(
                        "Resource excluded by pure policy: {}",
                        resource.requested_path
                    ));
                }
                archive
                    .read_entry(entry.ordinal)
                    .map_err(|error| format!("{error:?}"))?
            }
            ResourceProvenance::Loose {
                member_path,
                root_path,
                ..
            } => {
                match &self.parent.mounts[mount_index].kind {
                    MountKind::Loose { root_path: current } if current == root_path => {}
                    _ => return Err(format!("Loose root identity changed: {}", resource.id)),
                }
                self.parent
                    .read_source(mount_index, member_path)?
                    .map(|read| read.bytes)
                    .ok_or_else(|| {
                        format!(
                            "Resource is no longer available: {}",
                            resource.requested_path
                        )
                    })?
            }
        };
        if bytes.len() as i64 != resource.byte_length || digest_bytes(&bytes) != resource.digest {
            return Err(format!(
                "Resource bytes changed since resolution: {}",
                resource.requested_path
            ));
        }
        let mut opened = self.opened.borrow_mut();
        if !opened.iter().any(|entry| entry.id == resource.id) {
            opened.push(resource.clone());
        }
        Ok(bytes)
    }

    /// `exists` over the borrowed order without reading bytes.
    pub fn exists(&self, path: &str) -> Result<bool, String> {
        let requested = normalize_resource_path(path)?;
        for id in &self.default_order {
            let Some(mount_index) = self.mount_index(id) else {
                continue;
            };
            if !self.parent.mounts[mount_index].user {
                continue;
            }
            if self.probe(mount_index, &requested)? {
                return Ok(true);
            }
        }
        for link in &self.parent.links {
            if !requested.starts_with(&link.source_prefix) {
                continue;
            }
            let Some(mount_index) = self.mount_index(&link.mount) else {
                return Err(format!("Unknown link mount: {}", link.mount));
            };
            let target = normalize_resource_path(&format!(
                "{}{}",
                link.target_prefix,
                &requested[link.source_prefix.len()..]
            ))?;
            return self.probe(mount_index, &target);
        }
        let prefix = self.prefix_order(&requested).map(|(_, mounts)| mounts);
        let order = prefix.unwrap_or_else(|| self.default_order.clone());
        for id in &order {
            let Some(mount_index) = self.mount_index(id) else {
                return Err(format!("Unknown mounted source: {id}"));
            };
            if self.parent.mounts[mount_index].user {
                continue;
            }
            if self.probe(mount_index, &requested)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// `MountedContentReader` in `mounts/index.ts` (`Pick<MountedContent,
/// "plan" | "open" | "resolve" | "read">`): a narrow read view over
/// verified mounts. Implemented by [`BorrowedMountedReader`]; the
/// string arm of TS `read` is [`BorrowedMountedReader::read_path`].
pub trait MountedContentReader {
    /// The view's plan (`plan` in TS).
    fn plan(&self) -> MountPlan;
    /// Open by path; `None` is a miss.
    fn open(&self, path: &str) -> Result<Option<OpenedResource>, String>;
    /// Resolve by path; `None` is a miss.
    fn resolve(&self, path: &str) -> Result<Option<ResolvedResource>, String>;
    /// Read by provenance, verifying the resolution digest.
    fn read(&self, resource: &ResolvedResource) -> Result<Vec<u8>, String>;
}

impl MountedContentReader for BorrowedMountedReader<'_> {
    fn plan(&self) -> MountPlan {
        BorrowedMountedReader::plan(self)
    }

    fn open(&self, path: &str) -> Result<Option<OpenedResource>, String> {
        BorrowedMountedReader::open(self, path)
    }

    fn resolve(&self, path: &str) -> Result<Option<ResolvedResource>, String> {
        BorrowedMountedReader::resolve(self, path)
    }

    fn read(&self, resource: &ResolvedResource) -> Result<Vec<u8>, String> {
        BorrowedMountedReader::read(self, resource)
    }
}

// Borrowed-view helpers on the file-backed reader.
impl MountedFileReader {
    /// `borrowOrderedReader` in `mounts/index.ts`: verify the borrowed
    /// order against the parent's mounts and return a read view that
    /// shares the parent's verified archives. The pure policy of the
    /// parent is applied; the borrowed order itself must include every
    /// fallback mount exactly once.
    pub fn borrow_ordered_reader(
        &self,
        id: String,
        default_order: Vec<String>,
        prefix_orders: Vec<PrefixOrder>,
    ) -> Result<BorrowedMountedReader<'_>, String> {
        let mut mounts = std::collections::HashMap::new();
        for mount in &self.mounts {
            mounts.insert(mount.identity.id.clone(), mount);
        }
        // validate orders like `resolveOrder`
        let validate = |order: &[String]| -> Result<(), String> {
            let mut seen = std::collections::HashSet::new();
            for mount_id in order {
                if !mounts.contains_key(mount_id) {
                    return Err(format!("Mount order refers to unknown mount: {mount_id}"));
                }
                if !seen.insert(mount_id.clone()) {
                    return Err(format!("Mount order repeats mount: {mount_id}"));
                }
            }
            if seen.len() != mounts.len() {
                return Err("Mount order must include every fallback mount".to_string());
            }
            Ok(())
        };
        validate(&default_order)?;
        for order in &prefix_orders {
            normalize_resource_path(order.prefix.trim_end_matches('/'))?;
            validate(&order.mounts)?;
        }
        Ok(BorrowedMountedReader::new(
            self,
            id,
            default_order,
            prefix_orders,
        ))
    }
}
