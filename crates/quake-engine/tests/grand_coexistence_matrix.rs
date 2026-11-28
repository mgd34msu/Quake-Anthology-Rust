// SPDX-License-Identifier: GPL-2.0-or-later
//! Flagship Grand Cross-Category Coexistence Matrix (`quake-engine` + `quake-guest`
//! + `quake-network` + `quake-persistence`).
//!
//! Proves deterministically over multi-tick simulation that EVERY capability
//! category executes simultaneously inside ONE `UnifiedWorld` and ONE tick with
//! zero `GameFamily` silos:
//! 1. **Spatial Coexistence**: BSP29 pre-expanded clipnode hulls + Q2 planar
//!    brushes (solid + water + ladder) + Q3 subdivided quadratic Bezier
//!    `PatchSurface` + rotated Hipnotic/Q2 `InlineSubmodel` + `AreaPortalGraph`
//!    toggled by a `START_OPEN` door.
//! 2. **Locomotion & Pusher Coexistence**: 7 simultaneous actors (`netquake`,
//!    `quakeworld`, `q2_classic`, `q2_n64`, `q2_rerelease`, `q3_arena`, PLUS a
//!    custom hybrid `MoveProfile` mixing Q3 uncapped air-accel + Q2R
//!    `trick_jump_ms` + QW full-hull edge friction + Capsule trace) stepping in
//!    the same tick alongside a transactional `step_pusher` rotating/translating
//!    platform carrying multiple era riders.
//! 3. **Multi-Arsenal, Stackable Armor, Buff & Damage Coexistence**: Actors
//!    carrying weapons from Q1 + Hipnotic + Rogue + Q2 + Xatrix + Q2-Rogue +
//!    LMCTF + Q3 + Team Arena, wearing stacked `PowerScreen` (3D `dot > 0.3`) +
//!    `Q1 Red` + `Q2 Combat` + `Q3 Shards` + `Pentagram` + `EmpathyShields` +
//!    `Scout` / `Doubler` / `Tech3Haste`, firing hitscan + `3.2s` cooked trap
//!    (`item_foodcube`) + dual-LOS BFG + unlimited-wallbounce laser/rippers +
//!    post-falloff & pre-falloff Quad rockets in the same tick.
//! 4. **AI, Bots, Movers, Triggers & Multi-Objective Coexistence**: Q1 Zombie
//!    (`inpain`) + Q2 Gladiator (pre-locked `pos1` rail) + Charmed Ally +
//!    KEX `.nav` bot + Q3 fuzzy bot + `func_object` + `target_laser` +
//!    `trigger_teleport` + simultaneous `Coop` + `TwoFlagCtf` + `Obelisk` +
//!    `Horde` controllers active in one `ObjectivePipeline`.
//! 5. **Concurrent Multi-Language Guest Mods + Persistence + Superset Replay**:
//!    `ConcurrentGuestSupervisor` running a QuakeC `.dat` VM + Q2 C-ABI guest +
//!    Q3 `.qvm` (`Observe -> Transform -> Replace`) tracing against that exact
//!    `UnifiedWorld` and mutating its shared entities, followed by a lossless
//!    `quake_persistence` unified world save/load roundtrip (`QTSAVE5`) AND a
//!    `quake_network::unified_snapshot_codec` (`QUNI`) full + delta replay
//!    stream roundtrip.

use std::cell::RefCell;
use std::ffi::{c_char, c_int, CString};
use std::rc::Rc;

use quake_bots::navigation::nav::{KexKind, KexLink, KexNavigationAsset, KexNode};
use quake_contracts::math::{vec3, Bounds, Plane, Vec3};
use quake_engine::actors::{
    ActorDamageInput, ActorEvent, ActorWorld, FactionId, MonsterSpeciesSpec, ParticipantSnapshot,
    UnifiedActor,
};
use quake_engine::combat::{
    evaluate_damage, evaluate_splash, CombatActor, DamageContext, KnockbackRule, SplashEvalParams,
    ViewKickRule,
};
use quake_engine::contracts::{
    AirAccelMode, BallisticStopRule, CharacterTraceShape, ContentMask, DamageFlags, DamageSpec,
    EdgeFrictionProbe, EntityId, MoveProfile, MoverSpec, PusherProfile, SplashSpec, SurfaceFlags,
    TraceProfile, TriggerSpec,
};
use quake_engine::inventory::{
    ammo_pools, armor_tags, ActiveArmorLayer, PersistentBuff, TimedBuffKind,
};
use quake_engine::modes::{
    CoopController, FlagStatus, HordeController, ModeDirective, ModeEvent, ObeliskController,
    ObjectivePipeline, TeamSide, TwoFlagCtfController,
};
use quake_engine::movers::{LinearPhase, MoverEntity, MoverKind, MoverSystem, WorldKeyStyle};
use quake_engine::physics::{
    step_character, step_pusher, BlockedResponse, CharacterInput, CharacterState, PusherMotion,
    PusherRider,
};
use quake_engine::projectiles::ProjectileWorld;
use quake_engine::spatial::{
    DynamicEntity, InlineSubmodel, PatchSurface, PlanarBrush, PreExpandedHullSet, UnifiedWorld,
};
use quake_engine::timeline::{TimelineEvent, TimelineInput, TimelineRunner};
use quake_engine::triggers::{
    TargetEntity, TeleportExitMode, TriggerEntity, TriggerKind, TriggerOccupant, TriggerWorld,
    WorldTriggerEvent,
};
use quake_engine::weapons::{
    fire_weapon, hipnotic_laser_cannon, q1_rocket_launcher, q1_shotgun, q2_bfg10k, q2_grapple,
    q2_rocket_launcher, q2_rogue_etf_rifle, q2_xatrix_ion_ripper, q2_xatrix_trap, q3_railgun,
    q3_rocket_launcher, q3_ta_prox_launcher, FireInput, ShooterWeaponState,
};
use quake_guest::concurrent_supervisor::{
    ConcurrentGuestSupervisor, GuestHostEvent, GuestLanguage, ModCompositionMode,
    Q2CAbiGuestRuntime, Q2SharedEdictC, Q2SharedHostImportC, Q3QvmGuestRuntime, QuakeCGuestRuntime,
    SharedEntity, SharedTraceHost, SharedTraceRequest, SharedTraceResult, Q3_SHARED_ENTITY_STRIDE,
    Q3_TRAP_PRINT, Q3_TRAP_TRACE,
};
use quake_guest::qc_builtins::QcHostKind;
use quake_guest::qc_entities::{QcEntityLayout, QcEntityMemory};
use quake_guest::qc_machine::{QcBuiltinFn, QcField, QcFunction, QcMachine, QcOpcode, QcStatement};
use quake_guest::qvm_image::{QvmOpcode, QVM_MAGIC};
use quake_guest::qvm_module::QvmSemantics;
use quake_network::unified_snapshot_codec::{
    decode_delta_snapshot, decode_full_snapshot, encode_delta_snapshot, encode_full_snapshot,
    EntityEra, ReplayFrameKind, ReplayStreamReader, ReplayStreamWriter, UnifiedEntity,
    UnifiedSnapshot, REPLAY_MAGIC, REPLAY_VERSION,
};
use quake_persistence::armor::{ArmorState, PoweredProtection, RegularArmor};
use quake_persistence::container::{
    decode as decode_container, encode as encode_container, SaveHeader,
};
use quake_persistence::save_image::{
    ActorLifetime, ActorSlotCheckpoint, BodyCheckpoint, CombatCheckpoint, InventoryCheckpoint,
    ProviderCheckpoint, SaveImage, SavedActorId, SavedBodyState, SCHEMA_VERSION,
};
use quake_persistence::save_value::{decode_checkpoint_value, encode_checkpoint_value};
use quake_persistence::suite::{
    round_trip_body, round_trip_combat, round_trip_container, round_trip_image,
    round_trip_inventory,
};
use quake_persistence::world_state::{
    capture_full_bodies, capture_full_combat, capture_full_inventories, CapturedBodyObservation,
    SavedCombatState,
};
use quake_world::collision::{
    Q1ClipChild, Q1ClipNode, Q1Hull, Q1_CONTENTS_EMPTY, Q1_CONTENTS_SOLID,
};

// ============================================================================
// Shared World Geometry & Guest VM Helpers
// ============================================================================

fn make_q1_floor_hull(surface_z: f32, clip_mins: Vec3, clip_maxs: Vec3) -> Q1Hull {
    Q1Hull {
        planes: vec![Plane {
            normal: vec3(0.0, 0.0, 1.0),
            distance: surface_z,
        }],
        clipnodes: vec![Q1ClipNode {
            plane: 0,
            children: [
                Q1ClipChild::Contents {
                    value: Q1_CONTENTS_EMPTY,
                },
                Q1ClipChild::Contents {
                    value: Q1_CONTENTS_SOLID,
                },
            ],
        }],
        first_clipnode: 0,
        last_clipnode: 0,
        clip_bounds: Bounds {
            min: clip_mins,
            max: clip_maxs,
        },
    }
}

fn make_bezier_arch(center_x: f32, center_y: f32, base_z: f32) -> PatchSurface {
    let pts = vec![
        vec3(center_x - 64.0, center_y - 64.0, base_z),
        vec3(center_x, center_y - 64.0, base_z + 32.0),
        vec3(center_x + 64.0, center_y - 64.0, base_z),
        vec3(center_x - 64.0, center_y, base_z),
        vec3(center_x, center_y, base_z + 32.0),
        vec3(center_x + 64.0, center_y, base_z),
        vec3(center_x - 64.0, center_y + 64.0, base_z),
        vec3(center_x, center_y + 64.0, base_z + 32.0),
        vec3(center_x + 64.0, center_y + 64.0, base_z),
    ];
    PatchSurface::from_bezier(3, 3, &pts, ContentMask::SOLID, SurfaceFlags::NONE)
}

