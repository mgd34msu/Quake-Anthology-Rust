// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest call planning.
//! Port of `buildCallPlan` (without the retained-plan cache) from
//! `src/guest/abi/classify.ts`. Registers and ABI kinds are modeled
//! locally; the shared contract types do not cover them yet.

use quake_contracts::execution::{GuestStorage, GuestValueLayout};

use crate::abi_values::{
    classify_system_v_aggregate, value_alignment, value_bytes, validate_value_layout,
    AggregateClass, EightbyteClass,
};

/// Guest register (`GuestRegister`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestRegister {
    Rax,
    Rcx,
    Rdx,
    Rbx,
    Rsp,
    Rbp,
    Rsi,
    Rdi,
    R8,
    R9,
    R10,
    R11,
    R12,
    R13,
    R14,
    R15,
}

/// Native ABI (`NativeCallAbi`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallAbiKind {
    WindowsI386 { call: I386Call },
    WindowsX8664,
    LinuxI386,
    LinuxX8664,
}

/// Win32 call convention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum I386Call {
    Cdecl,
    Stdcall,
    Thiscall,
    Fastcall,
}

impl CallAbiKind {
    pub fn pointer_bytes(self) -> i64 {
        match self {
            CallAbiKind::WindowsI386 { .. } | CallAbiKind::LinuxI386 => 4,
            CallAbiKind::WindowsX8664 | CallAbiKind::LinuxX8664 => 8,
        }
    }
}

/// Guest call signature.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestCallSignature {
    pub abi: CallAbiKind,
    pub parameters: Vec<GuestValueLayout>,
    pub result: Option<GuestValueLayout>,
    pub variadic: bool,
}

/// Argument location.
#[derive(Clone, Debug, PartialEq)]
pub enum AbiLocation {
    Integer {
        register: GuestRegister,
        offset: i64,
        bytes: i64,
    },
    Sse {
        register: u32,
        offset: i64,
        bytes: i64,
    },
    Stack {
        stack_offset: i64,
        offset: i64,
        bytes: i64,
    },
}

/// Planned argument.
#[derive(Clone, Debug, PartialEq)]
pub struct AbiArgument {
    pub layout: GuestValueLayout,
    pub indirect: bool,
    pub locations: Vec<AbiLocation>,
}

/// Planned result.
#[derive(Clone, Debug, PartialEq)]
pub enum AbiResult {
    Void,
    X87 { storage: GuestStorage },
    Registers {
        layout: GuestValueLayout,
        locations: Vec<AbiLocation>,
    },
    Memory {
        layout: GuestValueLayout,
        pointer: Box<AbiArgument>,
    },
}

/// Full call plan (`AbiCallPlan`).
#[derive(Clone, Debug, PartialEq)]
pub struct AbiCallPlan {
    pub arguments: Vec<AbiArgument>,
    pub result: AbiResult,
    pub stack_bytes: i64,
    pub stack_alignment: i64,
    pub callee_pop_bytes: i64,
    pub vector_registers: u32,
}

fn hidden_result(signature: &GuestCallSignature) -> bool {
    let Some(result) = &signature.result else {
        return false;
    };
    if matches!(result, GuestValueLayout::Scalar { .. }) {
        return false;
    }
    match signature.abi {
        CallAbiKind::WindowsI386 {
            call: I386Call::Thiscall,
        } => true,
        CallAbiKind::LinuxI386 => true,
        CallAbiKind::LinuxX8664 => matches!(
            classify_system_v_aggregate(result),
            Ok(AggregateClass::Memory)
        ),
        _ => ![1, 2, 4, 8].contains(&value_bytes(result, signature.abi.pointer_bytes())),
    }
}

