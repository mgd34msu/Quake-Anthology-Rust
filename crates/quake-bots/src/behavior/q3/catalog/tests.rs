// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for catalog pure helpers.

use super::*;

#[test]
fn info_set_value_matches_source() {
    let mut print = Vec::new();
    assert_eq!(
        info_set_value_for_key("", "name", "bots", &mut print),
        "\\name\\bots"
    );
    assert_eq!(
        info_set_value_for_key("\\name\\old\\x\\y", "name", "new", &mut print),
        "\\name\\new\\x\\y"
    );
    assert_eq!(
        info_set_value_for_key("\\name\\old\\x\\y", "x", "z", &mut print),
        "\\x\\z\\name\\old"
    );
    assert_eq!(
        info_set_value_for_key("\\name\\old", "name", "", &mut print),
        ""
    );
    assert_eq!(info_set_value_for_key("", "a;b", "v", &mut print), "");
    assert_eq!(print.len(), 1);
}
#[test]
fn equal_and_clean_match_source() {
    assert!(equal("HELLO", "hello"));
    assert!(!equal("hello", "world"));
    // color pair stripping: ^X removed, printable kept
    assert_eq!(clean("^1red^2 blue"), "red blue");
    // non-printable stripped (source_command_text already NUL-truncates, clean strips <32)
    assert_eq!(clean("a\x1f\x1bb"), "ab");
    assert_eq!(source_command_text("a\0b"), "a");
    assert_eq!(bot_begin_delay(0), 2000);
    assert_eq!(bot_begin_delay(2), 5000);
    assert_eq!(MAX_INFOS, 1024);
}

struct ScriptFiles {
    map: std::collections::HashMap<String, Vec<u8>>,
    listing: Vec<String>,
}

impl BotCatalogFiles for ScriptFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.map.get(path).cloned()
    }

    fn list(&self, _directory: &str, _extension: &str) -> Vec<String> {
        self.listing.clone()
    }
}

struct ScriptHostCell {
    printed: Vec<String>,
    console: Vec<String>,
    userinfo: String,
    set_userinfo_calls: Vec<String>,
    gametype: i32,
    max_clients: usize,
    time: f64,
    intermission: f64,
    cvars: std::collections::HashMap<String, String>,
    random: i64,
}

struct ScriptHost {
    cell: std::cell::RefCell<ScriptHostCell>,
}

impl CatalogHost for ScriptHost {
    fn cvar_string(&self, name: &str) -> String {
        self.cell
            .borrow()
            .cvars
            .get(name)
            .cloned()
            .unwrap_or_default()
    }

    fn cvar_integer(&self, name: &str) -> i32 {
        let value = self
            .cell
            .borrow()
            .cvars
            .get(name)
            .cloned()
            .unwrap_or_default();
        quake_core::game_numeric::game_atoi(&value)
    }

    fn cvar_value(&self, name: &str) -> f64 {
        let value = self
            .cell
            .borrow()
            .cvars
            .get(name)
            .cloned()
            .unwrap_or_default();
        quake_core::game_numeric::game_atof(&value)
    }

    fn set_cvar(&mut self, name: &str, value: &str) {
        self.cell
            .borrow_mut()
            .cvars
            .insert(name.to_string(), value.to_string());
    }

    fn cvar_info_string(&self) -> String {
        "\\mapname\\q3dm1".to_string()
    }

    fn print(&self, text: &str) {
        self.cell.borrow_mut().printed.push(text.to_string());
    }

    fn game_type(&self) -> i32 {
        self.cell.borrow().gametype
    }

    fn max_clients(&self) -> usize {
        self.cell.borrow().max_clients
    }

    fn insert_console_command(&self, text: &str) {
        self.cell.borrow_mut().console.push(text.to_string());
    }

    fn append_console_command(&self, text: &str) {
        self.cell.borrow_mut().console.push(text.to_string());
    }

    fn send_server_command(&self, _client: i32, _text: &str) {}

    fn get_userinfo(&self, _client: usize) -> String {
        self.cell.borrow().userinfo.clone()
    }

    fn set_userinfo(&self, _client: usize, userinfo: &str) {
        self.cell
            .borrow_mut()
            .set_userinfo_calls
            .push(userinfo.to_string());
    }

