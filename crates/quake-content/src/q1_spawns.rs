// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 spawn selection. Port of the pure selection logic in
//! `src/content/q1/base/rules.ts` (client.qc). Host lookups parameterized.

/// Classic deathmatch scan: cyclic from last, first point not nearby-32.
pub fn classic_deathmatch_scan(nearby: &[bool], last_index: Option<usize>) -> Option<usize> {
    let n = nearby.len();
    if n == 0 {
        return None;
    }
    let start = match last_index {
        Some(i) => i,
        None => 0usize.wrapping_sub(1),
    };
    for i in 1..=n {
        let point = start.wrapping_add(i) % n;
        if Some(point) == last_index || !nearby[point] {
            return Some(point);
        }
    }
    None
}

/// Rerelease available points: 384-not-nearby-and-not-visible first,
/// then 84-not-nearby. Returns the filtered candidate indices.
pub fn rerelease_available(nearby384: &[bool], visible: &[bool], nearby84: &[bool]) -> Vec<usize> {
    let mut available: Vec<usize> = (0..nearby384.len())
        .filter(|&i| !nearby384[i] && !visible[i])
        .rev()
        .collect();
    if available.is_empty() {
        available = (0..nearby84.len())
            .filter(|&i| !nearby84[i])
            .rev()
            .collect();
    }
    available
}

/// Biased random index from the source: `floor(random * (len - 1) + 0.5)`.
pub fn biased_random_index(len: usize, random: f64) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(((random * (len - 1) as f64 + 0.5).floor() as usize).min(len - 1))
}

/// Coop scan: from after-last activated points, else any matching.
pub fn coop_scan(
    after: Option<usize>,
    points: &[bool],
    activated_flags: &[bool],
    any_activated: bool,
) -> Option<usize> {
    let n = points.len();
    let start = after.map(|i| i + 1).unwrap_or(0);
    let matches = |i: usize| points[i] && (!any_activated || activated_flags[i]);
    (start..n).chain(0..start.min(n)).find(|&i| matches(i))
}

#[cfg(test)]
mod spawn_tests {
    use super::*;

    #[test]
    fn classic_cases() {
        // nearby[2] set: scans past it
        assert_eq!(
            classic_deathmatch_scan(&[false, false, true], None),
            Some(0)
        );
        assert_eq!(
            classic_deathmatch_scan(&[true, false, false], Some(0)),
            Some(1)
        );
        // all nearby (except last): returns the last point itself
        assert_eq!(
            classic_deathmatch_scan(&[true, true, true], Some(2)),
            Some(2)
        );
        assert_eq!(classic_deathmatch_scan(&[], None), None);
        // wraps around
        assert_eq!(
            classic_deathmatch_scan(&[true, false, false], Some(1)),
            Some(2)
        );
    }

    #[test]
    fn rerelease_cases() {
        let near = [false, true, false];
        let visible = [false, false, true];
        let near84 = [false, true, true];
        assert_eq!(rerelease_available(&near, &visible, &near84), vec![0]);
        // fallback to 84 when 384 is empty
        let near = [true, true, true];
        assert_eq!(rerelease_available(&near, &visible, &near84), vec![0]);
        assert_eq!(biased_random_index(4, 0.0), Some(0));
        assert_eq!(biased_random_index(4, 0.99), Some(3));
        assert_eq!(biased_random_index(1, 0.5), Some(0));
        assert_eq!(biased_random_index(0, 0.5), None);
        assert_eq!(
            coop_scan(None, &[true, false, true], &[true, true, true], true),
            Some(0)
        );
        assert_eq!(
            coop_scan(Some(0), &[true, false, true], &[true, true, true], true),
            Some(2)
        );
        assert_eq!(coop_scan(None, &[false, false], &[true, true], true), None);
    }
}
