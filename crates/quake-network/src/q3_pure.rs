// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 pure checksums.
//! Pure core of `src/network/q3/pure.ts`: archive checksum feed,
//! `SV_VerifyPaks_f` verification, download-name checks, stock
//! package names, and reference comparison. Mounts stay host-side.

use std::collections::HashSet;

use quake_core::md4::{block_checksum, block_checksum_key};
use quake_core::numeric::native_atoi;

/// One archive entry for checksum purposes.
#[derive(Clone, Debug, PartialEq)]
pub struct ArchiveEntry {
    pub byte_length: u64,
    pub crc32: u32,
    pub is_pak: bool,
}

/// `q3ArchiveChecksums`.
pub fn q3_archive_checksums(
    entries: &[ArchiveEntry],
    checksum_feed: i32,
) -> Result<(u32, u32), String> {
    if entries.iter().any(|entry| entry.is_pak) {
        return Err("Q3 pak checksums require a ZIP/PK3 central directory".to_string());
    }
    let mut bytes = Vec::new();
    for entry in entries.iter().filter(|entry| entry.byte_length > 0) {
        bytes.extend_from_slice(&entry.crc32.to_le_bytes());
    }
    Ok((
        block_checksum(&bytes),
        block_checksum_key(&bytes, checksum_feed as u32),
    ))
}

/// Pure-check server snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PureServer {
    pub enabled: bool,
    pub checksum_feed: i32,
    pub checksum_feed_server_id: i32,
    pub cgame_checksum: Option<i32>,
    pub ui_checksum: Option<i32>,
    pub loaded_pure_checksums: Vec<i32>,
}

/// Verification outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3PureResult {
    Ignored(&'static str),
    Authentic,
    Rejected,
}

/// `verifyQ3PureCommand` (`SV_VerifyPaks_f`).
pub fn verify_q3_pure_command(server: &Q3PureServer, argv: &[String]) -> Q3PureResult {
    if !server.enabled {
        return Q3PureResult::Ignored("disabled");
    }
    if native_atoi(argv.get(1).map(String::as_str).unwrap_or("")) < server.checksum_feed_server_id {
        return Q3PureResult::Ignored("outdated");
    }
    let rejected = Q3PureResult::Rejected;
    let (Some(cgame_checksum), Some(ui_checksum)) = (server.cgame_checksum, server.ui_checksum)
    else {
        return rejected;
    };
    if argv.len() < 6 || argv.len() - 5 > 1024 {
        return rejected;
    }
    let cgame = argv.get(2).map(String::as_str).unwrap_or("");
    let ui = argv.get(3).map(String::as_str).unwrap_or("");
    if cgame.starts_with('@')
        || native_atoi(cgame) != cgame_checksum
        || ui.starts_with('@')
        || native_atoi(ui) != ui_checksum
        || !argv
            .get(4)
            .map(String::as_str)
            .unwrap_or("")
            .starts_with('@')
    {
        return rejected;
    }
    let checksums: Vec<i32> = argv[5..].iter().map(|text| native_atoi(text)).collect();
    let reference_count = checksums.len() - 1;
    let mut unique = HashSet::new();
    for checksum in checksums.iter().take(reference_count) {
        if !unique.insert(*checksum) {
            return rejected;
        }
    }
    let loaded: HashSet<i32> = server
        .loaded_pure_checksums
        .iter()
        .take(1024)
        .copied()
        .collect();
    let mut checksum = server.checksum_feed;
    for reference in &unique {
        if !loaded.contains(reference) {
            return rejected;
        }
        checksum ^= reference;
    }
    checksum ^= reference_count as i32;
    if checksum == checksums[reference_count] {
        Q3PureResult::Authentic
    } else {
        rejected
    }
}

/// `checkQ3DownloadName`.
pub fn check_q3_download_name(name: &str) -> Result<(), String> {
    let safe = !name.is_empty()
        && name.len() < 4096
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_+./-".contains(c))
        && !name.starts_with('/')
        && name
            .split('/')
            .all(|component| !component.is_empty() && component != ".")
        && name.to_ascii_lowercase().ends_with(".pk3");
    if !safe {
        return Err(format!("Unsafe package download name: {name:?}"));
    }
    Ok(())
}

/// `q3StockPackage`.
pub fn q3_stock_package(name: &str) -> Option<&'static str> {
    let normalized = name.replace(['\\', ':'], "/").to_ascii_lowercase();
    for (prefix, label) in [("baseq3", "baseq3"), ("missionpack", "missionpack")] {
        if let Some(rest) = normalized.strip_prefix(&format!("{prefix}/pak")) {
            let (digit, tail) = rest.split_at(1.min(rest.len()));
            if matches!(digit, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8")
                && (tail.is_empty() || tail == ".pk3")
            {
                return Some(label);
            }
        }
    }
    None
}

/// One referenced server pak.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerPak {
    pub name: Option<String>,
    pub checksum: u32,
}

/// `compareQ3Packages`.
pub fn compare_q3_packages(
    referenced: &[ServerPak],
    loaded_checksums: &[u32],
    exists: &dyn Fn(&str) -> bool,
    download: bool,
    capacity: usize,
) -> Result<String, String> {
    if capacity == 0 {
        return Err("Package comparison needs a nonempty buffer".to_string());
    }
    let loaded: HashSet<u32> = loaded_checksums.iter().copied().collect();
    let mut result = String::new();
    let mut append = |text: &str| {
        let room = capacity.saturating_sub(1).saturating_sub(result.len());
        result.push_str(&text.chars().take(room).collect::<String>());
    };
    for pack in referenced {
        let Some(name) = pack.name.as_deref() else {
            continue;
        };
        if name.is_empty() || loaded.contains(&pack.checksum) || q3_stock_package(name).is_some() {
            continue;
        }
        let remote = format!("{name}.pk3");
        check_q3_download_name(&remote)?;
        let present = exists(&remote);
        if download {
            append(&format!("@{remote}@"));
            append(&format!("{name}.{:08x}.pk3", pack.checksum));
        } else {
            append(&remote);
            if present {
                append(" (local file exists with wrong checksum)");
            }
            append("\n");
        }
    }
    Ok(result)
}
