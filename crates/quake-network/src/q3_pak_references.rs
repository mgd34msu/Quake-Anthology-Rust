// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 pak reference tracking.
//! Port of `src/network/q3/pak-references.ts` (from id Software's
//! `code/qcommon/files.c`).

use quake_core::numeric::native_atoi;

use crate::q3_tokenize::tokenize_command;

fn argv(text: &str) -> Vec<String> {
    tokenize_command(text).map(|tokens| tokens.argv).unwrap_or_default()
}

pub const ALL_REFERENCE_FLAGS: u32 = 0x0f;
const BIG_INFO_PAYLOAD_LENGTH: usize = 8191;
const MAX_SEARCH_PATHS: usize = 4096;

/// `PakReferenceFlag` in `src/network/q3/pak-references.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PakReferenceFlag(pub u32);

impl PakReferenceFlag {
    pub const GENERAL: PakReferenceFlag = PakReferenceFlag(0x01);
    pub const UI: PakReferenceFlag = PakReferenceFlag(0x02);
    pub const CGAME: PakReferenceFlag = PakReferenceFlag(0x04);
    pub const QAGAME: PakReferenceFlag = PakReferenceFlag(0x08);
}

/// `PakCatalogEntry` in `src/network/q3/pak-references.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PakCatalogEntry {
    pub game: String,
    pub basename: String,
    pub archive_path: String,
    pub checksum: u32,
    pub pure_checksum: u32,
}

/// `PakReferenceSnapshot`.
#[derive(Clone, Debug, PartialEq)]
pub struct PakReferenceSnapshot {
    pub pack: PakCatalogEntry,
    pub flags: u32,
}

/// `ServerPak`.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerPak {
    pub checksum: u32,
    pub name: Option<String>,
}

/// `PureSearchPath<T>`.
#[derive(Clone, Debug, PartialEq)]
pub enum PureSearchPath<T> {
    Directory { value: T },
    Pak { value: T, checksum: u32 },
}

/// `ServerPakSet`.
#[derive(Clone, Debug, Default)]
pub struct ServerPakSet {
    sums: Vec<i32>,
    names: Vec<Option<String>>,
}

impl ServerPakSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn checksums(&self) -> &[i32] {
        &self.sums
    }

    pub fn set_checksums(&mut self, text: &str) -> usize {
        self.sums = argv(text)
            .into_iter()
            .take(MAX_SEARCH_PATHS)
            .map(|token| native_atoi(&token))
            .collect();
        self.sums.len()
    }

    pub fn set_names(&mut self, text: &str, clear_count: Option<usize>) {
        let clear_count = clear_count.unwrap_or(self.sums.len());
        for slot in self.names.iter_mut().take(clear_count) {
            *slot = None;
        }
        let names = argv(text).into_iter().take(MAX_SEARCH_PATHS).collect::<Vec<_>>();
        for (index, name) in names.into_iter().enumerate() {
            if index >= self.names.len() {
                self.names.resize(index + 1, None);
            }
            self.names[index] = Some(name);
        }
    }

    pub fn snapshot(&self) -> Vec<ServerPak> {
        self.sums
            .iter()
            .enumerate()
            .map(|(index, sum)| ServerPak {
                checksum: *sum as u32,
                name: self.names.get(index).cloned().flatten(),
            })
            .collect()
    }
}

struct BigInfoString {
    value: String,
}

impl BigInfoString {
    fn new() -> Self {
        Self { value: String::new() }
    }

    fn append(&mut self, text: &str) {
        let remaining = BIG_INFO_PAYLOAD_LENGTH.saturating_sub(self.value.len());
        if remaining > 0 {
            self.value.push_str(&text.chars().take(remaining).collect::<String>());
        }
    }

    fn nonempty(&self) -> bool {
        !self.value.is_empty()
    }

    fn result(self) -> String {
        self.value
    }
}

