// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 entity-shared flags. Pure core of
//! `src/content/q3/base/shared/entity-shared.ts`: server entity flag bits.

pub const NOCLIENT: i32 = 1;
pub const CLIENTMASK: i32 = 2;
pub const BOT: i32 = 8;
pub const BROADCAST: i32 = 32;
pub const PORTAL: i32 = 64;
pub const USE_CURRENT_ORIGIN: i32 = 128;
pub const SINGLECLIENT: i32 = 256;
pub const NOSERVERINFO: i32 = 512;
pub const NOTSINGLECLIENT: i32 = 2048;

#[cfg(test)]
mod q3_entity_shared_tests {
    use super::*;

    #[test]
    fn flags() {
        assert_eq!(NOCLIENT, 1);
        assert_eq!(CLIENTMASK, 2);
        assert_eq!(BOT, 8);
        assert_eq!(BROADCAST, 32);
        assert_eq!(PORTAL, 64);
        assert_eq!(USE_CURRENT_ORIGIN, 128);
        assert_eq!(SINGLECLIENT, 256);
        assert_eq!(NOSERVERINFO, 512);
        assert_eq!(NOTSINGLECLIENT, 2048);
        // Bits are all distinct powers of two.
        let bits = [
            NOCLIENT,
            CLIENTMASK,
            BOT,
            BROADCAST,
            PORTAL,
            USE_CURRENT_ORIGIN,
            SINGLECLIENT,
            NOSERVERINFO,
            NOTSINGLECLIENT,
        ];
        for (index, bit) in bits.iter().enumerate() {
            for other in bits.iter().skip(index + 1) {
                assert_ne!(bit & other, *bit);
            }
        }
    }
}
