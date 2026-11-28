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
        let header_value: serde_json::Value = serde_json::from_slice(header_bytes)
            .map_err(|e| format!("invalid save header: {}", e))?;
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
    fn save_container_roundtrip() {
        let header = SaveHeader {
            map: "maps/e1m1.bsp".to_string(),
            content: "q1-classic-id1".to_string(),
        };
        let payload = vec![1u8, 2, 3, 4, 5];
        let encoded = encode(&header, &payload);
        let decoded = decode(&encoded).expect("own encoding must decode");
        assert_eq!(decoded.header.map, header.map);
        assert_eq!(decoded.header.content, header.content);
        assert_eq!(decoded.payload, payload);
    }

    #[test]
    fn save_container_rejects_corruption() {
        assert!(decode(b"").is_err());
        assert!(decode(b"QTSAVE9\nrest").is_err());
        // Truncated header length field.
        assert!(decode(b"QTSAVE5\n\x01\x02").is_err());
        // Header length over the 4096-byte limit.
        let mut over = b"QTSAVE5\n".to_vec();
        over.extend_from_slice(&5000u32.to_le_bytes());
        assert!(decode(&over).is_err());
        // Header length within limit but body truncated.
        let mut truncated = b"QTSAVE5\n".to_vec();
        truncated.extend_from_slice(&10u32.to_le_bytes());
        truncated.extend_from_slice(b"{}");
        assert!(decode(&truncated).is_err());
        // Header present but not JSON.
        let mut bad_json = b"QTSAVE5\n".to_vec();
        bad_json.extend_from_slice(&3u32.to_le_bytes());
        bad_json.extend_from_slice(b"xxx");
        assert!(decode(&bad_json).is_err());
    }

    #[test]
    fn legacy_payload_only_saves_decode() {
        let decoded = decode(b"QTSAVE3\npayload-bytes").expect("v3 must decode");
        assert_eq!(decoded.payload, b"payload-bytes");
        assert!(decoded.header.map.is_empty());
    }
}