fn checksum_pattern(value: i64, label: &str) -> Result<u32, String> {
    if value < -0x8000_0000 || value > 0xffff_ffff {
        return Err(format!("{label} must be a signed or unsigned 32-bit integer"));
    }
    Ok(value as u32)
}

fn signed_checksum(value: u32) -> String {
    (value as i32).to_string()
}

fn ascii_lower_code(code: u32) -> u32 {
    if (65..=90).contains(&code) {
        code + 32
    } else {
        code
    }
}

fn suffix_equals(path: &str, suffix: &str) -> bool {
    if path.len() < suffix.len() {
        return false;
    }
    let offset = path.len() - suffix.len();
    let path_bytes = path.as_bytes();
    let suffix_bytes = suffix.as_bytes();
    suffix_bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| ascii_lower_code(path_bytes[offset + index] as u32) == *byte as u32)
}

fn excludes_general_reference(path: &str) -> bool {
    suffix_equals(path, ".shader")
        || suffix_equals(path, ".txt")
        || suffix_equals(path, ".cfg")
        || suffix_equals(path, ".config")
        || path.contains("levelshots")
        || suffix_equals(path, ".bot")
        || suffix_equals(path, ".arena")
        || suffix_equals(path, ".menu")
}

/// `allowedPureLoosePath`.
pub fn allowed_pure_loose_path(path: &str) -> bool {
    suffix_equals(path, ".cfg")
        || suffix_equals(path, ".menu")
        || suffix_equals(path, ".game")
        || suffix_equals(path, ".dm_68")
        || suffix_equals(path, ".dat")
}

fn checked_reference_flags(flags: u32) -> Result<u32, String> {
    if flags > ALL_REFERENCE_FLAGS {
        return Err(format!(
            "Pak reference flags must use only the mask {ALL_REFERENCE_FLAGS}"
        ));
    }
    Ok(flags)
}

fn included_in_referenced_report(pack: &PakCatalogEntry, flags: u32) -> bool {
    flags != 0 || pack.game.get(..6).map_or(false, |prefix| prefix.to_lowercase() != "baseq3")
}

/// `isPakPure`.
pub fn is_pak_pure(checksum: i64, server_checksums: &[i64]) -> Result<bool, String> {
    let pattern = checksum_pattern(checksum, "Pak checksum")?;
    if server_checksums.is_empty() {
        return Ok(true);
    }
    let mut matched = false;
    for server_checksum in server_checksums {
        if pattern == checksum_pattern(*server_checksum, "Server pak checksum")? {
            matched = true;
        }
    }
    Ok(matched)
}

/// `reorderPurePaks`.
pub fn reorder_pure_paks<T: Clone>(
    search_paths: &[PureSearchPath<T>],
    server_checksums: &[i64],
) -> Result<Vec<PureSearchPath<T>>, String> {
    let mut reordered = search_paths.to_vec();
    for search_path in &reordered {
        if let PureSearchPath::Pak { checksum, .. } = search_path {
            checksum_pattern(*checksum as i64, "Pak checksum")?;
        }
    }
    let mut insertion_index = 0;
    for server_checksum in server_checksums {
        let pattern = checksum_pattern(*server_checksum, "Server pak checksum")?;
        for index in insertion_index..reordered.len() {
            let search_path = reordered[index].clone();
            if let PureSearchPath::Pak { checksum, .. } = search_path {
                if checksum_pattern(checksum as i64, "Pak checksum")? == pattern {
                    reordered.remove(index);
                    reordered.insert(insertion_index, search_path);
                    insertion_index += 1;
                    break;
                }
            }
        }
    }
    Ok(reordered)
}

struct PakReferenceState {
    pack: PakCatalogEntry,
    flags: u32,
}

/// `PakReferences`.
pub struct PakReferences<R: FnMut() -> f64> {
    states: Vec<PakReferenceState>,
    checksum_feed: u32,
    random: R,
    fake_checksum: u32,
}

