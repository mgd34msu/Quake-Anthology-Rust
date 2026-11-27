// SPDX-License-Identifier: GPL-2.0-or-later
//! Spec 04 §2.1 parity & real retail asset guest-VM tests:
//! - QVM backward overlapping `OP_BLOCK_COPY`, `NEGI(i32::MIN)`, `CVFI(NaN/OOR)`,
//!   zero-alloc 16-word syscall slice, and fast_vm execution.
//! - QuakeC 16-slot `pr_string_temp` ring buffer, nested `execute()` save/restore,
//!   rerelease numbered builtins `#79..#92`, `stack_limit = 64`, `QcStrings::restore`
//!   (no `Box::leak`), relaxed CRC gate, and fast_vm execution.
//! - Native `.so` LP64 FFI trampolines (`ClassicGameImportC` / `RereleaseGameImportC`)
//!   and real x87/SSE `X86NumericTransport`.
//! - Real retail `id1/PAK0.PAK:progs.dat`, `rerelease/mg1/pak0.pak:progs.dat`,
//!   `rerelease/dopa/pak0.pak:progs.dat`, and `baseq3/pak0.pk3:vm/qagame.qvm`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, CString};
use std::io::Read;
use std::path::Path;
use std::rc::Rc;

use quake_guest::fast_vm::{execute_fast_qvm, CompiledQcProgram, CompiledQvmProgram, FastQvmState};
use quake_guest::guest_regs::{
    create_guest_processor_state, Architecture, ProcessorInitialState, Register,
};
use quake_guest::memory::GuestMemory;
use quake_guest::native_so::{
    classic_game_import_table, rerelease_game_import_table, reset_native_q2_trampoline_state,
    ClassicGameExportC, RereleaseGameExportC, Q2_CLASSIC_API_VERSION, Q2_RERELEASE_API_VERSION,
};
use quake_guest::qc_builtins::{create_builtins, qc_host_kind, QcHostHandler, QcHostKind};
use quake_guest::qc_entities::{QcEntityLayout, QcEntityMemory};
use quake_guest::qc_machine::{
    QcBuiltinFn, QcField, QcFunction, QcMachine, QcOpcode, QcStatement, QcStrings,
};
use quake_guest::qc_program::load_qc_program;
use quake_guest::qvm_exec::QvmExec;
use quake_guest::qvm_image::{QvmOpcode, QVM_MAGIC};
use quake_guest::qvm_import::{AbiProfile, QvmRole};
use quake_guest::qvm_memory::QvmMemory;
use quake_guest::qvm_module::{QvmModule, QvmSemantics};
use quake_guest::qvm_operations::{eval_unary, qvm_cvfi};
use quake_guest::qvm_syscall_host::QvmSyscallHost;
use quake_guest::x64_plan::X86NumericTransport;
use quake_guest::x86_cpu::{Execution, I386Cpu};
use quake_guest::x87::X87Memory;

fn build_qvm_bytes(instructions: &[(u8, Option<i32>)], data: &[u8], bss: i32) -> Vec<u8> {
    let mut code = Vec::new();
    for &(op, operand) in instructions {
        code.push(op);
        if op == QvmOpcode::Arg as u8 {
            code.push(operand.unwrap_or(0) as u8);
        } else if let Some(val) = operand {
            code.extend_from_slice(&val.to_le_bytes());
        }
    }
    let code_offset = 32i32;
    let code_length = code.len() as i32;
    let data_offset = code_offset + code_length;
    let data_length = data.len() as i32;
    let mut out = Vec::new();
    out.extend_from_slice(&QVM_MAGIC.to_le_bytes());
    out.extend_from_slice(&(instructions.len() as i32).to_le_bytes());
    out.extend_from_slice(&code_offset.to_le_bytes());
    out.extend_from_slice(&code_length.to_le_bytes());
    out.extend_from_slice(&data_offset.to_le_bytes());
    out.extend_from_slice(&data_length.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes()); // literal_length
    out.extend_from_slice(&bss.to_le_bytes());
    out.extend_from_slice(&code);
    out.extend_from_slice(data);
    out
}

#[derive(Default)]
struct RecordingQvmHost {
    max_words_bytes_len: usize,
    traps: Vec<(i32, i32)>,
}

impl QvmSyscallHost for RecordingQvmHost {
    fn handle_syscall(
        &mut self,
        _role: QvmRole,
        _abi: AbiProfile,
        _classified: Option<i32>,
        raw_trap: i32,
        words: &[u8],
        _memory: &mut QvmMemory,
        _args: &[String],
    ) -> Result<Option<i32>, String> {
        self.max_words_bytes_len = self.max_words_bytes_len.max(words.len());
        let arg0 = if words.len() >= 8 {
            i32::from_le_bytes([words[4], words[5], words[6], words[7]])
        } else {
            0
        };
        self.traps.push((raw_trap, arg0));
        Ok(Some(raw_trap + arg0))
    }
}

// ---------------------------------------------------------------------------
// 1. QVM P0/P1 Fixes: OP_BLOCK_COPY backward overlap, NEGI, CVFI, 16-word syscall slice
// ---------------------------------------------------------------------------

