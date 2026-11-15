// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM region qualification.
//! Port of `src/compat/qvm/regions.ts` (`qualifyQvmRegion`,
//! `qualifyQvmRegionEvaluation`): checking scalar live-ins of a
//! standalone source frame and forward original regions with no
//! escaping edge or live operand at either boundary.

use std::collections::{HashMap, HashSet};

/// Compiler opcode numbers (`QvmOpcode` in `image.ts`).
pub mod opcode {
    pub const UNDEF: u8 = 0;
    pub const IGNORE: u8 = 1;
    pub const BREAK: u8 = 2;
    pub const ENTER: u8 = 3;
    pub const LEAVE: u8 = 4;
    pub const CALL: u8 = 5;
    pub const PUSH: u8 = 6;
    pub const POP: u8 = 7;
    pub const CONST: u8 = 8;
    pub const LOCAL: u8 = 9;
    pub const JUMP: u8 = 10;
    pub const EQ: u8 = 11;
    pub const GEF: u8 = 27;
    pub const LOAD1: u8 = 28;
    pub const LOAD4: u8 = 30;
    pub const STORE1: u8 = 31;
    pub const STORE4: u8 = 33;
    pub const ARG: u8 = 34;
    pub const BLOCK_COPY: u8 = 35;
    pub const SEX8: u8 = 36;
    pub const NEGI: u8 = 38;
    pub const ADD: u8 = 39;
    pub const SUB: u8 = 40;
    pub const RSHU: u8 = 52;
    pub const BCOM: u8 = 48;
    pub const NEGF: u8 = 53;
    pub const ADDF: u8 = 54;
    pub const MULF: u8 = 57;
    pub const CVIF: u8 = 58;
    pub const CVFI: u8 = 59;
}

/// One decoded instruction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QvmInstruction {
    pub opcode: u8,
    pub operand: i32,
    pub operand_width: u8,
}

/// One evaluated region.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmRegionEvaluation {
    pub entry: usize,
    pub join: usize,
    pub inputs: Vec<usize>,
    pub result: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Operand {
    Local { offset: usize },
    LocalDerived,
    Constant { value: i32 },
    Unknown,
}

const UNKNOWN: Operand = Operand::Unknown;

fn is_local(value: Operand) -> bool {
    matches!(value, Operand::Local { .. } | Operand::LocalDerived)
}

fn kind_of(value: Option<Operand>) -> Operand {
    value.unwrap_or(UNKNOWN)
}