impl<R: FnMut() -> f64> PakReferences<R> {
    pub fn new(packs: Vec<PakCatalogEntry>, checksum_feed: i64, mut random: R) -> Result<Self, String> {
        let checksum_feed = checksum_pattern(checksum_feed, "Checksum feed")?;
        let mut states = Vec::new();
        let mut seen = Vec::new();
        for pack in packs {
            checksum_pattern(pack.checksum as i64, &format!("Checksum for {}", pack.archive_path))?;
            checksum_pattern(pack.pure_checksum as i64, &format!("Pure checksum for {}", pack.archive_path))?;
            if seen.iter().any(|other: &PakCatalogEntry| other.archive_path == pack.archive_path) {
                return Err("Pak catalog contains the same identity more than once".to_string());
            }
            seen.push(pack.clone());
            states.push(PakReferenceState { pack, flags: 0 });
        }
        let _ = &mut random;
        Ok(Self {
            states,
            checksum_feed,
            random,
            fake_checksum: 0,
        })
    }

    fn add_state(&mut self, pack: PakCatalogEntry) -> Result<(), String> {
        checksum_pattern(pack.checksum as i64, &format!("Checksum for {}", pack.archive_path))?;
        checksum_pattern(pack.pure_checksum as i64, &format!("Pure checksum for {}", pack.archive_path))?;
        if self.states.iter().any(|state| state.pack.archive_path == pack.archive_path) {
            return Err("Pak catalog contains the same identity more than once".to_string());
        }
        self.states.insert(0, PakReferenceState { pack, flags: 0 });
        Ok(())
    }

    /// `prependPack`.
    pub fn prepend_pack(&mut self, pack: PakCatalogEntry) -> Result<(), String> {
        self.add_state(pack)
    }

    /// `reorderPacks`.
    pub fn reorder_packs(&mut self, packs: &[PakCatalogEntry]) -> Result<(), String> {
        if packs.len() != self.states.len() {
            return Err("Pak reorder must retain every catalog identity exactly once".to_string());
        }
        let mut ordered = Vec::with_capacity(packs.len());
        let mut seen: Vec<&str> = Vec::new();
        for pack in packs {
            if seen.contains(&pack.archive_path.as_str()) {
                return Err("Pak reorder must retain every catalog identity exactly once".to_string());
            }
            seen.push(&pack.archive_path);
            let Some(index) = self.states.iter().position(|state| state.pack.archive_path == pack.archive_path) else {
                return Err("Pak reorder contains an unmounted identity".to_string());
            };
            ordered.push(index);
        }
        let mut taken: Vec<Option<PakReferenceState>> =
            std::mem::take(&mut self.states).into_iter().map(Some).collect();
        self.states = ordered
            .into_iter()
            .filter_map(|index| taken[index].take())
            .collect();
        Ok(())
    }

    /// `retainLooseReference`.
    pub fn retain_loose_reference(&mut self, previous: &Self) {
        self.fake_checksum = previous.fake_checksum;
    }

    /// `recordPackedOpen`.
    pub fn record_packed_open(&mut self, archive_path: &str, requested_path: &str) -> Result<(), String> {
        let Some(state) = self.states.iter_mut().find(|state| state.pack.archive_path == archive_path) else {
            return Err("Packed open does not belong to this pak catalog".to_string());
        };
        if state.flags & PakReferenceFlag::GENERAL.0 == 0 && !excludes_general_reference(requested_path) {
            state.flags |= PakReferenceFlag::GENERAL.0;
        }
        if state.flags & PakReferenceFlag::QAGAME.0 == 0 && requested_path.contains("qagame.qvm") {
            state.flags |= PakReferenceFlag::QAGAME.0;
        }
        if state.flags & PakReferenceFlag::CGAME.0 == 0 && requested_path.contains("cgame.qvm") {
            state.flags |= PakReferenceFlag::CGAME.0;
        }
        if state.flags & PakReferenceFlag::UI.0 == 0 && requested_path.contains("ui.qvm") {
            state.flags |= PakReferenceFlag::UI.0;
        }
        Ok(())
    }

