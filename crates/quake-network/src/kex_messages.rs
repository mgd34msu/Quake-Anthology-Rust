// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX message readers.
//! Port of the message readers in `createKexContext` in
//! `src/network/q2/codecs/kexdemo.ts`: damage indicators,
//! POI, help path, muzzleflash3, achievement, locprint,
//! splitclient, sound, and the compressed configstring blast
//! (zlib via `flate2`, mirroring `inflateSync` in the TS port).

use crate::coord::MessageReader;

/// Max damage indicators retained.
pub const MAX_DAMAGE_INDICATORS: usize = 4;
/// Max localization args.
pub const MAX_LOCALIZATION_ARGS: usize = 8;

/// One damage indicator.
#[derive(Clone, Debug, PartialEq)]
pub struct DamageIndicator {
    pub damage: i32,
    pub health: bool,
    pub armor: bool,
    pub shield: bool,
    pub direction: [f64; 3],
}

/// `readDamageKex` (`createKexContext` in
/// `src/network/q2/codecs/kexdemo.ts`): count byte, then per
/// indicator an encoded byte plus a vertex-normal `MSG_ReadDir`
/// byte.
pub fn read_damage_kex(reader: &mut MessageReader<'_>) -> Vec<DamageIndicator> {
    let count = reader.byte() as usize;
    let mut result = Vec::new();
    for i in 0..count {
        let encoded = reader.byte() as i32;
        let dir_index = reader.byte() as usize;
        let direction = crate::q2_anorms::BYTE_DIRS
            .get(dir_index)
            .copied()
            .unwrap_or([0.0, 0.0, 0.0]);
        if i >= MAX_DAMAGE_INDICATORS {
            continue;
        }
        result.push(DamageIndicator {
            damage: encoded & 0x1f,
            health: encoded & 0x20 != 0,
            armor: encoded & 0x40 != 0,
            shield: encoded & 0x80 != 0,
            direction,
        });
    }
    result
}

/// `readPoiKex` output.
#[derive(Clone, Debug, PartialEq)]
pub struct Poi {
    pub key: i32,
    pub time: i32,
    pub pos: [f64; 3],
    pub image: i32,
    pub color: i32,
    pub flags: i32,
}

/// `readPoiKex`.
pub fn read_poi_kex(reader: &mut MessageReader<'_>) -> Poi {
    Poi {
        key: reader.short() as u32 as i32 & 0xffff,
        time: reader.short() as u32 as i32 & 0xffff,
        pos: [reader.float() as f64, reader.float() as f64, reader.float() as f64],
        image: reader.short() as u32 as i32 & 0xffff,
        color: reader.byte() as i32,
        flags: reader.byte() as i32,
    }
}

/// `readHelpPathKex` output.
#[derive(Clone, Debug, PartialEq)]
pub struct HelpPath {
    pub start: bool,
    pub pos: [f64; 3],
    pub dir: [f64; 3],
}

/// `readHelpPathKex` (`createKexContext` in
/// `src/network/q2/codecs/kexdemo.ts`): start byte, three floats,
/// then a vertex-normal `MSG_ReadDir` byte.
pub fn read_help_path_kex(reader: &mut MessageReader<'_>) -> HelpPath {
    let start = reader.byte() != 0;
    let pos = [reader.float() as f64, reader.float() as f64, reader.float() as f64];
    let dir_index = reader.byte() as usize;
    let dir = crate::q2_anorms::BYTE_DIRS
        .get(dir_index)
        .copied()
        .unwrap_or([0.0, 0.0, 0.0]);
    HelpPath { start, pos, dir }
}

/// `readMuzzleflash3Kex`.
pub fn read_muzzleflash3_kex(reader: &mut MessageReader<'_>) -> (i32, i32) {
    (reader.short() as i32, reader.short() as u32 as i32 & 0xffff)
}

/// `KexMuzzleflash3T` (`codecs/kexdemo.ts`): entity + weapon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KexMuzzleflash3 {
    pub entity: i32,
    pub weapon: i32,
}