/// Frame size of the owner function, or an error when the region
/// is not a forward original region of that function.
pub fn qualify_qvm_region(instructions: &[QvmInstruction], owner: usize, entry: usize, join: usize) -> Result<usize, String> {
    let first = instructions
        .get(owner)
        .filter(|instruction| instruction.opcode == opcode::ENTER)
        .ok_or("QVM region owner is not a function".to_string())?;
    let mut end = owner + 1;
    while end < instructions.len()
        && instructions[end].opcode != opcode::ENTER
    {
        end += 1;
    }
    if entry <= owner || join <= entry || join >= end {
        return Err("QVM region is outside its owning function".to_string());
    }
    let mut depth: HashMap<usize, usize> = HashMap::new();
    let mut pending: Vec<(usize, usize)> = vec![(entry, 0)];
    let mut joined = false;
    let mut edge = |pending: &mut Vec<(usize, usize)>, from: usize, target: usize, count: usize| -> Result<(), String> {
        if target <= from || target > join {
            return Err("QVM region has an escaping or backward edge".to_string());
        }
        pending.push((target, count));
        Ok(())
    };
    while let Some((next_pc, next_depth)) = pending.pop() {
        if let Some(known) = depth.get(&next_pc) {
            if *known != next_depth {
                return Err("QVM region paths disagree on operand depth".to_string());
            }
            continue;
        }
        depth.insert(next_pc, next_depth);
        if next_pc == join {
            if next_depth != 0 {
                return Err("QVM region join retains live operands".to_string());
            }
            joined = true;
            continue;
        }
        let instruction = instructions
            .get(next_pc)
            .ok_or("QVM region has no original instruction".to_string())?;
        let (required, change): (usize, i64) = match instruction.opcode {
            opcode::CONST | opcode::LOCAL | opcode::PUSH => (0, 1),
            opcode::POP | opcode::ARG | opcode::JUMP => (1, -1),
            opcode::STORE1 | 32 /* STORE2 */ | opcode::STORE4 | opcode::BLOCK_COPY => (2, -2),
            code if (opcode::EQ..=opcode::GEF).contains(&code) => (2, -2),
            code if (opcode::ADD..=opcode::RSHU).contains(&code) => {
                if code == opcode::BCOM { (1, 0) } else { (2, -1) }
            }
            code if (opcode::ADDF..=opcode::MULF).contains(&code) => (2, -1),
            code if code == opcode::CALL
                || (opcode::LOAD1..=opcode::LOAD4).contains(&code)
                || (opcode::SEX8..=opcode::NEGI).contains(&code)
                || code == opcode::NEGF
                || code == opcode::CVIF
                || code == opcode::CVFI =>
            {
                (1, 0)
            }
            opcode::IGNORE | opcode::BREAK => (0, 0),
            _ => return Err("QVM region contains a frame or unsupported instruction".to_string()),
        };
        if next_depth < required {
            return Err("QVM region requires operands from outside its boundary".to_string());
        }
        let result = next_depth as i64 + change;
        if result < 0 {
            return Err("QVM region requires operands from outside its boundary".to_string());
        }
        let result = result as usize;
        if instruction.opcode == opcode::JUMP {
            let target = instructions
                .get(next_pc.wrapping_sub(1))
                .filter(|instruction| instruction.opcode == opcode::CONST)
                .ok_or("QVM region has an indirect jump".to_string())?;
            edge(&mut pending, next_pc, target.operand as usize, result)?;
        } else {
            edge(&mut pending, next_pc, next_pc + 1, result)?;
            if (opcode::EQ..=opcode::GEF).contains(&instruction.opcode)
                && instruction.operand_width == 4
            {
                edge(&mut pending, next_pc, instruction.operand as usize, result)?;
            }
        }
    }
    if !joined {
        return Err("QVM region does not reach its original join".to_string());
    }
    for pc in (owner + 1)..end {
        if pc >= entry && pc < join {
            continue;
        }
        let instruction = instructions.get(pc);
        let destination: Option<usize> = match instruction {
            Some(instruction) if (opcode::EQ..=opcode::GEF).contains(&instruction.opcode)
                && instruction.operand_width == 4 =>
            {
                Some(instruction.operand as usize)
            }
            Some(instruction) if instruction.opcode == opcode::JUMP => instructions
                .get(pc.wrapping_sub(1))
                .filter(|previous| previous.opcode == opcode::CONST)
                .map(|previous| previous.operand as usize),
            _ => None,
        };
        if let Some(destination) = destination {
            if destination > entry && destination < join {
                return Err("QVM region has an incoming interior edge".to_string());
            }
        }
    }
    Ok(first.operand as usize)
}

