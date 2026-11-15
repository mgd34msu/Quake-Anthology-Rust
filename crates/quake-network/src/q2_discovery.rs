// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 discovery/protocol kernels.
//! Port of `negotiatedR1Q2Protocol` / `q2InfoText` /
//! `q2StatusText` from `network/q2/` (codec + connectionless).

/// `negotiatedR1Q2Protocol` in `network/q2/codec.ts`.
pub fn negotiated_r1q2_protocol(offered_revision: i64, reported: Option<i64>) -> Result<i64, String> {
    let reported = reported.ok_or_else(|| "Unsupported R1Q2 server revision ".to_owned())?;
    if reported != 1903 && reported != 1904 && reported != 1905 {
        return Err(format!("Unsupported R1Q2 server revision {reported}"));
    }
    // R1Q2 can report its highest revision while sending the
    // revision requested at connect.
    Ok(reported.min(offered_revision))
}

/// `q2InfoText` in `network/q2/connectionless.ts`.
pub fn q2_info_text(
    max_players: i64,
    name: &str,
    map: &str,
    players: i64,
    protocols: &[i64],
    version: i64,
) -> Option<String> {
    if max_players == 1 {
        return None;
    }
    if !protocols.contains(&version) {
        Some(format!("info\n{name}: wrong version\n"))
    } else {
        Some(format!(
            "info\n{:>16} {:>8} {:>2}/{:>2}\n",
            name, map, players, max_players
        ))
    }
}

/// One status player row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2StatusPlayer {
    pub score: i64,
    pub ping: i64,
    pub name: String,
}

/// `q2StatusText` in `network/q2/connectionless.ts`.
pub fn q2_status_text(server_info: &str, players: &[Q2StatusPlayer], maximum_bytes: usize) -> Result<String, String> {
    let mut result = format!("{server_info}\n");
    if result.len() >= maximum_bytes {
        return Err("Q2 serverinfo exceeds status packet capacity".to_owned());
    }
    for player in players {
        let line = format!("{} {} \"{}\"\n", player.score, player.ping, player.name);
        if result.len() + line.len() >= maximum_bytes {
            break;
        }
        result.push_str(&line);
    }
    Ok(result)
}

/// `readQ2MasterReply` in `network/q2/connectionless.ts`: parse
/// IPv4 records before text OOB decoding.
pub fn read_q2_master_reply(bytes: &[u8]) -> Result<Option<Vec<String>>, String> {
    let mut start = if bytes.len() >= 4 && bytes[..4].iter().all(|value| *value == 255) {
        4
    } else {
        0
    };
    let prefix = &bytes.get(start..start + 8).unwrap_or(&[]);
    if prefix.len() != 8 || !prefix.starts_with(b"servers") || (prefix[7] != 32 && prefix[7] != 10) {
        return Ok(None);
    }
    start += 8;
    if (bytes.len() - start) % 6 != 0 {
        return Err("Partial Q2 master address".to_owned());
    }
    let mut found = std::collections::HashMap::new();
    for chunk in bytes[start..].chunks_exact(6) {
        let address = format!("{}.{}.{}.{}", chunk[0], chunk[1], chunk[2], chunk[3]);
        if !found.contains_key(&address) {
            found.insert(address.clone(), address);
        }
    }
    let mut addresses: Vec<String> = found.into_values().collect();
    addresses.sort();
    Ok(Some(addresses))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiation() {
        assert_eq!(negotiated_r1q2_protocol(1905, Some(1903)).unwrap(), 1903);
        assert_eq!(negotiated_r1q2_protocol(1903, Some(1905)).unwrap(), 1903);
        assert!(negotiated_r1q2_protocol(1905, Some(1906)).is_err());
    }

    #[test]
    fn info_text() {
        assert_eq!(q2_info_text(1, "n", "m", 0, &[], 25), None);
        assert_eq!(
            q2_info_text(4, "n", "m", 2, &[], 25).unwrap(),
            "info\nn: wrong version\n"
        );
        let ok = q2_info_text(8, "n", "m", 2, &[25], 25).unwrap();
        assert!(ok.starts_with("info\n"));
    }

    #[test]
    fn master_reply() {
        let mut bytes = b"servers ".to_vec();
        bytes.extend([1, 2, 3, 4, 0, 25]);
        let parsed = read_q2_master_reply(&bytes).unwrap().unwrap();
        assert!(parsed.contains(&"1.2.3.4".to_owned()));
    }
}
