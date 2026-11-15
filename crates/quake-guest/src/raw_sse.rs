// SPDX-License-Identifier: GPL-2.0-or-later
//! Raw (basic) SSE move/logic instruction execution.
//! Port of `src/guest/floating-point/raw-sse.ts`: single-register 128-bit
//! moves (`movups/movaps/movss/movsd/movdqa/movdqu` classes) and the
//! elementwise bitwise logic forms (`andps/andnps/orps/xorps` and their
//! `66`-prefixed counterparts). Higher-level SSE arithmetic (packed
//! integer/float ALU) lives in later engine phases.

use crate::x87::{X87Error, X87Memory};

/// Instruction prefix relevant to SSE classification (`f2`/`f3`/`66`/none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SsePrefix {
    None,
    OperandSize,
    RepNe,
    Rep,
}

/// Elementwise byte logic operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicOperation {
    And,
    AndNot,
    Or,
    Xor,
}

/// Prepared raw-SSE operation (the `prepareRawSse` result).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawSseOperation {
    Move {
        register_index: u8,
        size: u8,
        store: bool,
        aligned: bool,
    },
    Logic {
        register_index: u8,
        operation: LogicOperation,
    },
}

/// Source/destination operand of a raw-SSE instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseOperand {
    Memory(u64),
    Register(u8),
}

/// Execution outcome (the `NumericExecutionResult` mirror).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseOutcome {
    Executed,
    Unsupported(String),
    Exception { vector: u8, detail: &'static str },
}

/// Classify an opcode/prefix/register triple. Returns `None` when the
/// encoding is not a raw-SSE operation (the caller reports it as
/// unsupported in its own idiom).
pub fn prepare_raw_sse(
    opcode: u8,
    prefix: SsePrefix,
    register_index: u8,
) -> Option<RawSseOperation> {
    if opcode == 0x10
        || opcode == 0x11
        || ((opcode == 0x28 || opcode == 0x29)
            && (prefix == SsePrefix::None || prefix == SsePrefix::OperandSize))
        || ((opcode == 0x6f || opcode == 0x7f)
            && (prefix == SsePrefix::OperandSize || prefix == SsePrefix::Rep))
    {
        let scalar = (opcode == 0x10 || opcode == 0x11)
            && (prefix == SsePrefix::RepNe || prefix == SsePrefix::Rep);
        return Some(RawSseOperation::Move {
            register_index,
            size: if scalar {
                if prefix == SsePrefix::RepNe {
                    8
                } else {
                    4
                }
            } else {
                16
            },
            store: opcode == 0x11 || opcode == 0x29 || opcode == 0x7f,
            aligned: opcode == 0x28
                || opcode == 0x29
                || ((opcode == 0x6f || opcode == 0x7f) && prefix == SsePrefix::OperandSize),
        });
    }
    if (0x54..=0x57).contains(&opcode)
        && (prefix == SsePrefix::None || prefix == SsePrefix::OperandSize)
        || [0xdb, 0xdf, 0xeb, 0xef].contains(&opcode) && prefix == SsePrefix::OperandSize
    {
        let operation = match opcode {
            0x54 | 0xdb => LogicOperation::And,
            0x55 | 0xdf => LogicOperation::AndNot,
            0x56 | 0xeb => LogicOperation::Or,
            _ => LogicOperation::Xor,
        };
        return Some(RawSseOperation::Logic {
            register_index,
            operation,
        });
    }
    None
}

fn valid_register(xmm: &[u8], index: u8) -> bool {
    (index as usize + 1) * 16 <= xmm.len()
}

