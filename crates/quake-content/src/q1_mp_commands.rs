// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack command kernels. Pure core of
//! `src/content/q1/missionpacks/commands.ts`.

/// Powerup cheat impulses.
pub const POWERUP_CHEATS: [i32; 3] = [200, 201, 255];
/// Cheat powerup names: wetsuit/empathy/quad.
pub const CHEAT_POWERUPS: [&str; 3] = ["hipnotic:wetsuit", "hipnotic:empathy", "quad"];
/// Cheat powerup keys.
pub const CHEAT_KEYS: [&str; 3] = ["$qc_wetsuit_cheat", "$qc_empathy_cheat", "$qc_quad_cheat"];
/// Genocide impulse.
pub const GENOCIDE_IMPULSE: i32 = 205;
/// Genocide damage: health + 10.
pub const GENOCIDE_BONUS: i32 = 10;
/// Cheat powerup duration.
pub const CHEAT_DURATION: f64 = 30.0;

/// Powerup cheat index.
pub fn cheat_index(impulse: i32) -> Option<usize> {
    POWERUP_CHEATS.iter().position(|entry| *entry == impulse)
}
/// Powerup name by impulse.
pub fn cheat_powerup(impulse: i32) -> Option<&'static str> {
    cheat_index(impulse).map(|index| CHEAT_POWERUPS[index])
}
/// Cheat key by impulse.
pub fn cheat_key(impulse: i32) -> Option<&'static str> {
    cheat_index(impulse).map(|index| CHEAT_KEYS[index])
}
/// Genocide damage.
pub fn genocide_damage(health: i32) -> i32 {
    health + GENOCIDE_BONUS
}
/// Dump coordinates toggle.
pub fn dump_toggle(current: i32) -> i32 {
    1 - current
}

#[cfg(test)]
mod q1_mp_commands_tests {
    use super::*;

    #[test]
    fn cheats() {
        assert_eq!(POWERUP_CHEATS, [200, 201, 255]);
        assert_eq!(cheat_powerup(200), Some("hipnotic:wetsuit"));
        assert_eq!(cheat_powerup(255), Some("quad"));
        assert_eq!(cheat_powerup(201), Some("hipnotic:empathy"));
        assert_eq!(cheat_powerup(999), None);
        assert_eq!(cheat_key(201), Some("$qc_empathy_cheat"));
        assert_eq!(cheat_key(255), Some("$qc_quad_cheat"));
        assert_eq!(GENOCIDE_IMPULSE, 205);
        assert_eq!(genocide_damage(100), 110);
        assert_eq!(CHEAT_DURATION, 30.0);
        assert_eq!(dump_toggle(0), 1);
        assert_eq!(dump_toggle(1), 0);
    }
}
