// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease message imports.
//! Port of the message shapes in
//! `src/compat/q2/rerelease/messages.ts`: unicast/multicast
//! packets and buffer limits.

/// Rerelease unicast message.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseUnicast {
    pub client_slot: usize,
    pub reliable: bool,
    pub dupe_key: i64,
    pub bytes: Vec<u8>,
}

/// Rerelease multicast message.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseMulticast {
    pub origin: Option<[f32; 3]>,
    pub destination: MulticastDestination,
    pub reliable: bool,
    pub bytes: Vec<u8>,
}

/// Multicast destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MulticastDestination {
    All,
    Phs,
    Pvs,
}

/// Buffer loss policy.
pub const UNICAST_MAX: usize = 9000;

/// `acceptsClient`: source slot > 0.
pub fn accepts_client(slot: usize) -> bool {
    slot != 0
}

/// Angle write byte: `trunc(fround(fround(value * 256) / 360)) & 255`.
pub fn write_angle_byte(value: f64) -> u8 {
    let scaled = (value * 256.0) as f32 as f64;
    (scaled / 360.0).trunc() as u8
}
