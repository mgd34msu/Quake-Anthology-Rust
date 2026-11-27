// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC builtin tables + the pure-builtin registry/dispatch.
//! Port of `src/compat/qc/builtins.ts` (`createQcBuiltins` numbers
//! without host services).
//!
//! `pr_cmds.c` builtin numbers plus the rerelease `ex_*` family.
//! Rerelease gamecode shares the NetQuake ABI; its signature is the
//! named `ex_*` builtins (`ex_centerprint` declared, `centerprint`
//! absent as a numbered builtin).
//!
//! The pure numbered builtins (`makevectors` … `extension`) are
//! implemented here with the TS donor `NumericOperations` profile:
//! f64 arithmetic, f32 only at word boundaries. Entity builtins
//! (`find` 18, `next` 47) need the entity hooks; the host-supplied map
//! (`services.host`) carries per-host handler bodies installed into
//! `host_numbered`/`host_named` at creation. Unbound numbers report
//! `unbound builtin {name} ({n|named})` exactly like TS.

use crate::qc_machine::{QcFault, QcFunction, QcMachine};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// `prepareEntities` hook: runs before every `find`/`next` call.
pub type QcPrepareEntitiesFn = std::rc::Rc<dyn Fn(&mut QcMachine)>;

/// Caller-supplied entity hooks (`isFreeEntity` / `prepareEntities` in TS).
pub struct EntityHooks {
    /// Slot → free (source-slot lifetime storage).
    pub free_entity: Box<dyn Fn(usize) -> bool>,
    /// Runs before every `find`/`next` call (actor-row borrow sync).
    pub prepare_entities: Option<QcPrepareEntitiesFn>,
}

/// Host-supplied builtin handler (`services.host` entries): the called
/// machine is passed by the dispatcher.
pub type QcHostHandler = Rc<dyn Fn(&mut QcMachine) -> Result<(), QcFault>>;

/// Pure-builtin registry (`createQcBuiltins` with the `services.host`
/// merge).
#[derive(Default)]
pub struct QcBuiltinRegistry {
    /// Host ABI kind (strictly isolates Classic NetQuake `#1..=#78` from
    /// QuakeWorld and 2021 Quake Rerelease `#79..=#92`).
    pub kind: QcHostKind,
    /// Bound numbered builtins.
    pub numbered: HashSet<i32>,
    /// Bound named builtins (none in the pure set; the host layer adds
    /// the `ex_*` family).
    pub named: HashSet<String>,
    pub(crate) random: Option<Box<dyn FnMut() -> u32>>,
    pub(crate) extensions: HashSet<String>,
    pub(crate) entity_hooks: Option<EntityHooks>,
    pub(crate) host_numbered: HashMap<i32, QcHostHandler>,
    pub(crate) host_named: HashMap<String, QcHostHandler>,
}

impl std::fmt::Debug for QcBuiltinRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QcBuiltinRegistry")
            .field("kind", &self.kind)
            .field("numbered", &self.numbered)
            .field("named", &self.named)
            .field("extensions", &self.extensions)
            .finish_non_exhaustive()
    }
}