    /// `recordLooseOpen`.
    pub fn record_loose_open(&mut self, requested_path: &str) -> Result<(), String> {
        if allowed_pure_loose_path(requested_path) {
            return Ok(());
        }
        let random = (self.random)();
        if !random.is_finite() || random < 0.0 || random > 1.0 {
            return Err("Filesystem random source must return a finite value from 0 through 1".to_string());
        }
        self.fake_checksum = random.trunc() as u32;
        Ok(())
    }

    /// `clear`.
    pub fn clear(&mut self, flags: u32) -> Result<(), String> {
        let mask = if flags == 0 {
            ALL_REFERENCE_FLAGS
        } else {
            checked_reference_flags(flags)?
        };
        for state in &mut self.states {
            state.flags &= !mask;
        }
        Ok(())
    }

    /// `snapshot`.
    pub fn snapshot(&self) -> Vec<PakReferenceSnapshot> {
        self.states
            .iter()
            .map(|state| PakReferenceSnapshot {
                pack: state.pack.clone(),
                flags: state.flags,
            })
            .collect()
    }

    /// `loadedPakChecksums`.
    pub fn loaded_pak_checksums(&self) -> String {
        let mut info = BigInfoString::new();
        for state in &self.states {
            info.append(&format!("{} ", signed_checksum(state.pack.checksum)));
        }
        info.result()
    }

    /// `loadedPakNames`.
    pub fn loaded_pak_names(&self) -> String {
        let mut info = BigInfoString::new();
        for state in &self.states {
            if info.nonempty() {
                info.append(" ");
            }
            info.append(&state.pack.basename);
        }
        info.result()
    }

    /// `loadedPakPureChecksums`.
    pub fn loaded_pak_pure_checksums(&self) -> String {
        let mut info = BigInfoString::new();
        for state in &self.states {
            info.append(&format!("{} ", signed_checksum(state.pack.pure_checksum)));
        }
        info.result()
    }

    /// `referencedPakChecksums`.
    pub fn referenced_pak_checksums(&self) -> String {
        let mut info = BigInfoString::new();
        for state in &self.states {
            if included_in_referenced_report(&state.pack, state.flags) {
                info.append(&format!("{} ", signed_checksum(state.pack.checksum)));
            }
        }
        info.result()
    }

    /// `referencedPakNames`.
    pub fn referenced_pak_names(&self) -> String {
        let mut info = BigInfoString::new();
        for state in &self.states {
            if info.nonempty() {
                info.append(" ");
            }
            if included_in_referenced_report(&state.pack, state.flags) {
                info.append(&format!("{}/{}", state.pack.game, state.pack.basename));
            }
        }
        info.result()
    }

    /// `referencedPakPureChecksums`.
    pub fn referenced_pak_pure_checksums(&self) -> String {
        let mut info = BigInfoString::new();
        let mut checksum = self.checksum_feed;
        let mut general_count = 0u32;
        for flag in [PakReferenceFlag::CGAME, PakReferenceFlag::UI, PakReferenceFlag::GENERAL] {
            if flag == PakReferenceFlag::GENERAL {
                info.append("@ ");
            }
            for state in &self.states {
                if state.flags & flag.0 == 0 {
                    continue;
                }
                info.append(&format!("{} ", signed_checksum(state.pack.pure_checksum)));
                if flag == PakReferenceFlag::CGAME || flag == PakReferenceFlag::UI {
                    break;
                }
                checksum ^= state.pack.pure_checksum;
                general_count += 1;
            }
            if self.fake_checksum != 0 {
                info.append(&format!("{} ", self.fake_checksum));
            }
        }
        checksum ^= general_count;
        info.append(&signed_checksum(checksum));
        info.result()
    }

