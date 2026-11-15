// SPDX-License-Identifier: GPL-2.0-or-later
//! Minimal arbitrary-precision unsigned integer (little-endian u32 limbs),
//! the digit substrate for exact binary floating-point models.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BigUint {
    limbs: Vec<u32>,
}

impl BigUint {
    /// Zero.
    pub fn zero() -> Self {
        Self { limbs: vec![] }
    }

    /// From a u128.
    pub fn from_u128(value: u128) -> Self {
        let mut limbs = vec![
            value as u32,
            (value >> 32) as u32,
            (value >> 64) as u32,
            (value >> 96) as u32,
        ];
        while limbs.last() == Some(&0) {
            limbs.pop();
        }
        Self { limbs }
    }

    /// From a u64.
    pub fn from_u64(value: u64) -> Self {
        let mut limbs = vec![value as u32, (value >> 32) as u32];
        while limbs.last() == Some(&0) {
            limbs.pop();
        }
        Self { limbs }
    }

    pub fn is_zero(&self) -> bool {
        self.limbs.iter().all(|limb| *limb == 0) || self.limbs.is_empty()
    }

    fn normalize(&mut self) {
        while let Some(0) = self.limbs.last() {
            self.limbs.pop();
        }
    }

    /// From a hex string (digits only; `0x` prefix tolerated).
    pub fn from_hex(text: &str) -> Self {
        let mut value = Self::zero();
        for digit in text.trim_start_matches("0x").bytes() {
            let nibble = (digit as char).to_digit(16).map(|d| d as u64).unwrap_or(0);
            value = value.shl(4).add(&Self::from_u64(nibble));
        }
        value
    }

    /// Number of bits (`0` for zero).
    pub fn bit_length(&self) -> usize {
        match self.limbs.last() {
            Some(top) if *top != 0 => {
                (self.limbs.len() - 1) * 32 + (32 - top.leading_zeros() as usize)
            }
            _ => 0,
        }
    }

    pub fn bit(&self, index: usize) -> bool {
        let limb = index / 32;
        let bit = index % 32;
        self.limbs
            .get(limb)
            .is_some_and(|value| (value >> bit) & 1 == 1)
    }

    /// Logical shift left by `count` bits.
    pub fn shl(&self, count: usize) -> Self {
        if self.is_zero() || count == 0 {
            return self.clone();
        }
        let limbs = count / 32;
        let bits = count % 32;
        let mut out = vec![0u32; limbs];
        if bits == 0 {
            out.extend_from_slice(&self.limbs);
        } else {
            let mut carry = 0u32;
            for limb in &self.limbs {
                out.push((limb << bits) | carry);
                carry = limb >> (32 - bits);
            }
            if carry != 0 {
                out.push(carry);
            }
        }
        let mut result = Self { limbs: out };
        result.normalize();
        result
    }

    /// Logical shift right by `count` bits.
    pub fn shr(&self, count: usize) -> Self {
        let limbs = count / 32;
        if limbs >= self.limbs.len() {
            return Self::zero();
        }
        let bits = count % 32;
        let mut out = self.limbs[limbs..].to_vec();
        if bits != 0 {
            for i in 0..out.len() {
                let low = out[i] >> bits;
                let high = if i + 1 < out.len() {
                    out[i + 1] << (32 - bits)
                } else {
                    0
                };
                out[i] = low | high;
            }
        }
        let mut result = Self { limbs: out };
        result.normalize();
        result
    }

    pub fn low_u64(&self) -> u64 {
        match (self.limbs.first(), self.limbs.get(1)) {
            (Some(low), Some(high)) => *low as u64 | ((*high as u64) << 32),
            (Some(low), None) => *low as u64,
            _ => 0,
        }
    }

    /// `self * (1 << count)`.
    pub fn mul_pow2(&self, count: usize) -> Self {
        self.shl(count)
    }

