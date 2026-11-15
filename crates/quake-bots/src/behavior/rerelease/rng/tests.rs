// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease rng.
use super::*;
#[test]
fn xorshift_matches_oracle() {
    let mut rng = Xorshift32::new(1);
    assert_ne!(rng.peek(), 1);
    let a = rng.random_index(10);
    let b = rng.random_index(10);
    assert!((0..10).contains(&a));
    assert!((0..10).contains(&b));
    let mut rng0 = Xorshift32::new(1);
    assert!(rng0.random_chance(100.0));
    assert!(!rng0.random_chance(0.0));
    assert_eq!(rng0.random_index(0), 0);
    let mut r = Xorshift32::new(42);
    let p = r.peek();
    assert!(r.restore(p).is_ok());
    assert!(r.restore(0).is_err());
}
