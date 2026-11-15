// SPDX-License-Identifier: GPL-2.0-or-later
//! Virtual CPU feature enumeration.
//! Port of `src/guest/core/cpuid.ts` (`virtualCpuid`): CPUID
//! register/feature encoding per Intel SDM Vol. 2A and Microsoft
//! `__cpuid` docs, independent of the host machine.

/// CPUID result registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuidResult {
    pub eax: u64,
    pub ebx: u64,
    pub ecx: u64,
    pub edx: u64,
}

/// `virtualCpuid`. `compare_exchange8` advertises CMPXCHG8B only
/// for CPUs that implement it.
pub fn virtual_cpuid(leaf: u64, compare_exchange8: bool) -> CpuidResult {
    let mut result = CpuidResult {
        eax: 0,
        ebx: 0,
        ecx: 0,
        edx: 0,
    };
    match leaf {
        0 => {
            result.eax = 7;
            // EBX, EDX, ECX spell "QuakeTSguest".
            result.ebx = 0x6b61_7551;
            result.edx = 0x6753_5465;
            result.ecx = 0x7473_6575;
        }
        1 => {
            result.eax = 0x600;
            result.ebx = 0x1_0000;
            // x87, CMOV, SSE, SSE2, and CMPXCHG8B where implemented.
            // No AVX, XSAVE, RDRAND or TSC.
            result.edx = if compare_exchange8 {
                0x0600_8101
            } else {
                0x0600_8001
            };
        }
        0x8000_0000 => result.eax = 0x8000_0001,
        0x8000_0001 => {
            result.ecx = 1;
            result.edx = 0x2000_0000;
        }
        _ => {}
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spells_the_vendor() {
        let result = virtual_cpuid(0, false);
        assert_eq!(result.eax, 7);
        let words: [u32; 3] = [result.ebx as u32, result.edx as u32, result.ecx as u32];
        let bytes = words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>();
        assert_eq!(&bytes, b"QuakeTSguest");
    }

    #[test]
    fn gates_cmpxchg8b() {
        assert_eq!(virtual_cpuid(1, false).edx, 0x0600_8001);
        assert_eq!(virtual_cpuid(1, true).edx, 0x0600_8101);
        assert_eq!(virtual_cpuid(2, true).eax, 0);
    }

    #[test]
    fn decodes_extended_leaves() {
        assert_eq!(virtual_cpuid(0x8000_0000, false).eax, 0x8000_0001);
        let extended = virtual_cpuid(0x8000_0001, false);
        assert_eq!(extended.ecx, 1);
        assert_eq!(extended.edx, 0x2000_0000);
    }
}