    /// `gamePureChecksum`.
    pub fn game_pure_checksum(&self) -> String {
        let mut info = String::new();
        for state in &self.states {
            if state.flags & PakReferenceFlag::QAGAME.0 != 0 {
                info = signed_checksum(state.pack.checksum);
            }
        }
        info
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(game: &str, basename: &str, checksum: u32, pure_checksum: u32) -> PakCatalogEntry {
        PakCatalogEntry {
            game: game.to_string(),
            basename: basename.to_string(),
            archive_path: format!("{game}/{basename}"),
            checksum,
            pure_checksum,
        }
    }

    #[test]
    fn allowed_loose_paths() {
        assert!(allowed_pure_loose_path("x.CFG"));
        assert!(allowed_pure_loose_path("x.menu"));
        assert!(allowed_pure_loose_path("x.game"));
        assert!(allowed_pure_loose_path("x.dm_68"));
        assert!(allowed_pure_loose_path("x.dat"));
        assert!(!allowed_pure_loose_path("x.txt"));
        assert!(!allowed_pure_loose_path("x.def"));
    }

    #[test]
    fn is_pak_pure_empty_and_match() {
        assert_eq!(is_pak_pure(5, &[]).unwrap(), true);
        assert_eq!(is_pak_pure(5, &[1, 5]).unwrap(), true);
        assert_eq!(is_pak_pure(5, &[1, 2]).unwrap(), false);
        assert_eq!(is_pak_pure(-1, &[0xffff_ffff]).unwrap(), true);
        assert!(is_pak_pure(0x1_0000_0000, &[1]).is_err());
    }

    #[test]
    fn reorder_pure_paks_moves_matches_first() {
        let paths = vec![
            PureSearchPath::Directory { value: "d" },
            PureSearchPath::Pak { value: "a", checksum: 11 },
            PureSearchPath::Pak { value: "b", checksum: 22 },
        ];
        let reordered = reorder_pure_paks(&paths, &[22]).unwrap();
        assert_eq!(
            reordered,
            vec![
                PureSearchPath::Pak { value: "b", checksum: 22 },
                PureSearchPath::Directory { value: "d" },
                PureSearchPath::Pak { value: "a", checksum: 11 },
            ]
        );
    }

    #[test]
    fn reference_round_trip_reports() {
        let mut refs = PakReferences::new(
            vec![pack("baseq3", "pak0.pk3", 100, 200), pack("missionpack", "pak1.pk3", 300, 400)],
            7,
            || 0.75,
        )
        .unwrap();
        refs.record_packed_open("baseq3/pak0.pk3", "scripts/x.shader").unwrap();
        refs.record_packed_open("missionpack/pak1.pk3", "cgame.qvm").unwrap();
        refs.record_loose_open("x.txt").unwrap();
        assert_eq!(refs.loaded_pak_checksums(), "100 300 ");
        assert_eq!(refs.loaded_pak_names(), "pak0.pk3 pak1.pk3");
        assert_eq!(refs.loaded_pak_pure_checksums(), "200 400 ");
        assert_eq!(refs.referenced_pak_checksums(), "300 ");
        assert_eq!(refs.referenced_pak_names(), "missionpack/pak1.pk3");
        assert_eq!(refs.snapshot()[0].flags, 0);
        assert_eq!(refs.snapshot()[1].flags, PakReferenceFlag::CGAME.0 | PakReferenceFlag::GENERAL.0);
        assert_eq!(refs.game_pure_checksum(), "");
    }

    #[test]
    fn server_pak_set_assigns() {
        let mut set = ServerPakSet::new();
        assert_eq!(set.set_checksums("1 2 3"), 3);
        set.set_names("a b", None);
        assert_eq!(
            set.snapshot(),
            vec![
                ServerPak { checksum: 1, name: Some("a".to_string()) },
                ServerPak { checksum: 2, name: Some("b".to_string()) },
                ServerPak { checksum: 3, name: None },
            ]
        );
    }
}