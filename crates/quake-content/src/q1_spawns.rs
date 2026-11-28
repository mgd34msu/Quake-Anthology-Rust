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