/// `create_builtins(random, extensions, kind, entity_hooks, host,
/// host_handlers)`: binds the pure numbered set plus the `services.host`
/// merge (TS `createQcBuiltins`). `entity_hooks` gates `find`/`next`
/// (18/47) like TS's `isFreeEntity` check; `host` installs `services.host`
/// entries (numbered and `ex_*` named bindings by name); `host_handlers`
/// supplies the dispatchable handler bodies keyed by builtin name.
pub fn create_builtins(
    random: Option<Box<dyn FnMut() -> u32>>,
    extensions: HashSet<String>,
    kind: QcHostKind,
    entity_hooks: Option<EntityHooks>,
    host: &HashSet<String>,
    host_handlers: HashMap<String, QcHostHandler>,
) -> QcBuiltinRegistry {
    let mut numbered: HashSet<i32> = [
        1, 6, 9, 10, 11, 12, 13, 26, 27, 28, 29, 30, 31, 36, 37, 38, 43, 51,
    ]
    .into_iter()
    .collect();
    if random.is_some() {
        numbered.insert(7);
    }
    match kind {
        QcHostKind::NetQuake => {
            // Classic WinQuake `pr_cmds.c:1831-1933` strictly defines builtins
            // `#1..=#78` (`pr_numbuiltins = 79`). Builtin numbers `>= 79` fault
            // with `"Bad builtin call number"` (`WinQuake/pr_exec.c:629`).
        }
        QcHostKind::QuakeWorld => {
            numbered.insert(81);
            numbered.insert(99);
        }
        QcHostKind::Rerelease => {
            // 2021 Quake Rerelease numbered builtins `#79..=#92` plus `#99` (`checkextension`).
            for n in 79..=92 {
                numbered.insert(n);
            }
            numbered.insert(99);
        }
    }
    if entity_hooks.is_some() {
        numbered.insert(18);
        numbered.insert(47);
    }
    let mut named: HashSet<String> = HashSet::new();
    let mut host_numbered: HashMap<i32, QcHostHandler> = HashMap::new();
    let mut host_named: HashMap<String, QcHostHandler> = HashMap::new();
    for requirement in qc_host_requirements(kind) {
        if host.contains(&requirement.name) || host_handlers.contains_key(&requirement.name) {
            match requirement.number {
                Some(number) => {
                    numbered.insert(number as i32);
                    if let Some(handler) = host_handlers.get(&requirement.name) {
                        host_numbered.insert(number as i32, Rc::clone(handler));
                    }
                }
                None => {
                    named.insert(requirement.name.clone());
                    if let Some(handler) = host_handlers.get(&requirement.name) {
                        host_named.insert(requirement.name.clone(), Rc::clone(handler));
                    }
                }
            }
        }
    }
    QcBuiltinRegistry {
        kind,
        numbered,
        named,
        random,
        extensions,
        entity_hooks,
        host_numbered,
        host_named,
    }
}

/// A builtin requirement not satisfied by the registry
/// (`MissingBuiltin`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingBuiltin {
    pub function_index: usize,
    pub name: String,
    pub number: Option<i32>,
}

/// `missingBuiltins()`: bound functions without a bound builtin.
pub fn missing_builtins(
    functions: &[QcFunction],
    builtins: &QcBuiltinRegistry,
) -> Vec<MissingBuiltin> {
    let mut missing = Vec::new();
    for function in functions {
        match function.builtin {
            Some(crate::qc_machine::QcBuiltinFn::Numbered(number))
                if !builtins.numbered.contains(&number) =>
            {
                missing.push(MissingBuiltin {
                    function_index: function.index,
                    name: function.name.clone(),
                    number: Some(number),
                });
            }
            Some(crate::qc_machine::QcBuiltinFn::Named)
                if !builtins.named.contains(&function.name) =>
            {
                missing.push(MissingBuiltin {
                    function_index: function.index,
                    name: function.name.clone(),
                    number: None,
                });
            }
            _ => {}
        }
    }
    missing
}

const PI: f64 = std::f64::consts::PI;

fn store(value: f64) -> f64 {
    // TS `NumericOperations.store` (always binary32).
    (value as f32) as f64
}

/// `length(machine, vector)`: `squareRoot(x^2 + y^2 + z^2)` with the donor
/// (pure f64) numeric profile; `returnFloat` stores the f32 word.
fn length_of(vector: [f32; 3]) -> f64 {
    (vector[0] as f64 * vector[0] as f64
        + vector[1] as f64 * vector[1] as f64
        + vector[2] as f64 * vector[2] as f64)
        .sqrt()
}

/// `yaw(vector)`: truncated degrees, +360 when negative.
fn yaw_of(vector: [f32; 3]) -> f64 {
    let (x, y) = (vector[0], vector[1]);
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let angle = ((y as f64).atan2(x as f64) * 180.0 / PI).trunc();
    if angle < 0.0 {
        angle + 360.0
    } else {
        angle
    }
}