/// Checks scalar live-ins of a standalone source frame;
/// arguments retain their original caller ABI.
#[allow(clippy::too_many_arguments)]
pub fn qualify_qvm_region_evaluation(
    instructions: &[QvmInstruction],
    owner: usize,
    region: &QvmRegionEvaluation,
    read_only: bool,
) -> Result<usize, String> {
    let frame = qualify_qvm_region(instructions, owner, region.entry, region.join)?;
    let valid = |offset: usize| offset >= 8 && offset % 4 == 0 && offset + 4 <= frame;
    let mut seen = HashSet::new();
    let duplicated = region.inputs.iter().any(|offset| !seen.insert(*offset));
    if region.inputs.iter().any(|offset| !valid(*offset))
        || duplicated
        || region.result.is_some_and(|result| !valid(result))
    {
        return Err("QVM region live-in or result is outside its source frame".to_string());
    }
    let mut pending: HashMap<usize, PathSnapshot> = HashMap::new();
    pending.insert(
        region.entry,
        PathSnapshot {
            stack: Vec::new(),
            initialized: region.inputs.iter().copied().collect(),
        },
    );
    while !pending.is_empty() {
        let pc = *pending.keys().min().unwrap();
        let path = pending.remove(&pc).unwrap();
        if pc == region.join {
            if region
                .result
                .is_some_and(|result| !path.initialized.contains(&result))
            {
                return Err(
                    "QVM region result is not initialized on every source path".to_string(),
                );
            }
            continue;
        }
        let instruction = instructions[pc];
        let mut stack = path.stack.clone();
        let mut initialized = path.initialized.clone();
        let code = instruction.opcode;
        if read_only
            && matches!(
                code,
                opcode::CALL | opcode::ARG | opcode::BLOCK_COPY | opcode::BREAK
            )
        {
            return Err(
                "Read-only QVM region cannot call, publish arguments, copy memory or break"
                    .to_string(),
            );
        }
        let pop = |stack: &mut Vec<Operand>| -> Result<Operand, String> {
            stack.pop().ok_or("Invalid QVM region operand proof".to_string())
        };
        let mut jump_to: Option<usize> = None;
        match code {
            opcode::LOCAL => {
                let offset = instruction.operand as usize;
                if offset < 8 || offset % 4 != 0 || offset + 4 > frame + 48 {
                    return Err(
                        "QVM region local address exceeds its source frame and arguments"
                            .to_string(),
                    );
                }
                stack.push(Operand::Local { offset });
            }
            opcode::CONST => stack.push(Operand::Constant {
                value: instruction.operand,
            }),
            opcode::PUSH => stack.push(UNKNOWN),
            opcode::POP | opcode::ARG => {
                pop(&mut stack)?;
                if code == opcode::ARG {
                    initialized.insert(instruction.operand as usize);
                }
            }
            code if (opcode::LOAD1..=opcode::LOAD4).contains(&code) => {
                let address = pop(&mut stack)?;
                if address == Operand::LocalDerived {
                    return Err(
                        "QVM region reads an unresolved source local address".to_string(),
                    );
                }
                if let Operand::Local { offset } = address {
                    if offset < frame && !initialized.contains(&offset) {
                        return Err(format!(
                            "QVM region reads undeclared source local {offset}"
                        ));
                    }
                }
                stack.push(UNKNOWN);
            }
            code if (opcode::STORE1..=opcode::STORE4).contains(&code) => {
                if is_local(pop(&mut stack)?) {
                    return Err("QVM region stores an escaping source local pointer".to_string());
                }
                let address = pop(&mut stack)?;
                if read_only
                    && !matches!(
                        address,
                        Operand::Local { offset } if offset >= 8 && offset + 4 <= frame
                    )
                {
                    return Err(
                        "Read-only QVM region cannot write outside its own local frame"
                            .to_string(),
                    );
                }
                if let Operand::Local { offset } = address {
                    if code == opcode::STORE4 {
                        initialized.insert(offset);
                    }
                }
            }
            opcode::BLOCK_COPY => {
                let source = pop(&mut stack)?;
                if source == Operand::LocalDerived {
                    return Err(
                        "QVM region copies an unresolved source local address".to_string(),
                    );
                }
                if let Operand::Local { offset } = source {
                    let mut at = 0;
                    while at + 4 <= instruction.operand as usize {
                        if !initialized.contains(&(offset + at)) {
                            return Err(
                                "QVM region copies an undeclared source local".to_string(),
                            );
                        }
                        at += 4;
                    }
                }
                let address = pop(&mut stack)?;
                if let Operand::Local { offset } = address {
                    let mut at = 0;
                    while at + 4 <= instruction.operand as usize {
                        initialized.insert(offset + at);
                        at += 4;
                    }
                }
            }
            opcode::JUMP => {
                let destination = pop(&mut stack)?;
                if !matches!(destination, Operand::Constant { .. }) {
                    return Err("QVM region jump lost its source target".to_string());
                }
                jump_to = Some(
                    if let Operand::Constant { value } = destination {
                        value as usize
                    } else {
                        unreachable!()
                    },
                );
            }
            code if (opcode::EQ..=opcode::GEF).contains(&code) && instruction.operand_width == 4 => {
                pop(&mut stack)?;
                pop(&mut stack)?;
                jump_to = Some(instruction.operand as usize);
            }
            opcode::CALL => {
                pop(&mut stack)?;
                stack.push(UNKNOWN);
            }
            code if (opcode::ADD..=opcode::RSHU).contains(&code)
                || (opcode::ADDF..=opcode::MULF).contains(&code) =>
            {
                let right = pop(&mut stack)?;
                let left = pop(&mut stack)?;
                let value = if (code == opcode::ADD || code == opcode::SUB)
                    && matches!(left, Operand::Local { .. })
                    && matches!(right, Operand::Constant { .. })
                {
                    let (offset, delta) = if let (Operand::Local { offset }, Operand::Constant { value }) =
                        (left, right)
                    {
                        (offset, if code == opcode::ADD { value } else { -value })
                    } else {
                        unreachable!()
                    };
                    Operand::Local {
                        offset: (offset as i64 + delta as i64) as usize,
                    }
                } else {
                    UNKNOWN
                };
                stack.push(value);
            }
            opcode::IGNORE | opcode::BREAK => {}
            _ => {
                let value = pop(&mut stack)?;
                stack.push(if is_local(value) {
                    Operand::LocalDerived
                } else {
                    UNKNOWN
                });
            }
        }
        if let Some(target) = jump_to {
            add_path(&mut pending, target, stack, initialized, jump_to.is_some());
            continue;
        }
        pending.insert(pc + 1, PathSnapshot { stack, initialized });
    }
    Ok(frame)
}

