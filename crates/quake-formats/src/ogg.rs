// SPDX-License-Identifier: GPL-2.0-or-later
//! Ogg movie container.
//! Pure core of `src/media/ogg.ts`: RFC 3533 page framing, packet lacing,
//! checksums, and logical stream ownership.

/// Ogg logical packet.
#[derive(Clone, Debug)]
pub struct OggPacket {
    pub data: Vec<u8>,
    pub first: bool,
    pub last: bool,
    pub granule: i64,
    pub index: usize,
}

/// Ogg movie: Theora video packets and raw Vorbis audio pages.
#[derive(Clone, Debug)]
pub struct OggMovie {
    pub video: Vec<OggPacket>,
    pub audio: Option<Vec<u8>>,
}

/// Maximum movie size (512 MiB).
pub const MAX_OGG_MOVIE_BYTES: usize = 512 * 1024 * 1024;

/// Maximum packet size (16 MiB).
pub const MAX_PACKET_BYTES: usize = 16 * 1024 * 1024;

/// Maximum logical streams.
pub const MAX_STREAMS: usize = 8;

fn checksum_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for (index, entry) in table.iter_mut().enumerate() {
        let mut value = (index as u32) << 24;
        for _ in 0..8 {
            value = if value & 0x80000000 != 0 {
                (value << 1) ^ 0x04c11db7
            } else {
                value << 1
            };
        }
        *entry = value;
    }
    table
}

struct LogicalStream {
    sequence: u32,
    packets: Vec<OggPacket>,
    pages: Vec<Vec<u8>>,
    pieces: Vec<Vec<u8>>,
    pending_bytes: usize,
    ended: bool,
}

/// Decodes an Ogg movie into video packets and audio pages.
pub fn decode_ogg_movie(bytes: &[u8]) -> Result<OggMovie, String> {
    if bytes.len() > MAX_OGG_MOVIE_BYTES {
        return Err("Ogg movie exceeds 512 MiB".to_string());
    }
    let table = checksum_table();
    let mut streams: Vec<(u32, LogicalStream)> = Vec::new();
    let mut offset = 0usize;
    while offset < bytes.len() {
        if offset + 27 > bytes.len()
            || u32_be(bytes, offset)? != 0x4f676753
            || bytes[offset + 4] != 0
        {
            return Err("Invalid or truncated Ogg page".to_string());
        }
        let flags = bytes[offset + 5];
        let segments = bytes[offset + 26] as usize;
        if flags & !7 != 0 || offset + 27 + segments > bytes.len() {
            return Err("Invalid Ogg page flags/lacing".to_string());
        }
        let lacing = &bytes[offset + 27..offset + 27 + segments];
        let payload_start = offset + 27 + segments;
        let mut payload_bytes = 0usize;
        for length in lacing {
            payload_bytes += *length as usize;
        }
        let end = payload_start + payload_bytes;
        if end > bytes.len() {
            return Err("Truncated Ogg page payload".to_string());
        }
        let mut crc = 0u32;
        for (position, &raw_byte) in bytes.iter().enumerate().take(end).skip(offset) {
            let byte = if position >= offset + 22 && position < offset + 26 {
                0
            } else {
                raw_byte
            };
            crc = (crc << 8) ^ table[((crc >> 24) ^ byte as u32) as usize & 0xff];
        }
        if crc != u32_le(bytes, offset + 22)? {
            return Err("Ogg page checksum mismatch".to_string());
        }
        let serial = u32_le(bytes, offset + 14)?;
        let sequence = u32_le(bytes, offset + 18)?;
        let stream_index = streams
            .iter()
            .position(|(serial_id, _)| *serial_id == serial);
        let index = match stream_index {
            Some(index) => {
                let (_, stream) = &streams[index];
                if flags & 2 != 0 || stream.ended {
                    return Err("Ogg logical stream restarted after admission".to_string());
                }
                index
            }
            None => {
                if flags & 2 == 0 || sequence != 0 || streams.len() >= MAX_STREAMS {
                    return Err("Invalid Ogg logical stream start".to_string());
                }
                streams.push((
                    serial,
                    LogicalStream {
                        sequence: 0,
                        packets: Vec::new(),
                        pages: Vec::new(),
                        pieces: Vec::new(),
                        pending_bytes: 0,
                        ended: false,
                    },
                ));
                streams.len() - 1
            }
        };
        let (_, stream) = &mut streams[index];
        if sequence != stream.sequence {
            return Err("Ogg packet sequence discontinuity".to_string());
        }
        stream.sequence += 1;
        if ((flags & 1) != 0) != (!stream.pieces.is_empty()) {
            return Err("Ogg packet sequence discontinuity".to_string());
        }
        stream.pages.push(bytes[offset..end].to_vec());
        let mut cursor = payload_start;
        let mut completed = Vec::new();
        for length in lacing {
            let length = *length as usize;
            stream.pieces.push(bytes[cursor..cursor + length].to_vec());
            stream.pending_bytes += length;
            cursor += length;
            if stream.pending_bytes > MAX_PACKET_BYTES {
                return Err("Ogg packet exceeds 16 MiB".to_string());
            }
            if length < 255 {
                let first = stream.packets.is_empty();
                let packet = if stream.pieces.len() == 1 {
                    stream.pieces[0].clone()
                } else {
                    stream.pieces.iter().flatten().copied().collect()
                };
                let packet_index = stream.packets.len();
                stream.packets.push(OggPacket {
                    data: packet,
                    first,
                    last: false,
                    granule: -1,
                    index: packet_index,
                });
                completed.push(packet_index);
                stream.pieces = Vec::new();
                stream.pending_bytes = 0;
            }
        }
        if let Some(&last) = completed.last() {
            let granule = i64::from_le_bytes(bytes[offset + 6..offset + 14].try_into().unwrap());
            let (_, stream) = &mut streams[index];
            stream.packets[last] = OggPacket {
                data: std::mem::take(&mut stream.packets[last].data),
                first: stream.packets[last].first,
                last: flags & 4 != 0,
                granule,
                index: last,
            };
        }
        if flags & 4 != 0 {
            let (_, stream) = &mut streams[index];
            if !stream.pieces.is_empty() {
                return Err("Ogg stream ends inside a packet".to_string());
            }
            stream.ended = true;
        }
        offset = end;
    }
    let mut video = None;
    let mut audio = None;
    for (_, stream) in streams {
        if !stream.ended {
            return Err("Truncated Ogg logical stream".to_string());
        }
        let first = stream
            .packets
            .first()
            .ok_or("Empty Ogg logical stream")?
            .data
            .clone();
        if first.len() < 7 {
            return Err("Empty Ogg logical stream".to_string());
        }
        let signature = String::from_utf8_lossy(&first[1..7]).into_owned();
        if first[0] == 0x80 && signature == "theora" {
            if video.is_some() {
                return Err("Multiple Theora video streams are unsupported".to_string());
            }
            video = Some(stream.packets);
        } else if first[0] == 1 && signature == "vorbis" {
            if audio.is_some() {
                return Err("Multiple Vorbis soundtracks are unsupported".to_string());
            }
            audio = Some(stream.pages.iter().flatten().copied().collect());
        }
    }
    let video = video.ok_or("Ogg movie has no complete Theora video")?;
    if video.len() < 4 {
        return Err("Ogg movie has no complete Theora video".to_string());
    }
    Ok(OggMovie { video, audio })
}

fn u32_be(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let slice = bytes.get(offset..offset + 4).ok_or("Truncated Ogg data")?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn u32_le(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let slice = bytes.get(offset..offset + 4).ok_or("Truncated Ogg data")?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