    fn drop_client(&self, _client: usize, _reason: &str) {}

    fn entity(&self, _number: usize) -> crate::behavior::q3::game_host::BotObservedEntity {
        crate::behavior::q3::game_host::BotObservedEntity {
            generation: 0,
            present: false,
            linked: false,
            hidden: false,
            bot: false,
            state: crate::behavior::q3::game_host::EntityState {
                e_type: 0,
                modelindex: 0,
                weapon: 0,
            },
            origin: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            angles: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            bounds: quake_contracts::math::Bounds {
                min: quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                max: quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            },
            contents: 0,
            inline_model: None,
            classname: None,
            event_time: 0,
            activator_frame: None,
            proximity_trigger: false,
            player: None,
        }
    }

    fn choose_team(&self, _client: usize) -> i32 {
        1
    }

    fn activate_bot(&self, _client: usize) {}

    fn reset_podium_players(&self) {}

    fn client_connect(&self, _client: usize, _first_time: bool, _is_bot: bool) -> Option<String> {
        None
    }

    fn client_begin(&self, _client: usize) {}

    fn random(&self) -> i64 {
        self.cell.borrow().random
    }

    fn clock_time(&self) -> f64 {
        self.cell.borrow().time
    }

    fn clock_intermission(&self) -> f64 {
        self.cell.borrow().intermission
    }
}

struct ScriptBotHost {
    allocated: i32,
}

impl GameBotCatalogHost for ScriptBotHost {
    fn allocate_client(&self) -> i32 {
        self.allocated
    }

    fn setup_client(
        &self,
        _client_num: i32,
        _settings: &crate::behavior::q3::ai_state::BotSettings,
        _restart: bool,
    ) -> bool {
        true
    }

    fn shutdown_client(&self, _client_num: i32, _restart: bool) {}
}

#[test]
fn catalog_initialize_and_addbot() {
    let files_map: std::collections::HashMap<String, Vec<u8>> = vec![
        (
            "scripts/bots.txt".to_string(),
            b"{\nname \"Sarge\"\nmodel \"visor/default\"\naifile \"bots/sarge.c\"\nfunname \"Sarge\"\n}\n"
                .to_vec(),
        ),
        (
            "scripts/arenas.txt".to_string(),
            b"{\nmap \"q3dm1\"\nbots \"Sarge\"\nfraglimit \"5\"\n}\n".to_vec(),
        ),
    ]
    .into_iter()
    .collect();
    let mut catalog = GameBotCatalog::new(ScriptFiles {
        map: files_map,
        listing: vec![],
    });
    let mut memory = crate::behavior::q3::game_memory::GameMemory::new();
    let mut parser = quake_core::common_parse::CommonParseState::new();
    let mut host = ScriptHost {
        cell: std::cell::RefCell::new(ScriptHostCell {
            printed: vec![],
            console: vec![],
            userinfo: String::new(),
            set_userinfo_calls: vec![],
            gametype: 0,
            max_clients: 8,
            time: 0.0,
            intermission: 0.0,
            cvars: std::collections::HashMap::new(),
            random: 1,
        }),
    };
    host.set_cvar("bot_enable", "1");
    catalog.initialize_bots(false, &mut memory, &mut parser, &mut host);
    assert_eq!(catalog.num_bots(), 1);
    assert_eq!(catalog.num_arenas(), 1);
    let info = catalog
        .get_bot_info_by_name(&memory, "Sarge")
        .expect("info");
    assert!(info.contains("Sarge"));
    let printed = host.cell.borrow().printed.clone();
    assert!(printed.iter().any(|line| line == "1 bots parsed\n"));
    assert!(printed.iter().any(|line| line == "1 arenas parsed\n"));
    let bot = ScriptBotHost { allocated: 3 };
    catalog.console_command(
        &["addbot".to_string(), "Sarge".to_string()],
        &memory,
        &bot,
        &mut host,
    );
    let set_calls = host.cell.borrow().set_userinfo_calls.clone();
    assert_eq!(set_calls.len(), 1);
    assert!(set_calls[0].contains("\\name\\Sarge"));
}
