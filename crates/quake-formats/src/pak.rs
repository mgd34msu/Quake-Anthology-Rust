// SPDX-License-Identifier: GPL-2.0-or-later
//! PAK archive directory (retail Quake/Quake II `PACK` format):
//! 12-byte header, then fixed 64-byte directory entries — 56-byte
//! NUL-padded name, `u32` data offset, `u32` data length.
//! Directories that are not 64-byte aligned fall back to the
//! variable-length layout (NUL-terminated name + offset + length)
//! emitted by some non-retail writers.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PakEntry {
    pub name: String,
    pub offset: u32,
    pub length: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PakHeader {
    pub directory_offset: u32,
    pub directory_length: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PakReader {
    pub header: PakHeader,
    pub entries: Vec<PakEntry>,
}

impl PakReader {
    /// Parses a PAK image's header and directory.
    ///
    /// # Errors
    /// Returns `Err` on truncated/malformed input (the TS equivalent throws).
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        if data.len() < 12 {
            return Err("PAK truncated header".to_string());
        }
        if &data[0..4] != b"PACK" {
            return Err("PAK bad magic".to_string());
        }
        let directory_offset = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        let directory_length = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
        let dir_start = directory_offset as usize;
        let dir_end = dir_start + directory_length as usize;
        if dir_end > data.len() {
            return Err("PAK directory exceeds image".to_string());
        }
        let directory = &data[dir_start..dir_end];
        let entries = if directory_length.is_multiple_of(64) {
            let mut entries = Vec::with_capacity(directory_length as usize / 64);
            for chunk in directory.as_chunks::<64>().0 {
                let name_bytes = &chunk[..56];
                let name_end = name_bytes.iter().position(|&b| b == 0).unwrap_or(56);
                let name = String::from_utf8_lossy(&name_bytes[..name_end]).to_string();
                let offset = u32::from_le_bytes([chunk[56], chunk[57], chunk[58], chunk[59]]);
                let length = u32::from_le_bytes([chunk[60], chunk[61], chunk[62], chunk[63]]);
                entries.push(PakEntry {
                    name,
                    offset,
                    length,
                });
            }
            entries
        } else {
            // Non-retail variable-length directory: each entry is a
            // NUL-terminated name followed by offset and length.
            let mut entries = Vec::new();
            let mut cursor = 0usize;
            while cursor < directory.len() {
                let name_end = directory[cursor..]
                    .iter()
                    .position(|&b| b == 0)
                    .ok_or_else(|| "PAK entry name not NUL-terminated".to_string())?
                    + cursor;
                let name = String::from_utf8_lossy(&directory[cursor..name_end]).to_string();
                if name_end + 9 > directory.len() {
                    return Err("PAK entry truncated".to_string());
                }
                let offset = u32::from_le_bytes([
                    directory[name_end + 1],
                    directory[name_end + 2],
                    directory[name_end + 3],
                    directory[name_end + 4],
                ]);
                let length = u32::from_le_bytes([
                    directory[name_end + 5],
                    directory[name_end + 6],
                    directory[name_end + 7],
                    directory[name_end + 8],
                ]);
                entries.push(PakEntry {
                    name,
                    offset,
                    length,
                });
                cursor = name_end + 9;
            }
            entries
        };
        Ok(Self {
            header: PakHeader {
                directory_offset,
                directory_length,
            },
            entries,
        })
    }

    pub fn find(&self, name: &str) -> Option<&PakEntry> {
        // PAK names compare case-insensitively on some builds; keep exact
        // match primary, then case-insensitive fallback.
        self.entries.iter().find(|e| e.name == name).or_else(|| {
            self.entries
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(name))
        })
    }

    pub fn read(&self, data: &[u8], entry: &PakEntry) -> Result<Vec<u8>, String> {
        let start = entry.offset as usize;
        let end = start + entry.length as usize;
        if end > data.len() {
            return Err("PAK entry out of bounds".to_string());
        }
        Ok(data[start..end].to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_pak() -> Vec<u8> {
        // Retail layout: payload first, then one fixed 64-byte entry.
        // The name field carries garbage after its NUL, as retail
        // writers leave the padding uninitialized.
        let payload = b"hello pak";
        let mut entry = [0xEEu8; 64];
        entry[..16].copy_from_slice(b"gfx/palette.lmp\0");
        entry[56..60].copy_from_slice(&12u32.to_le_bytes());
        entry[60..64].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        let directory_offset = 12 + payload.len();
        let mut data = Vec::new();
        data.extend_from_slice(b"PACK");
        data.extend_from_slice(&(directory_offset as u32).to_le_bytes());
        data.extend_from_slice(&64u32.to_le_bytes());
        data.extend_from_slice(payload);
        data.extend_from_slice(&entry);
        data
    }

    #[test]
    fn parses_directory_and_reads_entry() {
        let data = build_pak();
        let pak = PakReader::parse(&data).expect("valid PAK must parse");
        let entry = pak.find("gfx/palette.lmp").expect("entry must be found");
        assert_eq!(pak.read(&data, entry).unwrap(), b"hello pak");

        // Variable-length (non-retail) directory layout also parses.
        let payload = b"hello pak";
        let mut directory = Vec::new();
        directory.extend_from_slice(b"gfx/palette.lmp\0");
        directory.extend_from_slice(&12u32.to_le_bytes());
        directory.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        let mut legacy = Vec::new();
        legacy.extend_from_slice(b"PACK");
        legacy.extend_from_slice(&((12 + payload.len()) as u32).to_le_bytes());
        legacy.extend_from_slice(&(directory.len() as u32).to_le_bytes());
        legacy.extend_from_slice(payload);
        legacy.extend_from_slice(&directory);
        let pak = PakReader::parse(&legacy).expect("legacy-layout PAK must parse");
        let entry = pak.find("gfx/palette.lmp").expect("entry must be found");
        assert_eq!(pak.read(&legacy, entry).unwrap(), b"hello pak");
    }

    #[test]
    fn malformed_paks_error_instead_of_panicking() {
        assert!(PakReader::parse(b"").is_err());
        assert!(PakReader::parse(b"PAC").is_err());
        assert!(PakReader::parse(b"NOPE........").is_err());
        // Directory pointing past the image.
        let mut bad = Vec::new();
        bad.extend_from_slice(b"PACK");
        bad.extend_from_slice(&1000u32.to_le_bytes());
        bad.extend_from_slice(&64u32.to_le_bytes());
        assert!(PakReader::parse(&bad).is_err());
        // Entry name never NUL-terminated within the directory.
        let mut unterminated = Vec::new();
        unterminated.extend_from_slice(b"PACK");
        unterminated.extend_from_slice(&12u32.to_le_bytes());
        unterminated.extend_from_slice(&4u32.to_le_bytes());
        unterminated.extend_from_slice(b"abcd");
        assert!(PakReader::parse(&unterminated).is_err());
        // Entry data range past the image.
        let data = build_pak();
        let pak = PakReader::parse(&data).unwrap();
        let out_of_bounds = PakEntry {
            name: "x".to_string(),
            offset: 0,
            length: u32::MAX,
        };
        assert!(pak.read(&data, &out_of_bounds).is_err());
    }
}