#[derive(Clone)]
struct PathSnapshot {
    stack: Vec<Operand>,
    initialized: HashSet<usize>,
}

fn add_path(
    pending: &mut HashMap<usize, PathSnapshot>,
    pc: usize,
    stack: Vec<Operand>,
    initialized: HashSet<usize>,
    _branch: bool,
) {
    if let Some(previous) = pending.get(&pc) {
        let stack = stack
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let before = kind_of(previous.stack.get(index).copied());
                match (*value, before) {
                    (
                        Operand::Local { offset: a },
                        Operand::Local { offset: b },
                    ) if a == b => *value,
                    (Operand::Constant { value: a }, Operand::Constant { value: b }) if a == b => {
                        *value
                    }
                    _ => {
                        if is_local(*value) || is_local(before) {
                            Operand::LocalDerived
                        } else {
                            UNKNOWN
                        }
                    }
                }
            })
            .collect();
        let initialized = initialized
            .intersection(&previous.initialized)
            .copied()
            .collect();
        pending.insert(pc, PathSnapshot { stack, initialized });
    } else {
        pending.insert(pc, PathSnapshot { stack, initialized });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enter(frame: i32) -> QvmInstruction {
        QvmInstruction { opcode: opcode::ENTER, operand: frame, operand_width: 4 }
    }

    fn inst(opcode: u8, operand: i32) -> QvmInstruction {
        QvmInstruction { opcode, operand, operand_width: 0 }
    }

    #[test]
    fn qualifies_forward_region() {
        let program = vec![
            enter(32),
            inst(opcode::CONST, 8),
            inst(opcode::LOCAL, 8),
            inst(opcode::ADD, 0),
            inst(opcode::POP, 0),
            inst(opcode::IGNORE, 0),
        ];
        assert_eq!(qualify_qvm_region(&program, 0, 1, 5).unwrap(), 32);
    }

    #[test]
    fn rejects_backward_edge() {
        let program = vec![
            enter(32),
            inst(opcode::CONST, 2),
            inst(opcode::JUMP, 0),
            inst(opcode::POP, 0),
        ];
        assert!(qualify_qvm_region(&program, 0, 1, 3).is_err());
    }

    #[test]
    fn evaluation_requires_initialized_inputs() {
        let program = vec![
            enter(32),
            inst(opcode::LOCAL, 8),
            inst(opcode::CONST, 0),
            inst(opcode::STORE4, 0),
            inst(opcode::POP, 0),
        ];
        let region = QvmRegionEvaluation { entry: 1, join: 4, inputs: vec![8], result: None };
        assert_eq!(
            qualify_qvm_region_evaluation(&program, 0, &region, false).unwrap(),
            32
        );
    }
}