/// Execute a prepared raw-SSE operation against the XMM register file.
/// `scratch` is the 16-byte operand scratch (observable after logic
/// operations on memory sources). Memory faults surface as
/// `Err(X87Error::MemoryFault(crate::x87::MemoryFaultInfo::unmapped(address, byte_length as u64)))`.
pub fn execute_raw_sse(
    operation: &RawSseOperation,
    operand: SseOperand,
    xmm: &mut [u8],
    scratch: &mut [u8; 16],
    memory: &mut dyn X87Memory,
) -> Result<SseOutcome, X87Error> {
    let destination_index = match operation {
        RawSseOperation::Move { register_index, .. } => *register_index,
        RawSseOperation::Logic { register_index, .. } => *register_index,
    };
    if !valid_register(xmm, destination_index) {
        return Ok(SseOutcome::Unsupported("Invalid XMM register index".to_string()));
    }
    let destination = destination_index as usize * 16;
    if let SseOperand::Memory(address) = operand {
        let needs_alignment = matches!(operation, RawSseOperation::Logic { .. })
            || matches!(operation, RawSseOperation::Move { aligned: true, .. });
        if needs_alignment && address % 16 != 0 {
            return Ok(SseOutcome::Exception {
                vector: 13,
                detail: "Unaligned 16-byte SIMD operand",
            });
        }
    }
    if let SseOperand::Register(index) = operand {
        if !valid_register(xmm, index) {
            return Ok(SseOutcome::Unsupported("Invalid XMM register index".to_string()));
        }
    }
    match operation {
        RawSseOperation::Move { size, store, .. } => {
            let size = *size as usize;
            if let SseOperand::Memory(address) = operand {
                if size < 16 && memory.is_managed() {
                    // Scalar (word-at-a-time) path used when the memory is a
                    // managed SparseGuestMemory. Word reads/writes mirror the
                    // TS readUint32/writeUint32/readUint64Words/writeUint64Words.
                    if *store {
                        // Store: write low word(s) of the destination register.
                        let low = u32::from_le_bytes([
                            xmm[destination],
                            xmm[destination + 1],
                            xmm[destination + 2],
                            xmm[destination + 3],
                        ]);
                        if size == 4 {
                            memory.write(address, &low.to_le_bytes())?;
                        } else {
                            let high = u32::from_le_bytes([
                                xmm[destination + 4],
                                xmm[destination + 5],
                                xmm[destination + 6],
                                xmm[destination + 7],
                            ]);
                            let mut bytes = [0u8; 8];
                            bytes[..4].copy_from_slice(&low.to_le_bytes());
                            bytes[4..].copy_from_slice(&high.to_le_bytes());
                            memory.write(address, &bytes)?;
                        }
                    } else {
                        // Load: read into destination, zeroing the upper lanes.
                        let word = memory.copy(address, size)?;
                        debug_assert_eq!(word.len(), size);
                        xmm[destination..destination + size].copy_from_slice(&word);
                        for slot in xmm
                            .iter_mut()
                            .take(destination + 16)
                            .skip(destination + size)
                        {
                            *slot = 0;
                        }
                    }
                    return Ok(SseOutcome::Executed);
                }
            }
            match operand {
                SseOperand::Register(index) => {
                    let other = index as usize * 16;
                    // copyWithin semantics: only `size` bytes move; no zero fill.
                    if *store {
                        xmm.copy_within(destination..destination + size, other);
                    } else {
                        xmm.copy_within(other..other + size, destination);
                    }
                }
                SseOperand::Memory(address) => {
                    if *store {
                        let source = &xmm[destination..destination + size];
                        memory.write(address, source)?;
                    } else {
                        memory.copy_into(address, &mut xmm[destination..destination + size])?;
                        if size < 16 {
                            for slot in xmm
                                .iter_mut()
                                .take(destination + 16)
                                .skip(destination + size)
                            {
                                *slot = 0;
                            }
                        }
                    }
                }
            }
            Ok(SseOutcome::Executed)
        }
        RawSseOperation::Logic { operation, .. } => {
            // Fetch the right side before mutating to preserve overlap order.
            let mut right = [0u8; 16];
            match operand {
                SseOperand::Register(index) => {
                    let other = index as usize * 16;
                    right.copy_from_slice(&xmm[other..other + 16]);
                }
                SseOperand::Memory(address) => {
                    memory.copy_into(address, &mut right)?;
                    scratch.copy_from_slice(&right);
                }
            }
            let op = operation;
            for index in 0..16 {
                let left = xmm[destination + index];
                let right_byte = right[index];
                xmm[destination + index] = match op {
                    LogicOperation::And => left & right_byte,
                    LogicOperation::AndNot => !left & right_byte,
                    LogicOperation::Or => left | right_byte,
                    LogicOperation::Xor => left ^ right_byte,
                };
            }
            Ok(SseOutcome::Executed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Golden corpus: tables generated from the TypeScript oracle. Included
    // so the oracle data ships only with the test build.
    include!("raw_sse_goldens.rs");

    /// In-memory flat memory; `managed` flips `X87Memory::is_managed` to
    /// exercise both the scalar (managed) and bulk-copy (unmanaged) paths.
    struct FlatMemory {
        data: Vec<u8>,
        managed: bool,
    }

    impl FlatMemory {
        fn fill(seed: u8) -> Self {
            let mut data = vec![0u8; 768];
            for (i, byte) in data.iter_mut().enumerate() {
                let value = ((seed as i32 + 100) * 13 + i as i32 * 7 + 5) & 0xff;
                *byte = value as u8;
            }
            Self {
                data,
                managed: true,
            }
        }
        fn expected_mem(seed: u8) -> Vec<u8> {
            let mut data = vec![0u8; 768];
            for (i, byte) in data.iter_mut().enumerate() {
                let value = ((seed as i32 + 100) * 13 + i as i32 * 7 + 5) & 0xff;
                *byte = value as u8;
            }
            data
        }
        fn register_fill(seed: u8, size: usize) -> Vec<u8> {
            let mut out = vec![0u8; size];
            for (i, byte) in out.iter_mut().enumerate() {
                let value = (seed as i32 * 31 + i as i32 * 17 + 3) & 0xff;
                *byte = value as u8;
            }
            out
        }
    }

    impl X87Memory for FlatMemory {
        fn copy(&self, address: u64, byte_length: usize) -> Result<Vec<u8>, X87Error> {
            let start = address as usize;
            if start
                .checked_add(byte_length)
                .is_none_or(|end| end > self.data.len())
            {
                return Err(X87Error::MemoryFault(
                    crate::x87::MemoryFaultInfo::unmapped(
                        crate::x87::Access::Read,
                        address,
                        byte_length as u64,
                    ),
                ));
            }
            Ok(self.data[start..start + byte_length].to_vec())
        }

        fn copy_into(&self, address: u64, destination: &mut [u8]) -> Result<(), X87Error> {
            let start = address as usize;
            if start
                .checked_add(destination.len())
                .is_none_or(|end| end > self.data.len())
            {
                return Err(X87Error::MemoryFault(
                    crate::x87::MemoryFaultInfo::unmapped(
                        crate::x87::Access::Read,
                        address,
                        destination.len() as u64,
                    ),
                ));
            }
            destination.copy_from_slice(&self.data[start..start + destination.len()]);
            Ok(())
        }

        fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), X87Error> {
            let start = address as usize;
            if start
                .checked_add(bytes.len())
                .is_none_or(|end| end > self.data.len())
            {
                return Err(X87Error::MemoryFault(
                    crate::x87::MemoryFaultInfo::unmapped(
                        crate::x87::Access::Write,
                        address,
                        bytes.len() as u64,
                    ),
                ));
            }
            self.data[start..start + bytes.len()].copy_from_slice(bytes);
            Ok(())
        }

        fn is_managed(&self) -> bool {
            self.managed
        }
    }

    #[test]
    fn prepare_matches_exhaustive_sweep() {
        for case in PREPARE_CASES {
            let got = prepare_raw_sse(case.opcode, case.prefix, 0);
            assert_eq!(
                got, case.expected,
                "opcode {:#x} prefix {:?}",
                case.opcode, case.prefix
            );
        }
    }

    fn run_case(
        case: &ExecuteCase,
        managed: bool,
    ) -> (Result<SseOutcome, X87Error>, Vec<u8>, Vec<u8>, [u8; 16]) {
        let operation = prepare_raw_sse(case.opcode, case.prefix, case.register_index)
            .expect("oracle case must prepare");
        let operand = match case.operand {
            0 => SseOperand::Memory(case.offset as u64),
            _ => SseOperand::Register(case.reg),
        };
        let mut xmm = FlatMemory::register_fill(case.seed, case.xmm_size);
        let mut memory = FlatMemory::fill(case.seed);
        memory.managed = managed;
        let mut scratch = [0u8; 16];
        let outcome = execute_raw_sse(&operation, operand, &mut xmm, &mut scratch, &mut memory);
        (outcome, xmm, memory.data, scratch)
    }

    #[test]
    fn execute_matches_oracle_managed_and_unmanaged() {
        for (index, case) in EXECUTE_CASES.iter().enumerate() {
            for managed in [true, false] {
                let (outcome, xmm, mem, scratch) = run_case(case, managed);
                match case.outcome {
                    0 => assert_eq!(
                        outcome,
                        Ok(SseOutcome::Executed),
                        "case {index} managed={managed}"
                    ),
                    1 => assert_eq!(
                        outcome,
                        Ok(SseOutcome::Unsupported("Invalid XMM register index".to_string())),
                        "case {index} managed={managed}"
                    ),
                    2 => assert_eq!(
                        outcome,
                        Ok(SseOutcome::Exception {
                            vector: 13,
                            detail: "Unaligned 16-byte SIMD operand"
                        }),
                        "case {index} managed={managed}"
                    ),
                    3 => assert!(
                        matches!(outcome, Err(X87Error::MemoryFault(_))),
                        "case {index} managed={managed}"
                    ),
                    _ => unreachable!(),
                }
                assert_eq!(
                    xmm,
                    case.final_xmm.to_vec(),
                    "case {index} xmm managed={managed}"
                );
                assert_eq!(
                    mem,
                    case.final_mem.to_vec(),
                    "case {index} mem managed={managed}"
                );
                assert_eq!(
                    &scratch, case.final_scratch,
                    "case {index} scratch managed={managed}"
                );
            }
        }
    }

    #[test]
    fn move_scalar_load_zero_fills_upper_lanes() {
        let mut xmm = vec![0xAAu8; 128];
        let mut memory = FlatMemory::fill(1);
        let mut scratch = [0u8; 16];
        let operation = prepare_raw_sse(0x10, SsePrefix::Rep, 0).unwrap();
        let outcome = execute_raw_sse(
            &operation,
            SseOperand::Memory(0),
            &mut xmm,
            &mut scratch,
            &mut memory,
        )
        .unwrap();
        assert_eq!(outcome, SseOutcome::Executed);
        let expected = FlatMemory::expected_mem(1);
        assert_eq!(xmm[0..4], expected[0..4]);
        assert!(xmm[4..16].iter().all(|&b| b == 0));
        assert!(xmm[16..128].iter().all(|&b| b == 0xAA));
    }
}
