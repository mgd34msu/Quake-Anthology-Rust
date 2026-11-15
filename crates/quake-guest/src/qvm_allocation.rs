// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM allocation profile.
//! Port of `src/compat/qvm/allocation.ts` (`QvmAllocation`,
//! `QvmAllocationProfile`).

/// QVM allocation profile: unaccounted or accounted with a purpose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QvmAllocationProfile {
    Unaccounted,
    Accounted { purpose: String },
}

impl QvmAllocationProfile {
    pub fn accounted(purpose: &str) -> Self {
        Self::Accounted { purpose: purpose.to_string() }
    }

    pub fn is_accounted(&self) -> bool {
        matches!(self, Self::Accounted { .. })
    }

    pub fn purpose(&self) -> Option<&str> {
        match self {
            Self::Unaccounted => None,
            Self::Accounted { purpose } => Some(purpose),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_kinds() {
        assert!(!QvmAllocationProfile::Unaccounted.is_accounted());
        let profile = QvmAllocationProfile::accounted("qagame");
        assert!(profile.is_accounted());
        assert_eq!(profile.purpose(), Some("qagame"));
    }
}