    pub fn add(&self, other: &Self) -> Self {
        let len = self.limbs.len().max(other.limbs.len());
        let mut out = Vec::with_capacity(len + 1);
        let mut carry = 0u64;
        for i in 0..len {
            let sum = *self.limbs.get(i).unwrap_or(&0) as u64
                + *other.limbs.get(i).unwrap_or(&0) as u64
                + carry;
            out.push(sum as u32);
            carry = sum >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        let mut result = Self { limbs: out };
        result.normalize();
        result
    }

    /// `self - other`; panics if `other > self` (callers compare first).
    pub fn sub(&self, other: &Self) -> Self {
        assert!(
            self.cmp_abs(other) != std::cmp::Ordering::Less,
            "BigUint::sub underflow"
        );
        let mut out = Vec::with_capacity(self.limbs.len());
        let mut borrow = 0i64;
        for i in 0..self.limbs.len() {
            let diff = self.limbs[i] as i64 - *other.limbs.get(i).unwrap_or(&0) as i64 - borrow;
            if diff < 0 {
                borrow = 1;
                out.push((diff + (1i64 << 32)) as u32);
            } else {
                borrow = 0;
                out.push(diff as u32);
            }
        }
        let mut result = Self { limbs: out };
        result.normalize();
        result
    }

    pub fn cmp_abs(&self, other: &Self) -> std::cmp::Ordering {
        if self.limbs.len() != other.limbs.len() {
            return self.limbs.len().cmp(&other.limbs.len());
        }
        for i in (0..self.limbs.len()).rev() {
            if self.limbs[i] != other.limbs[i] {
                return self.limbs[i].cmp(&other.limbs[i]);
            }
        }
        std::cmp::Ordering::Equal
    }

    pub fn mul(&self, other: &Self) -> Self {
        if self.is_zero() || other.is_zero() {
            return Self::zero();
        }
        let mut out = vec![0u32; self.limbs.len() + other.limbs.len()];
        for (i, a) in self.limbs.iter().enumerate() {
            if *a == 0 {
                continue;
            }
            let mut carry = 0u64;
            for (j, b) in other.limbs.iter().enumerate() {
                let slot = i + j;
                let product = *a as u64 * *b as u64 + out[slot] as u64 + carry;
                out[slot] = product as u32;
                carry = product >> 32;
            }
            let mut k = i + other.limbs.len();
            while carry != 0 {
                let product = out[k] as u64 + carry;
                out[k] = product as u32;
                carry = product >> 32;
                k += 1;
            }
        }
        let mut result = Self { limbs: out };
        result.normalize();
        result
    }

    /// Exact division with remainder, `(quotient, remainder)` with
    /// `self == quotient * divisor + remainder` and `remainder < divisor`.
    pub fn div_rem(&self, divisor: &Self) -> (Self, Self) {
        assert!(!divisor.is_zero(), "BigUint division by zero");
        if self.cmp_abs(divisor) == std::cmp::Ordering::Less {
            return (Self::zero(), self.clone());
        }
        if divisor.limbs.len() == 1 {
            let word = divisor.limbs[0] as u64;
            let mut out = Vec::with_capacity(self.limbs.len());
            let mut remainder = 0u64;
            for limb in self.limbs.iter().rev() {
                let current = (remainder << 32) | *limb as u64;
                out.push((current / word) as u32);
                remainder = current % word;
            }
            out.reverse();
            let mut quotient = Self { limbs: out };
            quotient.normalize();
            return (quotient, Self::from_u64(remainder));
        }
        // Binary long division over bits (exact, sizes are modest).
        let n = self.bit_length();
        let d = divisor.bit_length();
        let mut quotient = Self::zero();
        let mut remainder = Self::zero();
        for i in (0..n).rev() {
            remainder = remainder.shl(1);
            if self.bit(i) {
                remainder = remainder.add(&Self::from_u64(1));
            }
            if remainder.cmp_abs(divisor) != std::cmp::Ordering::Less {
                remainder = remainder.sub(divisor);
                quotient = quotient.add(&Self::from_u64(1).shl(i));
            }
        }
        let _ = d;
        (quotient, remainder)
    }

    /// Number of words used (diagnostics).
    pub fn word_count(&self) -> usize {
        self.limbs.len()
    }
}

impl Default for BigUint {
    fn default() -> Self {
        Self::zero()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(value: &BigUint) -> String {
        match value.limbs.last() {
            Some(top) => {
                let mut text = format!("{top:x}");
                for limb in value.limbs.iter().rev().skip(1) {
                    text.push_str(&format!("{limb:08x}"));
                }
                text
            }
            None => "0".to_string(),
        }
    }

    #[test]
    fn shifts_match_python_oracle() {
        // (2^32 + 5) << 70 + 12345; shifting right 70 returns (2^32 + 5).
        let value = BigUint::from_u64(0x1_0000_0005)
            .shl(70)
            .add(&BigUint::from_u64(12345));
        assert_eq!(value.bit_length(), 103);
        assert_eq!(hex(&value.shr(70)), "100000005");
        assert_eq!(hex(&value.shl(0)), hex(&value));
        assert!(value.shr(103).is_zero());
        let neg = BigUint::from_u64(5).sub(&BigUint::from_u64(5));
        assert!(neg.is_zero());
    }

    #[test]
    fn mul_and_div_rem_match_python_oracle() {
        // (2^64 - 1) * (2^64 - 1) = 2^128 - 2^65 + 1.
        let max64 = BigUint::from_u64(u64::MAX);
        let product = max64.mul(&max64);
        assert_eq!(hex(&product), "fffffffffffffffe0000000000000001");
        let (quotient, remainder) = product.div_rem(&max64);
        assert_eq!(quotient, max64);
        assert!(remainder.is_zero());
        let (q, r) = BigUint::from_u64(10).div_rem(&BigUint::from_u64(3));
        assert_eq!((hex(&q), hex(&r)), ("3".to_string(), "1".to_string()));
        let (q, r) = BigUint::from_u64(3).div_rem(&BigUint::from_u64(10));
        assert_eq!((hex(&q), hex(&r)), ("0".to_string(), "3".to_string()));
    }

    #[test]
    fn big_quotients_match_python_oracle() {
        // 2^128 / 7 = 34028236692093846346337460743176821145 rem 4
        // 2^128 = 340282366920938463463374607431768211456
        let number = BigUint::from_u64(1).shl(128);
        let (quotient, remainder) = number.div_rem(&BigUint::from_u64(7));
        assert_eq!(hex(&remainder), "4");
        // quotient * 7 must equal 2^128 - 4
        let back = quotient.mul(&BigUint::from_u64(7)).add(&remainder);
        assert_eq!(back, number);
        let (q, r) = number.div_rem(&number);
        assert_eq!((hex(&q), hex(&r)), ("1".to_string(), "0".to_string()));
    }
}