/// `readMuzzleflash3Kex` as a `KexMuzzleflash3`.
pub fn read_muzzleflash3_t(reader: &mut MessageReader<'_>) -> KexMuzzleflash3 {
    let (entity, weapon) = read_muzzleflash3_kex(reader);
    KexMuzzleflash3 { entity, weapon }
}

/// `PROTOCOL_KEX_DEMOS` (`codecs/kexdemo.ts`).
pub const PROTOCOL_KEX_DEMOS: i32 = 2022;
/// `PROTOCOL_KEX` (`codecs/kexdemo.ts`).
pub const PROTOCOL_KEX: i32 = 2023;

/// `createKexContext` (`codecs/kexdemo.ts`): the KEX
/// demo-message reader context, with the live server protocol
/// (demos use 2022, the game 2023) and the message readers.
pub struct KexDemoContext<'a> {
    pub reader: MessageReader<'a>,
    /// `kexServerProtocol`: 2023 live, 2022 for demos.
    pub protocol: i32,
}

impl<'a> KexDemoContext<'a> {
    /// `createKexContext(net_message)`.
    pub fn new(bytes: &'a [u8]) -> Self {
        KexDemoContext {
            reader: MessageReader::new(bytes),
            protocol: PROTOCOL_KEX,
        }
    }

    /// `setKexProtocol`.
    pub fn set_protocol(&mut self, protocol: i32) {
        self.protocol = protocol;
    }

    /// Demo-stream predicate: the 2022 head-precision branch.
    pub fn is_demo_protocol(&self) -> bool {
        self.protocol == PROTOCOL_KEX_DEMOS
    }

    /// `readDamageKex`.
    pub fn read_damage(&mut self) -> Vec<DamageIndicator> {
        read_damage_kex(&mut self.reader)
    }

    /// `readPoiKex`.
    pub fn read_poi(&mut self) -> Poi {
        read_poi_kex(&mut self.reader)
    }

    /// `readHelpPathKex`.
    pub fn read_help_path(&mut self) -> HelpPath {
        read_help_path_kex(&mut self.reader)
    }

    /// `readMuzzleflash3Kex`.
    pub fn read_muzzleflash3(&mut self) -> KexMuzzleflash3 {
        read_muzzleflash3_t(&mut self.reader)
    }

    /// `readLocprintKex`.
    pub fn read_locprint(&mut self) -> Result<Locprint, String> {
        read_locprint_kex(&mut self.reader)
    }

    /// `readConfigblastKex`.
    pub fn read_configblast(&mut self) -> Result<Vec<ConfigStringRecord>, String> {
        read_configblast_kex(&mut self.reader)
    }

    /// `readSoundKex`.
    pub fn read_sound(&mut self) -> KexSound {
        let demo_protocol = self.is_demo_protocol();
        read_sound_kex(&mut self.reader, demo_protocol)
    }
}

/// `readAchievementKex`.
pub fn read_achievement_kex(reader: &mut MessageReader<'_>) -> String {
    reader.string(2047)
}

/// `readLocprintKex` output.
#[derive(Clone, Debug, PartialEq)]
pub struct Locprint {
    pub flags: i32,
    pub base: String,
    pub args: Vec<String>,
}

/// `readLocprintKex`.
pub fn read_locprint_kex(reader: &mut MessageReader<'_>) -> Result<Locprint, String> {
    let flags = reader.byte() as i32;
    let base = reader.string(2047);
    let num_args = reader.byte() as usize;
    if num_args > MAX_LOCALIZATION_ARGS {
        return Err(format!(
            "kexdemo: svc_rr_locprint num_args {num_args} exceeds MAX_LOCALIZATION_ARGS ({MAX_LOCALIZATION_ARGS})"
        ));
    }
    let mut args = Vec::new();
    for _ in 0..num_args {
        args.push(reader.string(2047));
    }
    Ok(Locprint { flags, base, args })
}

