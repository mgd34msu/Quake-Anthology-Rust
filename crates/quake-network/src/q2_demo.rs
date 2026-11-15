// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 demo (dm2) framing + recorded protocol classification.
//! Port of `readQ2Demo` / `writeQ2DemoRecord` / `finishQ2Demo`
//! / `recordedProtocol` in `network/q2/demo.ts`. Replay
//! (`playQ2Demo`/`readQ2DemoHeader`) routes through the codec.

/// One demo record (`Q2DemoRecord`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2DemoRecord {
    pub offset: usize,
    pub bytes: Vec<u8>,
}

/// `readQ2Demo` in `network/q2/demo.ts`: length-prefixed records,
/// `-1` terminates.
pub fn read_q2_demo(bytes: &[u8]) -> Result<Vec<Q2DemoRecord>, String> {
    let mut records = Vec::new();
    let mut offset = 0usize;
    while offset < bytes.len() {
        if offset + 4 > bytes.len() {
            return Err("Truncated Q2 demo record header".to_owned());
        }
        let start = offset;
        let length = i32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]]);
        offset += 4;
        if length == -1 {
            return Ok(records);
        }
        if length < 0 || offset + length as usize > bytes.len() {
            return Err("Truncated Q2 demo packet".to_owned());
        }
        records.push(Q2DemoRecord {
            offset: start,
            bytes: bytes[offset..offset + length as usize].to_vec(),
        });
        offset += length as usize;
    }
    Ok(records)
}

/// `writeQ2DemoRecord` in `network/q2/demo.ts`.
pub fn write_q2_demo_record(bytes: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(bytes.len() + 4);
    result.extend((bytes.len() as i32).to_le_bytes());
    result.extend_from_slice(bytes);
    result
}

/// `finishQ2Demo` in `network/q2/demo.ts`.
pub fn finish_q2_demo() -> [u8; 4] {
    [255, 255, 255, 255]
}

/// Classify a recorded protocol preamble (`recordedProtocol`
/// in `network/q2/demo.ts`): `(kind, version, revision)`.
pub fn recorded_protocol(version: i64, revision: Option<i64>) -> Result<(String, i64, i64), String> {
    match version {
        26 | 34 => Ok(("q2-classic".to_owned(), 34, 0)),
        35 | 36 => {
            let revision = revision.ok_or_else(|| "missing recorded revision".to_owned())?;
            if version == 35 {
                if (1903..=1905).contains(&revision) {
                    Ok(("q2-r1q2".to_owned(), 35, revision))
                } else {
                    Err(format!("Unsupported recorded R1Q2 revision {revision}"))
                }
            } else if revision == 1015 || (1017..=1026).contains(&revision) {
                Ok(("q2-q2pro".to_owned(), 36, revision))
            } else {
                Err(format!("Unsupported recorded Q2PRO revision {revision}"))
            }
        }
        1038 => Ok(("q2-rerelease".to_owned(), 1038, 0)),
        4038 => Ok(("q2-private-classic".to_owned(), 4038, 0)),
        2022 => Ok(("q2-kex-demo".to_owned(), 2022, 0)),
        2023 => Ok(("q2-kex".to_owned(), 2023, 0)),
        _ => Err(format!("Unsupported recorded Q2 protocol {version}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing() {
        let record = write_q2_demo_record(b"abc");
        assert_eq!(&record[..4], &[3, 0, 0, 0]);
        let mut stream = record.clone();
        stream.extend(finish_q2_demo());
        let records = read_q2_demo(&stream).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].bytes, vec![b'a', b'b', b'c']);
        assert!(read_q2_demo(&stream[..2]).is_err());
    }

    #[test]
    fn classification() {
        assert_eq!(recorded_protocol(34, None).unwrap().0, "q2-classic");
        assert_eq!(recorded_protocol(35, Some(1904)).unwrap().2, 1904);
        assert!(recorded_protocol(35, Some(1)).is_err());
        assert_eq!(recorded_protocol(36, Some(1020)).unwrap().0, "q2-q2pro");
        assert_eq!(recorded_protocol(2023, None).unwrap().0, "q2-kex");
        assert!(recorded_protocol(1, None).is_err());
    }
}