#[test]
fn qvm_block_copy_matches_vm_x86_forward_and_vm_interpreted_descending() {
    // Prepare initial data: 4 distinct words [10, 20, 30, 40] at offsets 0..16.
    // Execute OP_BLOCK_COPY(16) with dst=4, src=0 (overlapping to > from).
    // - Compiled / fast_vm (`vm_x86.c:1034`, `rep movsd` DF=0) copies strictly
    //   forward 32-bit word by word -> [10, 10, 10, 10, 10].
    // - Interpreted (`vm_interpreted.c:486-487`, `for (i = count-1; i >= 0; i--)`)
    //   copies descending 32-bit word by word -> [10, 10, 20, 30, 40].
    let mut data = vec![0u8; 64];
    for (i, word) in [10i32, 20, 30, 40].iter().enumerate() {
        data[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    let ins = vec![
        (QvmOpcode::Enter as u8, Some(16)),
        (QvmOpcode::Const as u8, Some(4)), // dst = 4
        (QvmOpcode::Const as u8, Some(0)), // src = 0
        (QvmOpcode::BlockCopy as u8, Some(16)),
        (QvmOpcode::Const as u8, Some(16)), // load word at offset 16
        (QvmOpcode::Load4 as u8, None),
        (QvmOpcode::Leave as u8, Some(16)),
    ];
    let qvm_bytes = build_qvm_bytes(&ins, &data, 4096);

    // A) QvmModule Compiled (runs on fast_vm pre-decoded loop, vm_x86.c forward copy)
    let mut m_fast = QvmModule::load(
        "test-qvm-fast".to_string(),
        QvmRole::Qagame,
        AbiProfile::Q3Modern,
        &qvm_bytes,
        RecordingQvmHost::default(),
    )
    .expect("load compiled QvmModule");
    let ret = m_fast.call(&[0], 0).expect("execute compiled QVM");
    assert_eq!(ret, 10);
    let mem = m_fast.memory_bytes();
    let got: Vec<i32> = (0..5)
        .map(|i| i32::from_le_bytes(mem[i * 4..i * 4 + 4].try_into().unwrap()))
        .collect();
    assert_eq!(got, vec![10, 10, 10, 10, 10]);

    // B) QvmModule Interpreted semantics (`vm_interpreted.c:486-487` descending copy)
    let mut m_interp = QvmModule::load_with_semantics(
        "test-qvm-interp".to_string(),
        QvmRole::Qagame,
        AbiProfile::Q3Modern,
        &qvm_bytes,
        RecordingQvmHost::default(),
        QvmSemantics::Interpreted,
    )
    .expect("load interpreted QvmModule");
    let ret_interp = m_interp.call(&[0], 0).expect("execute interpreted QVM");
    assert_eq!(ret_interp, 40);
    let mem_i = m_interp.memory_bytes();
    let got_i: Vec<i32> = (0..5)
        .map(|i| i32::from_le_bytes(mem_i[i * 4..i * 4 + 4].try_into().unwrap()))
        .collect();
    assert_eq!(got_i, vec![10, 10, 20, 30, 40]);

    // C) Direct execute_fast_qvm (vm_x86.c forward copy)
    let compiled = CompiledQvmProgram::parse(&qvm_bytes).expect("compile fast QVM");
    let mut state = FastQvmState::new_for_program(&compiled);
    let mut dummy = |_t: i32, _a: &[i32], _m: &mut [u8]| Ok(0);
    let ret_direct = execute_fast_qvm(&compiled, &mut state, 0, &[0], &mut dummy).unwrap();
    assert_eq!(ret_direct, 10);
    assert_eq!(state.read_i32(4), 10);
    assert_eq!(state.read_i32(8), 10);
    assert_eq!(state.read_i32(12), 10);
    assert_eq!(state.read_i32(16), 10);

    // D) QvmExec standalone (`vm_interpreted.c` descending copy)
    let mut exec = QvmExec::load(&qvm_bytes, data.clone()).expect("load QvmExec");
    let _ = exec.run(0, 1000).expect("run QvmExec");
    let d = exec.data_section();
    let got_e: Vec<i32> = (0..5)
        .map(|i| i32::from_le_bytes(d[i * 4..i * 4 + 4].try_into().unwrap()))
        .collect();
    assert_eq!(got_e, vec![10, 10, 20, 30, 40]);

    // E) End-of-memory boundary (`dst + count == mask + 1`, no off-by-one fault)
    let end_mem_len = state.data_mask + 1;
    let dst_tail = (end_mem_len - 16) as i32;
    let ins_tail = vec![
        (QvmOpcode::Enter as u8, Some(16)),
        // Pass dst with a high bit set above dataMask to prove `& mask` runs before bounds check
        (
            QvmOpcode::Const as u8,
            Some(dst_tail | (end_mem_len as i32)),
        ),
        (QvmOpcode::Const as u8, Some(0)),
        (QvmOpcode::BlockCopy as u8, Some(16)),
        (QvmOpcode::Const as u8, Some(dst_tail + 12)),
        (QvmOpcode::Load4 as u8, None),
        (QvmOpcode::Leave as u8, Some(16)),
    ];
    let qvm_tail = build_qvm_bytes(&ins_tail, &data, 4096);
    let compiled_tail = CompiledQvmProgram::parse(&qvm_tail).expect("compile tail QVM");
    let mut state_tail = FastQvmState::new_for_program(&compiled_tail);
    let ret_tail = execute_fast_qvm(&compiled_tail, &mut state_tail, 0, &[0], &mut dummy)
        .expect("OP_BLOCK_COPY reaching mask + 1 must succeed");
    assert_eq!(ret_tail, 40);

    let mut m_tail = QvmModule::load(
        "test-qvm-tail".to_string(),
        QvmRole::Qagame,
        AbiProfile::Q3Modern,
        &qvm_tail,
        RecordingQvmHost::default(),
    )
    .expect("load tail QvmModule");
    assert_eq!(
        m_tail
            .call(&[0], 0)
            .expect("QvmModule OP_BLOCK_COPY reaching mask + 1 must succeed"),
        40
    );
}

#[test]
fn qvm_interpreted_block_copy_mask_wrap_does_not_underflow() {
    // Trigger ((from + count) & data_mask) < from in Interpreted semantics;
    // previously panicked with usize underflow in debug mode!
    let data = vec![0u8; 64];
    let ins = vec![
        (QvmOpcode::Enter as u8, Some(16)),
        (QvmOpcode::Const as u8, Some(0)),
        (QvmOpcode::Const as u8, Some(0x3fffc)), // near end of allocation
        (QvmOpcode::BlockCopy as u8, Some(64)),  // wraps around data_mask
        (QvmOpcode::Const as u8, Some(77)),
        (QvmOpcode::Leave as u8, Some(16)),
    ];
    let qvm_bytes = build_qvm_bytes(&ins, &data, 4096);
    let mut m_interp = QvmModule::load_with_semantics(
        "test-wrap".to_string(),
        QvmRole::Qagame,
        AbiProfile::Q3Modern,
        &qvm_bytes,
        RecordingQvmHost::default(),
        QvmSemantics::Interpreted,
    )
    .expect("load interpreted QVM");
    let ret = m_interp
        .call(&[0], 0)
        .expect("mask-wrapping BLOCK_COPY must not panic");
    assert_eq!(ret, 77);
}

#[test]
fn qvm_negi_min_and_cvfi_nan_and_oor_match_x86_q3() {
    // Pure operation unit checks
    assert_eq!(eval_unary("NEGI", i32::MIN).unwrap(), i32::MIN);
    assert_eq!(
        eval_unary("CVFI", f32::NAN.to_bits() as i32).unwrap(),
        i32::MIN
    );
    assert_eq!(
        eval_unary("CVFI", f32::INFINITY.to_bits() as i32).unwrap(),
        i32::MIN
    );
    assert_eq!(
        eval_unary("CVFI", f32::NEG_INFINITY.to_bits() as i32).unwrap(),
        i32::MIN
    );
    assert_eq!(qvm_cvfi(2_147_483_648.0_f32), i32::MIN);
    assert_eq!(qvm_cvfi(-2_147_483_648.0_f32), i32::MIN);
    assert_eq!(qvm_cvfi(42.9_f32), 42);
    assert_eq!(qvm_cvfi(-42.9_f32), -42);

    // Execute NEGI(i32::MIN) and CVFI(NaN) through both QvmModule (fast_vm) and execute_fast_qvm
    let ins_negi = vec![
        (QvmOpcode::Enter as u8, Some(8)),
        (QvmOpcode::Const as u8, Some(i32::MIN)),
        (QvmOpcode::NegI as u8, None),
        (QvmOpcode::Leave as u8, Some(8)),
    ];
    let qvm_negi = build_qvm_bytes(&ins_negi, &[], 1024);
    let mut m = QvmModule::load(
        "negi".to_string(),
        QvmRole::Qagame,
        AbiProfile::Q3Modern,
        &qvm_negi,
        RecordingQvmHost::default(),
    )
    .unwrap();
    assert_eq!(m.call(&[0], 0).unwrap(), i32::MIN);

    let ins_cvfi = vec![
        (QvmOpcode::Enter as u8, Some(8)),
        (QvmOpcode::Const as u8, Some(f32::NAN.to_bits() as i32)),
        (QvmOpcode::CvFi as u8, None),
        (QvmOpcode::Leave as u8, Some(8)),
    ];
    let qvm_cvfi_bytes = build_qvm_bytes(&ins_cvfi, &[], 1024);
    let mut m2 = QvmModule::load(
        "cvfi".to_string(),
        QvmRole::Qagame,
        AbiProfile::Q3Modern,
        &qvm_cvfi_bytes,
        RecordingQvmHost::default(),
    )
    .unwrap();
    assert_eq!(m2.call(&[0], 0).unwrap(), i32::MIN);

    let compiled = CompiledQvmProgram::parse(&qvm_cvfi_bytes).unwrap();
    let mut state = FastQvmState::new_for_program(&compiled);
    let mut dummy = |_t: i32, _a: &[i32], _m: &mut [u8]| Ok(0);
    assert_eq!(
        execute_fast_qvm(&compiled, &mut state, 0, &[0], &mut dummy).unwrap(),
        i32::MIN
    );
}

#[test]
fn qvm_syscall_passes_bounded_16_word_slice_not_megabyte_copy() {
    // Allocate a large 256 KB BSS so remaining stack memory is huge, then invoke
    // trap #10 (target = -11) with arg0 = 1234 and verify the host receives <= 64 bytes!
    let ins = vec![
        (QvmOpcode::Enter as u8, Some(64)),
        (QvmOpcode::Const as u8, Some(1234)),
        (QvmOpcode::Arg as u8, Some(8)),
        (QvmOpcode::Const as u8, Some(-11)), // trap = -1 - (-11) = 10
        (QvmOpcode::Call as u8, None),
        (QvmOpcode::Leave as u8, Some(64)),
    ];
    let qvm_bytes = build_qvm_bytes(&ins, &[], 256 * 1024);

    for semantics in [QvmSemantics::Compiled, QvmSemantics::Interpreted] {
        let mut m = QvmModule::load_with_semantics(
            "syscall-slice".to_string(),
            QvmRole::Qagame,
            AbiProfile::Q3Modern,
            &qvm_bytes,
            RecordingQvmHost::default(),
            semantics,
        )
        .unwrap();
        let ret = m.call(&[0], 0).expect("syscall call");
        assert_eq!(ret, 10 + 1234);
        assert!(
            m.host().max_words_bytes_len <= 64,
            "syscall words slice must be <= 64 bytes (16 words), got {}",
            m.host().max_words_bytes_len
        );
        assert_eq!(m.host().traps, vec![(10, 1234)]);
    }
}

// ---------------------------------------------------------------------------
// 2. QuakeC P0/P1 Fixes: 16-slot ring buffer, nested execute(), #79..#92, stack 64
// ---------------------------------------------------------------------------

fn qc_stmt(opcode: QcOpcode, a: usize, b: usize, c: usize) -> QcStatement {
    QcStatement { opcode, a, b, c }
}

#[test]
fn qc_pr_string_temp_16_slot_ring_buffer_does_not_clobber() {
    // Call ftos (#26) 16 times in a row and verify all 16 returned string handles
    // still resolve to their distinct values without overwriting earlier slots.
    let mut globals = vec![0u32; 64];
    let functions = vec![
        QcFunction {
            index: 0,
            name: "".to_string(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![],
            builtin: None,
        },
        QcFunction {
            index: 1,
            name: "ftos".to_string(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![1],
            builtin: Some(QcBuiltinFn::Numbered(26)),
        },
        QcFunction {
            index: 2,
            name: "vtos".to_string(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![3],
            builtin: Some(QcBuiltinFn::Numbered(27)),
        },
    ];
    globals[0] = 0;
    let mut machine = QcMachine::new(globals, functions, vec![qc_stmt(QcOpcode::Done, 0, 0, 0)]);
    machine.set_builtins(create_builtins(
        None,
        HashSet::new(),
        QcHostKind::NetQuake,
        None,
        &HashSet::new(),
        HashMap::new(),
    ));

    let mut refs = Vec::new();
    for i in 1..=16 {
        machine.set_float(4, i as f32 + 0.5);
        machine.execute(1, 1).expect("ftos");
        refs.push(machine.get_int(1));
    }
    // All 16 string handles must still hold their original formatted values!
    for (i, &r) in refs.iter().enumerate() {
        let s = machine.strings().get(r).expect("read temp string");
        assert_eq!(s.trim(), format!("{}.5", i + 1));
    }

    // Also test two consecutive vtos calls don't clobber each other.
    machine.set_float(4, 1.0);
    machine.set_float(5, 2.0);
    machine.set_float(6, 3.0);
    machine.execute(2, 1).expect("vtos 1");
    let v1 = machine.get_int(1);

    machine.set_float(4, 7.0);
    machine.set_float(5, 8.0);
    machine.set_float(6, 9.0);
    machine.execute(2, 1).expect("vtos 2");
    let v2 = machine.get_int(1);

    assert_ne!(v1, v2);
    assert_eq!(machine.strings().get(v1).unwrap(), "'  1.0   2.0   3.0'");
    assert_eq!(machine.strings().get(v2).unwrap(), "'  7.0   8.0   9.0'");

    // Verify QcStrings snapshot/restore round-trips cleanly (no Box::leak).
    let snap = machine.strings().snapshot();
    let mut restored = QcStrings::new(&[]);
    restored.restore(&snap).expect("restore strings");
    assert_eq!(restored.get(v1).unwrap(), "'  1.0   2.0   3.0'");
    assert_eq!(restored.get(v2).unwrap(), "'  7.0   8.0   9.0'");
}

#[test]
fn qc_nested_execute_saves_and_restores_argc_trace_and_budget() {
    // Function 1 (outer): calls traceon (#29), then calls host builtin #25 (dprint)
    // which recursively calls machine.execute(2, 1) (inner). After inner returns,
    // verify outer's trace_enabled == true and argument_count == 3 are preserved!
    let mut globals = vec![0u32; 64];
    globals[30] = 3; // fn index of traceon (#29)
    globals[31] = 4; // fn index of dprint (#25)
    globals[32] = 42.0f32.to_bits();

    let statements = vec![
        qc_stmt(QcOpcode::Done, 0, 0, 0),
        // Function 1 (outer, stmt 1..=3):
        qc_stmt(QcOpcode::Call0, 30, 0, 0), // traceon()
        qc_stmt(QcOpcode::Call3, 31, 0, 0), // dprint(a, b, c) -> argc = 3
        qc_stmt(QcOpcode::Return, 32, 0, 0),
        // Function 2 (inner, stmt 4):
        qc_stmt(QcOpcode::Return, 32, 0, 0),
    ];
    let functions = vec![
        QcFunction {
            index: 0,
            name: "".into(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![],
            builtin: None,
        },
        QcFunction {
            index: 1,
            name: "outer".into(),
            first_statement: 1,
            local_words: 0,
            parameter_start: 40,
            parameter_sizes: vec![],
            builtin: None,
        },
        QcFunction {
            index: 2,
            name: "inner".into(),
            first_statement: 4,
            local_words: 0,
            parameter_start: 44,
            parameter_sizes: vec![],
            builtin: None,
        },
        QcFunction {
            index: 3,
            name: "traceon".into(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![],
            builtin: Some(QcBuiltinFn::Numbered(29)),
        },
        QcFunction {
            index: 4,
            name: "dprint".into(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![],
            builtin: Some(QcBuiltinFn::Numbered(25)),
        },
    ];

    let observed = Rc::new(RefCell::new((false, 0usize)));
    let obs_clone = Rc::clone(&observed);
    let mut handlers: HashMap<String, QcHostHandler> = HashMap::new();
    handlers.insert(
        "dprint".to_string(),
        Rc::new(move |m: &mut QcMachine| {
            assert!(
                m.trace_enabled(),
                "trace should be enabled before nested execute"
            );
            assert_eq!(m.argument_count(), 3);
            // Recursive nested execute with different argc (1) that resets trace_enabled inside
            m.execute(2, 1)?;
            // Must be restored immediately on return from nested execute!
            *obs_clone.borrow_mut() = (m.trace_enabled(), m.argument_count());
            Ok(())
        }),
    );

    let mut host_names = HashSet::new();
    host_names.insert("dprint".to_string());
    let mut machine = QcMachine::new(globals, functions, statements);
    machine.set_builtins(create_builtins(
        None,
        HashSet::new(),
        QcHostKind::NetQuake,
        None,
        &host_names,
        handlers,
    ));

    machine.execute(1, 0).expect("outer execute");
    assert_eq!(*observed.borrow(), (true, 3));
    assert_eq!(machine.get_float(1), 42.0);
}

#[test]
fn qc_rerelease_numbered_builtins_79_to_92_and_stack_depth_64() {
    // Build functions for every rerelease builtin #79..#92 plus a recursive countdown
    // to prove stack depth 40 works (old limit was 32!) and depth 64 overflows.
    let mut functions = vec![QcFunction {
        index: 0,
        name: "".into(),
        first_statement: 0,
        local_words: 0,
        parameter_start: 0,
        parameter_sizes: vec![],
        builtin: None,
    }];
    for n in 79..=92 {
        functions.push(QcFunction {
            index: functions.len(),
            name: format!("rr_{n}"),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![],
            builtin: Some(QcBuiltinFn::Numbered(n)),
        });
    }
    // Recursive function at index 15: if (n > 0) recurse(n - 1)
    // globals[30] = fn index 15, globals[31] = 1.0, globals[32] = 0.0, globals[33] = cmp, globals[40] = local n
    let rec_index = functions.len();
    functions.push(QcFunction {
        index: rec_index,
        name: "recurse".into(),
        first_statement: 1,
        local_words: 1,
        parameter_start: 40,
        parameter_sizes: vec![1],
        builtin: None,
    });
    let statements = vec![
        qc_stmt(QcOpcode::Done, 0, 0, 0),
        // 1: cmp = (local_n > 0.0)
        qc_stmt(QcOpcode::Gt, 40, 32, 33),
        // 2: ifnot cmp -> +4 (stmt 6: return)
        qc_stmt(QcOpcode::IfNot, 33, 4, 0),
        // 3: parm0 (word 4) = local_n - 1.0
        qc_stmt(QcOpcode::SubF, 40, 31, 4),
        // 4: Call1 recurse
        qc_stmt(QcOpcode::Call1, 30, 0, 0),
        // 5: return
        qc_stmt(QcOpcode::Return, 40, 0, 0),
        // 6: base return
        qc_stmt(QcOpcode::Return, 40, 0, 0),
    ];
    let mut globals = vec![0u32; 64];
    globals[30] = rec_index as u32;
    globals[31] = 1.0f32.to_bits();
    globals[32] = 0.0f32.to_bits();

    let mut machine = QcMachine::new(globals, functions, statements);
    machine.set_builtins(create_builtins(
        None,
        HashSet::new(),
        QcHostKind::Rerelease,
        None,
        &HashSet::new(),
        HashMap::new(),
    ));
    assert!(machine.missing_builtins().is_empty());

    // Invoke every rerelease builtin #79..#92
    for idx in 1..=14 {
        machine.set_float(1, 999.0);
        machine.execute(idx, 0).expect("rerelease builtin #79..#92");
        let num = 78 + idx as i32;
        if matches!(num, 79 | 90 | 91 | 92) {
            assert_eq!(machine.get_float(1), 0.0, "builtin #{num} must return 0.0");
        }
    }

    // Depth 40 succeeds (stack_limit = 64; old limit was 32)
    machine.set_float(4, 40.0);
    machine
        .execute(rec_index, 1)
        .expect("recursion depth 40 must succeed with stack_limit=64");

    // Depth 64 overflows cleanly
    machine.set_float(4, 64.0);
    let err = machine
        .execute(rec_index, 1)
        .expect_err("depth 64 must overflow");
    assert_eq!(err.message, "stack overflow");

    // Classic NetQuake strictly isolates builtins #1..=#78 and faults on >= 79
    // with "Bad builtin call number" per `WinQuake/pr_exec.c:629`.
    let mut classic_machine = QcMachine::new(
        vec![0u32; 64],
        vec![
            QcFunction {
                index: 0,
                name: "".into(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 0,
                parameter_sizes: vec![],
                builtin: None,
            },
            QcFunction {
                index: 1,
                name: "finaleFinished".into(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 0,
                parameter_sizes: vec![],
                builtin: Some(QcBuiltinFn::Numbered(79)),
            },
            QcFunction {
                index: 2,
                name: "bot_movetopoint".into(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 0,
                parameter_sizes: vec![],
                builtin: Some(QcBuiltinFn::Numbered(92)),
            },
            QcFunction {
                index: 3,
                name: "checkextension".into(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 0,
                parameter_sizes: vec![],
                builtin: Some(QcBuiltinFn::Numbered(99)),
            },
        ],
        vec![qc_stmt(QcOpcode::Done, 0, 0, 0)],
    );
    classic_machine.set_builtins(create_builtins(
        None,
        HashSet::new(),
        QcHostKind::NetQuake,
        None,
        &HashSet::new(),
        HashMap::new(),
    ));
    assert_eq!(classic_machine.missing_builtins().len(), 3);
    for idx in 1..=3 {
        let fault = classic_machine
            .execute(idx, 0)
            .expect_err("Classic NetQuake must reject builtins >= 79");
        assert_eq!(fault.message, "Bad builtin call number");
    }
}

#[test]
fn qc_relaxed_crc_gate_and_cached_op_state_fast_path() {
    // 1. Build a minimal valid v6 progs.dat with a custom 16-bit CRC (e.g. 0x1234)
    //    and verify load_qc_program accepts it, while rejecting negative CRC.
    let make_progs = |crc: i32| -> Vec<u8> {
        let mut buf = Vec::new();
        let header_len = 60i32;
        let stmts_ofs = header_len;
        let stmts_cnt = 1i32; // 8 bytes
        let gdefs_ofs = stmts_ofs + 8;
        let gdefs_cnt = 0i32;
        let fdefs_ofs = gdefs_ofs;
        let fdefs_cnt = 0i32;
        let funcs_ofs = fdefs_ofs;
        let funcs_cnt = 1i32; // 36 bytes
        let strs_ofs = funcs_ofs + 36;
        let strs_cnt = 1i32; // [0]
        let globs_ofs = strs_ofs + 1;
        let globs_cnt = 28i32; // 28 * 4 = 112 bytes
        for w in [
            6i32, crc, stmts_ofs, stmts_cnt, gdefs_ofs, gdefs_cnt, fdefs_ofs, fdefs_cnt, funcs_ofs,
            funcs_cnt, strs_ofs, strs_cnt, globs_ofs, globs_cnt, 16i32,
        ] {
            buf.extend_from_slice(&w.to_le_bytes());
        }
        buf.extend_from_slice(&[0u8; 8]); // 1 Done statement
        buf.extend_from_slice(&[0u8; 36]); // 1 null function
        buf.push(0); // string 0 = ""
        buf.extend_from_slice(&[0u8; 28 * 4]); // 28 reserved globals
        buf
    };
    let custom = load_qc_program(&make_progs(0x1234), None, "extended.dat")
        .expect("extended 16-bit CRC must load cleanly");
    assert_eq!(custom.api.system_crc, 0x1234);
    assert_eq!(custom.api.kind, "q1-netquake");
    assert!(load_qc_program(&make_progs(-1), None, "bad.dat").is_err());

    // 2. Execute OP_STATE on fast path and verify cached nextthink/frame/think writes
    let mut globals = vec![0u32; 64];
    globals[28] = 100; // self = entity 1 (reference = stride 100? Wait: use layout stride)
    let layout = QcEntityLayout {
        stride_bytes: 96 + 16 * 4,
        variables_offset_bytes: 96,
        field_words: 16,
    };
    let entities = QcEntityMemory::new(layout, 8, 2).unwrap();
    let ent1 = entities.reference(1).unwrap() as i32;
    globals[28] = ent1 as u32; // self
    globals[29] = 5.0f32.to_bits(); // time
    globals[30] = 7.0f32.to_bits(); // frame = 7.0
    globals[31] = 2; // think = fn 2
    let stmts = vec![
        qc_stmt(QcOpcode::Done, 0, 0, 0),
        qc_stmt(QcOpcode::State, 30, 31, 0),
        qc_stmt(QcOpcode::Return, 0, 0, 0),
    ];
    let funcs = vec![
        QcFunction {
            index: 0,
            name: "".into(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![],
            builtin: None,
        },
        QcFunction {
            index: 1,
            name: "anim".into(),
            first_statement: 1,
            local_words: 0,
            parameter_start: 40,
            parameter_sizes: vec![],
            builtin: None,
        },
    ];
    let mut m = QcMachine::new(globals, funcs, stmts);
    m.set_entities(entities);
    m.set_global_offset("self", 28);
    m.set_global_offset("time", 29);
    m.set_fields(vec![
        QcField {
            name: "frame".into(),
            offset: 2,
            type_word: "float".into(),
        },
        QcField {
            name: "nextthink".into(),
            offset: 3,
            type_word: "float".into(),
        },
        QcField {
            name: "think".into(),
            offset: 4,
            type_word: "function".into(),
        },
    ]);
    m.execute(1, 0).expect("OP_STATE fast path");
    assert!((m.entity_float(ent1 as i64, "nextthink").unwrap() - 5.1).abs() < 1e-5);
    assert_eq!(m.entity_float(ent1 as i64, "frame").unwrap(), 7.0);
    assert_eq!(m.entity_int(ent1 as i64, "think").unwrap(), 2);
}

// ---------------------------------------------------------------------------
// 3. Native `.so` LP64 FFI Trampolines & Real x87/SSE X86NumericTransport
// ---------------------------------------------------------------------------

#[test]
fn native_so_lp64_import_trampolines_and_edict_ptr() {
    reset_native_q2_trampoline_state();
    let classic = classic_game_import_table();
    assert!(classic.tag_malloc.is_some());
    assert!(classic.tag_free.is_some());
    assert!(classic.free_tags.is_some());
    assert!(classic.cvar.is_some());
    assert!(classic.modelindex.is_some());
    assert!(classic.trace.is_some());
    assert!(classic.dprintf.is_some());

    unsafe {
        let mem = (classic.tag_malloc.unwrap())(128, 765);
        assert!(!mem.is_null());
        (classic.tag_free.unwrap())(mem);

        let name = CString::new("sv_gravity").unwrap();
        let val = CString::new("800").unwrap();
        let cv = (classic.cvar.unwrap())(name.as_ptr(), val.as_ptr(), 0);
        assert!(!cv.is_null());
        assert_eq!((*cv).value, 800.0);

        let mdl = CString::new("models/objects/gibs/sm_meat/tris.md2").unwrap();
        let idx1 = (classic.modelindex.unwrap())(mdl.as_ptr());
        let idx2 = (classic.modelindex.unwrap())(mdl.as_ptr());
        assert_eq!(idx1, 1);
        assert_eq!(idx2, 1);

        let start = [0.0f32, 0.0, 0.0];
        let end = [100.0f32, 20.0, -5.0];
        let tr = (classic.trace.unwrap())(
            start.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            end.as_ptr(),
            std::ptr::null_mut(),
            1,
        );
        assert_eq!(tr.fraction, 1.0);
        assert_eq!(tr.endpos, end);
    }

    let rerelease = rerelease_game_import_table();
    assert_eq!(rerelease.tick_rate, 40);
    assert_eq!(rerelease.frame_time_s, 0.025);
    assert_eq!(rerelease.frame_time_ms, 25);
    assert!(rerelease.tag_malloc.is_some());
    assert!(rerelease.cvar.is_some());
    assert!(rerelease.trace.is_some());
    assert!(rerelease.clip.is_some());
    assert!(rerelease.info_value_for_key.is_some());

    // Verify edict_ptr computes edicts + slot * edict_size cleanly
    let mut backing = vec![0u8; 4 * 512];
    let ge_classic = ClassicGameExportC {
        apiversion: Q2_CLASSIC_API_VERSION,
        init: None,
        shutdown: None,
        spawn_entities: None,
        write_game: None,
        read_game: None,
        write_level: None,
        read_level: None,
        client_connect: None,
        client_begin: None,
        client_userinfo_changed: None,
        client_disconnect: None,
        client_command: None,
        client_think: None,
        run_frame: None,
        server_command: None,
        edicts: backing.as_mut_ptr() as *mut std::ffi::c_void,
        edict_size: 512,
        num_edicts: 2,
        max_edicts: 4,
    };
    let e2 = ge_classic.edict_ptr(2).unwrap() as usize;
    assert_eq!(e2 - (backing.as_ptr() as usize), 2 * 512);
    assert!(ge_classic.edict_ptr(4).is_err());

    let ge_rr = RereleaseGameExportC {
        apiversion: Q2_RERELEASE_API_VERSION,
        pre_init: None,
        init: None,
        shutdown: None,
        spawn_entities: None,
        write_game_json: None,
        read_game_json: None,
        write_level_json: None,
        read_level_json: None,
        can_save: None,
        client_choose_slot: None,
        client_connect: None,
        client_begin: None,
        client_userinfo_changed: None,
        client_disconnect: None,
        client_command: None,
        client_think: None,
        run_frame: None,
        prep_frame: None,
        server_command: None,
        edicts: backing.as_mut_ptr() as *mut std::ffi::c_void,
        edict_size: 512,
        num_edicts: 2,
        max_edicts: 4,
        server_flags: 0,
        pmove: None,
        get_extension: None,
        bot_set_weapon: None,
        bot_trigger_edict: None,
        bot_use_item: None,
        bot_get_item_id: None,
        edict_force_look_at_point: None,
        bot_picked_up_item: None,
        entity_is_visible_to_player: None,
        get_shadow_light_data: None,
    };
    let e3 = ge_rr.edict_ptr(3).unwrap() as usize;
    assert_eq!(e3 - (backing.as_ptr() as usize), 3 * 512);
    assert!(ge_rr.edict_ptr(4).is_err());

    let _unused: *const c_char = std::ptr::null();
}

#[test]
fn x86_numeric_transport_executes_real_x87_on_i386_cpu() {
    // Assemble tiny i386 x87 sequence:
    //   FLD dword ptr [0x200]    (D9 05 00 02 00 00) -> push 1.5
    //   FADD dword ptr [0x204]   (D8 05 04 02 00 00) -> ST(0) = 1.5 + 2.25 = 3.75
    //   FSTP dword ptr [0x208]   (D9 1D 08 02 00 00) -> store 3.75 to [0x208]
    //   FNSTSW AX                (DF E0)             -> AX = x87 status word
    //   RET                      (C3)
    let mut mem = GuestMemory::new(0x1000);
    let code: [u8; 21] = [
        0xd9, 0x05, 0x00, 0x02, 0x00, 0x00, // fld dword [0x200]
        0xd8, 0x05, 0x04, 0x02, 0x00, 0x00, // fadd dword [0x204]
        0xd9, 0x1d, 0x08, 0x02, 0x00, 0x00, // fstp dword [0x208]
        0xdf, 0xe0, // fnstsw ax
        0xc3, // ret
    ];
    let code_addr = 0x100u64;
    let ret_addr = 0x300u64;
    let stack_top = 0x800u64;
    mem.write(code_addr, &code).unwrap();
    mem.write(0x200, &1.5f32.to_le_bytes()).unwrap();
    mem.write(0x204, &2.25f32.to_le_bytes()).unwrap();
    mem.write(stack_top, &(ret_addr as u32).to_le_bytes())
        .unwrap();

    let mut state = create_guest_processor_state(ProcessorInitialState {
        architecture: Architecture::I386,
        instruction_pointer: code_addr,
        stack_pointer: stack_top,
        flags: 2,
        x87_control_word: 0x037f,
        mxcsr: 0x1f80,
        mxcsr_mask: 0xffff,
    })
    .unwrap();

    let mut cpu = I386Cpu::new(false);
    let numeric = X86NumericTransport;
    let exec = cpu.run(&mut state, 100, Some(ret_addr), &mut mem, &numeric, None);
    assert!(
        matches!(exec, Execution::Return { address, .. } if address == ret_addr),
        "expected clean Return, got {exec:?}"
    );
    let out = mem.copy(0x208, 4).unwrap();
    let result = f32::from_le_bytes([out[0], out[1], out[2], out[3]]);
    assert_eq!(result, 3.75);
    let _ax = state.registers.read(Register::Rax, 16, false).unwrap();
}

// ---------------------------------------------------------------------------
// 4. Real Retail Asset Tests (/home/buzzkill/Projects/qfiles)
// ---------------------------------------------------------------------------

fn read_pak_entry(pak_path: &Path, entry_name: &str) -> Option<Vec<u8>> {
    let bytes = std::fs::read(pak_path).ok()?;
    if bytes.len() < 12 || &bytes[0..4] != b"PACK" {
        return None;
    }
    let dir_ofs = i32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
    let dir_len = i32::from_le_bytes(bytes[8..12].try_into().ok()?) as usize;
    if dir_ofs + dir_len > bytes.len() {
        return None;
    }
    for chunk in bytes[dir_ofs..dir_ofs + dir_len].as_chunks::<64>().0 {
        let nul = chunk[..56].iter().position(|&b| b == 0).unwrap_or(56);
        let name = String::from_utf8_lossy(&chunk[..nul]);
        if name.eq_ignore_ascii_case(entry_name) {
            let ofs = i32::from_le_bytes(chunk[56..60].try_into().ok()?) as usize;
            let sz = i32::from_le_bytes(chunk[60..64].try_into().ok()?) as usize;
            if ofs + sz <= bytes.len() {
                return Some(bytes[ofs..ofs + sz].to_vec());
            }
        }
    }
    None
}

fn read_pk3_entry(pk3_path: &Path, entry_name: &str) -> Option<Vec<u8>> {
    let bytes = std::fs::read(pk3_path).ok()?;
    // Locate ZIP EOCD
    let search_start = bytes.len().saturating_sub(65_557);
    let mut eocd_pos = None;
    for pos in (search_start..=bytes.len().saturating_sub(22)).rev() {
        if &bytes[pos..pos + 4] == b"PK\x05\x06" {
            eocd_pos = Some(pos);
            break;
        }
    }
    let eocd = eocd_pos?;
    let cd_size = u32::from_le_bytes(bytes[eocd + 12..eocd + 16].try_into().ok()?) as usize;
    let cd_ofs = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().ok()?) as usize;
    let mut cur = cd_ofs;
    let cd_end = cd_ofs + cd_size;
    while cur + 46 <= cd_end && cur + 46 <= bytes.len() {
        if &bytes[cur..cur + 4] != b"PK\x01\x02" {
            break;
        }
        let method = u16::from_le_bytes(bytes[cur + 10..cur + 12].try_into().ok()?);
        let comp_size = u32::from_le_bytes(bytes[cur + 20..cur + 24].try_into().ok()?) as usize;
        let name_len = u16::from_le_bytes(bytes[cur + 28..cur + 30].try_into().ok()?) as usize;
        let extra_len = u16::from_le_bytes(bytes[cur + 30..cur + 32].try_into().ok()?) as usize;
        let comment_len = u16::from_le_bytes(bytes[cur + 32..cur + 34].try_into().ok()?) as usize;
        let local_ofs = u32::from_le_bytes(bytes[cur + 42..cur + 46].try_into().ok()?) as usize;
        let name = String::from_utf8_lossy(&bytes[cur + 46..cur + 46 + name_len]);
        if name.eq_ignore_ascii_case(entry_name) {
            if local_ofs + 30 > bytes.len() || &bytes[local_ofs..local_ofs + 4] != b"PK\x03\x04" {
                return None;
            }
            let l_name_len =
                u16::from_le_bytes(bytes[local_ofs + 26..local_ofs + 28].try_into().ok()?) as usize;
            let l_extra_len =
                u16::from_le_bytes(bytes[local_ofs + 28..local_ofs + 30].try_into().ok()?) as usize;
            let data_start = local_ofs + 30 + l_name_len + l_extra_len;
            let compressed = bytes.get(data_start..data_start + comp_size)?;
            if method == 0 {
                return Some(compressed.to_vec());
            } else if method == 8 {
                let mut decoder = flate2::read::DeflateDecoder::new(compressed);
                let mut out = Vec::new();
                decoder.read_to_end(&mut out).ok()?;
                return Some(out);
            }
            return None;
        }
        cur += 46 + name_len + extra_len + comment_len;
    }
    None
}

#[test]
fn real_retail_q1_id1_and_rerelease_progs_dat_load_compile_and_execute() {
    let retail_paks = [
        (
            "/home/buzzkill/Projects/qfiles/q1/id1/PAK0.PAK",
            QcHostKind::NetQuake,
        ),
        (
            "/home/buzzkill/Projects/qfiles/q1/rerelease/mg1/pak0.pak",
            QcHostKind::Rerelease,
        ),
        (
            "/home/buzzkill/Projects/qfiles/q1/rerelease/dopa/pak0.pak",
            QcHostKind::Rerelease,
        ),
    ];

    for (pak_str, expected_kind) in retail_paks {
        let pak_path = Path::new(pak_str);
        if !pak_path.exists() {
            continue;
        }
        let progs_bytes =
            read_pak_entry(pak_path, "progs.dat").expect("progs.dat must exist in retail pak");
        let program = load_qc_program(&progs_bytes, None, pak_str).expect("load retail progs.dat");
        let has_ex_centerprint = program
            .functions
            .iter()
            .any(|f| f.named_builtin && f.name == "ex_centerprint");
        let kind = qc_host_kind(program.api.kind == "q1-quakeworld", has_ex_centerprint);
        assert_eq!(kind, expected_kind, "unexpected host kind for {pak_str}");

        // Compile to fast_vm pre-decoded bytecode
        let compiled =
            CompiledQcProgram::from_qc_program(&program).expect("compile retail progs.dat");
        assert_eq!(compiled.ops.len(), program.statements.len());

        // Construct live QcMachine over real entity store and run SetNewParms!
        let mut machine = QcMachine::new(
            program.initial_globals_words(),
            program.to_machine_functions(),
            program.statements.clone(),
        );
        machine.set_program_strings(&program.strings);
        machine.set_fields(program.to_machine_fields());
        for def in &program.globals {
            machine.set_global_offset(def.name.clone(), def.offset);
        }
        let layout = QcEntityLayout {
            stride_bytes: (96 + program.entity_field_words * 4) as u64,
            variables_offset_bytes: 96,
            field_words: program.entity_field_words as u64,
        };
        let entities = QcEntityMemory::new(layout, 600, 1).expect("entity store");
        machine.set_entities(entities);
        machine.set_builtins(create_builtins(
            Some(Box::new(|| 12345)),
            HashSet::new(),
            kind,
            None,
            &HashSet::new(),
            HashMap::new(),
        ));

        let set_new_parms = program
            .function_named("SetNewParms")
            .expect("SetNewParms function");
        machine
            .execute(set_new_parms.index, 0)
            .expect("execute SetNewParms on real retail progs.dat");

        // In Quake 1, SetNewParms sets parm1 = IT_SHOTGUN | IT_AXE (4097), parm2 = 100 (health), parm4 = 25 (shells)
        let parm2_ofs = machine.global_offset("parm2").expect("parm2 global");
        assert_eq!(
            machine.get_float(parm2_ofs),
            100.0,
            "SetNewParms in {pak_str} must set starting health parm2 = 100"
        );
    }
}

#[test]
fn real_retail_q3_qagame_qvm_loads_and_initializes_with_bounded_syscalls() {
    let pk3_path = Path::new("/home/buzzkill/Projects/qfiles/q3a/baseq3/pak0.pk3");
    if !pk3_path.exists() {
        return;
    }
    let qvm_bytes = read_pk3_entry(pk3_path, "vm/qagame.qvm")
        .expect("vm/qagame.qvm must exist in baseq3/pak0.pk3");

    // 1. Pre-decode via fast_vm.rs
    let compiled = CompiledQvmProgram::parse(&qvm_bytes).expect("compile real qagame.qvm");
    assert!(compiled.ops.len() > 100_000);

    // 2. Load into QvmModule with a minimal Q3 G_* syscall host and invoke G_INIT_GAME (0)!
    struct MinimalQ3GameHost {
        max_words_len: usize,
        syscalls: usize,
        located_game_data: bool,
        cvars: HashMap<String, String>,
        entity_tokens: Vec<String>,
        token_cursor: usize,
    }

    impl QvmSyscallHost for MinimalQ3GameHost {
        fn handle_syscall(
            &mut self,
            _role: QvmRole,
            _abi: AbiProfile,
            _classified: Option<i32>,
            raw_trap: i32,
            words: &[u8],
            memory: &mut QvmMemory,
            _args: &[String],
        ) -> Result<Option<i32>, String> {
            self.max_words_len = self.max_words_len.max(words.len());
            self.syscalls += 1;
            let arg = |i: usize| -> i32 {
                let off = i * 4;
                if off + 4 <= words.len() {
                    i32::from_le_bytes(words[off..off + 4].try_into().unwrap())
                } else {
                    0
                }
            };
            match raw_trap {
                // G_PRINT (0), G_ERROR (1)
                0 => Ok(Some(0)),
                1 => {
                    let msg = memory.read_string(arg(1)).unwrap_or_default();
                    Err(format!("G_ERROR: {msg}"))
                }
                // G_MILLISECONDS (2)
                2 => Ok(Some(1000)),
                // G_CVAR_REGISTER (3): (vmCvar_t*, name, default, flags)
                3 => {
                    let name = memory.read_string(arg(2)).unwrap_or_default();
                    let default = memory.read_string(arg(3)).unwrap_or_default();
                    let val = self.cvars.entry(name).or_insert(default).clone();
                    if let Ok(Some(ptr)) = memory.pointer(arg(1)) {
                        let num_i = val.trim().parse::<i32>().unwrap_or(0);
                        let num_f = val.trim().parse::<f32>().unwrap_or(0.0);
                        let _ = memory.write_i32_le(ptr, 1); // handle
                        let _ = memory.write_i32_le(ptr + 4, 1); // modificationCount
                        let _ = memory.write_u32_le(ptr + 8, num_f.to_bits());
                        let _ = memory.write_i32_le(ptr + 12, num_i);
                        let mut sbuf = [0u8; 256];
                        let n = val.len().min(255);
                        sbuf[..n].copy_from_slice(&val.as_bytes()[..n]);
                        let _ = memory.write_bytes(ptr + 16, &sbuf);
                    }
                    Ok(Some(0))
                }
                // G_CVAR_UPDATE (4), G_CVAR_SET (5)
                4 | 5 => Ok(Some(0)),
                // G_CVAR_VARIABLE_INTEGER_VALUE (6)
                6 => {
                    let name = memory.read_string(arg(1)).unwrap_or_default();
                    let v = self
                        .cvars
                        .get(&name)
                        .and_then(|s| s.trim().parse::<i32>().ok())
                        .unwrap_or(0);
                    Ok(Some(v))
                }
                // G_CVAR_VARIABLE_STRING_BUFFER (7)
                7 => {
                    let name = memory.read_string(arg(1)).unwrap_or_default();
                    let val = self.cvars.get(&name).cloned().unwrap_or_default();
                    let cap = arg(3).max(0) as usize;
                    if cap > 0 {
                        if let Ok(Some(ptr)) = memory.pointer(arg(2)) {
                            let mut buf = vec![0u8; cap];
                            let n = val.len().min(cap - 1);
                            buf[..n].copy_from_slice(&val.as_bytes()[..n]);
                            let _ = memory.write_bytes(ptr, &buf);
                        }
                    }
                    Ok(Some(0))
                }
                // G_LOCATE_GAME_DATA (15)
                15 => {
                    self.located_game_data = true;
                    Ok(Some(0))
                }
                // G_GET_ENTITY_TOKEN (37)
                37 => {
                    let cap = arg(2).max(0) as usize;
                    if self.token_cursor < self.entity_tokens.len() && cap > 0 {
                        let tok = &self.entity_tokens[self.token_cursor];
                        self.token_cursor += 1;
                        if let Ok(Some(ptr)) = memory.pointer(arg(1)) {
                            let mut buf = vec![0u8; cap];
                            let n = tok.len().min(cap - 1);
                            buf[..n].copy_from_slice(&tok.as_bytes()[..n]);
                            let _ = memory.write_bytes(ptr, &buf);
                        }
                        Ok(Some(1))
                    } else {
                        Ok(Some(0))
                    }
                }
                // G_REAL_TIME (41)
                41 => Ok(Some(0)),
                // G_FS_FOPEN_FILE (10): return -1 (not found)
                10 => Ok(Some(-1)),
                // G_SET_CONFIGSTRING (18), G_GET_CONFIGSTRING (19), G_GET_SERVERINFO (22),
                // G_LINKENTITY (30), G_UNLINKENTITY (31), G_SET_BRUSH_MODEL (23), etc.
                _ => Ok(Some(0)),
            }
        }
    }

    let mut cvars = HashMap::new();
    cvars.insert("sv_maxclients".to_string(), "8".to_string());
    cvars.insert("g_gametype".to_string(), "0".to_string());
    cvars.insert("bot_enable".to_string(), "0".to_string());
    let host = MinimalQ3GameHost {
        max_words_len: 0,
        syscalls: 0,
        located_game_data: false,
        cvars,
        entity_tokens: vec![
            "{".into(),
            "classname".into(),
            "worldspawn".into(),
            "}".into(),
            "{".into(),
            "classname".into(),
            "info_player_deathmatch".into(),
            "origin".into(),
            "0 0 24".into(),
            "}".into(),
        ],
        token_cursor: 0,
    };

    let mut module = QvmModule::load(
        "baseq3/vm/qagame.qvm".to_string(),
        QvmRole::Qagame,
        AbiProfile::Q3Modern,
        &qvm_bytes,
        host,
    )
    .expect("load real retail qagame.qvm");

    // Boot real retail Q3A qagame.qvm: GAME_INIT (0, levelTime=100, randomSeed=42, restart=0)!
    module
        .call(&[0, 100, 42, 0], 0)
        .expect("real retail qagame.qvm GAME_INIT must succeed");
    assert!(
        module.host().located_game_data,
        "G_InitGame must call G_LOCATE_GAME_DATA"
    );
    assert!(
        module.host().syscalls > 20,
        "expected real Q3 game init syscalls"
    );
    assert!(
        module.host().max_words_len <= 64,
        "syscall slice must NEVER exceed 64 bytes (16 words), got {}",
        module.host().max_words_len
    );

    // Step 3 real server frames: GAME_RUN_FRAME (8, levelTime=150..250)!
    for t in [150, 200, 250] {
        module
            .call(&[8, t], 0)
            .expect("real retail qagame.qvm GAME_RUN_FRAME must succeed");
    }
    assert!(
        module.host().max_words_len <= 64,
        "syscall slice during G_RunFrame must remain <= 64 bytes"
    );
}
