// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows CRT helpers.
//! Port of `ucrtQuickSort` from
//! `src/guest/runtime/windows/crt.ts`.

/// `memcpy`/`memmove` byte move (forward, overlapping-safe via temp).
pub fn mem_move(memory: &mut [u8], source: usize, destination: usize, size: usize) -> Result<(), String> {
    if source + size > memory.len() || destination + size > memory.len() {
        return Err("CRT memory move is out of range".to_string());
    }
    let mut buf = memory[source..source + size].to_vec();
    memory[destination..destination + size].copy_from_slice(&buf);
    Ok(())
}

/// `memset` fill.
pub fn mem_set(memory: &mut [u8], destination: usize, size: usize, value: u8) -> Result<(), String> {
    if destination + size > memory.len() {
        return Err("CRT memory fill is out of range".to_string());
    }
    for slot in memory.iter_mut().skip(destination).take(size) {
        *slot = value;
    }
    Ok(())
}

/// `memcmp`: first differing byte.
pub fn mem_cmp(memory: &[u8], left: usize, right: usize, size: usize) -> Result<i32, String> {
    if left + size > memory.len() || right + size > memory.len() {
        return Err("CRT memory compare is out of range".to_string());
    }
    for offset in 0..size {
        let a = memory[left + offset] as i32;
        let b = memory[right + offset] as i32;
        if a != b {
            return Ok(a - b);
        }
    }
    Ok(0)
}

/// `memchr`: find a byte or None.
pub fn mem_chr(memory: &[u8], address: usize, size: usize, needle: u8) -> Result<Option<usize>, String> {
    if address + size > memory.len() {
        return Err("CRT memory search is out of range".to_string());
    }
    for offset in 0..size {
        if memory[address + offset] == needle {
            return Ok(Some(address + offset));
        }
    }
    Ok(None)
}

/// `strlen`: NUL-terminated length.
pub fn string_length(memory: &[u8], address: usize) -> Result<usize, String> {
    let mut length = 0;
    while address + length < memory.len() {
        if memory[address + length] == 0 {
            return Ok(length);
        }
        length += 1;
    }
    Err("CRT string is not terminated".to_string())
}

/// `_Xtime_get_ticks`: milliseconds to 100ns ticks.
pub fn xtime_ticks(milliseconds: i64) -> i64 {
    milliseconds.saturating_mul(10_000)
}

/// `ucrtQuickSort` over index-based compare/swap.
pub fn ucrt_quick_sort(length: usize, compare: &dyn Fn(usize, usize) -> i32, swap: &dyn Fn(usize, usize)) {
    if length < 2 {
        return;
    }
    let mut low_stack: Vec<usize> = Vec::new();
    let mut high_stack: Vec<usize> = Vec::new();
    let mut low: usize = 0;
    let mut high: usize = length - 1;
    loop {
        let size = high - low + 1;
        if size <= 8 {
            while high > low {
                let mut max = low;
                for position in low + 1..=high {
                    if compare(position, max) > 0 {
                        max = position;
                    }
                }
                swap(max, high);
                high = high.wrapping_sub(1);
            }
        } else {
            let mut mid = low + (size >> 1);
            if compare(low, mid) > 0 {
                swap(low, mid);
            }
            if compare(low, high) > 0 {
                swap(low, high);
            }
            if compare(mid, high) > 0 {
                swap(mid, high);
            }
            let mut loguy = low;
            let mut higuy = high;
            loop {
                if mid > loguy {
                    loop {
                        loguy += 1;
                        if !(loguy < mid && compare(loguy, mid) <= 0) {
                            break;
                        }
                    }
                }
                if mid <= loguy {
                    loop {
                        loguy += 1;
                        if !(loguy <= high && compare(loguy, mid) <= 0) {
                            break;
                        }
                    }
                }
                loop {
                    higuy = higuy.wrapping_sub(1);
                    if !(higuy > mid && compare(higuy, mid) > 0) {
                        break;
                    }
                }
                if higuy < loguy {
                    break;
                }
                swap(loguy, higuy);
                if mid == higuy {
                    mid = loguy;
                }
            }
            higuy += 1;
            if mid < higuy {
                loop {
                    higuy = higuy.wrapping_sub(1);
                    if !(higuy > mid && compare(higuy, mid) == 0) {
                        break;
                    }
                }
            }
            if mid >= higuy {
                loop {
                    higuy = higuy.wrapping_sub(1);
                    if !(higuy > low && compare(higuy, mid) == 0) {
                        break;
                    }
                }
            }
            if higuy - low >= high - loguy {
                if low < higuy {
                    low_stack.push(low);
                    high_stack.push(higuy);
                }
                if loguy < high {
                    low = loguy;
                    continue;
                }
            } else {
                if loguy < high {
                    low_stack.push(loguy);
                    high_stack.push(high);
                }
                if low < higuy {
                    high = higuy;
                    continue;
                }
            }
        }
        let Some(next_low) = low_stack.pop() else {
            return;
        };
        let Some(next_high) = high_stack.pop() else {
            return;
        };
        low = next_low;
        high = next_high;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crt_memory_helpers() {
        let mut memory = vec![1u8, 2, 3, 4];
        mem_move(&mut memory, 0, 2, 2).unwrap();
        assert_eq!(memory, vec![1, 2, 1, 2]);
        mem_set(&mut memory, 0, 2, 9).unwrap();
        assert_eq!(&memory[..2], &[9, 9]);
        assert_eq!(mem_cmp(&memory, 0, 2, 2).unwrap(), 8);
        assert_eq!(mem_chr(&memory, 0, 4, 1).unwrap(), Some(2));
        assert_eq!(mem_chr(&memory, 0, 4, 7).unwrap(), None);
        let mut text = b"abc\x00".to_vec();
        assert_eq!(string_length(&text, 0).unwrap(), 3);
        text.pop();
        assert!(string_length(&text, 0).is_err());
        assert_eq!(xtime_ticks(2), 20_000);
    }

    #[test]
    fn sorts() {
        use std::cell::RefCell;
        let raw = vec![5, 1, 4, 2, 3];
        let data = RefCell::new(raw);
        let len = data.borrow().len();
        ucrt_quick_sort(
            len,
            &|a, b| data.borrow()[a] - data.borrow()[b],
            &|max, high| data.borrow_mut().swap(max, high),
        );
        assert_eq!(*data.borrow(), vec![1, 2, 3, 4, 5]);
        let data = RefCell::new(vec![9, 7, 5, 3, 1, 8, 6, 4, 2, 0]);
        let len = data.borrow().len();
        ucrt_quick_sort(
            len,
            &|a, b| data.borrow()[a] - data.borrow()[b],
            &|max, high| data.borrow_mut().swap(max, high),
        );
        assert_eq!(*data.borrow(), vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }
}
