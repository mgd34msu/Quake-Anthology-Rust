// SPDX-License-Identifier: GPL-2.0-or-later
//! Demo recording paths and packet types.
//! Port of `src/app/bootstrap/demo-recording.ts`: `recordingPath`,
//! `DemoRecordingPacket`, `DemoRecordingSeed`, `DemoRecordingSink`.
//! Ordered disk writes (`DemoRecording`) live in
//! `crate::app_hosts_a::DemoRecordingWriter`; framing here reuses the
//! `quake-network` demo codecs instead of duplicating them.

use quake_content::paths::normalize_resource_path;
use quake_network::{mvd, q1_demo, q2_demo, q3_demo};

/// A demo recording identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DemoRecordingIdentity {
    pub kind: &'static str,
}

/// `DemoRecordingPacket` in `src/app/bootstrap/demo-recording.ts`:
/// one accepted protocol message, keyed by the `kind` discriminant.
/// The Q1 view angles ride in the packet (`[f64; 3]`, matching the
/// `quake-network` NetQuake demo record); the QW leg carries the
/// [`q1_demo::QuakeWorldDemoRecord`] the network codec frames.
#[derive(Clone, Debug, PartialEq)]
pub enum DemoRecordingPacket {
    Q2Server {
        message: Vec<u8>,
    },
    Mvd {
        message: Vec<u8>,
    },
    Q1 {
        message: Vec<u8>,
        view_angles: [f64; 3],
    },
    Qw {
        record: q1_demo::QuakeWorldDemoRecord,
    },
    Q2 {
        message: Vec<u8>,
    },
    Q3 {
        sequence: i32,
        message: Vec<u8>,
    },
}

impl DemoRecordingPacket {
    /// The TS `kind` discriminant.
    pub fn kind(&self) -> &'static str {
        match self {
            DemoRecordingPacket::Q2Server { .. } => "q2-server",
            DemoRecordingPacket::Mvd { .. } => "mvd",
            DemoRecordingPacket::Q1 { .. } => "q1",
            DemoRecordingPacket::Qw { .. } => "qw",
            DemoRecordingPacket::Q2 { .. } => "q2",
            DemoRecordingPacket::Q3 { .. } => "q3",
        }
    }
}

/// `DemoRecordingSeed` in `src/app/bootstrap/demo-recording.ts`:
/// the identity plus the complete signon/gamestate and baselines.
/// The producer then admits a non-delta first frame.
#[derive(Clone, Debug, PartialEq)]
pub struct DemoRecordingSeed {
    pub identity: DemoRecordingIdentity,
    pub packets: Vec<DemoRecordingPacket>,
}

/// `DemoRecordingSink` in `src/app/bootstrap/demo-recording.ts`:
/// ordered appends of accepted protocol messages. Synchronous here;
/// the TS promise chain is inline order in this single-threaded port.
pub trait DemoRecordingSink {
    fn append(&mut self, packet: &DemoRecordingPacket) -> Result<(), String>;
}

/// `DemoRecording.open` precondition in TS: the seed must be
/// non-empty and every packet must match the identity kind.
pub fn validate_recording_seed(seed: &DemoRecordingSeed) -> Result<(), String> {
    if seed.packets.is_empty()
        || seed
            .packets
            .iter()
            .any(|packet| packet.kind() != seed.identity.kind)
    {
        return Err("Recording requires matching initial source state".to_string());
    }
    Ok(())
}

/// The `append` framing switch in `DemoRecording` (TS): encode one
/// packet to its on-disk bytes via the `quake-network` codecs. The
/// Q1 view angles and QW clock ride in the packet itself; writer
/// state (accepting, latched failure) stays with the ordered writer.
pub fn frame_recording_packet(packet: &DemoRecordingPacket) -> Result<Vec<u8>, String> {
    match packet {
        DemoRecordingPacket::Mvd { message } => mvd::frame_mvd_message(message),
        DemoRecordingPacket::Q1 {
            message,
            view_angles,
        } => Ok(q1_demo::write_net_quake_demo_record(
            &q1_demo::NetQuakeDemoRecord {
                view_angles: *view_angles,
                message: message.clone(),
            },
        )),
        DemoRecordingPacket::Qw { record } => Ok(q1_demo::write_quake_world_demo_record(record)),
        DemoRecordingPacket::Q2Server { message } | DemoRecordingPacket::Q2 { message } => {
            Ok(q2_demo::write_q2_demo_record(message))
        }
        DemoRecordingPacket::Q3 { sequence, message } => {
            q3_demo::encode_demo_message(&q3_demo::DemoMessage {
                sequence: *sequence,
                payload: message.clone(),
            })
        }
    }
}

/// Extension for a recording identity kind.
pub fn recording_extension(kind: &str) -> &'static str {
    match kind {
        "mvd" => ".mvd",
        "q1" => ".dem",
        "qw" => ".qwd",
        "q2" | "q2-server" => ".dm2",
        _ => ".dm_68",
    }
}

/// Whether the kind records under `demos/`.
pub fn recording_needs_demos_prefix(kind: &str) -> bool {
    matches!(kind, "mvd" | "q2-server" | "q2" | "q3")
}

/// `recordingPath`: the recording file path for a name and identity.
pub fn recording_path(
    root: &str,
    name: &str,
    identity: &DemoRecordingIdentity,
) -> Result<String, String> {
    let normalized = normalize_resource_path(name)?;
    let extension = recording_extension(identity.kind);
    let filename = if normalized.to_lowercase().ends_with(extension) {
        normalized
    } else {
        format!("{normalized}{extension}")
    };
    let prefix = if recording_needs_demos_prefix(identity.kind)
        && !filename.to_lowercase().starts_with("demos/")
    {
        "demos"
    } else {
        ""
    };
    Ok(if prefix.is_empty() {
        join_path(root, &filename)
    } else {
        join_path(&join_path(root, prefix), &filename)
    })
}

fn join_path(root: &str, name: &str) -> String {
    if root.is_empty() {
        name.to_string()
    } else if root.ends_with('/') {
        format!("{root}{name}")
    } else {
        format!("{root}/{name}")
    }
}