fn normalize(machine: &mut QcMachine) -> Result<(), QcFault> {
    let value = machine.arg_vector(0)?;
    let magnitude = length_of(value);
    let inverse = if magnitude == 0.0 {
        0.0
    } else {
        1.0 / magnitude
    };
    machine.return_vector([
        (value[0] as f64 * inverse) as f32,
        (value[1] as f64 * inverse) as f32,
        (value[2] as f64 * inverse) as f32,
    ]);
    Ok(())
}

fn length(machine: &mut QcMachine) -> Result<(), QcFault> {
    let value = machine.arg_vector(0)?;
    machine.return_float(length_of(value) as f32);
    Ok(())
}

fn yaw(machine: &mut QcMachine) -> Result<(), QcFault> {
    let value = machine.arg_vector(0)?;
    machine.return_float(yaw_of(value) as f32);
    Ok(())
}

fn make_vectors(machine: &mut QcMachine) -> Result<(), QcFault> {
    let angles = machine.arg_vector(0)?;
    let y = angles[1] as f64 * PI / 180.0;
    let p = angles[0] as f64 * PI / 180.0;
    let r = angles[2] as f64 * PI / 180.0;
    let sy = store(y.sin());
    let cy = store(y.cos());
    let sp = store(p.sin());
    let cp = store(p.cos());
    let sr = store(r.sin());
    let cr = store(r.cos());
    let forward = [cp * cy, cp * sy, -sp];
    let right = [
        (-sr * sp) * cy + cr * sy,
        (-sr * sp) * sy - cr * cy,
        -sr * cp,
    ];
    let up = [(cr * sp) * cy + sr * sy, (cr * sp) * sy - sr * cy, cr * cp];
    for (name, vector) in [("v_forward", forward), ("v_right", right), ("v_up", up)] {
        let offset = machine.global_offset(name)?;
        machine.set_float(offset, vector[0] as f32);
        machine.set_float(offset + 1, vector[1] as f32);
        machine.set_float(offset + 2, vector[2] as f32);
    }
    Ok(())
}

fn angles(machine: &mut QcMachine) -> Result<(), QcFault> {
    let value = machine.arg_vector(0)?;
    let (x, y, z) = (value[0] as f64, value[1] as f64, value[2] as f64);
    let pitch = if x == 0.0 && y == 0.0 {
        if z > 0.0 {
            90.0
        } else {
            270.0
        }
    } else {
        let forward = (x * x + y * y).sqrt();
        let angle = (z.atan2(forward) * 180.0 / PI).trunc();
        if angle < 0.0 {
            angle + 360.0
        } else {
            angle
        }
    };
    let yaw = yaw_of(value);
    machine.return_vector([pitch as f32, yaw as f32, 0.0]);
    Ok(())
}

fn round_away(machine: &mut QcMachine) -> Result<(), QcFault> {
    let value = machine.arg_float(0)? as f64;
    let target = if value > 0.0 {
        value + 0.5
    } else {
        value - 0.5
    };
    machine.return_float(target.trunc() as f32);
    Ok(())
}

fn floor_value(machine: &mut QcMachine) -> Result<(), QcFault> {
    let value = machine.arg_float(0)? as f64;
    machine.return_float(value.floor() as f32);
    Ok(())
}

fn ceil_value(machine: &mut QcMachine) -> Result<(), QcFault> {
    let value = machine.arg_float(0)? as f64;
    machine.return_float(value.ceil() as f32);
    Ok(())
}

fn abs_value(machine: &mut QcMachine) -> Result<(), QcFault> {
    let value = machine.arg_float(0)? as f64;
    machine.return_float(value.abs() as f32);
    Ok(())
}

/// TS `formatFloat`: `toFixed(1)` (half-away decimal rounding) padded to 5.
fn format_float(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    let scaled = value * 10.0;
    let rounded = if scaled >= 0.0 {
        (scaled + 0.5).floor()
    } else {
        (scaled - 0.5).ceil()
    };
    let mut text = format!("{:.1}", rounded / 10.0);
    if text.len() < 5 {
        text = format!("{:>5}", text);
    }
    text
}

