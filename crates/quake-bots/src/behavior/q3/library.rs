// SPDX-License-Identifier: GPL-2.0-or-later
//! Botlib behavior composition root. Port of `bots/behavior/q3/library.ts`.
//!
//! The Rust composition mirrors the TS shared session: one
//! `Rc<RefCell<BotLibVars>>` is shared with the logger and the
//! move-state host, one `BotScriptSources` is shared by the
//! weights, weapons, goals, chat and characters subcompositions
//! (held behind `Rc<RefCell<>>` so all five see the same parses
//! and weight-config identities), and `BotMoveStateStore` shares
//! the same variables handle. The `setup`/`loadMap`/`shutdown`
//! dispatches follow the TS order, and the checkpoint envelope
//! preserves the TS field order exactly.

use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use quake_persistence::save_value::SaveReader;

use crate::behavior::library::actions::{BotActionBuffer, BotActionHost};
use crate::behavior::library::call_steps::CallSteps;
use crate::behavior::library::character::{
    BotCharacterLibrary, BotCharacterLibraryOptions, CharacterDiagnostic, CharacterLog,
};
use crate::behavior::library::chat::{BotChatHost, BotChatLibrary, BotChatOptions, ChatDiagnostic};
use crate::behavior::library::genetic::{GeneticInput, GeneticSelectionResult};
use crate::behavior::library::goals::{
    BotGoalLibrary, GoalDiagnostic, GoalLibraryOptions, GoalWorld,
};
use crate::behavior::library::libvars::{BotLibVar, BotLibVars};
use crate::behavior::library::log::{BotLog, BotLogOptions, BotLogStream};
use crate::behavior::library::memory::{
    image_from_json, image_to_json, BotMemory, BotMemoryCapture, BotMemoryCheckpoint,
    BotMemoryOptions, BotMemoryRestore,
};
use crate::behavior::library::script_sources::BotScriptSources;
use crate::behavior::library::weapons::{
    WeaponAi, WeaponAiOptions, WeaponCapacityOption, WeaponDiagnostic, WeaponLoadResult,
};
use crate::behavior::library::weights::{BotRandom, WeightConfigStore};
use crate::behavior::q3::movement_state::{BotMoveStateHost, BotMoveStateStore};
use crate::legacy_script::preprocessor::ScriptGlobalDefines;

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn f32_or_panic(value: f64) -> f64 {
    if !value.is_finite() {
        panic!("Bot observation time must be finite");
    }
    value as f32 as f64
}

/// `Math.trunc` on the float32 libvar, then clamp below 1 to 32
/// (TS `capacity`).
fn lib_capacity(variables: &Rc<RefCell<BotLibVars<'static>>>, name: &str) -> i32 {
    let value = variables.borrow_mut().value(name, "32") as f64;
    let truncated = f(value).trunc() as i64;
    if truncated < 1 {
        variables.borrow_mut().set(name, "32");
        return 32;
    }
    // Source truncates via `as` cast of the float; values are
    // already within int range for legitimate configs.
    truncated as i32
}

/// Host surface for `BotLibrary` construction.
pub trait SourceBotLibraryHost {
    fn files(&self) -> Rc<dyn Fn(&str) -> Option<Vec<u8>>>;
    fn random(&self) -> Rc<RefCell<dyn BotRandom>>;
    fn debug(&self) -> bool;
    fn milliseconds(&self) -> f64;
    fn print(&self, severity: u8, text: &str);
    fn client_command(&self, client: usize, command: &str);
    fn open_log(&self, filename: &str) -> Result<Box<dyn BotLogStream + 'static>, String>;
    fn resume_log(
        &self,
        filename: &str,
        position: i64,
    ) -> Option<Result<Box<dyn BotLogStream + 'static>, String>>;
}

pub struct SourceBotLibraryOptions {
    pub files: Rc<dyn Fn(&str) -> Option<Vec<u8>>>,
    pub random: Rc<RefCell<dyn BotRandom>>,
    pub debug: bool,
    pub print: Rc<dyn Fn(u8, &str)>,
    pub client_command: Rc<dyn Fn(usize, &str)>,
    pub open_log: Rc<dyn Fn(&str) -> Result<Box<dyn BotLogStream + 'static>, String>>,
    pub resume_log:
        Option<Rc<dyn Fn(&str, i64) -> Result<Box<dyn BotLogStream + 'static>, String>>>,
}

