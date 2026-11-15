// SPDX-License-Identifier: GPL-2.0-or-later
//! Draw-surface sorting (port of `src/render/scene/source-sort.ts`, from id
//! Software renderer/tr_main.c `qsortFast`/`shortsort`). All arithmetic
//! mirrors the TS `Number` (f64) indices; sort words are unsigned 32-bit.

/// Caller-provided range of unsigned sort words plus surface bindings.
pub trait SortRange {
    fn length(&self) -> usize;
    fn get_sort(&self, index: usize) -> u32;
    fn set_sort(&mut self, index: usize, value: u32);
    fn swap(&mut self, first: usize, second: usize);
}

impl SortRange for Vec<u32> {
    fn length(&self) -> usize {
        self.len()
    }

    fn get_sort(&self, index: usize) -> u32 {
        self[index]
    }

    fn set_sort(&mut self, index: usize, value: u32) {
        self[index] = value;
    }

    fn swap(&mut self, first: usize, second: usize) {
        <[u32]>::swap(self, first, second);
    }
}

/// `packSourceDrawSort` in `render/scene/source-sort.ts`:
/// `(shader << 17) | (entity << 7) | (fog << 2) | dlight` as unsigned 32.
pub fn pack_source_draw_sort(shader: u32, entity: u32, fog: u32, dlight: u32) -> u32 {
    shader.wrapping_shl(17) | entity.wrapping_shl(7) | fog.wrapping_shl(2) | dlight
}

fn defer_interval(stack: &mut Vec<(i64, i64)>, lo: i64, hi: i64) -> Result<(), String> {
    if stack.len() >= 30 {
        return Err("qsortFast exceeds the source 30-entry work stack".to_string());
    }
    stack.push((lo, hi));
    Ok(())
}

fn shortsort(range: &mut impl SortRange, lo: i64, hi: i64) {
    let mut hi = hi;
    while hi > lo {
        let mut max = lo;
        for p in lo + 1..=hi {
            if range.get_sort(p as usize) > range.get_sort(max as usize) {
                max = p;
            }
        }
        range.swap(max as usize, hi as usize);
        hi -= 1;
    }
}

/// `sortDrawSurfs` in `render/scene/source-sort.ts`. Error kind: RangeError.
pub fn sort_draw_surfs(range: &mut impl SortRange) -> Result<(), String> {
    if range.length() < 2 {
        return Ok(());
    }
    let mut stack: Vec<(i64, i64)> = Vec::new();
    let mut lo = 0i64;
    let mut hi = range.length() as i64 - 1;
    loop {
        let size = hi - lo + 1;
        if size <= 8 {
            shortsort(range, lo, hi);
        } else {
            let mid = lo + size / 2;
            range.swap(mid as usize, lo as usize);
            let mut loguy = lo;
            let mut higuy = hi + 1;
            loop {
                loop {
                    loguy += 1;
                    if !(loguy <= hi
                        && range.get_sort(loguy as usize) <= range.get_sort(lo as usize))
                    {
                        break;
                    }
                }
                loop {
                    higuy -= 1;
                    if !(higuy > lo
                        && range.get_sort(higuy as usize) >= range.get_sort(lo as usize))
                    {
                        break;
                    }
                }
                if higuy < loguy {
                    break;
                }
                range.swap(loguy as usize, higuy as usize);
            }
            range.swap(lo as usize, higuy as usize);
            // The source subtracts one byte here, not one drawSurf_t. Keep its byte comparison.
            if (higuy - lo) * 8 > (hi - loguy) * 8 {
                if lo + 1 < higuy {
                    defer_interval(&mut stack, lo, higuy - 1)?;
                }
                if loguy < hi {
                    lo = loguy;
                    continue;
                }
            } else {
                if loguy < hi {
                    defer_interval(&mut stack, loguy, hi)?;
                }
                if lo + 1 < higuy {
                    hi = higuy - 1;
                    continue;
                }
            }
        }
        match stack.pop() {
            None => return Ok(()),
            Some((pending_lo, pending_hi)) => {
                lo = pending_lo;
                hi = pending_hi;
            }
        }
    }
}

#[cfg(test)]
mod tests;