fn ftos(machine: &mut QcMachine) -> Result<(), QcFault> {
    let value = machine.arg_float(0)? as f64;
    let text = if value == value.trunc() {
        if value == 0.0 {
            "0".to_string()
        } else {
            format!("{}", value.trunc())
        }
    } else {
        format_float(value)
    };
    let reference = machine.strings_mut().alloc_temp_string(&text)?;
    machine.return_int(reference);
    Ok(())
}

fn vtos(machine: &mut QcMachine) -> Result<(), QcFault> {
    let value = machine.arg_vector(0)?;
    let text = format!(
        "'{} {} {}'",
        format_float(value[0] as f64),
        format_float(value[1] as f64),
        format_float(value[2] as f64)
    );
    let reference = machine.strings_mut().alloc_temp_string(&text)?;
    machine.return_int(reference);
    Ok(())
}

fn poll_fail(machine: &mut QcMachine) -> Result<(), QcFault> {
    let text = machine.var_string(0)?;
    Err(machine.fail(&text))
}

fn obj_error(machine: &mut QcMachine) -> Result<(), QcFault> {
    let name = machine
        .function_name(machine.current_function())
        .unwrap_or("?");
    let text = machine.var_string(0)?;
    Err(machine.fail(&format!("OBJECT ERROR in {name}: {text}")))
}

fn extension(machine: &mut QcMachine) -> Result<(), QcFault> {
    let name = machine.arg_string(0)?;
    machine.return_float(if machine.builtin_extensions().contains(&name) {
        1.0
    } else {
        0.0
    });
    Ok(())
}

/// `find` (18): first non-free entity past `argInt(0)` (reference) whose
/// source-string field `argInt(1)` (field offset) equals `argString(2)`.
fn find(machine: &mut QcMachine) -> Result<(), QcFault> {
    prepare_entities(machine);
    let start = machine.entity_slot(machine.arg_int(0)? as i64)?;
    let field = machine.arg_int(1)? as usize;
    let match_text = machine.arg_string(2)?;
    let name = match machine.field_name_for_offset(field) {
        Some(name) => name.to_string(),
        None => return Err(machine.fail("find requires a source string field")),
    };
    for slot in (start + 1)..machine.entity_count() {
        if machine.builtin_is_free_entity(slot) == Some(true) {
            continue;
        }
        let reference = machine.entity_reference(slot)? as i64;
        let text = machine.entity_int(reference, &name)?;
        let value = machine
            .strings()
            .get(text)
            .map_err(|fault| machine.fail(&fault.message))?;
        if value == match_text {
            machine.return_int(machine.entity_reference(slot)? as i32);
            return Ok(());
        }
    }
    machine.return_int(0);
    Ok(())
}

/// `next` (47): first non-free entity past `argInt(0)` (reference).
fn next(machine: &mut QcMachine) -> Result<(), QcFault> {
    prepare_entities(machine);
    for slot in (machine.entity_slot(machine.arg_int(0)? as i64)? + 1)..machine.entity_count() {
        if machine.builtin_is_free_entity(slot) != Some(true) {
            machine.return_int(machine.entity_reference(slot)? as i32);
            return Ok(());
        }
    }
    machine.return_int(0);
    Ok(())
}

fn prepare_entities(machine: &mut QcMachine) {
    let prepare = machine
        .builtin_entity_hooks()
        .and_then(|hooks| hooks.prepare_entities.clone());
    if let Some(prepare) = prepare {
        prepare(machine);
    }
}

/// Classic WinQuake `pr_numbuiltins` (`WinQuake/pr_cmds.c:1933`): valid
/// Classic NetQuake builtin indices are strictly `1..=78`.
pub const CLASSIC_NETQUAKE_NUM_BUILTINS: i32 = 79;