/// `readSplitclientKex`.
pub fn read_splitclient_kex(reader: &mut MessageReader<'_>) -> i32 {
    reader.byte() as i32
}

/// `KexConfigstringRecordT` in `src/network/q2/codecs/kexdemo.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigStringRecord {
    pub index: i32,
    pub value: String,
}

/// zlib-decompress (RFC 1950) with the expected uncompressed length
/// as the output bound, like `inflateSync`'s `maxOutputLength`.
fn zlib_inflate(compressed: &[u8], uncompressed_len: usize) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let mut decoder = flate2::read::ZlibDecoder::new(compressed);
    let mut inflated = Vec::new();
    let mut limited = decoder.take(uncompressed_len as u64 + 1);
    limited
        .read_to_end(&mut inflated)
        .map_err(|_| "kexdemo: zlib inflate failed".to_string())?;
    if inflated.len() != uncompressed_len {
        return Err("kexdemo: zlib inflate failed".to_string());
    }
    Ok(inflated)
}

/// `readConfigblastKex` (`createKexContext` in
/// `src/network/q2/codecs/kexdemo.ts`): two `MSG_ReadWord` lengths,
/// a zlib blob (`inflateSync`), then `(index, value)` pairs.
pub fn read_configblast_kex(
    reader: &mut MessageReader<'_>,
) -> Result<Vec<ConfigStringRecord>, String> {
    let compressed_len = reader.short() as u32 as usize;
    let uncompressed_len = reader.short() as u32 as usize;
    let compressed = reader.read_data(compressed_len);
    if reader.badread {
        return Err("kexdemo: truncated configblast".to_string());
    }
    let inflated = zlib_inflate(&compressed, uncompressed_len)?;
    let mut buf = MessageReader::new(&inflated);
    let mut records = Vec::new();
    while buf.offset < buf.len() {
        let index = buf.short() as u32 as i32;
        let value = buf.string(2047);
        records.push(ConfigStringRecord { index, value });
        if buf.badread {
            break;
        }
    }
    Ok(records)
}

/// KEX sound bits.
pub const SND_VOLUME: i32 = 1 << 0;
pub const SND_ATTENUATION: i32 = 1 << 1;
pub const SND_POS: i32 = 1 << 2;
pub const SND_ENT: i32 = 1 << 3;
pub const SND_OFFSET: i32 = 1 << 4;
pub const SND_KEX_LARGE_ENT: i32 = 1 << 6;

/// `readSoundKex` output.
#[derive(Clone, Debug, PartialEq)]
pub struct KexSound {
    pub flags: i32,
    pub index: i32,
    pub volume: f64,
    pub attenuation: f64,
    pub timeofs: f64,
    pub entity: i32,
    pub channel: i32,
    pub pos: Option<[f64; 3]>,
}

/// `readSoundKex`.
pub fn read_sound_kex(reader: &mut MessageReader<'_>, demo_protocol: bool) -> KexSound {
    let flags = reader.byte() as i32;
    let index = reader.short() as u32 as i32 & 0xffff;
    let volume = if flags & SND_VOLUME != 0 {
        reader.byte() as f64 / 255.0
    } else {
        1.0
    };
    let attenuation = if flags & SND_ATTENUATION != 0 {
        reader.byte() as f64 / 64.0
    } else {
        1.0
    };
    let timeofs = if flags & SND_OFFSET != 0 {
        reader.byte() as f64 / 1000.0
    } else {
        0.0
    };
    let mut entity = 0;
    let mut channel = 0;
    let mut pos = None;
    if flags & SND_ENT != 0 {
        let entchan = if flags & SND_KEX_LARGE_ENT != 0 {
            reader.long() as u32 as i64
        } else {
            reader.short() as u32 as i64 & 0xffff
        };
        entity = (entchan >> 3) as i32;
        channel = (entchan & 7) as i32;
    }
    if flags & SND_POS != 0 {
        let _ = demo_protocol;
        pos = Some([reader.float() as f64, reader.float() as f64, reader.float() as f64]);
    }
    KexSound {
        flags,
        index,
        volume,
        attenuation,
        timeofs,
        entity,
        channel,
        pos,
    }
}