pub(crate) struct LibraryMoveHost {
    variables: Rc<RefCell<BotLibVars<'static>>>,
    print: Rc<dyn Fn(u8, &str)>,
    time: Rc<Cell<f64>>,
}

impl BotMoveStateHost for LibraryMoveHost {
    fn time(&self) -> f64 {
        self.time.get()
    }
    fn print(&self, severity: u8, text: &str) {
        (self.print)(severity, text);
    }
    fn lib_var(&self, name: &str, default_value: &str) -> BotLibVar {
        self.variables
            .borrow_mut()
            .get_or_create(name, default_value)
    }
}

/// Chat/action host for the TS `commands` object: forwards client
/// commands to the game host and diagnostics to `print` with the
/// TS severity mapping (warning 2, error/fatal 3, otherwise 1).
struct LibraryChatHost {
    random: Rc<RefCell<dyn BotRandom>>,
    time: Rc<Cell<f64>>,
    print: Rc<dyn Fn(u8, &str)>,
    client_command: Rc<dyn Fn(usize, &str)>,
}

impl BotActionHost for LibraryChatHost {
    fn client_command(&self, client: usize, command: &str) -> CallSteps<()> {
        (self.client_command)(client, command);
        CallSteps::done(())
    }
}

impl BotChatHost for LibraryChatHost {
    fn next_random(&self) -> i64 {
        self.random.borrow_mut().next_int()
    }

    fn time(&self) -> f64 {
        self.time.get()
    }

    fn report(&self, diagnostic: &ChatDiagnostic) {
        let severity = match diagnostic.severity.as_str() {
            "warning" => 2,
            "error" | "fatal" => 3,
            _ => 1,
        };
        (self.print)(severity, &diagnostic.message);
    }
}

/// Characters dump sink backed by the shared bot log.
impl CharacterLog for Rc<RefCell<BotLog<'static>>> {
    fn write(&self, text: &str) {
        self.borrow_mut().write(text);
    }

    fn file_pointer_present(&self) -> bool {
        self.borrow().file_present()
    }
}

pub struct BotLibrary {
    pub variables: Rc<RefCell<BotLibVars<'static>>>,
    pub sources: Rc<RefCell<BotScriptSources>>,
    log_time: Rc<Cell<f64>>,
    print: Rc<dyn Fn(u8, &str)>,
    open_log: Box<dyn Fn(&str) -> Result<Box<dyn BotLogStream + 'static>, String> + 'static>,
    resume_log:
        Option<Box<dyn Fn(&str, i64) -> Result<Box<dyn BotLogStream + 'static>, String> + 'static>>,
    random: Rc<RefCell<dyn BotRandom>>,
    debug: bool,
    log_closed: bool,
    pub log: Rc<RefCell<BotLog<'static>>>,
    pub weights: Rc<RefCell<WeightConfigStore>>,
    pub characters: BotCharacterLibrary<'static>,
    pub actions: BotActionBuffer<'static>,
    pub chat: BotChatLibrary<'static>,
    pub weapons: WeaponAi<'static>,
    pub goals: BotGoalLibrary<'static>,
    pub move_states: BotMoveStateStore<LibraryMoveHost>,
    initialized: bool,
    closed: bool,
}

impl BotLibrary {
    /// `options.engine.print`: forward text to the print host
    /// (severity 1).
    pub fn engine_print(&self, text: &str) {
        (self.print)(1, text);
    }

    /// Inert hosts: no files, no output, no logs; for contexts that
    /// compose the library but do not yet drive it.
    pub fn new_inert() -> Self {
        struct InertRandom;
        impl crate::behavior::library::weights::BotRandom for InertRandom {
            fn next_int(&mut self) -> i64 {
                0
            }
        }
        let options = SourceBotLibraryOptions {
            files: std::rc::Rc::new(|_| None),
            random: std::rc::Rc::new(std::cell::RefCell::new(InertRandom)),
            debug: false,
            print: std::rc::Rc::new(|_, _| {}),
            client_command: std::rc::Rc::new(|_, _| {}),
            open_log: std::rc::Rc::new(|_| Err("inert library".to_string())),
            resume_log: None,
        };
        BotLibrary::new(options)
    }

