// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 chat flood and cheat gates.
//! Pure decisions from `src/content/q2/base/player/commands.ts`
//! (`q2ChatAllowed`, `q2CheatsAllowed`): the flood window and the
//! deathmatch/ multiplayer cheat block. Message emission stays host-side.

/// Flood window size.
pub const FLOOD_WINDOW: usize = 10;

/// Chat gate: returns (allowed, lock_until, times).
/// `flood_times` holds recent send times (oldest first, capped 10).
pub fn q2_chat_allowed(
    now: f64,
    flood_messages: i64,
    flood_seconds: f64,
    flood_wait_seconds: f64,
    lock_until: f64,
    times: &[f64],
) -> (bool, f64, Vec<f64>) {
    if flood_messages == 0 {
        return (true, lock_until, times.to_vec());
    }
    if now < lock_until {
        return (false, lock_until, times.to_vec());
    }
    let lookback = times.len().saturating_sub(10.min(flood_messages.max(0) as usize));
    let previous = times.get(lookback);
    if (flood_messages > 0) && times.len() >= flood_messages as usize && previous.is_some() {
        let previous = previous.unwrap();
        if now - previous < flood_seconds {
            return (false, now + flood_wait_seconds, times.to_vec());
        }
    }
    let mut next = times.to_vec();
    next.push(now);
    if next.len() > FLOOD_WINDOW {
        next.remove(0);
    }
    (true, lock_until, next)
}

/// Chat lock message seconds remaining (truncated).
pub fn chat_lock_seconds(lock_until: f64, now: f64) -> f64 {
    (lock_until - now).trunc()
}

/// `q2CheatsAllowed`: rerelease blocks when multiplayer, classic in deathmatch.
pub fn q2_cheats_allowed(edition: &str, max_clients: i64, mode: &str, cheats: bool) -> bool {
    let blocked = if edition == "rerelease" {
        max_clients > 1
    } else {
        mode == "deathmatch"
    };
    !blocked || cheats
}

#[cfg(test)]
mod q2_chat_rules_tests {
    use super::*;

    #[test]
    fn floods() {
        // Disabled.
        let (allowed, _, _) = q2_chat_allowed(1.0, 0, 5.0, 5.0, 0.0, &[]);
        assert!(allowed);
        // Locked.
        let (allowed, _, _) = q2_chat_allowed(1.0, 3, 5.0, 5.0, 10.0, &[]);
        assert!(!allowed);
        assert_eq!(chat_lock_seconds(10.0, 1.9), 8.0);
        // Window trips when enough recent messages.
        let times = [0.0, 0.1, 0.2];
        let (allowed, lock, _) = q2_chat_allowed(0.3, 3, 5.0, 7.0, 0.0, &times);
        assert!(!allowed);
        assert_eq!(lock, 7.3);
        // Spaced out: allowed and appended.
        let (allowed, _, next) = q2_chat_allowed(10.0, 3, 5.0, 7.0, 0.0, &times);
        assert!(allowed);
        assert_eq!(next.len(), 4);
    }

    #[test]
    fn cheats() {
        assert!(q2_cheats_allowed("classic", 8, "coop", false));
        assert!(!q2_cheats_allowed("classic", 8, "deathmatch", false));
        assert!(q2_cheats_allowed("classic", 8, "deathmatch", true));
        assert!(!q2_cheats_allowed("rerelease", 8, "coop", false));
        assert!(q2_cheats_allowed("rerelease", 1, "deathmatch", false));
    }
}
