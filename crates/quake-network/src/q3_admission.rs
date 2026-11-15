// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 admission address details.
//! Port of the address/userinfo helpers in
//! `src/network/q3/admission.ts` (`addressText`, `q3IsLanAddress`,
//! `q3PeerUserinfo`, `infoSet`).

/// Q3 network address.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3Address {
    Loopback,
    Ipv4 { host: [u8; 4], port: u32 },
    Ipx { network: u32, node: [u8; 6], port: u32 },
}

/// `addressText` in `src/network/q3/admission.ts`.
pub fn address_text(address: &Q3Address) -> String {
    match address {
        Q3Address::Loopback => "loopback".to_string(),
        Q3Address::Ipv4 { host, port } => format!("{}:{}", host.iter().map(u8::to_string).collect::<Vec<_>>().join("."), port),
        Q3Address::Ipx { network, node, port } => {
            let node_text: String = node.iter().map(|byte| format!("{byte:02x}")).collect();
            format!("{network:08x}.{node_text}:{port}")
        }
    }
}

/// `q3IsLanAddress` in `src/network/q3/admission.ts`.
pub fn q3_is_lan_address(address: &Q3Address) -> bool {
    match address {
        Q3Address::Loopback => true,
        Q3Address::Ipv4 { host, .. } => {
            host[0] == 127
                || host[0] == 10
                || (host[0] == 192 && host[1] == 168)
                || (host[0] == 172 && (16..=31).contains(&host[1]))
        }
        Q3Address::Ipx { .. } => true,
    }
}

/// `infoSet` in `src/network/q3/admission.ts`.
pub fn info_set(info: &str, key: &str, value: &str) -> Result<String, String> {
    quake_core::cvar_info::set_info_value(
        info,
        key,
        value,
        &quake_core::cvar_info::InfoOptions {
            dialect: quake_core::cvar_info::InfoDialect::Q3,
            maximum_length: 1024,
            target: quake_core::cvar_info::InfoTarget::ClientUserinfo,
            server_high_characters: false,
            print: String::new(),
        },
    )
}

/// `q3PeerUserinfo` in `src/network/q3/admission.ts`.
pub fn q3_peer_userinfo(info: &str, address: &Q3Address) -> Result<String, String> {
    let value = match address {
        Q3Address::Loopback => "localhost".to_string(),
        _ => address_text(address),
    };
    info_set(info, "ip", &value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_text_forms() {
        assert_eq!(address_text(&Q3Address::Loopback), "loopback");
        assert_eq!(
            address_text(&Q3Address::Ipv4 { host: [192, 168, 1, 7], port: 27960 }),
            "192.168.1.7:27960"
        );
        assert_eq!(
            address_text(&Q3Address::Ipx { network: 0x1a2b, node: [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff], port: 27960 }),
            "00001a2b.aabbccddeeff:27960"
        );
    }

    #[test]
    fn lan_detection() {
        assert!(q3_is_lan_address(&Q3Address::Loopback));
        assert!(q3_is_lan_address(&Q3Address::Ipv4 { host: [10, 0, 0, 1], port: 1 }));
        assert!(q3_is_lan_address(&Q3Address::Ipv4 { host: [127, 0, 0, 1], port: 1 }));
        assert!(q3_is_lan_address(&Q3Address::Ipv4 { host: [192, 168, 0, 1], port: 1 }));
        assert!(q3_is_lan_address(&Q3Address::Ipv4 { host: [172, 20, 0, 1], port: 1 }));
        assert!(!q3_is_lan_address(&Q3Address::Ipv4 { host: [172, 32, 0, 1], port: 1 }));
        assert!(!q3_is_lan_address(&Q3Address::Ipv4 { host: [8, 8, 8, 8], port: 1 }));
        assert!(q3_is_lan_address(&Q3Address::Ipx { network: 0, node: [0; 6], port: 1 }));
    }

    #[test]
    fn peer_userinfo_sets_ip() {
        let address = Q3Address::Ipv4 { host: [1, 2, 3, 4], port: 27960 };
        let info = q3_peer_userinfo("", &address).unwrap();
        assert!(info.contains("\\ip\\1.2.3.4:27960"), "{info}");
        let loopback = q3_peer_userinfo("", &Q3Address::Loopback).unwrap();
        assert!(loopback.contains("\\ip\\localhost"), "{loopback}");
    }
}
