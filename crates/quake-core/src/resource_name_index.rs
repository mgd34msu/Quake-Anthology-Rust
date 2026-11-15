// SPDX-License-Identifier: GPL-2.0-or-later
//! First-hole name-slot index.
//! Port of `src/core/resource-name-index.ts`.

use std::collections::{BTreeSet, HashMap, HashSet};

#[path = "resname_goldens.rs"]
mod resname_goldens;

struct NameSlots {
    slots: BTreeSet<usize>,
    first: usize,
}

/// Source lookup order: a matching name must occur before the first free slot.
pub struct ResourceNameIndex {
    values: Vec<String>,
    reserved: HashSet<usize>,
    names: HashMap<String, NameSlots>,
    free: usize,
}

impl ResourceNameIndex {
    /// Creates an index with `capacity` slots. Panics if `capacity` is 0,
    /// mirroring the TS `RangeError`.
    pub fn new(capacity: usize, reserved: &[usize]) -> Self {
        assert!(capacity >= 1, "Invalid resource capacity");
        let mut index = Self {
            values: vec![String::new(); capacity],
            reserved: reserved.iter().copied().collect(),
            names: HashMap::new(),
            free: 1,
        };
        index.advance();
        index
    }

    pub fn clear(&mut self) {
        for value in &mut self.values {
            value.clear();
        }
        self.names.clear();
        self.free = 1;
        self.advance();
    }

    pub fn set(&mut self, index: usize, value: &str) {
        if index == 0 || index >= self.values.len() || self.reserved.contains(&index) {
            return;
        }
        let previous = self.values[index].clone();
        if previous == value {
            return;
        }
        if previous != "" {
            if let Some(entry) = self.names.get_mut(&previous) {
                entry.slots.remove(&index);
                if entry.slots.is_empty() {
                    self.names.remove(&previous);
                } else if entry.first == index {
                    entry.first = *entry.slots.first().expect("nonempty slots");
                }
            }
        }
        self.values[index] = value.to_string();
        if value == "" {
            self.free = self.free.min(index);
        } else {
            match self.names.get_mut(value) {
                Some(entry) => {
                    entry.slots.insert(index);
                    entry.first = entry.first.min(index);
                }
                None => {
                    let mut slots = BTreeSet::new();
                    slots.insert(index);
                    self.names.insert(
                        value.to_string(),
                        NameSlots {
                            slots,
                            first: index,
                        },
                    );
                }
            }
            if index == self.free {
                self.advance();
            }
        }
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        if name == "" {
            return Some(0);
        }
        match self.names.get(name).map(|entry| entry.first) {
            Some(first) if first < self.free => Some(first),
            _ if self.free < self.values.len() => Some(self.free),
            _ => None,
        }
    }

    fn advance(&mut self) {
        while self.free < self.values.len()
            && (self.reserved.contains(&self.free) || self.values[self.free] != "")
        {
            self.free += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(slot: Option<usize>) -> String {
        slot.map(|value| value.to_string())
            .unwrap_or_else(|| "null".to_string())
    }

    fn run_ops(index: &mut ResourceNameIndex, ops: &str) -> Vec<(String, String)> {
        let mut obs = Vec::new();
        for token in ops.split(';') {
            match token {
                "x" => index.clear(),
                _ if token.starts_with("s:") => {
                    let rest = &token[2..];
                    let (index_str, value) = rest.split_once(':').expect("set token");
                    index.set(
                        index_str.parse::<usize>().expect("set index"),
                        value.to_string().as_str(),
                    );
                }
                _ if token.starts_with("f:") => {
                    let name = &token[2..];
                    obs.push((format!("find:{name}"), render(index.find(name))));
                }
                other => panic!("unknown resname op {other:?}"),
            }
        }
        obs
    }

    fn run_case(case: &resname_goldens::ResNameCase) -> Vec<(String, String)> {
        if case.ops.starts_with("lcg:") {
            let (mut seed, steps): (u32, usize) = {
                let parts: Vec<&str> = case.ops.split(':').collect();
                (
                    parts[1].parse().expect("seed"),
                    parts[2].parse().expect("steps"),
                )
            };
            let names = ["", "model/a", "model/b", "model/c", "missing"];
            let mut index = ResourceNameIndex::new(
                case.capacity as usize,
                &case
                    .reserved
                    .iter()
                    .map(|item| *item as usize)
                    .collect::<Vec<_>>(),
            );
            let mut steps_out = Vec::new();
            for _ in 0..steps {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let slot = 1 + (seed % 6) as usize;
                let name = names[(seed >> 8) as usize % 4];
                index.set(slot, name);
                steps_out.push(
                    names
                        .iter()
                        .map(|candidate| render(index.find(candidate)))
                        .collect::<Vec<_>>()
                        .join(","),
                );
            }
            return vec![("steps".to_string(), steps_out.join("|"))];
        }
        let reserved: Vec<usize> = case.reserved.iter().map(|item| *item as usize).collect();
        let constructed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ResourceNameIndex::new(case.capacity as usize, &reserved)
        }));
        let mut index = match constructed {
            Ok(index) => index,
            Err(payload) => {
                let message = if let Some(text) = payload.downcast_ref::<&str>() {
                    (*text).to_string()
                } else if let Some(text) = payload.downcast_ref::<String>() {
                    text.clone()
                } else {
                    "panic".to_string()
                };
                return vec![("error".to_string(), message)];
            }
        };
        run_ops(&mut index, case.ops)
    }

    #[test]
    fn resname_goldens() {
        for &case in resname_goldens::RESNAME_CASES {
            let mut expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            expected.sort();
            let mut actual = run_case(case);
            actual.sort();
            assert_eq!(actual, expected, "resname case {}", case.name);
        }
    }
}
