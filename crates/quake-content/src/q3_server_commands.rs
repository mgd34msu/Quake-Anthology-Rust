// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server command kernels. Pure core of
//! `src/content/q3/team-arena/server-commands.ts` (g_svcmds.c): IP filter
//! parsing, ban-list rendering, and packet filtering.

pub const MAX_IP_FILTERS: usize = 1024;
pub const MAX_BAN_STRING: usize = 256;
pub const FREE_FILTER: u32 = 0xffff_ffff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IpFilter {
    pub mask: u32,
    pub compare: u32,
}

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

fn is_digit(character: char) -> bool {
    character.is_ascii_digit()
}

/// Parse an IP filter address: up to four dot-separated octets, `*`
/// wildcards (or a trailing bare `*`), ASCII digits only.
pub fn string_to_filter(text: &str) -> Option<IpFilter> {
    let chars: Vec<char> = text.chars().collect();
    let mut offset = 0usize;
    let mut mask = 0u32;
    let mut compare = 0u32;
    for i in 0..4 {
        let first = chars.get(offset).copied().unwrap_or('\0');
        if !is_digit(first) {
            if first == '*' {
                offset += 1;
                if offset == chars.len() {
                    break;
                }
                offset += 1;
                continue;
            }
            return None;
        }
        let start = offset;
        while chars.get(offset).is_some_and(|c| is_digit(*c)) {
            offset += 1;
        }
        if offset - start >= 128 {
            return None;
        }
        let value: u32 = chars[start..offset]
            .iter()
            .collect::<String>()
            .parse::<i64>()
            .unwrap_or(0) as u32;
        compare |= (value & 255) << (i * 8);
        mask |= 255 << (i * 8);
        if offset == chars.len() {
            break;
        }
        offset += 1;
    }
    Some(IpFilter { mask, compare })
}

/// Render a filter back to dotted form: full octets as digits, others `*`.
pub fn render_filter(filter: &IpFilter) -> String {
    let mut address = String::new();
    for byte in 0..4 {
        let octet = (filter.compare >> (byte * 8)) & 255;
        if ((filter.mask >> (byte * 8)) & 255) == 255 {
            address.push_str(&octet.to_string());
        } else {
            address.push('*');
        }
        address.push(if byte < 3 { '.' } else { ' ' });
    }
    address
}

/// Parse a packet address for filtering: raw digit runs per octet with
/// & 255 byte accumulation; stops at ':' or end.
pub fn parse_packet_address(text: &str) -> (u32, i32) {
    let chars: Vec<char> = text.chars().collect();
    let mut offset = 0usize;
    let mut initialized = 0i32;
    let mut incoming = 0u32;
    while offset < chars.len() && initialized < 4 {
        let mut byte = 0u32;
        while chars.get(offset).is_some_and(|c| is_digit(*c)) {
            byte = (byte * 10 + (chars[offset] as u32 - 48)) & 255;
            offset += 1;
        }
        incoming |= byte << (initialized * 8);
        initialized += 1;
        if offset == chars.len() || chars[offset] == ':' {
            break;
        }
        offset += 1;
    }
    (incoming, initialized)
}

/// Initialized-octet mask: all ones for 4 octets, else low bytes.
pub fn initialized_mask(initialized: i32) -> u32 {
    if initialized == 4 {
        0xffff_ffff
    } else {
        (1u64 << (initialized * 8)) as u32 - 1
    }
}

/// Whether a filter matches an incoming address.
pub fn filter_matches(filter: &IpFilter, incoming: u32, initialized_mask: u32) -> bool {
    if (incoming & filter.mask & initialized_mask) != (filter.compare & initialized_mask) {
        return false;
    }
    if (filter.mask & !initialized_mask) != 0 {
        return false;
    }
    (incoming & filter.mask) == filter.compare
}

/// Admission decision: deny matches reject, otherwise the default flips.
pub fn filter_admits(match_found: bool, deny_matches: bool) -> bool {
    if match_found {
        !deny_matches
    } else {
        deny_matches
    }
}

#[cfg(test)]
mod q3_server_commands_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_IP_FILTERS, 1024);
        assert_eq!(MAX_BAN_STRING, 256);
        assert_eq!(FREE_FILTER, 0xffff_ffff);
    }

    #[test]
    fn parsing() {
        let filter = string_to_filter("192.168.1.50").unwrap();
        assert_eq!(render_filter(&filter), "192.168.1.50 ");
        let wild = string_to_filter("10.*.*.*").unwrap();
        assert_eq!(render_filter(&wild), "10.*.*.* ");
        assert_eq!(string_to_filter("bad"), None);
        let partial = string_to_filter("1.2.3").unwrap();
        assert_eq!(render_filter(&partial), "1.2.3.* ");
        let (incoming, initialized) = parse_packet_address("192.168.1.50");
        assert_eq!(initialized, 4);
        assert_eq!(incoming, 0x3201_a8c0);
        let (short, init2) = parse_packet_address("10.20");
        assert_eq!(init2, 2);
        assert_eq!(short, 20 * 256 + 10);
        assert_eq!(initialized_mask(4), 0xffff_ffff);
        assert_eq!(initialized_mask(2), 0xffff);
        assert!(filter_matches(&filter, incoming, initialized_mask(4)));
        assert!(!filter_matches(&filter, short, initialized_mask(2)));
        assert!(filter_admits(true, true) == false);
        assert!(filter_admits(true, false));
        assert!(filter_admits(false, true));
        assert!(!filter_admits(false, false));
    }
}
