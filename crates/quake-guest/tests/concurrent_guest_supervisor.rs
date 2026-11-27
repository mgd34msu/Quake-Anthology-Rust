// SPDX-License-Identifier: GPL-2.0-or-later
//! Integration tests for [`ConcurrentGuestSupervisor`]:
//! - Concurrent execution of a real QuakeC VM (`QcMachine`), a real Quake II
//!   C-ABI guest (`extern "C"` operating on `#[repr(C)] Q2SharedEdictC` +
//!   `Q2SharedHostImportC`), and a real Quake III `.qvm` (`QvmModule`) against
//!   the exact same shared entity table in a single tick.
//! - Deterministic `Observe -> Transform -> Replace` composition semantics.
//! - Unbounded mixed-language guest stack (6+ mods in one tick).

use std::ffi::{c_char, c_int, CString};

use quake_guest::concurrent_supervisor::{
    ConcurrentGuestSupervisor, FloorPlaneTraceHost, GuestHostEvent, GuestLanguage,
    ModCompositionMode, Q2CAbiGuestRuntime, Q2SharedEdictC, Q2SharedHostImportC,
    Q3NativeGuestRuntime, Q3QvmGuestRuntime, QuakeCGuestRuntime, SharedEntity,
    Q3_SHARED_ENTITY_STRIDE, Q3_TRAP_PRINT, Q3_TRAP_TRACE,
};
use quake_guest::qc_builtins::QcHostKind;
use quake_guest::qc_entities::{QcEntityLayout, QcEntityMemory};
use quake_guest::qc_machine::{QcBuiltinFn, QcField, QcFunction, QcMachine, QcOpcode, QcStatement};
use quake_guest::qvm_image::{QvmOpcode, QVM_MAGIC};
use quake_guest::qvm_module::QvmSemantics;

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
    for w in [
        QVM_MAGIC,
        instructions.len() as i32,
        code_offset,
        code_length,
        data_offset,
        data_length,
        0i32,
        bss,
    ] {
        out.extend_from_slice(&w.to_le_bytes());
    }
    out.extend_from_slice(&code);
    out.extend_from_slice(data);
    out
}

