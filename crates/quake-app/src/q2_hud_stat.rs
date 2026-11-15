// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Q2 HUD stat reader.
//! Pure core of `nativeQ2HudStat` from `src/ui/hud/q2-native.ts`:
//! public playerstate and received stats only, with the ammunition
//! presence/count override at indices 2 and 3.

/// `nativeQ2HudStat`.
pub fn native_q2_hud_stat(stats: &[i64], index: i64, ammo_count: Option<Option<i64>>) -> Result<i64, String> {
    if index < 0 || index as usize >= stats.len() {
        return Err(format!("Q2 HUD stat {index} is outside playerstate"));
    }
    match (index, ammo_count) {
        (2, Some(Some(_))) => Ok(1),
        (2, Some(None)) => Ok(0),
        (3, Some(count)) => Ok(count.unwrap_or(-1)),
        _ => Ok(stats[index as usize]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_stats_pass_through() {
        let stats = vec![10, 20, 30, 40];
        assert_eq!(native_q2_hud_stat(&stats, 0, None).unwrap(), 10);
        assert_eq!(native_q2_hud_stat(&stats, 3, None).unwrap(), 40);
    }

    #[test]
    fn ammunition_overrides_indices() {
        let stats = vec![0, 0, 0, 0];
        assert_eq!(native_q2_hud_stat(&stats, 2, Some(Some(50))).unwrap(), 1);
        assert_eq!(native_q2_hud_stat(&stats, 2, Some(None)).unwrap(), 0);
        assert_eq!(native_q2_hud_stat(&stats, 3, Some(Some(50))).unwrap(), 50);
        assert_eq!(native_q2_hud_stat(&stats, 3, Some(None)).unwrap(), -1);
    }

    #[test]
    fn out_of_range_is_a_layout_error() {
        assert_eq!(native_q2_hud_stat(&[1], -1, None).unwrap_err(), "Q2 HUD stat -1 is outside playerstate");
        assert_eq!(native_q2_hud_stat(&[1], 1, None).unwrap_err(), "Q2 HUD stat 1 is outside playerstate");
    }
}
