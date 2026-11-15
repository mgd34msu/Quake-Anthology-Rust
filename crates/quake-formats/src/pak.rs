// SPDX-License-Identifier: GPL-2.0-or-later
//! PAK archive directory. Port of `src/content/archive/` PAK subset.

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
        let dir_end = directory_offset as usize + directory_length as usize;
        if dir_end > data.len() {
            return Err("PAK directory exceeds image".to_string());
        }
        let mut entries = Vec::new();
        let mut cursor = directory_offset as usize;
        while cursor < dir_end {
            let name_end = data[cursor..dir_end]
                .iter()
                .position(|&b| b == 0)
                .ok_or_else(|| "PAK entry name not NUL-terminated".to_string())?
                + cursor;
            let name = String::from_utf8_lossy(&data[cursor..name_end]).to_string();
            if name_end + 8 > dir_end {
                return Err("PAK entry truncated".to_string());
            }
            let offset = u32::from_le_bytes([
                data[name_end + 1],
                data[name_end + 2],
                data[name_end + 3],
                data[name_end + 4],
            ]);
            let length = u32::from_le_bytes([
                data[name_end + 5],
                data[name_end + 6],
                data[name_end + 7],
                data[name_end + 8],
            ]);
            entries.push(PakEntry {
                name,
                offset,
                length,
            });
            cursor = name_end + 9;
        }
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
