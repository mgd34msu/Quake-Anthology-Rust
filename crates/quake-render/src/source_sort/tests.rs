// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the source-sort port.

use super::*;
#[path = "tests/source_sort_goldens.rs"]
mod source_sort_goldens;

fn joined(values: &[u32]) -> String {
    values
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn source_sort_oracle() {
    let observed: Vec<(String, String)> = vec![
        (
            "pack1".into(),
            pack_source_draw_sort(1, 2, 3, 4).to_string(),
        ),
        (
            "pack2".into(),
            pack_source_draw_sort(0, 0, 0, 0).to_string(),
        ),
        (
            "pack3".into(),
            pack_source_draw_sort(30000, 7, 1, 0).to_string(),
        ),
        (
            "pack4".into(),
            pack_source_draw_sort(100000, 65535, 15, 3).to_string(),
        ),
        ("sort-empty".into(), joined(&run(vec![]))),
        ("sort-one".into(), joined(&run(vec![7]))),
        ("sort-two".into(), joined(&run(vec![2, 1]))),
        (
            "sort-eight".into(),
            joined(&run(vec![5, 3, 8, 1, 9, 2, 7, 4])),
        ),
        (
            "sort-nine".into(),
            joined(&run(vec![9, 1, 8, 2, 7, 3, 6, 4, 5])),
        ),
        (
            "sort-big".into(),
            joined(&run(vec![
                42, 7, 19, 3, 88, 55, 1, 97, 30, 64, 12, 71, 25, 99, 8, 40, 53, 2, 76, 61,
            ])),
        ),
        (
            "sort-dup".into(),
            joined(&run(vec![3, 1, 4, 1, 5, 9, 2, 6, 3, 1, 4, 1, 5])),
        ),
        (
            "sort-rev".into(),
            joined(&run(vec![12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1])),
        ),
        (
            "sort-sorted".into(),
            joined(&run(vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])),
        ),
        (
            "sort-unsigned".into(),
            joined(&run(vec![
                4294967295, 1, 2147483648, 0, 4294967294, 3, 100000, 77,
            ])),
        ),
    ];
    assert_eq!(observed.len(), source_sort_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(source_sort_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}

fn run(values: Vec<u32>) -> Vec<u32> {
    let mut sorts = values;
    sort_draw_surfs(&mut sorts).unwrap();
    sorts
}
