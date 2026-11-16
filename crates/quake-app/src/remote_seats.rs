// NEEDS-LIB-REGISTRATION: pub mod remote_seats; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote seat channel validation.
//!
//! Ports the validation of `prepareRemoteSeatChannels` from
//! `src/app/bootstrap/remote-seats.ts`: one to four distinct live
//! seats and clients. The channel class itself stays behind the
//! unified client network; the seat-count / active kernels are in
//! `scores.rs`.

/// One seat presented to [`remote_channels_valid`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteSeatEntry {
    pub seat: i64,
    pub client: i64,
    pub closed: bool,
    pub client_closed: bool,
}

/// `prepareRemoteSeatChannels` seat validation: 1..=4 distinct
/// live seats and clients. Error strings match the TS throws.
pub fn remote_channels_valid(
    count: i64,
    seats: &[RemoteSeatEntry],
) -> Result<(), String> {
    if count < 1 || count > 4 {
        return Err("Remote play requires one to four local seats".to_string());
    }
    let mut seen_seats: Vec<i64> = Vec::new();
    let mut seen_clients: Vec<i64> = Vec::new();
    for entry in seats {
        if entry.closed
            || entry.client_closed
            || seen_seats.contains(&entry.seat)
            || seen_clients.contains(&entry.client)
        {
            return Err("Remote channels require distinct live seats and clients".to_string());
        }
        seen_seats.push(entry.seat);
        seen_clients.push(entry.client);
    }
    Ok(())
}