fn default_mover_spec(speed: f32, wait_secs: f32) -> MoverSpec {
    MoverSpec {
        speed,
        lip: 8.0,
        wait_secs,
        crush_damage: 2.0,
        reverse_on_block: true,
        shoot_only: false,
        rotation_axis: None,
        rotation_degrees: 0.0,
        pivot: vec3(0.0, 0.0, 0.0),
        area_portal: None,
    }
}

fn default_trigger_spec() -> TriggerSpec {
    TriggerSpec {
        delay_secs: 0.0,
        wait_secs: 0.2,
        count: 0,
        push_speed: 1000.0,
        hurt_damage: 10.0,
        start_off: false,
        toggleable: false,
        teleport_exit_speed: 300.0,
        filter_mask: ContentMask::MASK_PLAYERSOLID,
    }
}

fn add_actor_box(world: &mut UnifiedWorld, actor: &CombatActor) {
    world.upsert_entity(DynamicEntity {
        id: actor.id,
        origin: actor.origin,
        mins: actor.mins,
        maxs: actor.maxs,
        contents: ContentMask::SOLID | ContentMask::MONSTER,
        surface_flags: SurfaceFlags::NONE,
        owner: None,
        is_bsp: false,
        solid: true,
        aim_eligible: true,
        area: None,
    });
}

/// Bridges a live `UnifiedWorld` directly into `ConcurrentGuestSupervisor`'s
/// `SharedTraceHost` so QuakeC, Q2 C-ABI, and Q3 QVM guests trace against the
/// exact same BSP29 hulls, Q2 brushes, Q3 Bezier patches, and submodels.
struct UnifiedWorldTraceAdapter {
    world: Rc<RefCell<UnifiedWorld>>,
}

impl SharedTraceHost for UnifiedWorldTraceAdapter {
    fn trace_box(&self, request: &SharedTraceRequest) -> SharedTraceResult {
        let mask = ContentMask(request.content_mask);
        let is_point = request.mins == [0.0; 3] && request.maxs == [0.0; 3];
        let mut profile = if is_point {
            TraceProfile::point(mask)
        } else {
            TraceProfile::aabb(
                vec3(request.mins[0], request.mins[1], request.mins[2]),
                vec3(request.maxs[0], request.maxs[1], request.maxs[2]),
                mask,
            )
        };
        if let Some(pass) = request.pass_entity {
            profile = profile.with_pass(Some(EntityId(pass)), None);
        }
        let outcome = self.world.borrow().trace(
            vec3(request.start[0], request.start[1], request.start[2]),
            vec3(request.end[0], request.end[1], request.end[2]),
            &profile,
        );
        SharedTraceResult {
            all_solid: outcome.all_solid,
            start_solid: outcome.start_solid,
            fraction: outcome.fraction,
            end_pos: [outcome.endpos.x, outcome.endpos.y, outcome.endpos.z],
            plane_normal: [
                outcome.plane_normal.x,
                outcome.plane_normal.y,
                outcome.plane_normal.z,
            ],
            plane_dist: outcome.plane_dist,
            contents: outcome.contents.0 as i32,
            hit_entity: outcome.entity.map(|e| e.0),
        }
    }

    fn point_contents(&self, point: [f32; 3]) -> i32 {
        self.world
            .borrow()
            .point_contents(vec3(point[0], point[1], point[2]), None)
            .0 as i32
    }
}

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

