// SPDX-License-Identifier: GPL-2.0-or-later
//! QTSAVE shared container framing.
//! Port of `src/persistence/save-image.ts` framing (save-image.ts
//! `decodeSaveImage` envelope handling).
//!
//! Layout:
//! ```text
//! bytes 0..8   ASCII "QTSAVE5\n"
//! bytes 8..12  header length (u32 little endian)
//! bytes 12..   header (map and content id, <= 4096 bytes), then checkpoint envelope
//! ```
//! QTSAVE4 uses the same header layout; QTSAVE3/QTSAVE2 are
//! payload-only (no header). Older magics are read, never written.

pub const MAGIC: &[u8] = b"QTSAVE5\n";
pub const MAGIC_V4: &[u8] = b"QTSAVE4\n";
pub const MAGIC_V3: &[u8] = b"QTSAVE3\n";
pub const MAGIC_V2: &[u8] = b"QTSAVE2\n";
pub const HEADER_LIMIT: usize = 4096;

#[derive(Debug, Clone)]
pub struct SaveHeader {
    pub map: String,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct SaveContainer {
    pub header: SaveHeader,
    pub payload: Vec<u8>,
}

pub fn encode(header: &SaveHeader, payload: &[u8]) -> Vec<u8> {
    let header_bytes = serde_json::to_vec(&serde_json::json!({
        "map": header.map,
        "content": header.content,
    }))
    .expect("SaveHeader is JSON-encodable");
    assert!(
        header_bytes.len() <= HEADER_LIMIT,
        "Save header exceeds 4096 bytes"
    );
    let mut out = Vec::with_capacity(12 + header_bytes.len() + payload.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&header_bytes);
    out.extend_from_slice(payload);
    out
}

pub fn decode(data: &[u8]) -> Result<SaveContainer, String> {
    // QTSAVE5 and QTSAVE4 share the header layout (length-prefixed header).
    if data.starts_with(MAGIC) || data.starts_with(MAGIC_V4) {
        let is_v5 = data.starts_with(MAGIC);
        if data.len() < 12 {
            return Err(if is_v5 {
                "QTSAVE5 truncated header length".to_string()
            } else {
                "QTSAVE4 truncated header length".to_string()
            });
        }
        let len = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
        if len > HEADER_LIMIT {
            return Err(format!("Save header exceeds {} bytes", HEADER_LIMIT));
        }
        if 12 + len > data.len() {
            return Err(if is_v5 {
                "QTSAVE5 truncated header".to_string()
            } else {
                "QTSAVE4 truncated header".to_string()
            });
        }
        let header_bytes = &data[12..12 + len];
        let header_value: serde_json::Value =
            serde_json::from_slice(header_bytes).map_err(|e| format!("invalid save header: {}", e))?;
        let header = SaveHeader {
            map: header_value
                .get("map")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            content: header_value
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        };
        return Ok(SaveContainer {
            header,
            payload: data[12 + len..].to_vec(),
        });
    }
    // QTSAVE3 and QTSAVE2 are payload-only (no header).
    if data.starts_with(MAGIC_V3) || data.starts_with(MAGIC_V2) {
        return Ok(SaveContainer {
            header: SaveHeader {
                map: String::new(),
                content: String::new(),
            },
            payload: data[8..].to_vec(),
        });
    }
    Err("unsupported unified save signature/version".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let header = SaveHeader {
            map: "e1m1".to_string(),
            content: "q1:classic:id1:1".to_string(),
        };
        let encoded = encode(&header, b"{\"schemaVersion\":4}");
        let decoded = decode(&encoded).unwrap();
        assert_eq!(decoded.header.map, "e1m1");
        assert_eq!(decoded.payload, b"{\"schemaVersion\":4}");
    }

    #[test]
    fn rejects_unknown_magic() {
        assert!(decode(b"QTSAVE9\njunk").is_err());
        assert!(decode(b"random").is_err());
    }
}
