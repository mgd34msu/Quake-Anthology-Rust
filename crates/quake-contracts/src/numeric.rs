// SPDX-License-Identifier: GPL-2.0-or-later
//! Arithmetic selection belongs to the executable recipe.
//! Port of `src/contracts/numeric.ts`.

/// Arithmetic selection belongs to the executable recipe, independently of wire format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArithmeticProfile {
    Binary32,
    DonorBinary64 {
        source: String,
    },
    X87 {
        precision_bits: u32,
    },
    Sse {
        flush_to_zero: bool,
        denormals_are_zero: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FloatToIntProfile {
    QvmIndefinite,
    X86Indefinite,
    CheckedCTruncation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumericProfile {
    pub id: String,
    pub arithmetic: ArithmeticProfile,
    pub float_to_int: FloatToIntProfile,
}

impl NumericProfile {
    pub fn q3_binary32() -> Self {
        Self {
            id: "q3:binary32".to_string(),
            arithmetic: ArithmeticProfile::Binary32,
            float_to_int: FloatToIntProfile::QvmIndefinite,
        }
    }
    pub fn q1_donor() -> Self {
        Self {
            id: "q1:donor-binary64".to_string(),
            arithmetic: ArithmeticProfile::DonorBinary64 {
                source: "q1-ts".to_string(),
            },
            float_to_int: FloatToIntProfile::CheckedCTruncation,
        }
    }
    pub fn q2_donor() -> Self {
        Self {
            id: "q2:donor-binary64".to_string(),
            arithmetic: ArithmeticProfile::DonorBinary64 {
                source: "q2-ts".to_string(),
            },
            float_to_int: FloatToIntProfile::CheckedCTruncation,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RandomState {
    Q3Lcg {
        seed: i32,
        draws: u64,
    },
    MsvcrtRand {
        seed: u32,
        draws: u64,
    },
    GlibcRandom {
        words: Vec<u32>,
        front: usize,
        rear: usize,
        draws: u64,
    },
    Q2RereleaseMt19937 {
        words: Vec<u32>,
        index: usize,
        draws: u64,
    },
    Guest {
        module: String,
        bytes: Vec<u8>,
        draws: u64,
    },
}

impl RandomState {
    pub fn draws(&self) -> u64 {
        match self {
            RandomState::Q3Lcg { draws, .. } => *draws,
            RandomState::MsvcrtRand { draws, .. } => *draws,
            RandomState::GlibcRandom { draws, .. } => *draws,
            RandomState::Q2RereleaseMt19937 { draws, .. } => *draws,
            RandomState::Guest { draws, .. } => *draws,
        }
    }
}

pub trait RandomSource {
    fn next_integer(&mut self) -> i32;
    fn next_unit(&mut self) -> f64;
    fn checkpoint(&self) -> RandomState;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_ids_match_ts() {
        assert_eq!(NumericProfile::q3_binary32().id, "q3:binary32");
        assert_eq!(NumericProfile::q1_donor().id, "q1:donor-binary64");
        assert_eq!(NumericProfile::q2_donor().id, "q2:donor-binary64");
    }
}

pub trait NumericOperations {
    fn profile(&self) -> NumericProfile;
    fn store(&self, value: f64) -> f64;
    fn add(&self, left: f64, right: f64) -> f64;
    fn subtract(&self, left: f64, right: f64) -> f64;
    fn multiply(&self, left: f64, right: f64) -> f64;
    fn divide(&self, left: f64, right: f64) -> f64;
    fn square_root(&self, value: f64) -> f64;
    fn to_int32(&self, value: f64) -> i32;
    fn wrap_int32(&self, value: i64) -> i32;
    fn wrap_uint32(&self, value: u64) -> u32;
}

pub struct Binary64Numeric;

impl NumericOperations for Binary64Numeric {
    fn profile(&self) -> NumericProfile {
        NumericProfile {
            id: "binary64".to_string(),
            arithmetic: ArithmeticProfile::DonorBinary64 {
                source: "binary64".to_string(),
            },
            float_to_int: FloatToIntProfile::CheckedCTruncation,
        }
    }
    fn store(&self, value: f64) -> f64 {
        value
    }
    fn add(&self, left: f64, right: f64) -> f64 {
        left + right
    }
    fn subtract(&self, left: f64, right: f64) -> f64 {
        left - right
    }
    fn multiply(&self, left: f64, right: f64) -> f64 {
        left * right
    }
    fn divide(&self, left: f64, right: f64) -> f64 {
        left / right
    }
    fn square_root(&self, value: f64) -> f64 {
        value.sqrt()
    }
    fn to_int32(&self, value: f64) -> i32 {
        value as i32
    }
    fn wrap_int32(&self, value: i64) -> i32 {
        value as i32
    }
    fn wrap_uint32(&self, value: u64) -> u32 {
        value as u32
    }
}

/// Binary32 operations (`NumericProfile::q3_binary32`): every
/// stored value rounds to float32.
pub struct Binary32Numeric;

impl NumericOperations for Binary32Numeric {
    fn profile(&self) -> NumericProfile {
        NumericProfile::q3_binary32()
    }
    fn store(&self, value: f64) -> f64 {
        (value as f32) as f64
    }
    fn add(&self, left: f64, right: f64) -> f64 {
        (left as f32 + right as f32) as f64
    }
    fn subtract(&self, left: f64, right: f64) -> f64 {
        (left as f32 - right as f32) as f64
    }
    fn multiply(&self, left: f64, right: f64) -> f64 {
        (left as f32 * right as f32) as f64
    }
    fn divide(&self, left: f64, right: f64) -> f64 {
        (left as f32 / right as f32) as f64
    }
    fn square_root(&self, value: f64) -> f64 {
        ((value as f32).sqrt()) as f64
    }
    fn to_int32(&self, value: f64) -> i32 {
        value as i32
    }
    fn wrap_int32(&self, value: i64) -> i32 {
        value as i32
    }
    fn wrap_uint32(&self, value: u64) -> u32 {
        value as u32
    }
}