    pub fn new(options: SourceBotLibraryOptions) -> Self {
        let print: Rc<dyn Fn(u8, &str)> = options.print.clone();
        let print_for_host: Rc<dyn Fn(u8, &str)> = print.clone();
        let files = options.files.clone();
        let random = options.random.clone();
        let debug = options.debug;

        // Leak a central heap for libvars with 'static lifetime.
        let variables_memory: &'static mut BotMemory<'static> =
            Box::leak(Box::new(BotMemory::new(BotMemoryOptions {
                host: None,
                debug: None,
            })));
        let variables = Rc::new(RefCell::new(BotLibVars::new(variables_memory)));
        // globals owns its own heap; sources owns its own.
        let globals_memory = BotMemory::new(BotMemoryOptions {
            host: None,
            debug: None,
        });
        let globals = ScriptGlobalDefines::new(globals_memory);
        let sources_memory = BotMemory::new(BotMemoryOptions {
            host: None,
            debug: None,
        });
        let print_rc: Rc<dyn Fn(i32, &str)> = {
            let p = print.clone();
            Rc::new(move |severity: i32, text: &str| {
                let sev = severity as u8;
                p(sev, text);
            })
        };
        let common_print: Rc<dyn Fn(&str)> = {
            let p = print.clone();
            Rc::new(move |text: &str| p(1, text))
        };
        let sources = BotScriptSources::new(
            files.clone(),
            globals,
            print_rc.clone(),
            common_print,
            sources_memory,
            None,
        );
        // One shared sources instance feeds every subcomposition,
        // mirroring the single TS `BotScriptSources`.
        let sources = Rc::new(RefCell::new(sources));

        let log_time = Rc::new(Cell::new(0.0));
        let log_variables: Rc<RefCell<BotLibVars<'static>>> = variables.clone();
        // BotLog expects &'static dyn Fn for print/open_file.
        // Leak the Rc closures to 'static for this composition root.
        let print_leaked: &'static dyn Fn(u8, &str) = Box::leak(Box::new({
            let p = print.clone();
            move |severity: u8, text: &str| p(severity, text)
        }));
        let open_log_rc: Rc<dyn Fn(&str) -> Result<Box<dyn BotLogStream + 'static>, String>> =
            options.open_log.clone();
        let open_log_leaked: &'static dyn Fn(
            &str,
        )
            -> Result<Box<dyn BotLogStream + 'static>, String> =
            Box::leak(Box::new(move |name: &str| open_log_rc(name)));
        let resume_leaked: Option<
            &'static dyn Fn(&str, i64) -> Result<Box<dyn BotLogStream + 'static>, String>,
        > = match &options.resume_log {
            Some(resume) => {
                let resume_rc = resume.clone();
                Some(Box::leak(Box::new(move |name: &str, pos: i64| {
                    resume_rc(name, pos)
                })))
            }
            None => None,
        };
        // Unleak sizes are fine; store original open_log box for shutdown.
        let log = Rc::new(RefCell::new(BotLog::new(BotLogOptions {
            variables: log_variables,
            time: 0.0,
            print: print_leaked,
            open_file: open_log_leaked,
            resume_file: resume_leaked,
        })));

        // Weights store, shared by weapons + goals in the TS session;
        // the Rust weights layer holds its own heap behind Rc.
        let weights_reload: Rc<dyn Fn() -> bool> = {
            let variables = variables.clone();
            Rc::new(move || variables.borrow_mut().get_value("bot_reloadcharacters") != 0.0)
        };
        let weights = Rc::new(RefCell::new(
            WeightConfigStore::new(
                BotMemory::new(BotMemoryOptions {
                    host: None,
                    debug: None,
                }),
                Some(weights_reload),
                Some(print_rc),
                None,
                Vec::new(),
                false,
                None,
            )
            .expect("BotLibrary weight config store"),
        ));

        // Characters dump sink reads the shared bot log (TS `this.log`).
        let characters_log: &'static Rc<RefCell<BotLog<'static>>> =
            Box::leak(Box::new(log.clone()));
        let characters_report_print = print.clone();
        let characters_report: &'static dyn Fn(&CharacterDiagnostic) =
            Box::leak(Box::new(move |diagnostic: &CharacterDiagnostic| {
                let severity = if diagnostic.severity == "warning" {
                    2
                } else {
                    3
                };
                characters_report_print(severity, &diagnostic.message);
            }));
        let characters_reload: &'static dyn Fn() -> bool = Box::leak(Box::new({
            let variables = variables.clone();
            move || variables.borrow_mut().get_value("bot_reloadcharacters") != 0.0
        }));
        let characters = BotCharacterLibrary::new(
            sources.clone(),
            BotCharacterLibraryOptions {
                memory: None,
                log: Some(characters_log as &dyn CharacterLog),
                reload_characters: Some(characters_reload),
                report: Some(characters_report),
            },
        );

        // Weapons: TS passes live `capacity` getters; the Rust
        // options snapshot them at construction.
        let weapons_report_print = print.clone();
        let weapons_report: &'static dyn Fn(&WeaponDiagnostic) =
            Box::leak(Box::new(move |diagnostic: &WeaponDiagnostic| {
                let severity = if diagnostic.severity == "warning" {
                    2
                } else {
                    3
                };
                weapons_report_print(severity, &diagnostic.message);
            }));
        // TS passes live `capacity` getters (read at `setup`).
        let weapon_info_getter: &'static dyn Fn() -> f64 = Box::leak(Box::new({
            let variables = variables.clone();
            move || lib_capacity(&variables, "max_weaponinfo") as f64
        }));
        let projectile_info_getter: &'static dyn Fn() -> f64 = Box::leak(Box::new({
            let variables = variables.clone();
            move || lib_capacity(&variables, "max_projectileinfo") as f64
        }));
        let mut weapon_options = WeaponAiOptions::new();
        weapon_options.max_weapon_info = Some(WeaponCapacityOption::Getter(weapon_info_getter));
        weapon_options.max_projectile_info =
            Some(WeaponCapacityOption::Getter(projectile_info_getter));
        weapon_options.report = Some(weapons_report);
        let weapons = WeaponAi::new(sources.clone(), weights.clone(), weapon_options);

        // Goals: live libvar getters (TS closures), leaked to 'static
        // for this composition root.
        let goals_report_print = print.clone();
        let goals_report: &'static dyn Fn(&GoalDiagnostic) =
            Box::leak(Box::new(move |diagnostic: &GoalDiagnostic| {
                let severity = match diagnostic.severity.as_str() {
                    "warning" => 2,
                    "error" => 3,
                    _ => 1,
                };
                goals_report_print(severity, &diagnostic.message);
            }));
        let goals_clock: &'static dyn Fn() -> f64 = Box::leak(Box::new({
            let time = log_time.clone();
            move || time.get()
        }));
        let goals_random: &'static dyn Fn() -> i64 = Box::leak(Box::new({
            let random = random.clone();
            move || random.borrow_mut().next_int()
        }));
        let goals_game_type: &'static dyn Fn() -> f64 = Box::leak(Box::new({
            let variables = variables.clone();
            move || variables.borrow_mut().value("g_gametype", "0") as f64
        }));
        let goals_max_item_info: &'static dyn Fn() -> f64 = Box::leak(Box::new({
            let variables = variables.clone();
            move || variables.borrow_mut().value("max_iteminfo", "256") as f64
        }));
        let goals_set_max_item_info: &'static dyn Fn(i32) = Box::leak(Box::new({
            let variables = variables.clone();
            move |value: i32| {
                variables
                    .borrow_mut()
                    .set("max_iteminfo", &value.to_string())
            }
        }));
        let goals_max_level_items: &'static dyn Fn() -> f64 = Box::leak(Box::new({
            let variables = variables.clone();
            move || variables.borrow_mut().value("max_levelitems", "256") as f64
        }));
        let goals_dropped_weight: &'static dyn Fn() -> f64 = Box::leak(Box::new({
            let variables = variables.clone();
            move || variables.borrow_mut().value("droppedweight", "1000") as f64
        }));
        let goals_developer: &'static dyn Fn() -> bool = Box::leak(Box::new({
            let variables = variables.clone();
            move || variables.borrow_mut().get_value("bot_developer") != 0.0
        }));
        let goals_log = log.clone();
        let goals_log_write: &'static dyn Fn(&str) = Box::leak(Box::new(move |text: &str| {
            goals_log.borrow_mut().write(text);
        }));
        let mut goals_options = GoalLibraryOptions::new();
        goals_options.debug = debug;
        goals_options.clock = Some(goals_clock);
        goals_options.random = Some(goals_random);
        goals_options.game_type = Some(goals_game_type);
        goals_options.max_item_info = Some(goals_max_item_info);
        goals_options.set_max_item_info = Some(goals_set_max_item_info);
        goals_options.max_level_items = Some(goals_max_level_items);
        goals_options.dropped_weight = Some(goals_dropped_weight);
        goals_options.developer = Some(goals_developer);
        goals_options.report = Some(goals_report);
        goals_options.log_write = Some(goals_log_write);
        let goals = BotGoalLibrary::new(sources.clone(), weights.clone(), goals_options);

        // Actions: the TS `commands` object, leaked to 'static for
        // the borrowed action host.
        let action_host: &'static LibraryChatHost = Box::leak(Box::new(LibraryChatHost {
            random: random.clone(),
            time: log_time.clone(),
            print: print.clone(),
            client_command: options.client_command.clone(),
        }));
        let actions = BotActionBuffer::new(
            None,
            action_host,
            BotMemory::new(BotMemoryOptions {
                host: None,
                debug: None,
            }),
        );

        // Chat: file getters snapshot the TS libvar names at
        // construction; random/time/clientCommand/report flow
        // through the shared host.
        let chat_host: Rc<dyn BotChatHost> = Rc::new(LibraryChatHost {
            random: random.clone(),
            time: log_time.clone(),
            print: print.clone(),
            client_command: options.client_command.clone(),
        });
        let synfile: &'static str =
            Box::leak(Box::new(variables.borrow_mut().string("synfile", "syn.c")));
        let rndfile: &'static str =
            Box::leak(Box::new(variables.borrow_mut().string("rndfile", "rnd.c")));
        let matchfile: &'static str = Box::leak(Box::new(
            variables.borrow_mut().string("matchfile", "match.c"),
        ));
        let rchatfile: &'static str = Box::leak(Box::new(
            variables.borrow_mut().string("rchatfile", "rchat.c"),
        ));
        let chat_log = log.clone();
        let chat_log_write: &'static dyn Fn(&str) = Box::leak(Box::new(move |text: &str| {
            chat_log.borrow_mut().write(text);
        }));
        let mut chat_options = BotChatOptions::new();
        chat_options.log_write = Some(chat_log_write);
        chat_options.max_messages =
            Some(variables.borrow_mut().value("max_messages", "1024") as f64);
        chat_options.synonym_file = Some(synfile);
        chat_options.random_file = Some(rndfile);
        chat_options.match_file = Some(matchfile);
        chat_options.reply_file = Some(rchatfile);
        let chat = BotChatLibrary::new(sources.clone(), chat_host, chat_options);

        let move_host = LibraryMoveHost {
            variables: variables.clone(),
            print: print_for_host,
            time: log_time.clone(),
        };
        let move_states = BotMoveStateStore::new(move_host);

        // Keep the original open_log/resume_log boxes alive via boxing the Rc.
        // BotLog already leaked clones so the Rc here is for close.
        let open_log_box: Box<
            dyn Fn(&str) -> Result<Box<dyn BotLogStream + 'static>, String> + 'static,
        > = Box::new({
            let rc = options.open_log.clone();
            move |name: &str| rc(name)
        });
        let resume_log_box = match options.resume_log {
            Some(resume) => {
                let rc = resume.clone();
                Some(Box::new(move |name: &str, pos: i64| rc(name, pos))
                    as Box<
                        dyn Fn(&str, i64) -> Result<Box<dyn BotLogStream + 'static>, String>
                            + 'static,
                    >)
            }
            None => None,
        };

        BotLibrary {
            variables,
            sources,
            log_time,
            print,
            open_log: open_log_box,
            resume_log: resume_log_box,
            random,
            debug,
            log_closed: false,
            log,
            weights,
            characters,
            actions,
            chat,
            weapons,
            goals,
            move_states,
            initialized: false,
            closed: false,
        }
    }

    pub fn debug_build(&self) -> bool {
        self.debug
    }

    pub fn time(&self) -> f64 {
        self.log_time.get()
    }

    fn capacity(&mut self, name: &str) -> i32 {
        lib_capacity(&self.variables, name)
    }

    pub fn setup(&mut self) -> i32 {
        if self.closed {
            panic!("Bot behavior library is closed");
        }
        // `log.open` is conditional on the `log` libvar; empty name
        // prints `openlog <filename>\n` via the host.
        let _ = self.log.borrow_mut().open(Some("botlib.log"));
        (self.print)(1, "------- BotLib Initialization -------\n");
        let max_clients =
            f(self.variables.borrow_mut().value("maxclients", "128") as f64).trunc() as i32;
        self.actions.setup(max_clients);
        let weapon_path = self
            .variables
            .borrow_mut()
            .string("weaponconfig", "weapons.c");
        let weapons = self.weapons.setup(&weapon_path);
        if weapons != WeaponLoadResult::NoError {
            return weapons as i32;
        }
        let item_path = self.variables.borrow_mut().string("itemconfig", "items.c");
        let goals = self.goals.setup(&item_path);
        if goals != 0 {
            return goals;
        }
        // `getOrCreate("droppedweight","1000")` mirrors the TS side-effect.
        self.variables
            .borrow_mut()
            .get_or_create("droppedweight", "1000");
        self.chat.setup();
        let movement = self.move_states.setup();
        if movement != 0 {
            return movement;
        }
        self.initialized = true;
        0
    }

    pub fn load_map(&mut self, world: &GoalWorld) -> i32 {
        if !self.initialized || self.closed {
            panic!("Initialize bot behavior before loading its map goals");
        }
        self.goals.init_level_items(Some(world.clone()));
        0
    }

    pub fn start_frame(&mut self, time: f64) -> i32 {
        if !self.initialized || self.closed {
            panic!("Initialize bot behavior before advancing its observations");
        }
        let t = f32_or_panic(time);
        self.log_time.set(t);
        self.log.borrow_mut().set_time(t);
        0
    }

    pub fn genetic_selection(&mut self, ranks: &GeneticInput<'_>) -> GeneticSelectionResult {
        let print = self.print.clone();
        let warning = move |text: &str| print(2, text);
        let mut random = self.random.borrow_mut();
        crate::behavior::library::genetic::genetic_parents_and_child_selection(
            ranks,
            &mut *random,
            Some(&warning),
        )
    }

    pub fn shutdown(&mut self) -> i32 {
        if self.closed {
            return 0;
        }
        // TS order: chat, moveStates, goals, weapons, weights,
        // characters, actions, variables, globals, log, sources, memory.
        self.chat.shutdown();
        self.move_states.shutdown();
        self.goals.shutdown();
        self.weapons.shutdown();
        self.weights.borrow_mut().shutdown();
        self.characters.shutdown();
        self.actions.shutdown();
        self.variables.borrow_mut().clear();
        // globals.clear() is owned by sources; staged no-op.
        let _ = self.log.borrow_mut().shutdown();
        self.sources.borrow_mut().check_open_source_handles();
        self.sources.borrow_mut().dispose_resources();
        // memory.dispose() is owned by the leaked heap; mark closed.
        self.closed = true;
        self.initialized = false;
        self.log_closed = true;
        0
    }

    pub fn capture_save_state(&mut self) -> Result<serde_json::Value, String> {
        if self.closed {
            return Err("Cannot checkpoint a closed bot library".to_string());
        }
        let (memory_capture, variables_checkpoint) = self.variables.borrow().capture_self()?;
        // Variables share their arena with no other section, so the
        // memory image travels with the state (the shared-memory
        // design of the TS session does not hold in Rust).
        let variables_json = serde_json::json!({
            "memory": image_to_json(&memory_capture.image),
            "state": match variables_checkpoint {
                data => serde_json::json!({
                    "nextPointer": data.next_pointer,
                    "head": data.head,
                    "records": data.records.iter().map(|(p, r)| serde_json::json!([p, r])).collect::<Vec<_>>(),
                    "strings": data.strings.iter().map(|(p, a, o)| serde_json::json!([p, a, o])).collect::<Vec<_>>(),
                }),
            },
        });
        let log_checkpoint = self.log.borrow_mut().capture_save_state()?;
        let (log_filename, log_opened, log_numwrites, log_state) = match log_checkpoint {
            crate::behavior::library::log::BotLogCheckpoint {
                filename,
                opened_filename,
                numwrites,
                state,
            } => (filename, opened_filename, numwrites, state),
        };
        let variables_ref: Rc<RefCell<BotLibVars<'static>>> = self.variables.clone();
        // Movement owns a separate arena from variables; its image
        // travels with its state just like the other sections.
        let movement_capture = self.move_states.memory_capture()?;
        let movement_state = self
            .move_states
            .checkpoint(&movement_capture, &variables_ref.borrow());
        let movement_json = section(&movement_capture, movement_state);
        // Each subcomposition checkpoints against its own arena;
        // the image travels with the state (the shared-memory
        // design of the TS session does not hold in Rust).
        fn section(capture: &BotMemoryCapture, state: serde_json::Value) -> serde_json::Value {
            serde_json::json!({
                "memory": image_to_json(&capture.image),
                "state": state,
            })
        }
        let sources_json = self.sources.borrow().capture_save_state()?;
        let weights_capture = self.weights.borrow().memory_capture()?;
        let weights_json = section(
            &weights_capture,
            self.weights.borrow().checkpoint(&weights_capture),
        );
        let characters_capture = self.characters.memory_capture()?;
        let characters_json = section(
            &characters_capture,
            self.characters.checkpoint(&characters_capture),
        );
        let actions_capture = self.actions.memory_capture()?;
        let (capacity, allocation) = self.actions.checkpoint(&actions_capture);
        let actions_json = section(
            &actions_capture,
            serde_json::json!({
                "capacity": capacity as i64,
                "allocation": allocation.map(|value| value as i64),
            }),
        );
        let chat_capture = self.chat.memory_capture()?;
        let chat_json = section(&chat_capture, self.chat.checkpoint(&chat_capture));
        let weapons_capture = self.weapons.memory_capture()?;
        let weapons_json = section(&weapons_capture, self.weapons.checkpoint(&weapons_capture));
        let goals_capture = self.goals.memory_capture()?;
        let goals_json = section(&goals_capture, self.goals.checkpoint(&goals_capture));
        Ok(serde_json::json!({
            "version": 1,
            "initialized": self.initialized,
            "debug": self.debug,
            "time": self.log_time.get(),
            "variables": variables_json,
            "sources": sources_json,
            "characters": characters_json,
            "actions": actions_json,
            "chat": chat_json,
            "weights": weights_json,
            "weapons": weapons_json,
            "goals": goals_json,
            "movement": movement_json,
            "log": {
                "state": match log_state {
                    crate::behavior::library::log::BotLogSaveState::Closed => serde_json::json!({ "kind": "closed" }),
                    crate::behavior::library::log::BotLogSaveState::ClosedRetained => serde_json::json!({ "kind": "closed-retained" }),
                    crate::behavior::library::log::BotLogSaveState::Open { position } => serde_json::json!({ "kind": "open", "position": position }),
                },
                "filename": log_filename,
                "openedFilename": log_opened,
                "numwrites": log_numwrites,
            },
        }))
    }

    pub fn restore_save_state(
        &mut self,
        value: &serde_json::Value,
        world: Option<GoalWorld>,
        actor: &dyn Fn(quake_persistence::SavedActorId) -> quake_contracts::identity::ActorId,
    ) -> Result<(), String> {
        if self.initialized || self.closed {
            return Err("Bot library restoration requires a fresh owner".to_string());
        }
        let reader = SaveReader::with_path(value, "bot.library");
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        let raw = |name: &str| -> Result<serde_json::Value, String> {
            reader
                .field(name)
                .map_err(err.clone())?
                .raw()
                .cloned()
                .ok_or_else(|| format!("bot.library: missing {name}"))
        };
        let version = reader.field("version").map_err(err.clone())?;
        let _version_val = version.integer(1).map_err(err.clone())?;
        if _version_val != 1 {
            return Err("bot.library: version is not 1".to_string());
        }
        let debug_field = reader.field("debug").map_err(err.clone())?;
        let saved_debug = debug_field.boolean().map_err(err.clone())?;
        if saved_debug != self.debug {
            return Err("Saved bot library debug profile differs".to_string());
        }
        let initialized_field = reader.field("initialized").map_err(err.clone())?;
        let initialized = initialized_field.boolean().map_err(err.clone())?;
        let time_field = reader.field("time").map_err(err.clone())?;
        let time_val = time_field.finite().map_err(err.clone())?;
        // TS restore order: variables, sources, weights,
        // characters, actions, chat, weapons, goals, movement, log.
        let variables_value = raw("variables")?;
        let sources_value = raw("sources")?;
        let weights_value = raw("weights")?;
        let characters_value = raw("characters")?;
        let actions_value = raw("actions")?;
        let chat_value = raw("chat")?;
        let weapons_value = raw("weapons")?;
        let goals_value = raw("goals")?;
        let movement_value = raw("movement")?;
        let log_json = raw("log")?;
        fn split(
            section: &serde_json::Value,
            name: &str,
        ) -> Result<(serde_json::Value, serde_json::Value), String> {
            let memory = section
                .get("memory")
                .cloned()
                .ok_or_else(|| format!("bot.library: missing {name} memory"))?;
            let state = section
                .get("state")
                .cloned()
                .ok_or_else(|| format!("bot.library: missing {name} state"))?;
            Ok((memory, state))
        }
        fn image_of(
            section: &serde_json::Value,
            name: &str,
        ) -> Result<BotMemoryCheckpoint, String> {
            Ok(image_from_json(&split(section, name)?.0)?)
        }
        // Variables restore first (TS order): construction already
        // created libvar records, so clear() emulates the fresh
        // empty map TS restores into. The image carries the arena
        // bytes; the state carries the record/string maps.
        {
            let image = image_of(&variables_value, "variables")?;
            fn libvars_capture(
                state: &serde_json::Value,
            ) -> Result<crate::behavior::library::libvars::BotLibVarsCapture, String> {
                let bad = || "Invalid saved bot library variable state".to_string();
                let num = |value: &serde_json::Value| -> Result<i64, String> {
                    value.as_i64().ok_or_else(bad)
                };
                let next_pointer = num(state.get("nextPointer").ok_or_else(bad)?)? as u64;
                let head = num(state.get("head").ok_or_else(bad)?)? as u32;
                let records = state
                    .get("records")
                    .and_then(|v| v.as_array())
                    .ok_or_else(bad)?
                    .iter()
                    .map(|entry| {
                        let pair = entry.as_array().ok_or_else(bad)?;
                        Ok((
                            num(pair.first().ok_or_else(bad)?)? as u32,
                            num(pair.get(1).ok_or_else(bad)?)? as usize,
                        ))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let strings = state
                    .get("strings")
                    .and_then(|v| v.as_array())
                    .ok_or_else(bad)?
                    .iter()
                    .map(|entry| {
                        let triple = entry.as_array().ok_or_else(bad)?;
                        Ok((
                            num(triple.first().ok_or_else(bad)?)? as u32,
                            num(triple.get(1).ok_or_else(bad)?)? as usize,
                            num(triple.get(2).ok_or_else(bad)?)? as usize,
                        ))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Ok(crate::behavior::library::libvars::BotLibVarsCapture {
                    next_pointer,
                    head,
                    records,
                    strings,
                })
            }
            let capture_state = split(&variables_value, "variables")?.1;
            let capture = libvars_capture(&capture_state)?;
            let mut vars = self.variables.borrow_mut();
            vars.clear();
            let handle = vars.memory_restore(&image)?;
            vars.restore(&capture, &handle)?;
        }
        self.sources
            .borrow_mut()
            .restore_save_state(&sources_value)?;
        {
            let image = image_of(&weights_value, "weights")?;
            let handle = self.weights.borrow_mut().memory_restore(&image)?;
            let state = split(&weights_value, "weights")?.1;
            self.weights.borrow_mut().restore(&state, &handle)?;
        }
        {
            let image = image_of(&characters_value, "characters")?;
            let handle = self.characters.memory_restore(&image)?;
            let state = split(&characters_value, "characters")?.1;
            self.characters.restore(&state, &handle)?;
        }
        {
            let image = image_of(&actions_value, "actions")?;
            let handle = self.actions.memory_restore(&image)?;
            let state = split(&actions_value, "actions")?.1;
            self.actions.restore(&state, &handle)?;
        }
        {
            let image = image_of(&chat_value, "chat")?;
            let handle = self.chat.memory_restore(&image)?;
            let state = split(&chat_value, "chat")?.1;
            self.chat.restore(&state, &handle)?;
        }
        {
            let image = image_of(&weapons_value, "weapons")?;
            let handle = self.weapons.memory_restore(&image)?;
            let state = split(&weapons_value, "weapons")?.1;
            self.weapons.restore(&state, &handle)?;
        }
        {
            let image = image_of(&goals_value, "goals")?;
            let handle = self.goals.memory_restore(&image)?;
            let state = split(&goals_value, "goals")?.1;
            self.goals.restore(&state, &handle, world, actor)?;
        }
        // Movement restores last (TS order): its variable pointers
        // resolve against the restored variables. Saved walk edges
        // need a navigation resolver; the library save path has
        // none, so a state with a walk edge is rejected (staged).
        {
            let image = image_of(&movement_value, "movement")?;
            let handle = self.move_states.memory_restore(&image)?;
            let state = split(&movement_value, "movement")?.1;
            let no_edges =
                |_client: i32, _id: u32| -> Option<crate::navigation::NavigationEdge> { None };
            let variables_ref = self.variables.borrow();
            self.move_states
                .restore(&state, &handle, &variables_ref, &no_edges)?;
        }
        self.log_time.set(f(time_val));
        self.log.borrow_mut().set_time(f(time_val));
        self.log.borrow_mut().restore_save_state(&log_json)?;
        self.initialized = initialized;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