/// `buildCallPlan`.
pub fn build_call_plan(
    signature: &GuestCallSignature,
    layouts: &[GuestValueLayout],
) -> Result<AbiCallPlan, String> {
    let word = signature.abi.pointer_bytes();
    let hidden = hidden_result(signature);
    if (!signature.variadic && layouts.len() != signature.parameters.len())
        || layouts.len() < signature.parameters.len()
    {
        return Err("Call argument count differs from signature".to_string());
    }
    for layout in layouts {
        validate_value_layout(layout, word)?;
    }
    if let Some(result) = &signature.result {
        validate_value_layout(result, word)?;
    }
    let microsoft64 = signature.abi == CallAbiKind::WindowsX8664;
    let system64 = signature.abi == CallAbiKind::LinuxX8664;
    let integer_registers: &[GuestRegister] = if microsoft64 {
        &[GuestRegister::Rcx, GuestRegister::Rdx, GuestRegister::R8, GuestRegister::R9]
    } else if system64 {
        &[
            GuestRegister::Rdi,
            GuestRegister::Rsi,
            GuestRegister::Rdx,
            GuestRegister::Rcx,
            GuestRegister::R8,
            GuestRegister::R9,
        ]
    } else {
        &[]
    };
    let mut stack_bytes = word + if microsoft64 { 32 } else { 0 };
    let mut integer_count = 0usize;
    let mut vector_count = 0u32;
    let mut ordinal = 0usize;
    let mut stack_alignment = if word == 8 || signature.abi == CallAbiKind::LinuxI386 {
        16
    } else {
        4
    };
    let pointer_layout = GuestValueLayout::Scalar {
        storage: GuestStorage::Pointer,
    };
    struct Planner<'a> {
        abi: CallAbiKind,
        word: i64,
        microsoft64: bool,
        system64: bool,
        integer_registers: &'a [GuestRegister],
        variadic: bool,
        stack_bytes: i64,
        integer_count: usize,
        vector_count: u32,
        ordinal: usize,
        stack_alignment: i64,
    }
    impl Planner<'_> {
        fn stack(&mut self, layout: GuestValueLayout, indirect: bool) -> AbiArgument {
            let size = if indirect {
                self.word
            } else {
                crate::abi_values::argument_bytes(&layout, self.word)
            };
            let alignment = if matches!(self.abi, CallAbiKind::WindowsI386 { .. }) {
                4
            } else if indirect {
                    self.word
                } else {
                    self.word.max(crate::abi_values::value_alignment(&layout, self.word))
                };
            self.stack_alignment = self.stack_alignment.max(alignment);
            self.stack_bytes = crate::abi_values::align_up(self.stack_bytes - self.word, alignment)
                + self.word;
            let location = AbiLocation::Stack {
                stack_offset: self.stack_bytes,
                offset: 0,
                bytes: size,
            };
            self.stack_bytes += crate::abi_values::align_up(size, self.word);
            AbiArgument {
                layout,
                indirect,
                locations: vec![location],
            }
        }

        fn assign(
            &mut self,
            layout: GuestValueLayout,
            is_hidden: bool,
            parameter_index: usize,
        ) -> Result<AbiArgument, String> {
            let size = crate::abi_values::argument_bytes(&layout, self.word);
            let floating = matches!(
                &layout,
                GuestValueLayout::Scalar {
                    storage: GuestStorage::Float32 | GuestStorage::Float64
                }
            );
            if self.microsoft64 {
                let position = self.ordinal;
                self.ordinal += 1;
                let indirect = matches!(layout, GuestValueLayout::Aggregate { .. })
                    && ![1, 2, 4, 8].contains(&size);
                let Some(register) = self.integer_registers.get(position) else {
                    return Ok(self.stack(layout, indirect));
                };
                let mut locations = vec![if floating {
                    AbiLocation::Sse {
                        register: position as u32,
                        offset: 0,
                        bytes: size,
                    }
                } else {
                    AbiLocation::Integer {
                        register: *register,
                        offset: 0,
                        bytes: if indirect { self.word } else { size },
                    }
                }];
                if floating && self.variadic {
                    locations.push(AbiLocation::Integer {
                        register: *register,
                        offset: 0,
                        bytes: size,
                    });
                }
                if floating {
                    self.vector_count = self.vector_count.max(position as u32 + 1);
                }
                return Ok(AbiArgument {
                    layout,
                    indirect,
                    locations,
                });
            }
            if self.system64 {
                let classes =
                    classify_system_v_aggregate(&layout).unwrap_or(AggregateClass::Memory);
                let AggregateClass::Classes(classes) = classes else {
                    return Ok(self.stack(layout, false));
                };
                let needed_integers = classes
                    .iter()
                    .filter(|kind| **kind == EightbyteClass::Integer)
                    .count();
                let needed_vectors = classes
                    .iter()
                    .filter(|kind| **kind == EightbyteClass::Sse)
                    .count();
                if self.integer_count + needed_integers > self.integer_registers.len()
                    || self.vector_count as usize + needed_vectors > 8
                {
                    return Ok(self.stack(layout, false));
                }
                let mut locations = Vec::new();
                for (index, kind) in classes.iter().enumerate() {
                    let offset = (index * 8) as i64;
                    let bytes = (size - offset).min(8);
                    match kind {
                        EightbyteClass::Integer => {
                            let register = self.integer_registers[self.integer_count];
                            self.integer_count += 1;
                            locations.push(AbiLocation::Integer {
                                register,
                                offset,
                                bytes,
                            });
                        }
                        EightbyteClass::Sse => {
                            locations.push(AbiLocation::Sse {
                                register: self.vector_count,
                                offset,
                                bytes,
                            });
                            self.vector_count += 1;
                        }
                        EightbyteClass::None => {}
                    }
                }
                return Ok(AbiArgument {
                    layout,
                    indirect: false,
                    locations,
                });
            }
            if let CallAbiKind::WindowsI386 { call } = self.abi {
                if !self.variadic {
                    if call == I386Call::Thiscall && parameter_index == 0 && !is_hidden {
                        if !matches!(
                            &layout,
                            GuestValueLayout::Scalar {
                                storage: GuestStorage::Pointer
                            }
                        ) {
                            return Err(
                                "thiscall's first explicit argument must be the this pointer"
                                    .to_string(),
                            );
                        }
                        return Ok(AbiArgument {
                            layout,
                            indirect: false,
                            locations: vec![AbiLocation::Integer {
                                register: GuestRegister::Rcx,
                                offset: 0,
                                bytes: 4,
                            }],
                        });
                    }
                    if call == I386Call::Fastcall
                        && matches!(layout, GuestValueLayout::Scalar { .. })
                        && !floating
                        && size <= 4
                        && self.integer_count < 2
                    {
                        let register = if self.integer_count == 0 {
                            GuestRegister::Rcx
                        } else {
                            GuestRegister::Rdx
                        };
                        self.integer_count += 1;
                        return Ok(AbiArgument {
                            layout,
                            indirect: false,
                            locations: vec![AbiLocation::Integer {
                                register,
                                offset: 0,
                                bytes: size,
                            }],
                        });
                    }
                }
            }
            Ok(self.stack(layout, false))
        }
    }
    let mut planner = Planner {
        abi: signature.abi,
        word,
        microsoft64,
        system64,
        integer_registers,
        variadic: signature.variadic,
        stack_bytes,
        integer_count,
        vector_count,
        ordinal,
        stack_alignment,
    };
    let this_before_hidden = hidden
        && matches!(
            signature.abi,
            CallAbiKind::WindowsI386 {
                call: I386Call::Thiscall
            }
        )
        && signature.variadic;
    let first_layout = layouts.first().cloned();
    if this_before_hidden
        && !matches!(
            first_layout,
            Some(GuestValueLayout::Scalar {
                storage: GuestStorage::Pointer
            })
        )
    {
        return Err("Variadic thiscall requires an explicit this pointer".to_string());
    }
    let first_argument = if this_before_hidden {
        first_layout
            .clone()
            .map(|layout| planner.assign(layout, false, 0))
            .transpose()?
    } else {
        None
    };
    let hidden_pointer = if hidden {
        // The TS hidden pointer is assigned with parameter index -1; only
        // index 0 is special, so an out-of-range index is equivalent.
        Some(planner.assign(pointer_layout, true, usize::MAX)?)
    } else {
        None
    };
    let mut arguments = Vec::with_capacity(layouts.len());
    for (index, layout) in layouts.iter().enumerate() {
        arguments.push(if index == 0 {
            first_argument
                .clone()
                .map(Ok)
                .unwrap_or_else(|| planner.assign(layout.clone(), false, index))?
        } else {
            planner.assign(layout.clone(), false, index)?
        });
    }
    let result = match &signature.result {
        None => AbiResult::Void,
        Some(layout) if hidden_pointer.is_some() => AbiResult::Memory {
            layout: layout.clone(),
            pointer: Box::new(hidden_pointer.unwrap()),
        },
        Some(
            GuestValueLayout::Scalar {
                storage: GuestStorage::Float32,
            },
        )
        | Some(
            GuestValueLayout::Scalar {
                storage: GuestStorage::Float64,
            },
        ) if word == 4 => AbiResult::X87 {
            storage: match &signature.result {
                Some(GuestValueLayout::Scalar { storage }) => *storage,
                _ => unreachable!(),
            },
        },
        Some(layout) => {
            let size = value_bytes(layout, word);
            let mut locations: Vec<AbiLocation> = Vec::new();
            if system64 {
                let AggregateClass::Classes(classes) =
                    classify_system_v_aggregate(layout).unwrap_or(AggregateClass::Memory)
                else {
                    return Err("Memory result lacks hidden pointer".to_string());
                };
                let mut integer_return = 0;
                let mut vector_return = 0u32;
                for (index, kind) in classes.iter().enumerate() {
                    let offset = (index * 8) as i64;
                    let bytes = (size - offset).min(8);
                    match kind {
                        EightbyteClass::Integer => {
                            let register = if integer_return == 0 {
                                GuestRegister::Rax
                            } else {
                                GuestRegister::Rdx
                            };
                            integer_return += 1;
                            locations.push(AbiLocation::Integer {
                                register,
                                offset,
                                bytes,
                            });
                        }
                        EightbyteClass::Sse => {
                            locations.push(AbiLocation::Sse {
                                register: vector_return,
                                offset,
                                bytes,
                            });
                            vector_return += 1;
                        }
                        EightbyteClass::None => {}
                    }
                }
            } else if microsoft64
                && matches!(
                    layout,
                    GuestValueLayout::Scalar {
                        storage: GuestStorage::Float32 | GuestStorage::Float64
                    }
                )
            {
                locations.push(AbiLocation::Sse {
                    register: 0,
                    offset: 0,
                    bytes: size,
                });
            } else {
                locations.push(AbiLocation::Integer {
                    register: GuestRegister::Rax,
                    offset: 0,
                    bytes: word.min(size),
                });
                if size > word {
                    locations.push(AbiLocation::Integer {
                        register: GuestRegister::Rdx,
                        offset: word,
                        bytes: size - word,
                    });
                }
            }
            AbiResult::Registers {
                layout: layout.clone(),
                locations,
            }
        }
    };
    let callee_pop_bytes = match signature.abi {
        CallAbiKind::LinuxI386 if hidden => 4,
        CallAbiKind::WindowsI386 { call } => {
            if !signature.variadic && call != I386Call::Cdecl {
                planner.stack_bytes - word
            } else {
                0
            }
        }
        _ => 0,
    };
    Ok(AbiCallPlan {
        arguments,
        result,
        stack_bytes: planner.stack_bytes,
        stack_alignment: planner.stack_alignment,
        callee_pop_bytes,
        vector_registers: planner.vector_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scalar(storage: GuestStorage) -> GuestValueLayout {
        GuestValueLayout::Scalar { storage }
    }

    #[test]
    fn plans_variadic_and_registers() {
        let signature = GuestCallSignature {
            abi: CallAbiKind::LinuxX8664,
            parameters: vec![scalar(GuestStorage::Int32)],
            result: None,
            variadic: false,
        };
        let plan = build_call_plan(&signature, &[scalar(GuestStorage::Int32)]).unwrap();
        assert_eq!(plan.arguments.len(), 1);
        assert!(matches!(
            plan.arguments[0].locations[0],
            AbiLocation::Integer {
                register: GuestRegister::Rdi,
                ..
            }
        ));
        assert_eq!(plan.result, AbiResult::Void);
        assert!(build_call_plan(&signature, &[]).is_err());
    }

    #[test]
    fn plans_windows64_positional_registers() {
        let signature = GuestCallSignature {
            abi: CallAbiKind::WindowsX8664,
            parameters: vec![scalar(GuestStorage::Float64)],
            result: Some(scalar(GuestStorage::Int32)),
            variadic: false,
        };
        let plan = build_call_plan(&signature, &[scalar(GuestStorage::Float64)]).unwrap();
        assert!(matches!(plan.arguments[0].locations[0], AbiLocation::Sse { register: 0, .. }));
        assert_eq!(plan.vector_registers, 1);
        assert!(matches!(plan.result, AbiResult::Registers { .. }));
    }

    #[test]
    fn plans_fastcall_and_thiscall_registers() {
        use quake_contracts::execution::GuestFieldLayout;
        use quake_contracts::execution::GuestLayout;
        // `fastcall`: first two small scalars land in rcx/rdx, the rest
        // on the stack with a callee pop.
        let fast = GuestCallSignature {
            abi: CallAbiKind::WindowsI386 {
                call: I386Call::Fastcall,
            },
            parameters: vec![
                scalar(GuestStorage::Int32),
                scalar(GuestStorage::Int32),
                scalar(GuestStorage::Int32),
            ],
            result: None,
            variadic: false,
        };
        let plan = build_call_plan(&fast, &fast.parameters).unwrap();
        assert!(matches!(
            plan.arguments[0].locations[0],
            AbiLocation::Integer {
                register: GuestRegister::Rcx,
                ..
            }
        ));
        assert!(matches!(
            plan.arguments[1].locations[0],
            AbiLocation::Integer {
                register: GuestRegister::Rdx,
                ..
            }
        ));
        assert!(matches!(plan.arguments[2].locations[0], AbiLocation::Stack { .. }));
        assert!(plan.callee_pop_bytes > 0);
        // `thiscall`: the this pointer lands in rcx.
        let this = GuestCallSignature {
            abi: CallAbiKind::WindowsI386 {
                call: I386Call::Thiscall,
            },
            parameters: vec![scalar(GuestStorage::Pointer), scalar(GuestStorage::Int32)],
            result: None,
            variadic: false,
        };
        let plan = build_call_plan(&this, &this.parameters).unwrap();
        assert!(matches!(
            plan.arguments[0].locations[0],
            AbiLocation::Integer {
                register: GuestRegister::Rcx,
                bytes: 4,
                ..
            }
        ));
        // A non-pointer first explicit argument is rejected, matching the
        // TS `TypeError` for `thiscall`.
        let bad = GuestCallSignature {
            abi: CallAbiKind::WindowsI386 {
                call: I386Call::Thiscall,
            },
            parameters: vec![scalar(GuestStorage::Int32)],
            result: None,
            variadic: false,
        };
        let err = build_call_plan(&bad, &bad.parameters).err().unwrap();
        assert!(err.contains("this pointer"));
        // Variadic `thiscall` without an explicit this pointer is rejected.
        let bad_var = GuestCallSignature {
            abi: CallAbiKind::WindowsI386 {
                call: I386Call::Thiscall,
            },
            parameters: vec![],
            result: Some(GuestValueLayout::Aggregate {
                layout: GuestLayout {
                    id: "big".to_string(),
                    byte_length: 12,
                    alignment: 4,
                    pointer_bytes: 4,
                    fields: vec![GuestFieldLayout {
                        name: "a".to_string(),
                        byte_offset: 0,
                        count: 3,
                        storage: GuestStorage::Int32,
                    }],
                },
            }),
            variadic: true,
        };
        assert!(build_call_plan(&bad_var, &bad_var.parameters).is_err());
    }

    #[test]
    fn plans_x87_and_memory_results() {
        // 32-bit float results pass through x87.
        let signature = GuestCallSignature {
            abi: CallAbiKind::WindowsI386 {
                call: I386Call::Cdecl,
            },
            parameters: vec![],
            result: Some(scalar(GuestStorage::Float64)),
            variadic: false,
        };
        let plan = build_call_plan(&signature, &[]).unwrap();
        assert!(matches!(plan.result, AbiResult::X87 { .. }));
        // A large System V aggregate result uses the hidden memory pointer.
        use quake_contracts::execution::{GuestFieldLayout, GuestLayout};
        let big = GuestValueLayout::Aggregate {
            layout: GuestLayout {
                id: "big".to_string(),
                byte_length: 24,
                alignment: 8,
                pointer_bytes: 8,
                fields: vec![GuestFieldLayout {
                    name: "a".to_string(),
                    byte_offset: 0,
                    count: 3,
                    storage: GuestStorage::Int64,
                }],
            },
        };
        let signature = GuestCallSignature {
            abi: CallAbiKind::LinuxX8664,
            parameters: vec![],
            result: Some(big),
            variadic: false,
        };
        let plan = build_call_plan(&signature, &[]).unwrap();
        assert!(matches!(plan.result, AbiResult::Memory { .. }));
        // Argument counts must match the signature (TS `RangeError`).
        let narrow = GuestCallSignature {
            abi: CallAbiKind::LinuxI386,
            parameters: vec![scalar(GuestStorage::Int32)],
            result: None,
            variadic: true,
        };
        assert!(build_call_plan(&narrow, &[]).is_err());
        assert!(build_call_plan(&narrow, &[scalar(GuestStorage::Int32), scalar(GuestStorage::Int32)]).is_ok());
    }
}