fn build_quakec_guest(delta_health: f32) -> QuakeCGuestRuntime {
    let mut strings = vec![0u8];
    let msg_ofs = strings.len() as u32;
    strings.extend_from_slice(b"grand:qc:tick\0");

    let layout = QcEntityLayout {
        stride_bytes: 96 + 24 * 4,
        variables_offset_bytes: 96,
        field_words: 24,
    };
    let entities = QcEntityMemory::new(layout, 16, 2).expect("qc entity memory");
    let ent1_ref = entities.reference(1).expect("ent1 ref") as u32;

    let mut globals = vec![0u32; 96];
    globals[30] = ent1_ref;
    globals[31] = 9; // health field offset
    globals[32] = delta_health.to_bits();
    globals[36] = 2; // traceline
    globals[37] = 3; // bprint
    globals[38] = msg_ofs;
    // Trace straight down onto the Bezier arch at (500, 0, 128) -> (500, 0, -32)
    globals[40] = 500.0f32.to_bits();
    globals[42] = 128.0f32.to_bits();
    globals[43] = 500.0f32.to_bits();
    globals[45] = (-32.0f32).to_bits();

    let stmts = vec![
        QcStatement {
            opcode: QcOpcode::Done,
            a: 0,
            b: 0,
            c: 0,
        },
        QcStatement {
            opcode: QcOpcode::LoadF,
            a: 30,
            b: 31,
            c: 33,
        },
        QcStatement {
            opcode: QcOpcode::AddF,
            a: 33,
            b: 32,
            c: 34,
        },
        QcStatement {
            opcode: QcOpcode::Address,
            a: 30,
            b: 31,
            c: 35,
        },
        QcStatement {
            opcode: QcOpcode::StorePF,
            a: 34,
            b: 35,
            c: 0,
        },
        QcStatement {
            opcode: QcOpcode::StoreV,
            a: 40,
            b: 4,
            c: 0,
        },
        QcStatement {
            opcode: QcOpcode::StoreV,
            a: 43,
            b: 7,
            c: 0,
        },
        QcStatement {
            opcode: QcOpcode::Call4,
            a: 36,
            b: 0,
            c: 0,
        },
        QcStatement {
            opcode: QcOpcode::StoreS,
            a: 38,
            b: 4,
            c: 0,
        },
        QcStatement {
            opcode: QcOpcode::Call1,
            a: 37,
            b: 0,
            c: 0,
        },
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

unsafe extern "C" fn q2_cabi_guest_tick(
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
    ent1.health += 30;
    ent1.armor += 25;

    // Trace downward against the UnifiedWorld floor at (0, 0, 120) -> (0, 0, -64)
    let start = [0.0f32, 0.0, 120.0];
    let end = [0.0f32, 0.0, -64.0];
    let mins = [-16.0f32, -16.0, -24.0];
    let maxs = [16.0f32, 16.0, 32.0];
    let mut endpos = [0.0f32; 3];
    let mut hit_ent: c_int = -1;
    let frac = (imp.trace)(
        imp.context,
        &start,
        &mins,
        &maxs,
        &end,
        1,
        ContentMask::SOLID.0,
        &mut endpos,
        &mut hit_ent,
    );
    if frac < 1.0 {
        ent1.origin[2] = endpos[2];
    }

    let msg = CString::new("grand:q2:cabi").unwrap();
    (imp.dprintf)(imp.context, msg.as_ptr() as *const c_char);
    let snd = CString::new("weapons/bfg__f1y.wav").unwrap();
    (imp.sound)(imp.context, 1, 1, snd.as_ptr() as *const c_char, 1.0, 1.0);
}

fn build_q3_qvm_guest(mod_id: &str) -> Q3QvmGuestRuntime {
    let mut data = vec![0u8; 0x300];
    data[4..18].copy_from_slice(b"grand:q3:qvm\0\0");
    // Trace onto the Q3 Bezier arch at (500, 0, 96) -> (500, 0, -16)
    data[0x40..0x44].copy_from_slice(&500.0f32.to_le_bytes());
    data[0x48..0x4C].copy_from_slice(&96.0f32.to_le_bytes());
    data[0x50..0x54].copy_from_slice(&500.0f32.to_le_bytes());
    data[0x58..0x5C].copy_from_slice(&(-16.0f32).to_le_bytes());

    let ent1_health = (0x100 + Q3_SHARED_ENTITY_STRIDE + 44) as i32;
    let ent1_effects = (0x100 + Q3_SHARED_ENTITY_STRIDE + 56) as i32;

    let ins = vec![
        (QvmOpcode::Enter as u8, Some(64)),
        // ent1.health += 11
        (QvmOpcode::Const as u8, Some(ent1_health)),
        (QvmOpcode::Const as u8, Some(ent1_health)),
        (QvmOpcode::Load4 as u8, None),
        (QvmOpcode::Const as u8, Some(11)),
        (QvmOpcode::Add as u8, None),
        (QvmOpcode::Store4 as u8, None),
        // ent1.effects = 0x77
        (QvmOpcode::Const as u8, Some(ent1_effects)),
        (QvmOpcode::Const as u8, Some(0x77)),
        (QvmOpcode::Store4 as u8, None),
        // G_TRACE(0x80, 0x40, 0, 0, 0x50, 1, 1)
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
        (QvmOpcode::Const as u8, Some(ContentMask::SOLID.0 as i32)),
        (QvmOpcode::Arg as u8, Some(32)),
        (QvmOpcode::Const as u8, Some(-1 - Q3_TRAP_TRACE)),
        (QvmOpcode::Call as u8, None),
        (QvmOpcode::Pop as u8, None),
        // G_PRINT("grand:q3:qvm")
        (QvmOpcode::Const as u8, Some(4)),
        (QvmOpcode::Arg as u8, Some(8)),
        (QvmOpcode::Const as u8, Some(-1 - Q3_TRAP_PRINT)),
        (QvmOpcode::Call as u8, None),
        (QvmOpcode::Pop as u8, None),
        (QvmOpcode::Const as u8, Some(0)),
        (QvmOpcode::Leave as u8, Some(64)),
    ];
    let qvm_bytes = build_qvm_bytes(&ins, &data, 4096);
    Q3QvmGuestRuntime::load(mod_id, &qvm_bytes, QvmSemantics::Compiled)
        .expect("load Q3 QVM")
        .with_shared_entity_region(0x100, 8, Q3_SHARED_ENTITY_STRIDE)
}

// ============================================================================
// FLAGSHIP GRAND COEXISTENCE MATRIX TEST
// ============================================================================

fn run_grand_coexistence_simulation() -> (Vec<u8>, Vec<u8>) {
    // ------------------------------------------------------------------------
    // 1. SPATIAL COEXISTENCE: ONE UnifiedWorld holding BSP29 pre-expanded hulls,
    //    Q2 planar brushes (solid + water + ladder), Q3 subdivided quadratic
    //    Bezier PatchSurface, rotated Hipnotic/Q2 InlineSubmodel, AND an
    //    AreaPortalGraph toggled by a START_OPEN door!
    // ------------------------------------------------------------------------
    let mut world = UnifiedWorld::new();
    world.set_area_count(3);
    let portal_01 = world.add_area_portal(0, 1, false);
    let portal_start_open = world.add_area_portal(1, 2, false);

    // 1a. BSP29 pre-expanded clipnode hull set (floor at z = 0)
    let h0 = make_q1_floor_hull(0.0, vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0));
    let h1 = make_q1_floor_hull(24.0, vec3(-16.0, -16.0, -24.0), vec3(16.0, 16.0, 32.0));
    let h2 = make_q1_floor_hull(24.0, vec3(-32.0, -32.0, -24.0), vec3(32.0, 32.0, 64.0));
    world.add_hull_set(PreExpandedHullSet::new(
        [Some(h0), Some(h1), Some(h2)],
        SurfaceFlags::NONE,
    ));

    // 1b. Q2 planar brushes: main solid floor, water pool, ladder brush, and bounce wall
    world.add_brush(PlanarBrush::from_aabb(
        vec3(-2048.0, -2048.0, -128.0),
        vec3(2048.0, 2048.0, 0.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    world.add_brush(PlanarBrush::from_aabb(
        vec3(-500.0, 300.0, 0.0),
        vec3(-300.0, 500.0, 128.0),
        ContentMask::WATER,
        SurfaceFlags::NONE,
    ));
    world.add_brush(PlanarBrush::from_aabb(
        vec3(-260.0, 300.0, 0.0),
        vec3(-240.0, 360.0, 192.0),
        ContentMask::LADDER | ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    // Solid bounce wall at x = 900..932 for laser/ion-ripper wallbounce tests
    world.add_brush(PlanarBrush::from_aabb(
        vec3(900.0, -128.0, 0.0),
        vec3(932.0, 128.0, 256.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    // Solid pillar at x = 750, y = 200 to occlude one BFG bystander from shooter (dual-LOS proof)
    world.add_brush(PlanarBrush::from_aabb(
        vec3(720.0, 160.0, 0.0),
        vec3(760.0, 240.0, 128.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));

    // 1c. Q3 subdivided quadratic Bezier PatchSurface arch at (500, 0, 0) (crown at z=16)
    world.add_patch(make_bezier_arch(500.0, 0.0, 0.0));

    // 1d. Rotated Hipnotic/Q2 InlineSubmodel with non-zero pivot in Area 1
    let mut rotated_sm = InlineSubmodel::new(
        0,
        EntityId(900),
        vec3(0.0, -400.0, 32.0),
        vec3(0.0, 90.0, 0.0),
        vec3(50.0, 0.0, 0.0),
    );
    rotated_sm.area = Some(1);
    rotated_sm.add_brush(PlanarBrush::from_aabb(
        vec3(40.0, -16.0, -16.0),
        vec3(60.0, 16.0, 16.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    world.add_submodel(rotated_sm);

    // 1e. AreaPortalGraph toggled by a START_OPEN door (Area 1 <-> Area 2)
    let mut movers = MoverSystem::new();
    let start_open_door_id = EntityId(901);
    let mut so_sm = InlineSubmodel::new(
        0,
        start_open_door_id,
        vec3(200.0, -400.0, 64.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    so_sm.add_brush(PlanarBrush::from_aabb(
        vec3(0.0, 0.0, 0.0),
        vec3(16.0, 64.0, 64.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let so_sm_id = world.add_submodel(so_sm);
    let mut so_spec = default_mover_spec(64.0, 0.4);
    so_spec.area_portal = Some(portal_start_open);
    movers.add(
        MoverEntity {
            id: start_open_door_id,
            submodel_id: so_sm_id,
            targetname: Some("grand_start_open_door".to_string()),
            target: None,
            message: None,
            spec: so_spec,
            pusher_profile: PusherProfile::default(),
            origin: vec3(200.0, -400.0, 64.0),
            angles: vec3(0.0, 0.0, 0.0),
            ltime: 0.0,
            visible: true,
            solid: true,
            kind: MoverKind::LinearDoor {
                phase: LinearPhase::Bottom,
                pos_closed: vec3(200.0, -400.0, 64.0),
                pos_open: vec3(200.0, -400.0, 0.0),
                wait_timer: 0.0,
                start_open: true,
                toggle: false,
                no_monster: false,
                dont_link: true,
                link_group: None,
                required_key_mask: 0,
                key_is_gold: false,
                consume_key_on_unlock: false,
                world_key_style: WorldKeyStyle::from_worldtype(0),
                health: 0,
                max_health: 0,
            },
        },
        &mut world,
    );

    // Verify all 5 spatial primitives live simultaneously in `world`:
    // - BSP29 hull Minkowski offset on [-8..8] box lands at z=8
    let hull_tr = world.trace(
        vec3(-100.0, -100.0, 48.0),
        vec3(-100.0, -100.0, 0.0),
        &TraceProfile::hull(
            vec3(-8.0, -8.0, -8.0),
            vec3(8.0, 8.0, 8.0),
            ContentMask::SOLID,
        ),
    );
    assert!((hull_tr.endpos.z - 8.0).abs() < 0.2);
    // - Water + ladder contents
    assert_ne!(
        world.point_contents(vec3(-400.0, 400.0, 64.0), None).0 & ContentMask::WATER.0,
        0
    );
    assert_ne!(
        world.point_contents(vec3(-250.0, 330.0, 64.0), None).0 & ContentMask::LADDER.0,
        0
    );
    // - Bezier arch crown at ~z=16 (point + AABB + Capsule)
    let patch_tr = world.trace(
        vec3(502.0, 4.0, 64.0),
        vec3(502.0, 4.0, -16.0),
        &TraceProfile::point(ContentMask::SOLID),
    );
    assert!(
        patch_tr.fraction < 1.0 && (patch_tr.endpos.z - 16.0).abs() < 2.0,
        "patch_tr={patch_tr:?}"
    );
    let patch_cap = world.trace(
        vec3(500.0, 0.0, 80.0),
        vec3(500.0, 0.0, 0.0),
        &TraceProfile::capsule(
            vec3(-15.0, -15.0, -24.0),
            vec3(15.0, 15.0, 32.0),
            ContentMask::SOLID,
        ),
    );
    assert!(
        patch_cap.fraction < 1.0 && patch_cap.endpos.z >= 38.0,
        "patch_cap={patch_cap:?}"
    );
    // - Area portal 0<->1 closed hides Area 1 rotated submodel; opening reveals it!
    let mut area_tp = TraceProfile::point(ContentMask::SOLID);
    area_tp.source_area = Some(0);
    let culled_tr = world.trace(vec3(0.0, -400.0, 32.0), vec3(100.0, -400.0, 32.0), &area_tp);
    assert_eq!(culled_tr.fraction, 1.0);
    world.set_area_portal_state(portal_01, true);
    let visible_tr = world.trace(vec3(0.0, -400.0, 32.0), vec3(100.0, -400.0, 32.0), &area_tp);
    assert!(visible_tr.fraction < 1.0 && (visible_tr.endpos.x - 34.0).abs() < 1.0);
    // - START_OPEN door portal starts OPEN (`true`), closes upon reaching Top!
    assert!(world.areas_connected(1, 2));

    // ------------------------------------------------------------------------
    // 2. LOCOMOTION & PUSHER COEXISTENCE: 7 simultaneous actors (6 canonical
    //    presets + 1 custom hybrid MoveProfile) + transactional rotating/
    //    translating `step_pusher` carrying multiple era riders in the SAME tick!
    // ------------------------------------------------------------------------
    let mut hybrid_profile = MoveProfile::q3_arena();
    hybrid_profile.air_accel = AirAccelMode::Uncapped { accel: 1.0 };
    hybrid_profile.trick_jump_ms = 64;
    hybrid_profile.edge_friction_probe = EdgeFrictionProbe::FullHull {
        forward_dist: 16.0,
        down_dist: 34.0,
    };
    hybrid_profile.trace_shape = CharacterTraceShape::Capsule;

    let profiles: [(&str, MoveProfile, EntityEra); 7] = [
        ("netquake", MoveProfile::netquake(), EntityEra::Q1),
        ("quakeworld", MoveProfile::quakeworld(), EntityEra::Qw),
        ("q2_classic", MoveProfile::q2_classic(), EntityEra::Q2),
        ("q2_n64", MoveProfile::q2_n64(), EntityEra::Q2),
        ("q2_rerelease", MoveProfile::q2_rerelease(), EntityEra::Q2),
        ("q3_arena", MoveProfile::q3_arena(), EntityEra::Q3),
        ("hybrid_custom", hybrid_profile, EntityEra::Q3),
    ];

    let mut loc_states: Vec<CharacterState> = profiles
        .iter()
        .enumerate()
        .map(|(i, (_, prof, _))| {
            CharacterState::new(
                EntityId(100 + i as u32),
                vec3(-800.0 + i as f32 * 80.0, -700.0, 24.0),
                prof,
            )
        })
        .collect();

    let move_input = CharacterInput {
        forward_move: 320.0,
        right_move: 120.0,
        up_move: 0.0,
        view_angles: vec3(0.0, 0.0, 0.0),
        jump: false,
        crouch: false,
        msec: 50,
    };

    // Transactional rotating + translating platform carrying 3 riders from Q1, Q2, Q3!
    let plat_id = EntityId(902);
    let mut plat_sm = InlineSubmodel::new(
        0,
        plat_id,
        vec3(-600.0, -300.0, 16.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    plat_sm.add_brush(PlanarBrush::from_aabb(
        vec3(-96.0, -96.0, -8.0),
        vec3(96.0, 96.0, 8.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let plat_sm_id = world.add_submodel(plat_sm);

    let mut plat_riders = vec![
        PusherRider {
            id: EntityId(100), // NQ rider
            origin: vec3(-632.0, -300.0, 48.0),
            angles: vec3(0.0, 0.0, 0.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            on_ground: true,
            ground_entity: Some(plat_id),
            is_walker: true,
            pushable: true,
            nonsolid_or_trigger: false,
        },
        PusherRider {
            id: EntityId(102), // Q2 Classic rider
            origin: vec3(-600.0, -268.0, 48.0),
            angles: vec3(0.0, 0.0, 0.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            on_ground: true,
            ground_entity: Some(plat_id),
            is_walker: true,
            pushable: true,
            nonsolid_or_trigger: false,
        },
        PusherRider {
            id: EntityId(106), // Hybrid Q3/Q2R/QW capsule rider
            origin: vec3(-568.0, -300.0, 48.0),
            angles: vec3(0.0, 0.0, 0.0),
            mins: vec3(-15.0, -15.0, -24.0),
            maxs: vec3(15.0, 15.0, 32.0),
            on_ground: true,
            ground_entity: Some(plat_id),
            is_walker: true,
            pushable: true,
            nonsolid_or_trigger: false,
        },
    ];

    // ------------------------------------------------------------------------
    // 3. MULTI-ARSENAL, STACKABLE ARMOR, BUFF & DAMAGE COEXISTENCE
    // ------------------------------------------------------------------------
    let mut hero = CombatActor::new_player(EntityId(1), vec3(0.0, 0.0, 24.0));
    hero.forward = vec3(1.0, 0.0, 0.0);
    hero.health = 100.0;

    // Equip weapons from ALL 9 lineages simultaneously into ONE InventoryState!
    let w_q1_sg = q1_shotgun();
    let w_q1_rl = q1_rocket_launcher();
    let w_hip_laser = hipnotic_laser_cannon();
    let w_rogue_mrl = quake_engine::weapons::rogue_multi_rocket_launcher();
    let w_q2_bfg = q2_bfg10k(false, false);
    let w_q2_rl = q2_rocket_launcher(false);
    let w_xat_ripper = q2_xatrix_ion_ripper(false, false);
    let w_xat_trap = q2_xatrix_trap(false, false);
    let w_q2r_etf = q2_rogue_etf_rifle(false);
    let w_lmctf_grapple = q2_grapple(true);
    let w_q3_rail = q3_railgun();
    let w_q3_rl = q3_rocket_launcher();
    let w_ta_prox = q3_ta_prox_launcher();

    for w in [
        &w_q1_sg,
        &w_q1_rl,
        &w_hip_laser,
        &w_rogue_mrl,
        &w_q2_bfg,
        &w_q2_rl,
        &w_xat_ripper,
        &w_xat_trap,
        &w_q2r_etf,
        &w_lmctf_grapple,
        &w_q3_rail,
        &w_q3_rl,
        &w_ta_prox,
    ] {
        hero.inventory.grant_weapon(w.to_owned_weapon());
    }
    assert_eq!(hero.inventory.weapons.len(), 13);

    hero.inventory.ammo.set_count(ammo_pools::SHELLS, 100);
    hero.inventory.ammo.set_count(ammo_pools::ROCKETS, 50);
    hero.inventory.ammo.set_count(ammo_pools::MULTI_ROCKETS, 20);
    hero.inventory.ammo.set_count(ammo_pools::CELLS, 200);
    hero.inventory.ammo.set_count(ammo_pools::TRAP, 10);
    hero.inventory.ammo.set_count(ammo_pools::FLECHETTES, 100);
    hero.inventory.ammo.set_count(ammo_pools::SLUGS, 50);
    hero.inventory.ammo.set_count(ammo_pools::Q3_PROX, 20);
    hero.inventory.ammo.set_count(ammo_pools::BFG, 20);

    // Stackable armor: PowerScreen (3D dot > 0.3) + Q1 Red + Q2 Combat + Q3 Shards
    hero.inventory
        .armor
        .push_layer(ActiveArmorLayer::q2_power_screen());
    hero.inventory
        .armor
        .push_layer(ActiveArmorLayer::q1_red(100.0));
    hero.inventory
        .armor
        .push_layer(ActiveArmorLayer::q2_combat(80.0));
    hero.inventory
        .armor
        .push_layer(ActiveArmorLayer::q3_armor(150.0));

    // Coexisting buffs: Pentagram + EmpathyShields + Scout + Doubler + Tech3Haste
    hero.inventory
        .buffs
        .grant_timed_default(TimedBuffKind::Pentagram, 30.0);
    hero.inventory
        .buffs
        .grant_timed_default(TimedBuffKind::EmpathyShields, 30.0);
    hero.inventory.buffs.grant_persistent(PersistentBuff::Scout);
    hero.inventory
        .buffs
        .grant_persistent(PersistentBuff::Doubler);
    hero.inventory
        .buffs
        .grant_persistent(PersistentBuff::Tech3Haste);

    // Verify 3D PowerScreen frontal cone (`dot > 0.3`) + Q1 Red + Q2 Combat + Q3 Shards + Empathy + Pentagram:
    // 1) Frontal hit from (+100, 0, 24) -> dot = +1.0 > 0.3 -> PowerScreen engages!
    let cells_before_front = hero.inventory.ammo.count(ammo_pools::CELLS);
    let mut front_hit = DamageContext::direct(
        EntityId(500),
        vec3(100.0, 0.0, 24.0),
        vec3(16.0, 0.0, 24.0),
        vec3(-1.0, 0.0, 0.0),
        DamageSpec {
            amount: 120.0,
            knockback: 80.0,
            flags: DamageFlags::BULLET,
            damage_scale: 1.0,
            splash: None,
            means_of_death: 0,
        },
    );
    front_hit.knockback_rule = KnockbackRule::q3_mass_scaled();
    front_hit.view_kick_rule = ViewKickRule::q3();
    let front_res = evaluate_damage(&mut hero, &mut front_hit);
    assert_eq!(front_res.reflected_damage, 60.0); // Empathy halves to 60 + 60 reflected
    assert!(hero.inventory.ammo.count(ammo_pools::CELLS) < cells_before_front);
    assert!(front_res.blocked_by_invuln); // Pentagram blocks final HP damage
    assert_eq!(hero.health, 100.0);
    assert!(front_res.sounds.contains(&"hipitems/empathy2.wav"));
    assert!(front_res.sounds.contains(&"items/protect3.wav"));

    // 2) Rear hit from (-100, 0, 24) -> dot = -1.0 <= 0.3 -> PowerScreen does NOT consume cells!
    let cells_before_rear = hero.inventory.ammo.count(ammo_pools::CELLS);
    let mut rear_hit = DamageContext::direct(
        EntityId(500),
        vec3(-100.0, 0.0, 24.0),
        vec3(-16.0, 0.0, 24.0),
        vec3(1.0, 0.0, 0.0),
        DamageSpec {
            amount: 60.0,
            knockback: 40.0,
            flags: DamageFlags::BULLET,
            damage_scale: 1.0,
            splash: None,
            means_of_death: 0,
        },
    );
    let _rear_res = evaluate_damage(&mut hero, &mut rear_hit);
    assert_eq!(
        hero.inventory.ammo.count(ammo_pools::CELLS),
        cells_before_rear,
        "PowerScreen must NOT absorb hits from outside its 3D dot > 0.3 frontal cone"
    );

    // Combat targets in the live UnifiedWorld:
    // - Target 200: Hitscan + direct fire target at (320, 0, 24)
    // - Target 201: Trap victim (light mass = 120 < 400) near trap settle point (160, -80, 24)
    // - Target 202: Dual-LOS BFG visible bystander at (800, 80, 24) (clear LOS to BOTH shooter & BFG!)
    // - Target 203: Dual-LOS BFG occluded bystander at (800, 200, 24) (pillar at x=720..760 blocks shooter->203 LOS!)
    // - Target 204 & 205: Post-falloff (Q1) vs Pre-falloff (Q2) Quad rocket splash comparison targets
    let mut combat_targets = vec![
        CombatActor::new_monster(EntityId(200), vec3(320.0, 0.0, 24.0), 600.0, 200.0),
        CombatActor::new_monster(EntityId(201), vec3(160.0, -80.0, 24.0), 150.0, 120.0),
        CombatActor::new_monster(EntityId(202), vec3(800.0, 80.0, 24.0), 800.0, 200.0),
        CombatActor::new_monster(EntityId(203), vec3(800.0, 200.0, 24.0), 800.0, 200.0),
        CombatActor::new_monster(EntityId(204), vec3(100.0, 600.0, 24.0), 600.0, 200.0),
        CombatActor::new_monster(EntityId(205), vec3(100.0, 800.0, 24.0), 600.0, 200.0),
    ];
    for t in &combat_targets {
        add_actor_box(&mut world, t);
    }

    // Cook Xatrix Trap via TimelineRunner (verify 3.2s cook window!) and throw it
    let mut trap_runner = TimelineRunner::new_ready(&w_xat_trap.timeline);
    let hold_attack = TimelineInput {
        attack_held: true,
        attack_latched: true,
        has_ammo: true,
        ..Default::default()
    };
    let cook_evs = trap_runner.step(&w_xat_trap.timeline, &hold_attack, 1.8);
    assert!(cook_evs
        .iter()
        .any(|e| matches!(e, TimelineEvent::CookStarted { frame: 11 })));
    let release_attack = TimelineInput {
        attack_held: false,
        attack_latched: false,
        has_ammo: true,
        ..Default::default()
    };
    let throw_evs = trap_runner.step(&w_xat_trap.timeline, &release_attack, 0.3);
    let (trap_fuse, trap_speed) = throw_evs
        .iter()
        .find_map(|e| match *e {
            TimelineEvent::Thrown {
                remaining_fuse_secs,
                throw_speed,
                ..
            } => Some((remaining_fuse_secs, throw_speed)),
            _ => None,
        })
        .expect("cooked trap must emit Thrown");
    assert!(trap_fuse > 1.5 && (400.0..=800.0).contains(&trap_speed));

    // Fire hitscan (Q3 Railgun) + cooked Trap + unlimited-wallbounce Hipnotic Laser +
    // Xatrix Ion Ripper + Q2 BFG10K + Q1 & Q2 Rockets in the SAME tick!
    let mut weapon_rng = ShooterWeaponState::new(42);
    let mut pworld = ProjectileWorld::new();

    let fi_rail = FireInput {
        shooter: hero.id,
        shooter_team: None,
        origin: vec3(0.0, 0.0, 24.0),
        view_angles: vec3(0.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 1.0,
        gunframe: 0,
        throw_override: None,
        is_hand_grenade: false,
    };
    let rail_out = fire_weapon(
        &world,
        &w_q3_rail,
        &mut hero.inventory,
        &mut weapon_rng,
        &fi_rail,
        &mut combat_targets,
    );
    // Doubler (2x) scales Q3 Railgun 100 -> 200 immediate hitscan damage!
    assert_eq!(rail_out.direct_hits.len(), 1);
    assert_eq!(combat_targets[0].health, 400.0);

    // Spawn cooked Trap so it bounces, settles on the floor, arms, sucks victim 201, chews, and spawns foodcube!
    let fi_trap = FireInput {
        shooter: hero.id,
        shooter_team: None,
        origin: vec3(150.0, -240.0, 24.0),
        view_angles: vec3(30.0, 0.0, 0.0),
        water_level: 0,
        time_secs: 1.0,
        gunframe: 12,
        throw_override: Some((trap_fuse, trap_speed)),
        is_hand_grenade: false,
    };
    let trap_out = fire_weapon(
        &world,
        &w_xat_trap,
        &mut hero.inventory,
        &mut weapon_rng,
        &fi_trap,
        &mut combat_targets,
    );
    let trap_pid = pworld.spawn(trap_out.spawned_projectiles[0]);

    // Spawn unlimited-wallbounce Hipnotic Laser & Xatrix Ion Ripper aimed at the bounce wall x=900!
    let fi_bounce = FireInput {
        shooter: hero.id,
        shooter_team: None,
        origin: vec3(820.0, -40.0, 48.0),
        view_angles: vec3(0.0, 20.0, 0.0),
        water_level: 0,
        time_secs: 1.0,
        gunframe: 6,
        throw_override: None,
        is_hand_grenade: false,
    };
    let laser_out = fire_weapon(
        &world,
        &w_hip_laser,
        &mut hero.inventory,
        &mut weapon_rng,
        &fi_bounce,
        &mut combat_targets,
    );
    let ripper_out = fire_weapon(
        &world,
        &w_xat_ripper,
        &mut hero.inventory,
        &mut weapon_rng,
        &fi_bounce,
        &mut combat_targets,
    );
    assert_eq!(
        laser_out.spawned_projectiles[0].spec.ballistic.stop_rule,
        BallisticStopRule::Never
    );
    assert_eq!(
        ripper_out.spawned_projectiles[0].spec.ballistic.stop_rule,
        BallisticStopRule::Never
    );
    assert_eq!(
        ripper_out.spawned_projectiles[0].spec.ballistic.max_bounces,
        None
    );
    let laser_pid = pworld.spawn(laser_out.spawned_projectiles[0]);
    let ripper_pid = pworld.spawn(ripper_out.spawned_projectiles[0]);

    // Dual-LOS BFG splash evaluation in the SAME tick (`require_dual_los: true`):
    // Shooter at (600, 120, 24), BFG burst at (820, 140, 24):
    // - Target 202 at (800, 80, 24): visible to BOTH shooter and BFG -> DAMAGED!
    // - Target 203 at (800, 200, 24): visible to BFG, OCCLUDED from shooter by pillar x=720..760 -> SKIPPED!
    let bfg_splash = SplashSpec {
        radius: 256.0,
        max_damage: 500.0,
        falloff_per_unit: 0.0,
        damage_scale: 1.0,
        self_scale: 0.0,
        require_dual_los: true,
        knockback_scale: 1.0,
    };
    let bfg_params = SplashEvalParams::q2_explosion(hero.id, EntityId(990), 1.0);
    let bfg_hits = evaluate_splash(
        &world,
        vec3(820.0, 140.0, 24.0),
        vec3(600.0, 120.0, 24.0),
        &bfg_splash,
        &bfg_params,
        &mut combat_targets,
    );
    assert!(bfg_hits.iter().any(|h| h.target_id == EntityId(202)));
    assert!(
        !bfg_hits.iter().any(|h| h.target_id == EntityId(203)),
        "Dual-LOS BFG must skip victim occluded from shooter"
    );

    // Post-falloff Q1 Quad rocket vs Pre-falloff Q2 Quad rocket in the SAME tick:
    // Both explode 100u away from identical targets (204 at y=600, 205 at y=800):
    // - Q1 PostFalloff: 4 * (120 - 0.5 * 100) = 280
    // - Q2 PreFalloff:  (4 * 120) - 0.5 * 100 = 430
    let rocket_splash = SplashSpec {
        radius: 160.0,
        max_damage: 120.0,
        falloff_per_unit: 0.5,
        damage_scale: 1.0,
        self_scale: 0.5,
        require_dual_los: false,
        knockback_scale: 1.0,
    };
    let q1_quad_hits = evaluate_splash(
        &world,
        vec3(0.0, 600.0, 28.0),
        vec3(0.0, 600.0, 28.0),
        &rocket_splash,
        &SplashEvalParams::q1_explosion(hero.id, EntityId(991), 4.0),
        &mut combat_targets,
    );
    let q2_quad_hits = evaluate_splash(
        &world,
        vec3(0.0, 800.0, 28.0),
        vec3(0.0, 800.0, 28.0),
        &rocket_splash,
        &SplashEvalParams::q2_explosion(hero.id, EntityId(992), 4.0),
        &mut combat_targets,
    );
    let q1_dmg = q1_quad_hits
        .iter()
        .find(|h| h.target_id == EntityId(204))
        .expect("Q1 Quad rocket hit")
        .outcome
        .health_taken;
    let q2_dmg = q2_quad_hits
        .iter()
        .find(|h| h.target_id == EntityId(205))
        .expect("Q2 Quad rocket hit")
        .outcome
        .health_taken;
    assert!(
        (q1_dmg - 280.0).abs() < 1.0,
        "Q1 post-falloff Quad={q1_dmg}"
    );
    assert!((q2_dmg - 430.0).abs() < 1.0, "Q2 pre-falloff Quad={q2_dmg}");

    // ------------------------------------------------------------------------
    // 4. AI, BOTS, MOVERS, TRIGGERS & MULTI-OBJECTIVE COEXISTENCE
    // ------------------------------------------------------------------------
    let mut actors = ActorWorld::new();
    let zombie_id = EntityId(301);
    let gladiator_id = EntityId(302);
    let charmed_id = EntityId(303);
    let kex_bot_id = EntityId(304);
    let q3_bot_id = EntityId(305);

    actors.add_actor(UnifiedActor::spawn_monster(
        zombie_id,
        MonsterSpeciesSpec::lookup("monster_zombie", false, false, 0).unwrap(),
        vec3(120.0, 200.0, 24.0),
        vec3(0.0, 180.0, 0.0),
        1,
        0,
    ));
    actors.add_actor(UnifiedActor::spawn_monster(
        gladiator_id,
        MonsterSpeciesSpec::lookup("monster_gladiator", false, false, 0).unwrap(),
        vec3(360.0, 200.0, 24.0),
        vec3(0.0, 180.0, 0.0),
        2,
        0,
    ));
    actors.add_actor(UnifiedActor::spawn_charmed_ally(
        charmed_id,
        hero.id,
        MonsterSpeciesSpec::lookup("monster_ogre", false, false, 0).unwrap(),
        vec3(-140.0, 200.0, 24.0),
        vec3(0.0, 0.0, 0.0),
        1,
        Some(60.0),
    ));

    let kex_nav = KexNavigationAsset {
        kind: KexKind::Nav2,
        source: "grand_matrix.nav".to_string(),
        version: 18,
        heuristic: 1.0,
        nodes: vec![
            KexNode {
                flags: 0,
                first_link: 0,
                link_count: 1,
                radius: 32,
                origin: vec3(-400.0, 420.0, 24.0),
            },
            KexNode {
                flags: 0,
                first_link: 0,
                link_count: 0,
                radius: 32,
                origin: vec3(-160.0, 420.0, 24.0),
            },
        ],
        links: vec![KexLink {
            target: 1,
            travel_type: 0,
            flags: 0,
            stored_flags: 0,
            traversal: None,
        }],
        traversals: Vec::new(),
        entities: Vec::new(),
    };
    actors.add_actor(UnifiedActor::spawn_kex_bot(
        kex_bot_id,
        FactionId::TEAM_RED,
        vec3(-400.0, 420.0, 24.0),
        vec3(0.0, 0.0, 0.0),
        Some(kex_nav),
    ));
    actors.add_actor(UnifiedActor::spawn_q3_bot(
        q3_bot_id,
        FactionId::TEAM_BLUE,
        "Sarge",
        vec3(620.0, 420.0, 24.0),
        vec3(0.0, 180.0, 0.0),
        4.0,
        true,
    ));

    // Q2 `func_object` falling crusher mover in the SAME MoverSystem as the START_OPEN door
    let func_obj_id = EntityId(903);
    let mut fall_sm = InlineSubmodel::new(
        0,
        func_obj_id,
        vec3(-350.0, -400.0, 220.0),
        vec3(0.0, 0.0, 0.0),
        vec3(0.0, 0.0, 0.0),
    );
    fall_sm.add_brush(PlanarBrush::from_aabb(
        vec3(-16.0, -16.0, 0.0),
        vec3(16.0, 16.0, 32.0),
        ContentMask::SOLID,
        SurfaceFlags::NONE,
    ));
    let fall_sm_id = world.add_submodel(fall_sm);
    movers.add(
        MoverEntity {
            id: func_obj_id,
            submodel_id: fall_sm_id,
            targetname: None,
            target: None,
            message: None,
            spec: MoverSpec {
                crush_damage: 100.0,
                ..default_mover_spec(0.0, 0.0)
            },
            pusher_profile: PusherProfile::default(),
            origin: vec3(-350.0, -400.0, 220.0),
            angles: vec3(0.0, 0.0, 0.0),
            ltime: 0.0,
            visible: true,
            solid: true,
            kind: MoverKind::FallingObject {
                released: true,
                release_delay: 0.0,
                gravity: 800.0,
                velocity: vec3(0.0, 0.0, 0.0),
                landed: false,
                trigger_spawn: false,
            },
        },
        &mut world,
    );

    // Unified TriggerWorld: Q2 `target_laser` + Q1/Q3 `trigger_teleport`
    let mut triggers = TriggerWorld::new("grand_coexistence_arena");
    triggers.add_target(TargetEntity::laser(
        EntityId(910),
        "grand_laser",
        vec3(-200.0, -600.0, 32.0),
        vec3(1.0, 0.0, 0.0),
        None,
        1 | 2 | 64, // START_ON | RED | FAT(16)
    ));
    triggers.add_trigger(TriggerEntity {
        id: EntityId(911),
        targetname: None,
        target: None,
        killtarget: None,
        message: None,
        bounds: Bounds {
            min: vec3(-16.0, -616.0, 0.0),
            max: vec3(16.0, -584.0, 64.0),
        },
        spec: default_trigger_spec(),
        enabled: true,
        kind: TriggerKind::Teleport {
            dest_origin: vec3(400.0, -600.0, 0.0),
            dest_angles: vec3(0.0, 90.0, 0.0),
            player_only: false,
            exit_mode: TeleportExitMode::ForwardSpeed {
                speed: 300.0,
                dest_z_offset: 27.0,
                targeted_pulse_secs: None,
            },
            pulse_until: None,
        },
    });

    // Simultaneous 4-controller ObjectivePipeline: Coop + TwoFlagCtf + Obelisk + Horde!
    let mut modes = ObjectivePipeline::new();
    modes.add(CoopController::default());
    modes.add(TwoFlagCtfController::new(5, 15.0));
    modes.add(ObeliskController::default());
    modes.add(HordeController::new(3));
    assert_eq!(
        modes.controller_ids(),
        vec!["coop", "two_flag_ctf", "obelisk", "horde"]
    );

    // Trigger START_OPEN door so it begins closing during the multi-tick loop
    let mut door_use_ev = Vec::new();
    movers.use_by_targetname("grand_start_open_door", &mut world, &mut door_use_ev);

    // ------------------------------------------------------------------------
    // 5. CONCURRENT MULTI-LANGUAGE GUEST SUPERVISOR (QuakeC + Q2 C-ABI + Q3 QVM)
    //    tracing directly against our live UnifiedWorld!
    // ------------------------------------------------------------------------
    let shared_world = Rc::new(RefCell::new(world));
    let mut supervisor = ConcurrentGuestSupervisor::new(Box::new(UnifiedWorldTraceAdapter {
        world: Rc::clone(&shared_world),
    }));
    let mut shared_hero = SharedEntity::new(1, "player");
    shared_hero.origin = [0.0, 0.0, 120.0];
    shared_hero.health = hero.health;
    shared_hero.armor = 100.0;
    supervisor.entities_mut().insert(shared_hero);

    // Register out of phase order to prove strict `Observe -> Transform -> Replace`!
    supervisor
        .register_guest(
            "grand-q3-qvm-replace",
            ModCompositionMode::Replace,
            Box::new(build_q3_qvm_guest("grand-q3-qvm-replace")),
        )
        .expect("register Q3 QVM");
    supervisor
        .register_guest(
            "grand-qc-observe",
            ModCompositionMode::Observe,
            Box::new(build_quakec_guest(999.0)),
        )
        .expect("register QC observer");
    supervisor
        .register_guest(
            "grand-qc-transform",
            ModCompositionMode::Transform,
            Box::new(build_quakec_guest(15.0)),
        )
        .expect("register QC transformer");
    supervisor
        .register_guest(
            "grand-q2-cabi-transform",
            ModCompositionMode::Transform,
            Box::new(Q2CAbiGuestRuntime::from_c_abi(q2_cabi_guest_tick)),
        )
        .expect("register Q2 C-ABI");

    // ------------------------------------------------------------------------
    // MULTI-TICK UNIFIED SIMULATION LOOP (12 deterministic 100ms ticks)
    // Captures live snapshots into a `QUNI` replay stream across ticks!
    // ------------------------------------------------------------------------
    let mut trigger_occs = vec![
        TriggerOccupant {
            id: EntityId(401), // stands inside target_laser beam
            origin: vec3(-100.0, -600.0, 32.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            velocity: vec3(0.0, 0.0, 0.0),
            on_ground: true,
            is_player: true,
            is_monster: false,
            is_flying_or_swimming: false,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: false,
            alive: true,
        },
        TriggerOccupant {
            id: EntityId(402), // enters trigger_teleport
            origin: vec3(0.0, -600.0, 16.0),
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            velocity: vec3(0.0, 0.0, 0.0),
            on_ground: true,
            is_player: true,
            is_monster: false,
            is_flying_or_swimming: false,
            is_grenade: false,
            has_flight_powerup: false,
            immune_to_laser: false,
            alive: true,
        },
    ];

    let mut replay_writer = ReplayStreamWriter::new();
    let mut recorded_snapshots: Vec<UnifiedSnapshot> = Vec::new();
    let mut foodcube_spawned = false;
    let mut laser_bounced = false;
    let mut ripper_bounced = false;
    let mut zombie_knocked_down = false;
    let mut gladiator_locked_pos1: Option<Vec3> = None;
    let mut gladiator_fired_prelocked = false;
    let mut kex_bot_decided = false;
    let mut q3_bot_decided = false;
    let mut laser_beam_ticked = false;
    let mut teleporter_fired = false;
    let mut horde_wave_spawned = false;
    let mut start_open_portal_closed = false;

    let mut plat_ltime = 0.0f32;
    for tick in 0..30u32 {
        let time_secs = 1.0 + tick as f32 * 0.1;

        // A. Step all 7 heterogeneous locomotion actors in ONE UnifiedWorld
        {
            let w = shared_world.borrow();
            for (idx, (_, prof, _)) in profiles.iter().enumerate() {
                step_character(&*w, &mut loc_states[idx], &move_input, prof);
            }
        }

        // B. Step transactional rotating + translating pusher platform carrying 3 era riders
        let pusher_res = {
            let mut w = shared_world.borrow_mut();
            step_pusher(
                &mut w,
                &PusherMotion {
                    pusher_id: plat_id,
                    submodel_id: plat_sm_id,
                    linear_velocity: vec3(40.0, 0.0, 20.0),
                    angular_velocity: vec3(0.0, 50.0, 0.0),
                    dt: 0.1,
                },
                &mut plat_ltime,
                &PusherProfile::default(),
                &mut plat_riders,
                |_, _| BlockedResponse::default(),
            )
        };
        assert!(
            pusher_res.blocked_by.is_none() && !pusher_res.rolled_back,
            "rotating/translating pusher must succeed"
        );

        // C. Step unified ProjectileWorld (Trap settle+chew->foodcube + bouncing laser/ripper)
        let psum = {
            let w = shared_world.borrow();
            pworld.step(&*w, &mut combat_targets, time_secs, 0.1)
        };
        if !psum.foodcubes.is_empty() {
            foodcube_spawned = true;
        }
        if let Some(lp) = pworld.get(laser_pid) {
            if lp.state.bounces > 0 {
                laser_bounced = true;
            }
        }
        if let Some(rp) = pworld.get(ripper_pid) {
            if rp.state.bounces > 0 {
                ripper_bounced = true;
            }
        }

        // D. Tick Hero inventory (Q3 armor decays above 100 while Q1 Red & Q2 Combat stay constant)
        let mut hero_hp = hero.health;
        hero.inventory.tick(0.1, &mut hero_hp, 100.0);

        // E. Step AI & Bots (Zombie inpain knockdown on tick 1 + Gladiator pre-locked pos1 + Charmed Ally + KEX + Q3)
        if tick == 1 {
            let mut zev = Vec::new();
            actors.apply_damage(ActorDamageInput::new(zombie_id, 30), &mut zev);
            if zev
                .iter()
                .any(|e| matches!(e, ActorEvent::ZombieKnockedDown { .. }))
            {
                zombie_knocked_down = true;
            }
        }
        // Player strafes away in Y as soon as Gladiator emits `PreLockRailLocked`!
        let player_y = if gladiator_locked_pos1.is_some() {
            340.0
        } else {
            200.0
        };
        let player_snap = ParticipantSnapshot {
            id: hero.id,
            faction: FactionId::PLAYER,
            owner: None,
            origin: vec3(0.0, player_y, 24.0),
            view_ofs_z: 22.0,
            alive: true,
            invisible: false,
            carrying_flag: false,
            recently_fired: false,
        };
        let aev = {
            let w = shared_world.borrow();
            actors.step(&w, &[player_snap], 0.1)
        };
        for e in &aev {
            match e {
                ActorEvent::PreLockRailLocked {
                    actor, locked_pos1, ..
                } if *actor == gladiator_id && gladiator_locked_pos1.is_none() => {
                    gladiator_locked_pos1 = Some(*locked_pos1);
                }
                ActorEvent::PreLockRailFired {
                    actor, locked_pos1, ..
                } if *actor == gladiator_id => {
                    // Pre-locked `pos1` must preserve original y=200 despite player strafing to y=340!
                    if (locked_pos1.y - 200.0).abs() < 1.0 {
                        gladiator_fired_prelocked = true;
                    }
                }
                ActorEvent::BotDecision { actor, .. } if *actor == kex_bot_id => {
                    kex_bot_decided = true;
                }
                ActorEvent::BotDecision { actor, .. } if *actor == q3_bot_id => {
                    q3_bot_decided = true;
                }
                _ => {}
            }
        }

        // F. Step Movers (`START_OPEN` door + `func_object`)
        {
            let mut w = shared_world.borrow_mut();
            let mut dummy_riders = Vec::new();
            let _mev = movers.step(&mut w, &mut dummy_riders, 0.1);
            if !w.areas_connected(1, 2) {
                start_open_portal_closed = true;
            }
        }

        // G. Step Triggers (`target_laser` + `trigger_teleport`)
        let tev = triggers.step(&mut trigger_occs, 0.1);
        if tev
            .iter()
            .any(|e| matches!(e, WorldTriggerEvent::LaserBeamTick { .. }))
        {
            laser_beam_ticked = true;
        }
        if tev
            .iter()
            .any(|e| matches!(e, WorldTriggerEvent::Teleported { .. }))
        {
            teleporter_fired = true;
        }

        // H. Step 4-controller ObjectivePipeline
        let mdirs = modes.step(0.1);
        if mdirs
            .iter()
            .any(|d| matches!(d, ModeDirective::SpawnHordeWave { wave_number: 1, .. }))
        {
            horde_wave_spawned = true;
        }

        // I. Run Concurrent Multi-Language Guest Supervisor on tick 0
        if tick == 0 {
            let report = supervisor.step_tick(0.1).expect("guest supervisor tick");
            assert!(report.replaced_base_simulation);
            let exec_order: Vec<(&str, GuestLanguage, ModCompositionMode)> = report
                .executed_mods
                .iter()
                .map(|m| (m.mod_id.as_str(), m.language, m.composition))
                .collect();
            assert_eq!(
                exec_order,
                vec![
                    (
                        "grand-qc-observe",
                        GuestLanguage::QuakeC,
                        ModCompositionMode::Observe
                    ),
                    (
                        "grand-qc-transform",
                        GuestLanguage::QuakeC,
                        ModCompositionMode::Transform
                    ),
                    (
                        "grand-q2-cabi-transform",
                        GuestLanguage::Q2NativeSo,
                        ModCompositionMode::Transform
                    ),
                    (
                        "grand-q3-qvm-replace",
                        GuestLanguage::Q3Qvm,
                        ModCompositionMode::Replace
                    ),
                ]
            );
            // Observer could not mutate authoritative entity; chained Transform+Replace mutations took effect:
            // Health: 100 + 15 (QC) + 30 (Q2 C-ABI) + 11 (Q3 QVM) = 156; Armor: 100 + 25 = 125; effects = 0x77;
            // Q2 C-ABI trace snapped z from 120 down onto floor z=24 (since mins.z = -24)!
            assert!(report.executed_mods[0].mutated_entities.is_empty());
            let e1 = supervisor.entities().get(1).expect("shared entity 1");
            assert_eq!(e1.health, 156.0);
            assert_eq!(e1.armor, 125.0);
            assert_eq!(e1.effects, 0x77);
            assert!((e1.origin[2] - 24.0).abs() < 0.25);
            // Every guest VM emitted real UnifiedWorld traces + prints!
            assert!(report
                .events
                .iter()
                .filter(|ev| matches!(ev, GuestHostEvent::TracePerformed { fraction, .. } if *fraction < 1.0))
                .count()
                >= 4);
        }

        // J. Capture live mixed-era UnifiedSnapshot into `QUNI` replay stream
        let mut snap_entities: Vec<UnifiedEntity> = loc_states
            .iter()
            .enumerate()
            .map(|(i, st)| UnifiedEntity {
                number: st.entity.0,
                era: profiles[i].2,
                origin: [st.origin.x, st.origin.y, st.origin.z],
                angles: [st.view_angles.x, st.view_angles.y, st.view_angles.z],
                model_index: 1 + i as u32,
                frame: tick,
                skin: 0,
                effects: if i == 0 {
                    supervisor.entities().get(1).map_or(0, |e| e.effects)
                } else {
                    0
                },
                renderfx: 0,
                solid: 1,
                sound: 0,
                event: 0,
            })
            .collect();
        // Spawn a transient Q3 entity on ticks 1..=5 to exercise delta creation + removal!
        if (1..=5).contains(&tick) {
            snap_entities.push(UnifiedEntity {
                number: 777,
                era: EntityEra::Q3,
                origin: [500.0, tick as f32 * 10.0, 32.0],
                angles: [0.0, 90.0, 0.0],
                model_index: 42,
                frame: tick,
                skin: 1,
                effects: 0x10,
                renderfx: 0x02,
                solid: 1,
                sound: 3,
                event: 9,
            });
        }
        let snapshot = UnifiedSnapshot {
            sequence: tick + 1,
            timestamp_ms: 1000 + u64::from(tick) * 100,
            entities: snap_entities,
        };
        if let Some(prev) = recorded_snapshots.last() {
            replay_writer
                .write_delta(prev, &snapshot)
                .expect("write QUNI delta frame");
        } else {
            replay_writer
                .write_full(&snapshot)
                .expect("write QUNI full frame");
        }
        recorded_snapshots.push(snapshot);
    }

    // ------------------------------------------------------------------------
    // Verify ALL Cross-Category Assertions After Multi-Tick Coexistence!
    // ------------------------------------------------------------------------
    // 1. Spatial + START_OPEN door area portal toggled cleanly
    assert!(
        start_open_portal_closed,
        "START_OPEN door must close AreaPortalGraph upon reaching Top"
    );
    // 2. All 7 locomotion actors moved + rotating/translating platform carried all 3 riders
    for (idx, st) in loc_states.iter().enumerate() {
        assert!(
            st.origin.x > -800.0 + idx as f32 * 80.0 + 10.0,
            "actor {} ({}) must advance forward",
            idx,
            profiles[idx].0
        );
    }
    assert!(plat_riders
        .iter()
        .all(|r| r.origin.z > 48.0 && r.angles.y > 0.0));
    // 3. Multi-arsenal + stackable armor decay + cooked Trap foodcube + unlimited wallbounce laser/ripper
    let q1_red_after = hero
        .inventory
        .armor
        .layers()
        .iter()
        .find(|l| l.spec.kind_tag == armor_tags::Q1_RED)
        .unwrap()
        .points;
    let q2_combat_after = hero
        .inventory
        .armor
        .layers()
        .iter()
        .find(|l| l.spec.kind_tag == armor_tags::Q2_COMBAT)
        .unwrap()
        .points;
    let q3_shards_after = hero
        .inventory
        .armor
        .layers()
        .iter()
        .find(|l| l.spec.kind_tag == armor_tags::Q3_ARMOR)
        .unwrap()
        .points;
    assert!(q1_red_after > 0.0 && q2_combat_after > 0.0);
    assert!(
        q3_shards_after < 145.0,
        "Q3 shard layer must decay above 100 over 1.2s, got {q3_shards_after}"
    );
    // Continue stepping pworld until the cooked trap finishes settling, arming, chewing victim 201, and emitting foodcube
    let mut victim_lured = false;
    for extra in 0..90 {
        if !victim_lured {
            if let Some(tp) = pworld.get(trap_pid) {
                if tp.armed {
                    combat_targets[1].origin = vec3(
                        tp.state.origin.x + 18.0,
                        tp.state.origin.y,
                        tp.state.origin.z,
                    );
                    victim_lured = true;
                }
            }
        }
        let psum = {
            let w = shared_world.borrow();
            pworld.step(&*w, &mut combat_targets, 4.0 + extra as f32 * 0.1, 0.1)
        };
        if !psum.foodcubes.is_empty() {
            foodcube_spawned = true;
            break;
        }
    }
    assert!(
        foodcube_spawned,
        "3.2s cooked Xatrix Trap must chew victim and spawn foodcube"
    );
    assert!(laser_bounced, "Hipnotic laser must bounce off bounce wall");
    assert!(
        ripper_bounced,
        "Xatrix ion ripper must bounce off bounce wall"
    );
    // 4. AI, Bots, Movers, Triggers, Multi-Objective Pipeline
    assert!(zombie_knocked_down, "Q1 Zombie must enter inpain knockdown");
    assert!(
        gladiator_fired_prelocked,
        "Q2 Gladiator must fire railgun at pre-locked pos1 (locked={gladiator_locked_pos1:?}, glad={:?})",
        actors.actor(gladiator_id).map(|g| (g.origin, g.target, g.alive))
    );
    assert!(
        actors.actor(charmed_id).unwrap().target != Some(hero.id),
        "Charmed Ally must never target its owner"
    );
    assert!(kex_bot_decided, "KEX .nav bot must emit BotDecision");
    assert!(q3_bot_decided, "Q3 fuzzy bot must emit BotDecision");
    assert!(
        movers.mover(func_obj_id).unwrap().origin.z < 220.0,
        "Q2 func_object must fall under gravity"
    );
    assert!(laser_beam_ticked, "target_laser must tick and hit occupant");
    assert!(teleporter_fired, "trigger_teleport must teleport occupant");
    assert!(horde_wave_spawned, "HordeController must spawn Wave 1");

    // Dispatch live events across ALL 4 coexisting ObjectivePipeline controllers:
    let coop_dirs = modes.dispatch(&ModeEvent::Kill {
        attacker: Some(hero.id),
        victim: zombie_id,
        victim_team: TeamSide::Neutral,
        attacker_team: TeamSide::Red,
        victim_is_monster: true,
    });
    assert!(coop_dirs.iter().any(|d| matches!(
        d,
        ModeDirective::AwardPlayerScore {
            reason: "coop_monster_kill",
            ..
        }
    )));
    let ctf_dirs = modes.dispatch(&ModeEvent::FlagTouched {
        player: hero.id,
        player_team: TeamSide::Red,
        flag_team: TeamSide::Blue,
    });
    assert!(ctf_dirs.iter().any(|d| matches!(
        d,
        ModeDirective::FlagStateChanged {
            flag_team: TeamSide::Blue,
            status: FlagStatus::Carried(p),
        } if *p == hero.id
    )));
    let ob_dirs = modes.dispatch(&ModeEvent::ObeliskDamaged {
        obelisk_team: TeamSide::Blue,
        attacker: hero.id,
        attacker_team: TeamSide::Red,
        damage: 2500,
    });
    assert!(ob_dirs
        .iter()
        .any(|d| matches!(d, ModeDirective::ObeliskDestroyed { .. })));

    // ------------------------------------------------------------------------
    // 5b. LOSSLESS `quake_persistence` UNIFIED WORLD SAVE/LOAD ROUNDTRIP
    // ------------------------------------------------------------------------
    let saved_hero_id = SavedActorId {
        slot: 1,
        generation: 1,
    };
    let e1_final = supervisor.entities().get(1).unwrap();
    let full_bodies = capture_full_bodies(&[CapturedBodyObservation {
        actor: saved_hero_id.clone(),
        body: Some(SavedBodyState {
            origin: (
                e1_final.origin[0] as f64,
                e1_final.origin[1] as f64,
                e1_final.origin[2] as f64,
            ),
            angles: (0.0, 0.0, 0.0),
            velocity: (0.0, 0.0, 0.0),
            bounds: [(-16.0, -16.0, -24.0), (16.0, 16.0, 32.0)],
            ground: None,
        }),
        attachment: None,
        link_count: Some(1),
        linked: None,
    }]);
    assert_eq!(full_bodies.len(), 1);

    let full_combat = capture_full_combat(&[(
        saved_hero_id.clone(),
        SavedCombatState {
            health: e1_final.health as f64,
            armor: ArmorState {
                regular: RegularArmor::Q1 {
                    points: q1_red_after as f64,
                    absorption: 0.8,
                    item: "item_armorInv".to_string(),
                },
                powered: PoweredProtection::Screen {
                    cells: hero.inventory.ammo.count(ammo_pools::CELLS) as f64,
                },
            },
            mass: 200.0,
            can_take_damage: true,
            invulnerable: true,
            team: Some("red".to_string()),
            no_knockback: Some(false),
        },
    )]);
    assert_eq!(full_combat.len(), 1);

    let full_inv = capture_full_inventories(&[(saved_hero_id.clone(), Vec::new())]);
    assert_eq!(full_inv.len(), 1);

    // Body / Combat / Inventory checkpoint codec roundtrips
    let body_cp = BodyCheckpoint {
        actor: saved_hero_id.clone(),
        link_count: 1,
    };
    assert_eq!(round_trip_body(&body_cp).expect("body rt"), body_cp);

    let combat_cp = CombatCheckpoint {
        actor: saved_hero_id.clone(),
    };
    assert_eq!(
        round_trip_combat(&combat_cp, e1_final.health, 200.0).expect("combat rt"),
        combat_cp
    );

    let inv_cp = InventoryCheckpoint {
        actor: saved_hero_id.clone(),
        entry_count: 3,
    };
    let inv_entries = vec![
        ("weapon_railgun".to_string(), 1.0, 1.0),
        ("weapon_bfg10k".to_string(), 1.0, 1.0),
        (
            "ammo_cells".to_string(),
            hero.inventory.ammo.count(ammo_pools::CELLS) as f64,
            200.0,
        ),
    ];
    let (rt_inv_cp, rt_inv_entries) =
        round_trip_inventory(&inv_cp, &inv_entries).expect("inventory rt");
    assert_eq!(rt_inv_cp, inv_cp);
    assert_eq!(rt_inv_entries, inv_entries);

    // Full SaveImage + QTSAVE5 container binary roundtrip
    let raw_value = quake_persistence::codec::encode_body(&body_cp);
    let image = SaveImage {
        schema_version: SCHEMA_VERSION,
        legacy_armor_layout: false,
        next_event_sequence: 12,
        actors: vec![ActorSlotCheckpoint {
            actor: saved_hero_id.clone(),
            lifetime: ActorLifetime::Active {
                owner: "unified-engine".to_string(),
                definition: "player".to_string(),
            },
        }],
        providers: vec![ProviderCheckpoint {
            provider: "concurrent-guest-supervisor".to_string(),
            schema: "guest:quakec+q2+q3".to_string(),
            version: 1,
            bytes: vec![0x51, 0x55, 0x4E, 0x49],
        }],
        bodies: vec![body_cp],
        combat: vec![combat_cp],
        inventories: vec![InventoryCheckpoint {
            actor: saved_hero_id.clone(),
            entry_count: 0,
        }],
        thinks: Vec::new(),
        raw: raw_value,
    };
    let rt_image = round_trip_image(&image).expect("SaveImage roundtrip");
    assert_eq!(rt_image.schema_version, SCHEMA_VERSION);
    assert_eq!(rt_image.actors, image.actors);
    assert_eq!(rt_image.providers, image.providers);
    assert_eq!(rt_image.bodies, image.bodies);
    assert_eq!(rt_image.combat, image.combat);
    assert_eq!(rt_image.inventories, image.inventories);

    let payload_bytes = encode_checkpoint_value(&quake_persistence::save_image_to_json(&image))
        .expect("encode checkpoint payload");
    let header = SaveHeader {
        map: "grand_coexistence_arena".to_string(),
        content: "unified-anthology".to_string(),
    };
    let container_bytes = encode_container(&header, &payload_bytes);
    let decoded_container = decode_container(&container_bytes).expect("decode QTSAVE5");
    assert_eq!(decoded_container.header.map, "grand_coexistence_arena");
    assert_eq!(decoded_container.header.content, "unified-anthology");
    assert_eq!(
        round_trip_container(&header, &payload_bytes).expect("container rt"),
        payload_bytes
    );
    let reparsed_val =
        decode_checkpoint_value(&decoded_container.payload).expect("decode payload value");
    let reparsed_img =
        quake_persistence::parse_save_image(&reparsed_val).expect("reparse SaveImage");
    assert_eq!(reparsed_img.actors, image.actors);
    assert_eq!(reparsed_img.providers, image.providers);

    // ------------------------------------------------------------------------
    // 5c. LOSSLESS `quake_network::unified_snapshot_codec` (`QUNI`) FULL + DELTA
    //     REPLAY STREAM ROUNDTRIP!
    // ------------------------------------------------------------------------
    let replay_bytes = replay_writer.into_bytes();
    assert_eq!(&replay_bytes[0..4], &REPLAY_MAGIC);

    // Verify individual full & delta encode/decode parity
    let full0_wire = encode_full_snapshot(&recorded_snapshots[0]).expect("encode full0");
    assert_eq!(
        decode_full_snapshot(&full0_wire).expect("decode full0"),
        recorded_snapshots[0]
    );
    let delta01_wire =
        encode_delta_snapshot(&recorded_snapshots[0], &recorded_snapshots[1]).expect("delta 0->1");
    assert!(
        delta01_wire.len() < full0_wire.len(),
        "delta frame ({}) should be smaller than full snapshot ({})",
        delta01_wire.len(),
        full0_wire.len()
    );
    assert_eq!(
        decode_delta_snapshot(&recorded_snapshots[0], &delta01_wire).expect("decode delta 0->1"),
        recorded_snapshots[1]
    );

    // Verify frame kinds (1 Full followed by 29 Deltas)
    let frame_reader = ReplayStreamReader::new(&replay_bytes).expect("open QUNI reader");
    assert_eq!(frame_reader.version(), REPLAY_VERSION);
    let frames: Vec<_> = frame_reader
        .collect::<Result<Vec<_>, _>>()
        .expect("read all QUNI frames");
    assert_eq!(frames.len(), 30);
    assert_eq!(frames[0].kind, ReplayFrameKind::Full);
    assert!(frames[1..].iter().all(|f| f.kind == ReplayFrameKind::Delta));

    // Reconstruct every single tick from the `QUNI` stream and assert exact equality!
    let reconstructed: Vec<UnifiedSnapshot> = ReplayStreamReader::new(&replay_bytes)
        .expect("reopen QUNI reader")
        .into_snapshots()
        .collect::<Result<Vec<_>, _>>()
        .expect("reconstruct all snapshots");
    assert_eq!(reconstructed, recorded_snapshots);
    // Confirm entity 777 appeared in tick 2..6 and was cleanly removed by tick 7!
    assert!(reconstructed[1].entities.iter().any(|e| e.number == 777));
    assert!(!reconstructed[6].entities.iter().any(|e| e.number == 777));

    (replay_bytes, container_bytes)
}

#[test]
fn grand_cross_category_coexistence_single_world_and_multi_tick() {
    let (replay_bytes, container_bytes) = run_grand_coexistence_simulation();
    assert!(replay_bytes.starts_with(&REPLAY_MAGIC));
    assert!(container_bytes.starts_with(b"QTSAVE5\n"));
}

#[test]
fn grand_coexistence_replay_and_persistence_are_bit_deterministic() {
    let (replay_a, save_a) = run_grand_coexistence_simulation();
    let (replay_b, save_b) = run_grand_coexistence_simulation();
    assert_eq!(
        replay_a, replay_b,
        "QUNI mixed-era replay stream must be bit-for-bit deterministic"
    );
    assert_eq!(
        save_a, save_b,
        "QTSAVE5 unified world container must be bit-for-bit deterministic"
    );
}