/// Build a real QuakeC `QcMachine` whose `StartFrame` (fn 1):
/// 1. Reads entity 1's `health`, adds `25.0`, stores back into entity 1's `health`.
/// 2. Calls `traceline` (#16) straight down from `(0, 0, 100)` to `(0, 0, -100)`.
/// 3. Calls `bprint` (#23) with `"qc:tick"`.
fn build_quakec_tick_vm(delta_health: f32) -> QuakeCGuestRuntime {
    // String table: [0]="", [1..]="qc:tick\0"
    let mut strings = vec![0u8];
    let msg_ofs = strings.len() as u32;
    strings.extend_from_slice(b"qc:tick\0");

    // Entity layout: 24 field words covering origin(0..3), velocity(3..6), angles(6..9),
    // health(9), max_health(10), armorvalue(11), solid(12), flags(13), effects(14),
    // frame(15), skin(16), modelindex(17).
    let layout = QcEntityLayout {
        stride_bytes: 96 + 24 * 4,
        variables_offset_bytes: 96,
        field_words: 24,
    };
    let entities = QcEntityMemory::new(layout, 8, 2).expect("qc entity store");
    let ent1_ref = entities.reference(1).expect("ent 1 ref") as u32;

    let mut globals = vec![0u32; 96];
    globals[30] = ent1_ref; // global 30: entity 1 reference
    globals[31] = 9; // global 31: field offset of `health`
    globals[32] = delta_health.to_bits(); // global 32: +delta_health
                                          // global 33: temp health read, global 34: temp sum, global 35: temp field addr
    globals[36] = 2; // fn index of traceline (#16)
    globals[37] = 3; // fn index of bprint (#23)
    globals[38] = msg_ofs; // string ref "qc:tick"
                           // global 40..43: trace start (0, 0, 100)
    globals[42] = 100.0f32.to_bits();
    // global 43..46: trace end (0, 0, -100)
    globals[45] = (-100.0f32).to_bits();

    let stmts = vec![
        QcStatement {
            opcode: QcOpcode::Done,
            a: 0,
            b: 0,
            c: 0,
        },
        // 1: globals[33] = ent1.health
        QcStatement {
            opcode: QcOpcode::LoadF,
            a: 30,
            b: 31,
            c: 33,
        },
        // 2: globals[34] = globals[33] + delta_health
        QcStatement {
            opcode: QcOpcode::AddF,
            a: 33,
            b: 32,
            c: 34,
        },
        // 3: globals[35] = &ent1.health
        QcStatement {
            opcode: QcOpcode::Address,
            a: 30,
            b: 31,
            c: 35,
        },
        // 4: *globals[35] = globals[34]
        QcStatement {
            opcode: QcOpcode::StorePF,
            a: 34,
            b: 35,
            c: 0,
        },
        // 5: parm0 (words 4..7) = trace start (globals 40..43)
        QcStatement {
            opcode: QcOpcode::StoreV,
            a: 40,
            b: 4,
            c: 0,
        },
        // 6: parm1 (words 7..10) = trace end (globals 43..46)
        QcStatement {
            opcode: QcOpcode::StoreV,
            a: 43,
            b: 7,
            c: 0,
        },
        // 7: Call4 traceline
        QcStatement {
            opcode: QcOpcode::Call4,
            a: 36,
            b: 0,
            c: 0,
        },
        // 8: parm0 (word 4) = "qc:tick"
        QcStatement {
            opcode: QcOpcode::StoreS,
            a: 38,
            b: 4,
            c: 0,
        },
        // 9: Call1 bprint
        QcStatement {
            opcode: QcOpcode::Call1,
            a: 37,
            b: 0,
            c: 0,
        },
        // 10: Return
        QcStatement {
            opcode: QcOpcode::Return,
            a: 0,
            b: 0,
            c: 0,
        },
    ];

    let functions = vec![
        QcFunction {
            index: 0,
            name: String::new(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![],
            builtin: None,
        },
        QcFunction {
            index: 1,
            name: "StartFrame".to_string(),
            first_statement: 1,
            local_words: 0,
            parameter_start: 60,
            parameter_sizes: vec![],
            builtin: None,
        },
        QcFunction {
            index: 2,
            name: "traceline".to_string(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![3, 3, 1, 1],
            builtin: Some(QcBuiltinFn::Numbered(16)),
        },
        QcFunction {
            index: 3,
            name: "bprint".to_string(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![1],
            builtin: Some(QcBuiltinFn::Numbered(23)),
        },
    ];

    let mut machine = QcMachine::new(globals, functions, stmts);
    machine.set_program_strings(&strings);
    machine.set_fields(vec![
        QcField {
            name: "origin".into(),
            offset: 0,
            type_word: "vector".into(),
        },
        QcField {
            name: "velocity".into(),
            offset: 3,
            type_word: "vector".into(),
        },
        QcField {
            name: "angles".into(),
            offset: 6,
            type_word: "vector".into(),
        },
        QcField {
            name: "health".into(),
            offset: 9,
            type_word: "float".into(),
        },
        QcField {
            name: "max_health".into(),
            offset: 10,
            type_word: "float".into(),
        },
        QcField {
            name: "armorvalue".into(),
            offset: 11,
            type_word: "float".into(),
        },
        QcField {
            name: "solid".into(),
            offset: 12,
            type_word: "float".into(),
        },
        QcField {
            name: "flags".into(),
            offset: 13,
            type_word: "float".into(),
        },
        QcField {
            name: "effects".into(),
            offset: 14,
            type_word: "float".into(),
        },
        QcField {
            name: "frame".into(),
            offset: 15,
            type_word: "float".into(),
        },
        QcField {
            name: "skin".into(),
            offset: 16,
            type_word: "float".into(),
        },
        QcField {
            name: "modelindex".into(),
            offset: 17,
            type_word: "float".into(),
        },
    ]);
    machine.set_global_offset("time", 50);
    machine.set_global_offset("frametime", 51);
    machine.set_global_offset("trace_allsolid", 52);
    machine.set_global_offset("trace_startsolid", 53);
    machine.set_global_offset("trace_fraction", 54);
    machine.set_global_offset("trace_endpos", 55);
    machine.set_global_offset("trace_plane_normal", 58);
    machine.set_global_offset("trace_plane_dist", 61);
    machine.set_global_offset("trace_ent", 62);
    machine.set_entities(entities);

    QuakeCGuestRuntime::new(machine, 1, QcHostKind::NetQuake)
}

/// Real C-ABI Quake II guest function (`extern "C"`):
/// 1. Reads entity 1's health (already transformed by QuakeC!) and doubles it.
/// 2. Calls `imports.trace` downward to snap `origin[2]` onto the floor plane.
/// 3. Emits a C-string `dprintf("q2:cabi:tick")` and a `sound` event.
unsafe extern "C" fn q2_c_abi_run_frame(
    imports: *const Q2SharedHostImportC,
    edicts: *mut Q2SharedEdictC,
    num_edicts: c_int,
    _dt_secs: f32,
) {
    if imports.is_null() || edicts.is_null() || num_edicts < 2 {
        return;
    }
    let imp = &*imports;
    let ent1 = &mut *edicts.add(1);
    ent1.health *= 2;
    ent1.armor += 50;

    let start = ent1.origin;
    let end = [ent1.origin[0], ent1.origin[1], ent1.origin[2] - 256.0];
    let mins = [0.0f32; 3];
    let maxs = [0.0f32; 3];
    let mut endpos = [0.0f32; 3];
    let mut hit_ent: c_int = -1;
    let frac = (imp.trace)(
        imp.context,
        &start,
        &mins,
        &maxs,
        &end,
        1,
        1,
        &mut endpos,
        &mut hit_ent,
    );
    if frac < 1.0 {
        ent1.origin = endpos;
    }

    let msg = CString::new("q2:cabi:tick").unwrap();
    (imp.dprintf)(imp.context, msg.as_ptr() as *const c_char);
    let snd = CString::new("weapons/railgf1a.wav").unwrap();
    (imp.sound)(imp.context, 1, 1, snd.as_ptr() as *const c_char, 1.0, 1.0);
}

/// Build a real Q3 `.qvm` bytecode module whose `vmMain` (at instruction 0):
/// 1. Reads entity 1's `health` from shared entity region (`base + 64 + 44 = 0x100 + 64 + 44 = 0x16C`),
///    adds `7`, writes it back, and sets `effects = 0x42` (`0x100 + 64 + 56 = 0x178`).
/// 2. Calls `G_TRACE` (trap 24, target `-25`) and `G_PRINT` (trap 0, target `-1`) with `"q3:qvm:tick"`.
fn build_q3_qvm_guest(mod_id: &str, semantics: QvmSemantics) -> Q3QvmGuestRuntime {
    // Data layout:
    // 0x004..0x020: "q3:qvm:tick\0" (non-zero QVM address; 0 is NULL)
    // 0x040..0x04C: trace start (0, 0, 50)
    // 0x050..0x05C: trace end   (0, 0, -50)
    // 0x080..0x0B8: trace_t result (56 bytes)
    // 0x100..0x200: shared entity table (4 slots * 64 bytes)
    let mut data = vec![0u8; 0x300];
    data[4..16].copy_from_slice(b"q3:qvm:tick\0");
    data[0x48..0x4C].copy_from_slice(&50.0f32.to_le_bytes());
    data[0x58..0x5C].copy_from_slice(&(-50.0f32).to_le_bytes());

    let ent1_health = (0x100 + Q3_SHARED_ENTITY_STRIDE + 44) as i32;
    let ent1_effects = (0x100 + Q3_SHARED_ENTITY_STRIDE + 56) as i32;

    let ins = vec![
        (QvmOpcode::Enter as u8, Some(64)),
        // ent1.health = ent1.health + 7
        (QvmOpcode::Const as u8, Some(ent1_health)),
        (QvmOpcode::Const as u8, Some(ent1_health)),
        (QvmOpcode::Load4 as u8, None),
        (QvmOpcode::Const as u8, Some(7)),
        (QvmOpcode::Add as u8, None),
        (QvmOpcode::Store4 as u8, None),
        // ent1.effects = 0x42
        (QvmOpcode::Const as u8, Some(ent1_effects)),
        (QvmOpcode::Const as u8, Some(0x42)),
        (QvmOpcode::Store4 as u8, None),
        // G_TRACE(0x80, 0x40, 0, 0, 0x50, 1, 1) -> trap 24 => target = -1 - 24 = -25
        (QvmOpcode::Const as u8, Some(0x80)),
        (QvmOpcode::Arg as u8, Some(8)),
        (QvmOpcode::Const as u8, Some(0x40)),
        (QvmOpcode::Arg as u8, Some(12)),
        (QvmOpcode::Const as u8, Some(0)),
        (QvmOpcode::Arg as u8, Some(16)),
        (QvmOpcode::Const as u8, Some(0)),
        (QvmOpcode::Arg as u8, Some(20)),
        (QvmOpcode::Const as u8, Some(0x50)),
        (QvmOpcode::Arg as u8, Some(24)),
        (QvmOpcode::Const as u8, Some(1)),
        (QvmOpcode::Arg as u8, Some(28)),
        (QvmOpcode::Const as u8, Some(1)),
        (QvmOpcode::Arg as u8, Some(32)),
        (QvmOpcode::Const as u8, Some(-1 - Q3_TRAP_TRACE)),
        (QvmOpcode::Call as u8, None),
        (QvmOpcode::Pop as u8, None),
        // G_PRINT("q3:qvm:tick") at ptr 0x04 -> trap 0 => target = -1 - 0 = -1
        (QvmOpcode::Const as u8, Some(4)),
        (QvmOpcode::Arg as u8, Some(8)),
        (QvmOpcode::Const as u8, Some(-1 - Q3_TRAP_PRINT)),
        (QvmOpcode::Call as u8, None),
        (QvmOpcode::Pop as u8, None),
        // Return 0
        (QvmOpcode::Const as u8, Some(0)),
        (QvmOpcode::Leave as u8, Some(64)),
    ];
    let qvm_bytes = build_qvm_bytes(&ins, &data, 4096);
    Q3QvmGuestRuntime::load(mod_id, &qvm_bytes, semantics)
        .expect("load Q3 QVM guest")
        .with_shared_entity_region(0x100, 4, Q3_SHARED_ENTITY_STRIDE)
}

#[test]
fn quakec_q2_cabi_and_q3_qvm_execute_concurrently_on_shared_entity_table_in_one_tick() {
    let mut supervisor = ConcurrentGuestSupervisor::new(Box::new(FloorPlaneTraceHost {
        floor_z: 16.0,
        contents: 1,
    }));

    // Seed shared entity #1 (player) at z = 100 with 100 HP, 0 armor.
    let mut player = SharedEntity::new(1, "player");
    player.origin = [32.0, -64.0, 100.0];
    player.health = 100.0;
    player.armor = 0.0;
    supervisor.entities_mut().insert(player);

    // Register all three distinct guest runtimes in mixed order to prove
    // supervisor enforces `Observe -> Transform -> Replace` regardless of
    // registration order!
    // 1) Q3 QVM in `Replace` phase (should execute LAST: health += 7, effects = 0x42)
    supervisor
        .register_guest(
            "q3-qvm-replacer",
            ModCompositionMode::Replace,
            Box::new(build_q3_qvm_guest(
                "q3-qvm-replacer",
                QvmSemantics::Compiled,
            )),
        )
        .expect("register Q3 QVM");

    // 2) QuakeC VM in `Observe` phase (runs FIRST; attempts health += 999 which MUST
    //    NOT mutate the shared table, while its traceline & bprint events ARE captured!)
    supervisor
        .register_guest(
            "qc-observer",
            ModCompositionMode::Observe,
            Box::new(build_quakec_tick_vm(999.0)),
        )
        .expect("register QC observer");

    // 3) QuakeC VM in `Transform` phase (runs SECOND: health 100 -> 125)
    supervisor
        .register_guest(
            "qc-transformer",
            ModCompositionMode::Transform,
            Box::new(build_quakec_tick_vm(25.0)),
        )
        .expect("register QC transformer");

    // 4) Q2 C-ABI guest in `Transform` phase (runs THIRD: health 125 -> 250,
    //    armor 0 -> 50, snaps origin.z from 100 -> floor_z 16 via C-ABI trace)
    supervisor
        .register_guest(
            "q2-cabi-transformer",
            ModCompositionMode::Transform,
            Box::new(Q2CAbiGuestRuntime::from_c_abi(q2_c_abi_run_frame)),
        )
        .expect("register Q2 C-ABI");

    // Execute ALL FOUR mods concurrently in ONE single tick!
    let report = supervisor.step_tick(0.05).expect("step concurrent tick");

    assert_eq!(report.tick, 1);
    assert!(report.replaced_base_simulation);

    // Verify exact phase execution order: Observe -> Transform (registration order) -> Replace
    let order: Vec<(&str, GuestLanguage, ModCompositionMode)> = report
        .executed_mods
        .iter()
        .map(|m| (m.mod_id.as_str(), m.language, m.composition))
        .collect();
    assert_eq!(
        order,
        vec![
            (
                "qc-observer",
                GuestLanguage::QuakeC,
                ModCompositionMode::Observe
            ),
            (
                "qc-transformer",
                GuestLanguage::QuakeC,
                ModCompositionMode::Transform
            ),
            (
                "q2-cabi-transformer",
                GuestLanguage::Q2NativeSo,
                ModCompositionMode::Transform
            ),
            (
                "q3-qvm-replacer",
                GuestLanguage::Q3Qvm,
                ModCompositionMode::Replace
            ),
        ]
    );

    // Verify the observer did NOT mutate the shared entity table!
    assert!(report.executed_mods[0].mutated_entities.is_empty());

    // Verify chained cross-language entity mutations on entity #1 in the same tick:
    // Start: 100 -> QC Transform (+25 = 125) -> Q2 C-ABI (*2 = 250, armor +50, z=16) -> Q3 QVM (+7 = 257, effects=0x42)
    let ent1 = supervisor.entities().get(1).expect("entity 1");
    assert_eq!(ent1.health, 257.0);
    assert_eq!(ent1.armor, 50.0);
    assert_eq!(ent1.origin, [32.0, -64.0, 16.0]);
    assert_eq!(ent1.effects, 0x42);
    assert_eq!(ent1.last_modified_by.as_deref(), Some("q3-qvm-replacer"));
    assert_eq!(ent1.revision, 3);

    // Verify every guest's host events (prints, sounds, traces) arrived on the shared bus!
    assert!(report.events.iter().any(|e| matches!(
        e,
        GuestHostEvent::Print { source_mod, text, .. } if source_mod == "qc-observer" && text == "qc:tick"
    )));
    assert!(report.events.iter().any(|e| matches!(
        e,
        GuestHostEvent::Print { source_mod, text, .. } if source_mod == "qc-transformer" && text == "qc:tick"
    )));
    assert!(report.events.iter().any(|e| matches!(
        e,
        GuestHostEvent::Print { source_mod, text, .. } if source_mod == "q2-cabi-transformer" && text == "q2:cabi:tick"
    )));
    assert!(report.events.iter().any(|e| matches!(
        e,
        GuestHostEvent::Sound { source_mod, sample, .. } if source_mod == "q2-cabi-transformer" && sample == "weapons/railgf1a.wav"
    )));
    assert!(report.events.iter().any(|e| matches!(
        e,
        GuestHostEvent::Print { source_mod, text, .. } if source_mod == "q3-qvm-replacer" && text == "q3:qvm:tick"
    )));
    let trace_sources: Vec<&str> = report
        .events
        .iter()
        .filter_map(|e| match e {
            GuestHostEvent::TracePerformed { source_mod, .. } => Some(source_mod.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        trace_sources,
        vec![
            "qc-observer",
            "qc-transformer",
            "q2-cabi-transformer",
            "q3-qvm-replacer"
        ]
    );
}

#[test]
fn unbounded_mixed_language_guest_stack_scales_beyond_fixed_limits() {
    let mut supervisor = ConcurrentGuestSupervisor::default();
    let mut ent = SharedEntity::new(1, "monster_ogre");
    ent.health = 10.0;
    supervisor.entities_mut().insert(ent);

    // Stack 8 mixed-language mods (2 QuakeC + 2 Q2 C-ABI + 2 Q3 QVM Interpreted/Compiled + 2 Q3 Native)
    for i in 0..2 {
        supervisor
            .register_guest(
                format!("qc-{i}"),
                ModCompositionMode::Transform,
                Box::new(build_quakec_tick_vm(5.0)),
            )
            .unwrap();
        supervisor
            .register_guest(
                format!("q2-{i}"),
                ModCompositionMode::Transform,
                Box::new(Q2CAbiGuestRuntime::from_c_abi(q2_c_abi_run_frame)),
            )
            .unwrap();
        let sem = if i == 0 {
            QvmSemantics::Interpreted
        } else {
            QvmSemantics::Compiled
        };
        supervisor
            .register_guest(
                format!("qvm-{i}"),
                ModCompositionMode::Transform,
                Box::new(build_q3_qvm_guest(&format!("qvm-{i}"), sem)),
            )
            .unwrap();
        supervisor
            .register_guest(
                format!("q3native-{i}"),
                ModCompositionMode::Transform,
                Box::new(Q3NativeGuestRuntime::from_callback(|ctx| {
                    if let Some(e) = ctx.entities.get_mut(1) {
                        e.health += 1.0;
                    }
                    Ok(())
                })),
            )
            .unwrap();
    }

    assert_eq!(supervisor.guest_count(), 8);
    let report = supervisor.step_tick(0.1).expect("8-mod concurrent tick");
    assert_eq!(report.executed_mods.len(), 8);
    assert!(!report.replaced_base_simulation);

    // Verify disable/enable and unregister work dynamically.
    assert!(supervisor.set_guest_enabled("qvm-0", false));
    let report2 = supervisor.step_tick(0.1).expect("7-mod concurrent tick");
    assert_eq!(report2.executed_mods.len(), 7);
    assert!(supervisor.unregister_guest("qvm-0"));
    assert_eq!(supervisor.guest_count(), 7);
}