#[cfg(test)]
mod kex_messages_tests {
    use super::*;

    #[test]
    fn damage() {
        // TS `readDamageKex`: count, encoded byte, MSG_ReadDir byte
        // (vertex-normal index). Index 5 is [0,0,1] in bytedirs.
        let bytes = vec![1u8, 0b1100_1111, 5u8];
        let mut reader = MessageReader::new(&bytes);
        let indicators = read_damage_kex(&mut reader);
        assert_eq!(indicators.len(), 1);
        assert_eq!(indicators[0].damage, 15);
        assert!(indicators[0].shield);
        assert!(indicators[0].armor);
        assert_eq!(indicators[0].direction, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn poi_and_locprint() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&7i16.to_le_bytes());
        bytes.extend_from_slice(&99i16.to_le_bytes());
        for value in [1.0f32, 2.0, 3.0] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&4i16.to_le_bytes());
        bytes.push(1);
        bytes.push(2);
        let mut reader = MessageReader::new(&bytes);
        let poi = read_poi_kex(&mut reader);
        assert_eq!((poi.key, poi.time, poi.image), (7, 99, 4));
        let mut bytes = vec![3u8];
        bytes.extend_from_slice(b"key\0");
        bytes.push(2);
        bytes.extend_from_slice(b"a\0b\0");
        let mut reader = MessageReader::new(&bytes);
        let locprint = read_locprint_kex(&mut reader).unwrap();
        assert_eq!(locprint.args, vec!["a", "b"]);
        let mut bad = vec![0u8];
        bad.extend_from_slice(b"k\0");
        bad.push(9);
        let mut reader = MessageReader::new(&bad);
        assert!(read_locprint_kex(&mut reader).is_err());
    }

    #[test]
    fn sound() {
        let mut bytes = vec![1u8, 9, 0, 255];
        let mut reader = MessageReader::new(&bytes);
        let sound = read_sound_kex(&mut reader, false);
        assert_eq!((sound.index, sound.volume), (9, 1.0));
        assert_eq!(read_muzzleflash3_kex(&mut MessageReader::new(&[1, 0, 2, 0])), (1, 2));
        assert_eq!(read_achievement_kex(&mut MessageReader::new(b"win\0")), "win");
        assert_eq!(read_splitclient_kex(&mut MessageReader::new(&[3u8])), 3);
    }

    #[test]
    fn configblast_round_trip() {
        use std::io::Write as _;
        // Build the inflated payload: (index, value) pairs.
        let mut inflated = Vec::new();
        inflated.extend_from_slice(&7i16.to_le_bytes());
        inflated.extend_from_slice(b"sv_map=dm1\0");
        inflated.extend_from_slice(&42i16.to_le_bytes());
        inflated.extend_from_slice(b"hello\0");
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&inflated).unwrap();
        let compressed = encoder.finish().unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(compressed.len() as i16).to_le_bytes());
        bytes.extend_from_slice(&(inflated.len() as i16).to_le_bytes());
        bytes.extend_from_slice(&compressed);
        let mut reader = MessageReader::new(&bytes);
        let records = read_configblast_kex(&mut reader).unwrap();
        assert_eq!(
            records,
            vec![
                ConfigStringRecord {
                    index: 7,
                    value: "sv_map=dm1".to_string()
                },
                ConfigStringRecord {
                    index: 42,
                    value: "hello".to_string()
                },
            ]
        );
        // Length mismatch surfaces as an error, not partial records.
        let mut bad = bytes.clone();
        bad[3] = 255;
        let mut reader = MessageReader::new(&bad);
        assert!(read_configblast_kex(&mut reader).is_err());
    }
}
