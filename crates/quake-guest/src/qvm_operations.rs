// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM operations.
//! Port of `src/compat/qvm/operations.ts`.

fn bits_to_f32(word: i32) -> f32 {
    f32::from_bits(word as u32)
}

fn f32_to_bits(value: f32) -> i32 {
    value.to_bits() as i32
}

/// `evaluateQvmUnary` for NEGI/NEGF/CVIF/CVFI/SEX8/SEX16.
pub fn eval_unary(op: &str, word: i32) -> Result<i32, String> {
    match op {
        "SEX8" => Ok((word << 24) >> 24),
        "SEX16" => Ok((word << 16) >> 16),
        "NEGI" => Ok(-word),
        "NEGF" => Ok(f32_to_bits(-bits_to_f32(word))),
        "CVIF" => Ok(f32_to_bits(word as f32)),
        "CVFI" => Ok(bits_to_f32(word) as i32),
        _ => Err(format!("Unsupported QVM unary opcode {op}")),
    }
}

/// `evaluateQvmBinary`: left is r1 and right is r0.
pub fn eval_binary(op: &str, left: i32, right: i32) -> Result<i32, String> {
    match op {
        "ADD" => Ok(left.wrapping_add(right)),
        "SUB" => Ok(left.wrapping_sub(right)),
        "DIVI" | "MODI" => {
            if right == 0 {
                return Err("QVM integer division or modulo by zero".to_string());
            }
            if left == i32::MIN && right == -1 {
                return Err("QVM signed division or modulo overflow".to_string());
            }
            Ok(if op == "DIVI" {
                left.wrapping_div(right)
            } else {
                left.wrapping_rem(right)
            })
        }
        "DIVU" | "MODU" => {
            if right == 0 {
                return Err("QVM integer division or modulo by zero".to_string());
            }
            let left = left as u32;
            let right = right as u32;
            Ok((if op == "DIVU" { left / right } else { left % right }) as i32)
        }
        "MULI" | "MULU" => Ok(left.wrapping_mul(right)),
        "BAND" => Ok(left & right),
        "BOR" => Ok(left | right),
        "BXOR" => Ok(left ^ right),
        "LSH" => Ok(left << (right as u32 & 31)),
        "RSHI" => Ok(left >> (right as u32 & 31)),
        "RSHU" => Ok(((left as u32) >> (right as u32 & 31)) as i32),
        "ADDF" => Ok(f32_to_bits(bits_to_f32(left) + bits_to_f32(right))),
        "SUBF" => Ok(f32_to_bits(bits_to_f32(left) - bits_to_f32(right))),
        "DIVF" => Ok(f32_to_bits(bits_to_f32(left) / bits_to_f32(right))),
        "MULF" => Ok(f32_to_bits(bits_to_f32(left) * bits_to_f32(right))),
        _ => Err(format!("Unsupported QVM binary opcode {op}")),
    }
}

/// `evaluateQvmBranch`: left is r1 and right is r0.
pub fn eval_branch(op: &str, left: i32, right: i32) -> Result<bool, String> {
    match op {
        "EQ" => Ok(left == right),
        "NE" => Ok(left != right),
        "LTI" => Ok(left < right),
        "LEI" => Ok(left <= right),
        "GTI" => Ok(left > right),
        "GEI" => Ok(left >= right),
        "LTU" => Ok((left as u32) < (right as u32)),
        "LEU" => Ok((left as u32) <= (right as u32)),
        "GTU" => Ok((left as u32) > (right as u32)),
        "GEU" => Ok((left as u32) >= (right as u32)),
        "EQF" => Ok(bits_to_f32(left) == bits_to_f32(right)),
        "NEF" => Ok(bits_to_f32(left) != bits_to_f32(right)),
        "LTF" => Ok(bits_to_f32(left) < bits_to_f32(right)),
        "LEF" => Ok(bits_to_f32(left) <= bits_to_f32(right)),
        "GTF" => Ok(bits_to_f32(left) > bits_to_f32(right)),
        "GEF" => Ok(bits_to_f32(left) >= bits_to_f32(right)),
        _ => Err(format!("Unsupported QVM branch opcode {op}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unary_binary_branch() {
        assert_eq!(eval_unary("SEX8", 0xFF).unwrap(), -1);
        assert_eq!(eval_binary("ADD", 1, 2).unwrap(), 3);
        assert!(eval_binary("DIVI", 1, 0).is_err());
        assert_eq!(eval_binary("ADDF", f32_to_bits(1.0), f32_to_bits(2.0)).unwrap(), f32_to_bits(3.0));
        assert!(eval_branch("EQ", 1, 1).unwrap());
        assert!(!eval_branch("EQ", 1, 2).unwrap());
        assert!(eval_branch("LTU", -1, 1).unwrap() == false);
    }
}
