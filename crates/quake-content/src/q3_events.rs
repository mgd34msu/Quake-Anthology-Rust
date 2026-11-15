// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 event kernels. Pure core of
//! `src/content/q3/presentation/events.ts` (cg_event.c): sound channels,
//! center-print rows, place strings, and pain debounces.

pub const CHANNEL_AUTO: i32 = 0;
pub const CHANNEL_VOICE: i32 = 3;
pub const CHANNEL_ITEM: i32 = 4;
pub const CHANNEL_BODY: i32 = 5;
pub const CHANNEL_ANNOUNCER: i32 = 7;
pub const CENTER_Y_BASE: i32 = 143;
pub const CENTER_Y_MISSIONPACK: i32 = 144;
pub const PAIN_DEBOUNCE: i32 = 500;
pub const PLACE_CAP: usize = 64;
pub const HI_TELEPORTER: i32 = 1;
pub const HI_MEDKIT: i32 = 2;
pub const HI_KAMIKAZE: i32 = 3;
pub const HI_PORTAL: i32 = 4;
pub const HI_INVULNERABILITY: i32 = 5;
pub const HI_NUM_HOLDABLE: i32 = 6;
pub const RANK_TIE: i32 = 0x4000;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Center-print row by product.
pub fn center_y(missionpack: bool) -> i32 {
    if missionpack {
        CENTER_Y_MISSIONPACK
    } else {
        CENTER_Y_BASE
    }
}

/// Place string: 1st/2nd/3rd with color codes, teeny teen, tie prefix.
pub fn place_string(rank: i32) -> String {
    let tied = (rank & RANK_TIE) != 0;
    let rank = rank & !RANK_TIE;
    let place = match rank {
        1 => "^41st^7".to_string(),
        2 => "^12nd^7".to_string(),
        3 => "^33rd^7".to_string(),
        _ => {
            let suffix = if (11..=13).contains(&rank) {
                "th"
            } else {
                match rank % 10 {
                    1 => "st",
                    2 => "nd",
                    3 => "rd",
                    _ => "th",
                }
            };
            format!("{}{}", rank, suffix)
        }
    };
    let result = format!("{}{}", if tied { "Tied for " } else { "" }, place);
    result.chars().take(PLACE_CAP).collect()
}

/// Pain sound level by health.
pub fn pain_level(health: i32) -> i32 {
    if health < 25 {
        25
    } else if health < 50 {
        50
    } else if health < 75 {
        75
    } else {
        100
    }
}

/// Pain debounce: 500 ms gate.
pub fn pain_due(time: i32, last_pain: i32) -> bool {
    time.wrapping_sub(last_pain) >= PAIN_DEBOUNCE
}

/// Holdable item from an event word, clamped into range.
pub fn holdable_item(event: i32, event_bits: i32, use_item0: i32) -> i32 {
    let mut item = (event & !event_bits) - use_item0;
    if !(0..=HI_NUM_HOLDABLE).contains(&item) {
        item = 0;
    }
    item
}

#[cfg(test)]
mod q3_events_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(CHANNEL_AUTO, 0);
        assert_eq!(CHANNEL_VOICE, 3);
        assert_eq!(CHANNEL_ITEM, 4);
        assert_eq!(CHANNEL_BODY, 5);
        assert_eq!(CHANNEL_ANNOUNCER, 7);
        assert_eq!(center_y(false), 143);
        assert_eq!(center_y(true), 144);
        assert_eq!(PAIN_DEBOUNCE, 500);
        assert_eq!(HI_NUM_HOLDABLE, 6);
        assert_eq!(RANK_TIE, 0x4000);
    }

    #[test]
    fn strings() {
        assert_eq!(place_string(1), "^41st^7");
        assert_eq!(place_string(2), "^12nd^7");
        assert_eq!(place_string(3), "^33rd^7");
        assert_eq!(place_string(4), "4th");
        assert_eq!(place_string(11), "11th");
        assert_eq!(place_string(21), "21st");
        assert_eq!(place_string(22), "22nd");
        assert_eq!(place_string(23), "23rd");
        assert_eq!(place_string(0x4001), "Tied for ^41st^7");
        assert_eq!(place_string(0x4004), "Tied for 4th");
        assert_eq!(pain_level(10), 25);
        assert_eq!(pain_level(30), 50);
        assert_eq!(pain_level(60), 75);
        assert_eq!(pain_level(99), 100);
        assert!(!pain_due(1000, 800));
        assert!(pain_due(1000, 500));
        assert_eq!(holdable_item(24, 0x300, 24), 0);
        assert_eq!(holdable_item(99, 0x300, 24), 0);
    }
}