/// Dispatch a bound numbered builtin (`callBuiltin`).
pub fn dispatch_numbered(machine: &mut QcMachine, number: i32) -> Result<(), QcFault> {
    if machine.builtins().kind == QcHostKind::NetQuake
        && !(1..CLASSIC_NETQUAKE_NUM_BUILTINS).contains(&number)
    {
        return Err(machine.fail("Bad builtin call number"));
    }
    // Host-supplied handlers (`services.host`) dispatch by number before
    // the pure set; unbound numbers fall through to the unbound error.
    if let Some(handler) = machine.builtin_host_numbered(number) {
        return handler(machine);
    }
    match number {
        1 => make_vectors(machine),
        6 | 28 | 31 => Ok(()),
        7 => {
            let draw = machine
                .builtin_random_slot()
                .as_mut()
                .expect("random builtin is only bound when exposed")();
            machine.return_float(((draw & 0x7fff) as f64 / 0x7fff as f64) as f32);
            Ok(())
        }
        9 => normalize(machine),
        10 => poll_fail(machine),
        11 => obj_error(machine),
        12 => length(machine),
        13 => yaw(machine),
        18 => find(machine),
        26 => ftos(machine),
        27 => vtos(machine),
        29 => {
            machine.set_trace_enabled(true);
            Ok(())
        }
        30 => {
            machine.set_trace_enabled(false);
            Ok(())
        }
        36 => round_away(machine),
        37 => floor_value(machine),
        38 => ceil_value(machine),
        43 => abs_value(machine),
        47 => next(machine),
        51 => angles(machine),
        // 2021 Quake Rerelease numbered builtins #79..#92.
        // Note: in QuakeWorld, #79=logfrag, #80=infokey, #81=stof, #82=multicast.
        79 => {
            // float() finaleFinished = #79
            machine.return_float(0.0);
            Ok(())
        }
        80 => {
            // void(entity client, string sample) localsound = #80
            Ok(())
        }
        81 => {
            if machine.strings().quakeworld() {
                let text = machine.arg_string(0)?;
                machine.return_float(quake_core::numeric::native_atof(&text) as f32);
            }
            // else: void draw_point(...) = #81 (debug draw no-op)
            Ok(())
        }
        // #82..#89: draw_line, draw_arrow, draw_ray, draw_circle, draw_bounds,
        // draw_worldtext, draw_sphere, draw_cylinder (debug draw no-ops)
        82..=89 => Ok(()),
        90 => {
            // float(entity playerEnt) CheckPlayerEXFlags = #90
            machine.return_float(0.0);
            Ok(())
        }
        91 => {
            // float(float movedist, vector goal) walkpathtogoal = #91 (PATH_ERROR = 0)
            machine.return_float(0.0);
            Ok(())
        }
        92 => {
            // float(entity bot, ...) bot_movetopoint / bot_followentity = #92
            machine.return_float(0.0);
            Ok(())
        }
        99 => extension(machine),
        other => Err(machine.fail(&format!("unbound builtin ({other})"))),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QcHostKind {
    #[default]
    NetQuake,
    QuakeWorld,
    Rerelease,
}

/// (number, name) from `hostNumbers` in `builtins.ts`.
pub const HOST_NUMBERS: &[(u32, &str)] = &[
    (2, "setorigin"),
    (3, "setmodel"),
    (4, "setsize"),
    (6, "break"),
    (8, "sound"),
    (11, "objerror"),
    (14, "spawn"),
    (15, "remove"),
    (16, "traceline"),
    (17, "checkclient"),
    (19, "precache_sound"),
    (20, "precache_model"),
    (21, "stuffcmd"),
    (22, "findradius"),
    (23, "bprint"),
    (24, "sprint"),
    (25, "dprint"),
    (28, "coredump"),
    (31, "eprint"),
    (32, "walkmove"),
    (34, "droptofloor"),
    (35, "lightstyle"),
    (40, "checkbottom"),
    (41, "pointcontents"),
    (44, "aim"),
    (45, "cvar"),
    (46, "localcmd"),
    (48, "particle"),
    (49, "changeyaw"),
    (52, "WriteByte"),
    (53, "WriteChar"),
    (54, "WriteShort"),
    (55, "WriteLong"),
    (56, "WriteCoord"),
    (57, "WriteAngle"),
    (58, "WriteString"),
    (59, "WriteEntity"),
    (67, "movetogoal"),
    (68, "precache_file"),
    (69, "makestatic"),
    (70, "changelevel"),
    (72, "cvar_set"),
    (73, "centerprint"),
    (74, "ambientsound"),
    (75, "precache_model"),
    (76, "precache_sound"),
    (77, "precache_file"),
    (78, "setspawnparms"),
];

/// 2021 Quake Rerelease numbered builtins `#79..=#92`.
pub const RERELEASE_NUMBERED: &[(u32, &str)] = &[
    (79, "finaleFinished"),
    (80, "localsound"),
    (81, "draw_point"),
    (82, "draw_line"),
    (83, "draw_arrow"),
    (84, "draw_ray"),
    (85, "draw_circle"),
    (86, "draw_bounds"),
    (87, "draw_worldtext"),
    (88, "draw_sphere"),
    (89, "draw_cylinder"),
    (90, "CheckPlayerEXFlags"),
    (91, "walkpathtogoal"),
    (92, "bot_movetopoint"),
];

/// Rerelease `ex_*` names (unnumbered).
pub const RERELEASE_NAMES: &[&str] = &[
    "ex_bprint",
    "ex_sprint",
    "ex_centerprint",
    "ex_finaleFinished",
    "ex_localsound",
    "ex_draw_point",
    "ex_draw_line",
    "ex_draw_arrow",
    "ex_draw_ray",
    "ex_draw_circle",
    "ex_draw_bounds",
    "ex_draw_worldtext",
    "ex_draw_sphere",
    "ex_draw_cylinder",
    "ex_bot_movetopoint",
    "ex_bot_followentity",
    "ex_CheckPlayerEXFlags",
    "ex_walkpathtogoal",
    "ex_prompt",
    "ex_promptchoice",
    "ex_clearprompt",
];

/// A builtin requirement: number (None for named) + name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcBuiltinRequirement {
    pub number: Option<u32>,
    pub name: String,
}

/// Host requirements for one host kind.
pub fn qc_host_requirements(kind: QcHostKind) -> Vec<QcBuiltinRequirement> {
    let mut requirements: Vec<QcBuiltinRequirement> = HOST_NUMBERS
        .iter()
        .filter(|(number, _)| kind != QcHostKind::QuakeWorld || *number != 48)
        .map(|(number, name)| QcBuiltinRequirement {
            number: Some(*number),
            name: name.to_string(),
        })
        .collect();
    if kind == QcHostKind::QuakeWorld {
        requirements.push(QcBuiltinRequirement {
            number: Some(79),
            name: "logfrag".to_string(),
        });
        requirements.push(QcBuiltinRequirement {
            number: Some(80),
            name: "infokey".to_string(),
        });
        requirements.push(QcBuiltinRequirement {
            number: Some(82),
            name: "multicast".to_string(),
        });
    }
    if kind == QcHostKind::Rerelease {
        for (number, name) in RERELEASE_NUMBERED {
            requirements.push(QcBuiltinRequirement {
                number: Some(*number),
                name: name.to_string(),
            });
        }
        requirements.push(QcBuiltinRequirement {
            number: Some(401),
            name: "setcolor".to_string(),
        });
        for name in RERELEASE_NAMES {
            requirements.push(QcBuiltinRequirement {
                number: None,
                name: name.to_string(),
            });
        }
    }
    requirements
}

/// Host kind for a loaded program, given its API kind and whether it
/// declares a named `ex_centerprint` builtin.
pub fn qc_host_kind(is_quakeworld_api: bool, has_ex_centerprint: bool) -> QcHostKind {
    if is_quakeworld_api {
        return QcHostKind::QuakeWorld;
    }
    if has_ex_centerprint {
        QcHostKind::Rerelease
    } else {
        QcHostKind::NetQuake
    }
}
