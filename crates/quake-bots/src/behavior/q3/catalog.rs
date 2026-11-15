// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 bot catalog pure helpers + `G_ParseInfos` + `GameBotCatalog`
//! (`g_bot.c`). Port of `bots/behavior/q3/catalog.ts`.

use quake_core::game_format::game_format;
use quake_core::game_format::GameFormatArgument;
use quake_core::info_string::info_value_for_key;

pub fn source_command_text(input: &str) -> String {
    let text = match input.find('\0') {
        Some(idx) => &input[..idx],
        None => input,
    };
    for c in text.chars() {
        if (c as u32) > 255 {
            panic!("Command text requires source bytes");
        }
    }
    text.to_string()
}

pub fn equal(left: &str, right: &str) -> bool {
    let fold = |text: &str| -> String {
        source_command_text(text)
            .chars()
            .map(|c| {
                if ('A'..='Z').contains(&c) {
                    ((c as u8) + 32) as char
                } else {
                    c
                }
            })
            .collect()
    };
    fold(left) == fold(right)
}

/// Q_CleanStr strips color pairs and non-printable bytes, without renaming blanks.
pub fn clean(text: &str) -> String {
    let input = source_command_text(text);
    let mut result = String::new();
    let mut iter = input.chars().peekable();
    while let Some(character) = iter.next() {
        if character == '^' {
            if let Some(next) = iter.peek() {
                if *next != '^' {
                    iter.next();
                    continue;
                }
            }
        }
        let code = character as u32;
        if (32..=126).contains(&code) {
            result.push(character);
        }
    }
    result
}

pub const MAX_INFOS: usize = 1024;
pub const MAX_TEXT: usize = 8192;
pub const MAX_INFO: usize = 1024;

pub fn info_set_value_for_key(
    input: &str,
    key_input: &str,
    value_input: &str,
    print: &mut Vec<String>,
) -> String {
    let info = source_command_text(input);
    let key = source_command_text(key_input);
    let value = source_command_text(value_input);
    if info.len() >= 1024 {
        panic!("Info_SetValueForKey: oversize infostring");
    }
    if key.contains('\\') || value.contains('\\') {
        print.push("Can't use keys or values with a \\\n".to_string());
        return info;
    }
    if key.contains(';') || value.contains(';') {
        print.push("Can't use keys or values with a semicolon\n".to_string());
        return info;
    }
    if key.contains('"') || value.contains('"') {
        print.push("Can't use keys or values with a \"\n".to_string());
        return info;
    }
    let mut result = info.clone();
    let mut cursor = 0usize;
    while cursor < info.len() {
        let start = cursor;
        if info.as_bytes()[cursor] == b'\\' {
            cursor += 1;
        }
        let rest = &info[cursor..];
        let Some(sep_off) = rest.find('\\') else {
            break;
        };
        let separator = cursor + sep_off;
        let after = &info[separator + 1..];
        let end = match after.find('\\') {
            Some(off) => separator + 1 + off,
            None => info.len(),
        };
        if &info[cursor..separator] == key {
            result = format!("{}{}", &info[..start], &info[end..]);
            break;
        }
        cursor = end;
    }
    if value.is_empty() {
        return result;
    }
    let mut pair = format!("\\{}\\{}", key, value);
    if pair.len() >= 1024 {
        pair = pair[..1023].to_string();
    }
    if pair.len() + result.len() > 1024 {
        print.push("Info string length exceeded\n".to_string());
        return result;
    }
    if pair.len() + result.len() == 1024 {
        panic!("Info string overflows source terminator");
    }
    format!("{}{}", pair, result)
}

/// Minimum spawn delay for the `q`th queued bot (source formula).
pub fn bot_begin_delay(queue_index: usize) -> i32 {
    2000 + 1500 * queue_index as i32
}

/// `G_ParseInfos` port: COM_ParseExt-tokenized `{ key value ... }`
/// groups appended to `infos` starting at `start`, capped at
/// `maximum` total allocations.
pub fn parse_game_infos(
    cursor: &mut quake_core::common_parse::CommonParseCursor,
    parser: &mut quake_core::common_parse::CommonParseState,
    memory: &mut crate::behavior::q3::game_memory::GameMemory,
    infos: &mut Vec<crate::behavior::q3::game_memory::GameMemoryAllocation>,
    start: usize,
    maximum: usize,
    print: &mut dyn FnMut(&str),
) -> usize {
    let mut count = 0usize;
    loop {
        let token = parser.parse(cursor, true);
        if token.is_empty() {
            break;
        }
        if token != "{" {
            print("Missing { in info file\n");
            break;
        }
        if count == maximum {
            print("Max infos exceeded\n");
            break;
        }
        let mut info = String::new();
        let mut prints: Vec<String> = Vec::new();
        loop {
            let key = parser.parse(cursor, true);
            if key.is_empty() {
                print("Unexpected end of info file\n");
                break;
            }
            if key == "}" {
                break;
            }
            let value = parser.parse(cursor, false);
            info = info_set_value_for_key(
                &info,
                &key,
                if value.is_empty() { "<NULL>" } else { &value },
                &mut prints,
            );
        }
        for line in prints {
            print(&line);
        }
        let size = (info.len() + "\\num\\".len() + MAX_INFOS.to_string().len() + 1) as i32;
        let allocation = memory.allocate(size, None);
        memory.write_allocation(&allocation, &info);
        infos.insert(start + count, allocation);
        count += 1;
    }
    count
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    #[test]
    fn parse_game_infos_roundtrip() {
        let mut prints: Vec<String> = Vec::new();
        let text = "{\nname \"A\"\nmodel \"visor\"\n}\n{\nname \"B\"\n}\n";
        let mut cursor = quake_core::common_parse::CommonParseCursor::new(text);
        let mut parser = quake_core::common_parse::CommonParseState::new();
        let mut memory = crate::behavior::q3::game_memory::GameMemory::new();
        let mut infos = Vec::new();
        let mut printer = |text: &str| prints.push(text.to_string());
        let count = parse_game_infos(
            &mut cursor,
            &mut parser,
            &mut memory,
            &mut infos,
            0,
            MAX_INFOS,
            &mut printer,
        );
        assert_eq!(count, 2);
        let first = memory.read_allocation(&infos[0]);
        assert!(first.contains("name"));
        assert!(first.contains("A"));
        let second = memory.read_allocation(&infos[1]);
        assert!(second.contains("B"));
    }

    #[test]
    fn max_infos_truncation_message() {
        let mut prints: Vec<String> = Vec::new();
        let text = "{\na \"1\"\n}\n{\nb \"2\"\n}\n";
        let mut cursor = quake_core::common_parse::CommonParseCursor::new(text);
        let mut parser = quake_core::common_parse::CommonParseState::new();
        let mut memory = crate::behavior::q3::game_memory::GameMemory::new();
        let mut infos = Vec::new();
        let mut printer = |text: &str| prints.push(text.to_string());
        let count = parse_game_infos(
            &mut cursor,
            &mut parser,
            &mut memory,
            &mut infos,
            0,
            1,
            &mut printer,
        );
        assert_eq!(count, 1);
        assert!(prints.iter().any(|line| line == "Max infos exceeded\n"));
    }
}

#[cfg(test)]
mod tests;

pub trait BotCatalogFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    fn list(&self, directory: &str, extension: &str) -> Vec<String>;
}

pub trait GameBotCatalogHost {
    fn allocate_client(&self) -> i32;
    fn setup_client(
        &self,
        client_num: i32,
        settings: &crate::behavior::q3::ai_state::BotSettings,
        restart: bool,
    ) -> bool;
    fn shutdown_client(&self, client_num: i32, restart: bool);
}

/// The `SourceBotGame` + engine surface `GameBotCatalog` reads
/// and writes (cvar registry, userinfo, console, entities, clock).
pub trait CatalogHost {
    fn cvar_string(&self, name: &str) -> String;
    fn cvar_integer(&self, name: &str) -> i32;
    fn cvar_value(&self, name: &str) -> f64;
    fn set_cvar(&mut self, name: &str, value: &str);
    fn cvar_info_string(&self) -> String;
    fn print(&self, text: &str);
    fn game_type(&self) -> i32;
    fn max_clients(&self) -> usize;
    fn insert_console_command(&self, text: &str);
    fn append_console_command(&self, text: &str);
    fn send_server_command(&self, client: i32, text: &str);
    fn get_userinfo(&self, client: usize) -> String;
    fn set_userinfo(&self, client: usize, userinfo: &str);
    fn drop_client(&self, client: usize, reason: &str);
    fn entity(&self, number: usize) -> crate::behavior::q3::game_host::BotObservedEntity;
    fn choose_team(&self, client: usize) -> i32;
    fn activate_bot(&self, client: usize);
    fn reset_podium_players(&self);
    fn client_connect(&self, client: usize, first_time: bool, is_bot: bool) -> Option<String>;
    fn client_begin(&self, client: usize);
    fn random(&self) -> i64;
    fn clock_time(&self) -> f64;
    fn clock_intermission(&self) -> f64;
}

struct SpawnSlot {
    client_num: i32,
    spawn_time: i32,
}

/// Owns only g_bot.c catalogs, VM cvar and delayed begins; the
/// game owns clients.
pub struct GameBotCatalog<F: BotCatalogFiles> {
    bots: Vec<crate::behavior::q3::game_memory::GameMemoryAllocation>,
    bots_count: usize,
    arenas: Vec<crate::behavior::q3::game_memory::GameMemoryAllocation>,
    arenas_count: usize,
    queue: Vec<SpawnSlot>,
    minimum_players: Option<crate::behavior::q3::ai_context::BotCvar>,
    check_minimum_time: i32,
    files: F,
}

impl<F: BotCatalogFiles> GameBotCatalog<F> {
    pub const SPAWN_QUEUE_DEPTH: usize = 16;

    pub fn new(files: F) -> Self {
        GameBotCatalog {
            bots: Vec::new(),
            bots_count: 0,
            arenas: Vec::new(),
            arenas_count: 0,
            queue: (0..Self::SPAWN_QUEUE_DEPTH)
                .map(|_| SpawnSlot {
                    client_num: 0,
                    spawn_time: 0,
                })
                .collect(),
            minimum_players: None,
            check_minimum_time: 0,
            files,
        }
    }

    pub fn num_bots(&self) -> usize {
        self.bots_count
    }

    pub fn num_arenas(&self) -> usize {
        self.arenas_count
    }

    fn set_info(host: &impl CatalogHost, info: &str, key: &str, value: &str) -> String {
        let mut prints: Vec<String> = Vec::new();
        let result = info_set_value_for_key(info, key, value, &mut prints);
        for line in prints {
            host.print(&line);
        }
        result
    }

    fn load_file(
        files: &F,
        filename: &str,
        destination: &mut Vec<crate::behavior::q3::game_memory::GameMemoryAllocation>,
        count: &mut usize,
        memory: &mut crate::behavior::q3::game_memory::GameMemory,
        parser: &mut quake_core::common_parse::CommonParseState,
        host: &impl CatalogHost,
    ) {
        let Some(bytes) = files.read(filename) else {
            host.print(&format!("^1file not found: {}\n", filename));
            return;
        };
        if bytes.len() >= MAX_TEXT {
            host.print(&format!(
                "^1file too large: {} is {}, max allowed is {}",
                filename,
                bytes.len(),
                MAX_TEXT
            ));
            return;
        }
        let text: String = bytes.iter().map(|byte| *byte as char).collect();
        let mut cursor = quake_core::common_parse::CommonParseCursor::new(&text);
        let mut printer = |line: &str| host.print(line);
        let parsed = parse_game_infos(
            &mut cursor,
            parser,
            memory,
            destination,
            *count,
            MAX_INFOS - *count,
            &mut printer,
        );
        *count += parsed;
    }

    fn load_catalog(
        files: &F,
        kind: &str,
        destination: &mut Vec<crate::behavior::q3::game_memory::GameMemoryAllocation>,
        count: &mut usize,
        memory: &mut crate::behavior::q3::game_memory::GameMemory,
        parser: &mut quake_core::common_parse::CommonParseState,
        host: &impl CatalogHost,
    ) {
        let is_bots = kind == "bots";
        *count = 0;
        let mut variable = crate::behavior::q3::ai_context::BotCvar::new();
        variable.register(
            if is_bots {
                "g_botsFile"
            } else {
                "g_arenasFile"
            },
            None,
        );
        let filename = if variable.value.is_empty() {
            format!("scripts/{}.txt", kind)
        } else {
            variable.value.clone()
        };
        Self::load_file(files, &filename, destination, count, memory, parser, host);
        let extension = if is_bots { ".bot" } else { ".arena" };
        for name in files.list("scripts", extension) {
            let filename = format!("scripts/{}", name);
            if filename.len() >= 128 {
                panic!("Game catalog filename exceeds source 128-byte storage");
            }
            Self::load_file(files, &filename, destination, count, memory, parser, host);
        }
        let total = *count;
        host.print(&format!("{} {} parsed\n", total, kind));
    }

    pub fn get_bot_info_by_number(
        &self,
        memory: &crate::behavior::q3::game_memory::GameMemory,
        number: i32,
        host: &impl CatalogHost,
    ) -> Option<String> {
        if number < 0 || number >= self.bots_count as i32 {
            host.print(&format!("^1Invalid bot number: {}\n", number));
            return None;
        }
        Some(memory.read_allocation(&self.bots[number as usize]))
    }

    pub fn get_bot_info_by_name(
        &self,
        memory: &crate::behavior::q3::game_memory::GameMemory,
        name: &str,
    ) -> Option<String> {
        for index in 0..self.bots_count {
            let info = memory.read_allocation(&self.bots[index]);
            if equal(&info_value_for_key(&info, "name", MAX_INFO), name) {
                return Some(info);
            }
        }
        None
    }

    pub fn get_arena_info_by_map(
        &self,
        memory: &crate::behavior::q3::game_memory::GameMemory,
        map: &str,
    ) -> Option<String> {
        for index in 0..self.arenas_count {
            let info = memory.read_allocation(&self.arenas[index]);
            if equal(&info_value_for_key(&info, "map", MAX_INFO), map) {
                return Some(info);
            }
        }
        None
    }

    pub fn initialize_bots(
        &mut self,
        restart: bool,
        memory: &mut crate::behavior::q3::game_memory::GameMemory,
        parser: &mut quake_core::common_parse::CommonParseState,
        host: &mut impl CatalogHost,
    ) {
        if host.cvar_integer("bot_enable") != 0 {
            Self::load_catalog(
                &self.files,
                "bots",
                &mut self.bots,
                &mut self.bots_count,
                memory,
                parser,
                host,
            );
        }
        Self::load_catalog(
            &self.files,
            "arenas",
            &mut self.arenas,
            &mut self.arenas_count,
            memory,
            parser,
            host,
        );
        for index in 0..self.arenas_count {
            let info = memory.read_allocation(&self.arenas[index]);
            let numbered = Self::set_info(host, &info, "num", &index.to_string());
            memory.write_allocation(&self.arenas[index], &numbered);
        }
        let mut minimum_players = crate::behavior::q3::ai_context::BotCvar::new();
        minimum_players.register("bot_minplayers", None);
        self.minimum_players = Some(minimum_players);
        if host.game_type() != crate::behavior::q3::ai_orders::GT_SINGLE_PLAYER {
            return;
        }
        let serverinfo = host.cvar_info_string();
        let mapname = info_value_for_key(&serverinfo, "mapname", MAX_INFO);
        let mapname = mapname[..mapname.len().min(63)].to_string();
        let Some(arena) = self.get_arena_info_by_map(memory, &mapname) else {
            return;
        };
        let frag = info_value_for_key(&arena, "fraglimit", MAX_INFO);
        let time = info_value_for_key(&arena, "timelimit", MAX_INFO);
        let frag_limit = quake_core::game_numeric::game_atoi(&frag);
        let time_limit = quake_core::game_numeric::game_atoi(&time);
        host.set_cvar("fraglimit", if frag_limit != 0 { &frag } else { "0" });
        host.set_cvar("timelimit", if time_limit != 0 { &time } else { "0" });
        if frag_limit == 0 && time_limit == 0 {
            host.set_cvar("fraglimit", "10");
            host.set_cvar("timelimit", "0");
        }
        let special = info_value_for_key(&arena, "special", MAX_INFO);
        let delay = 2000
            + if equal(&special, "training") {
                10000
            } else {
                0
            };
        if !restart {
            let bots = info_value_for_key(&arena, "bots", MAX_INFO);
            self.spawn_bots(&bots, delay, host);
        }
    }

    fn spawn_bots(&mut self, bot_list: &str, base_delay: i32, host: &mut impl CatalogHost) {
        host.reset_podium_players();
        let mut skill = host.cvar_value("g_spSkill");
        if skill < 1.0 {
            host.set_cvar("g_spSkill", "1");
            skill = 1.0;
        } else if skill > 5.0 {
            host.set_cvar("g_spSkill", "5");
            skill = 5.0;
        }
        let list = source_command_text(bot_list);
        let list = list[..list.len().min(1023)].to_string();
        let mut position = 0usize;
        let mut delay = base_delay;
        let bytes: Vec<u8> = list.bytes().collect();
        while position < bytes.len() {
            while position < bytes.len() && bytes[position] == b' ' {
                position += 1;
            }
            let start = position;
            while position < bytes.len() && bytes[position] != b' ' {
                position += 1;
            }
            let bot = list[start..position].to_string();
            if position < bytes.len() {
                position += 1;
            }
            host.insert_console_command(&game_format(
                "addbot %s %f free %i\n",
                &[
                    GameFormatArgument::Text(bot),
                    GameFormatArgument::Number(skill),
                    GameFormatArgument::Number(delay as f64),
                ],
                32_000,
            ));
            delay = delay.wrapping_add(1500);
        }
    }

    pub fn connect(
        &self,
        client_num: usize,
        restart: bool,
        bot: &impl GameBotCatalogHost,
        host: &impl CatalogHost,
    ) -> bool {
        let info = host.get_userinfo(client_num);
        let info = info[..info.len().min(1023)].to_string();
        let settings = crate::behavior::q3::ai_state::BotSettings {
            character_file: info_value_for_key(&info, "characterfile", MAX_INFO)
                .chars()
                .take(crate::behavior::q3::ai_definitions::BOT_SETTINGS_PATH_LENGTH - 1)
                .collect(),
            skill: quake_core::game_numeric::game_atof(&info_value_for_key(
                &info, "skill", MAX_INFO,
            )) as i32,
            team: info_value_for_key(&info, "team", MAX_INFO)
                .chars()
                .take(crate::behavior::q3::ai_definitions::BOT_SETTINGS_PATH_LENGTH - 1)
                .collect(),
        };
        if !bot.setup_client(client_num as i32, &settings, restart) {
            host.drop_client(client_num, "BotAISetupClient failed");
            return false;
        }
        true
    }

    pub fn shutdown_client(&self, client_num: i32, restart: bool, bot: &impl GameBotCatalogHost) {
        bot.shutdown_client(client_num, restart);
    }

    fn add_bot(
        &mut self,
        name: &str,
        skill: f64,
        requested_team: &str,
        delay: i32,
        alternate_name: &str,
        memory: &crate::behavior::q3::game_memory::GameMemory,
        bot: &impl GameBotCatalogHost,
        host: &mut impl CatalogHost,
    ) {
        let skill = skill as f32 as f64;
        let Some(info) = self.get_bot_info_by_name(memory, name) else {
            host.print(&format!("^1Error: Bot '{}' not defined\n", name));
            return;
        };
        let mut userinfo = String::new();
        let mut set = |userinfo: &mut String, key: &str, value: &str| {
            *userinfo = Self::set_info(host, userinfo, key, value);
        };
        let funname = info_value_for_key(&info, "funname", MAX_INFO);
        let bot_name = info_value_for_key(&info, "name", MAX_INFO);
        let chosen = if !alternate_name.is_empty() {
            alternate_name.to_string()
        } else if !funname.is_empty() {
            funname
        } else {
            bot_name
        };
        set(&mut userinfo, "name", &chosen);
        set(&mut userinfo, "rate", "25000");
        set(&mut userinfo, "snaps", "20");
        set(
            &mut userinfo,
            "skill",
            &game_format("%1.2f", &[GameFormatArgument::Number(skill)], 32_000),
        );
        if (1.0..2.0).contains(&skill) {
            set(&mut userinfo, "handicap", "50");
        } else if (2.0..3.0).contains(&skill) {
            set(&mut userinfo, "handicap", "70");
        } else if (3.0..4.0).contains(&skill) {
            set(&mut userinfo, "handicap", "90");
        }
        let model = info_value_for_key(&info, "model", MAX_INFO);
        let model = if model.is_empty() {
            "visor/default"
        } else {
            &model
        };
        set(&mut userinfo, "model", model);
        set(&mut userinfo, "team_model", model);
        let headmodel = info_value_for_key(&info, "headmodel", MAX_INFO);
        let headmodel = if headmodel.is_empty() {
            model
        } else {
            &headmodel
        };
        set(&mut userinfo, "headmodel", headmodel);
        set(&mut userinfo, "team_headmodel", headmodel);
        let gender = info_value_for_key(&info, "gender", MAX_INFO);
        set(
            &mut userinfo,
            "sex",
            if gender.is_empty() { "male" } else { &gender },
        );
        let color1 = info_value_for_key(&info, "color1", MAX_INFO);
        set(
            &mut userinfo,
            "color1",
            if color1.is_empty() { "4" } else { &color1 },
        );
        let color2 = info_value_for_key(&info, "color2", MAX_INFO);
        set(
            &mut userinfo,
            "color2",
            if color2.is_empty() { "5" } else { &color2 },
        );
        if info_value_for_key(&info, "aifile", MAX_INFO).is_empty() {
            host.print("^1Error: bot has no aifile specified\n");
            return;
        }
        let client_num = bot.allocate_client();
        if client_num == -1 {
            host.print("^1Unable to add bot.  All player slots are in use.\n");
            host.print(
                "^1Start server with more 'open' slots (or check setting of sv_maxclients cvar).\n",
            );
            return;
        }
        let mut team = requested_team.to_string();
        if team.is_empty() {
            team = if host.game_type() >= crate::behavior::q3::ai_orders::GT_TEAM {
                if host.choose_team(client_num as usize) == crate::behavior::q3::ai_orders::TEAM_RED
                {
                    "red".to_string()
                } else {
                    "blue".to_string()
                }
            } else {
                "red".to_string()
            };
        }
        set(
            &mut userinfo,
            "characterfile",
            &info_value_for_key(&info, "aifile", MAX_INFO),
        );
        set(
            &mut userinfo,
            "skill",
            &game_format("%5.2f", &[GameFormatArgument::Number(skill)], 32_000),
        );
        set(&mut userinfo, "team", &team);
        host.activate_bot(client_num as usize);
        host.set_userinfo(client_num as usize, &userinfo);
        if host
            .client_connect(client_num as usize, true, true)
            .is_some()
        {
            return;
        }
        if delay == 0 {
            host.client_begin(client_num as usize);
        } else {
            self.add_to_spawn_queue(client_num, delay, &*host);
        }
        if host.cvar_integer("cl_running") != 0 {
            host.send_server_command(-1, "loaddefered\n");
        }
    }

    pub fn console_command(
        &mut self,
        argv: &[String],
        memory: &crate::behavior::q3::game_memory::GameMemory,
        bot: &impl GameBotCatalogHost,
        host: &mut impl CatalogHost,
    ) {
        let command = argv.first().map(String::as_str).unwrap_or("");
        if equal(command, "botlist") {
            self.list_bots(memory, host);
            return;
        }
        if !equal(command, "addbot") || host.cvar_integer("bot_enable") == 0 {
            return;
        }
        let argument = |index: usize| -> String {
            let value = source_command_text(argv.get(index).map(String::as_str).unwrap_or(""));
            value[..value.len().min(1023)].to_string()
        };
        let name = argument(1);
        if name.is_empty() {
            host.print("Usage: Addbot <botname> [skill 1-5] [team] [msec delay] [altname]\n");
            return;
        }
        let skill = argument(2);
        let delay = argument(4);
        self.add_bot(
            &name,
            if skill.is_empty() {
                4.0
            } else {
                quake_core::game_numeric::game_atof(&skill)
            },
            &argument(3),
            if delay.is_empty() {
                0
            } else {
                quake_core::game_numeric::game_atoi(&delay)
            },
            &argument(5),
            memory,
            bot,
            host,
        );
    }

    fn list_bots(
        &self,
        memory: &crate::behavior::q3::game_memory::GameMemory,
        host: &impl CatalogHost,
    ) {
        host.print("^1name             model            aifile              funname\n");
        for index in 0..self.bots_count {
            let info = memory.read_allocation(&self.bots[index]);
            let name = info_value_for_key(&info, "name", MAX_INFO);
            let model = info_value_for_key(&info, "model", MAX_INFO);
            let aifile = info_value_for_key(&info, "aifile", MAX_INFO);
            let funname = info_value_for_key(&info, "funname", MAX_INFO);
            host.print(&game_format(
                "%-16s %-16s %-20s %-20s\n",
                &[
                    GameFormatArgument::Text(if name.is_empty() {
                        "UnnamedPlayer".into()
                    } else {
                        name
                    }),
                    GameFormatArgument::Text(if model.is_empty() {
                        "visor/default".into()
                    } else {
                        model
                    }),
                    GameFormatArgument::Text(if aifile.is_empty() {
                        "bots/default_c.c".into()
                    } else {
                        aifile
                    }),
                    GameFormatArgument::Text(funname),
                ],
                32_000,
            ));
        }
    }

    fn add_to_spawn_queue(&mut self, client_num: i32, delay: i32, host: &impl CatalogHost) {
        for slot in self.queue.iter_mut() {
            if slot.spawn_time == 0 {
                slot.spawn_time = (host.clock_time() as i32).wrapping_add(delay);
                slot.client_num = client_num;
                return;
            }
        }
        host.print("^3Unable to delay spawn\n");
        host.client_begin(client_num as usize);
    }

    pub fn remove_queued_begin(&mut self, client_num: i32) {
        for slot in self.queue.iter_mut() {
            if slot.client_num == client_num {
                slot.spawn_time = 0;
                return;
            }
        }
    }

    pub fn check_spawn(
        &mut self,
        memory: &crate::behavior::q3::game_memory::GameMemory,
        host: &mut impl CatalogHost,
    ) {
        self.check_minimum_players(memory, host);
        let now = host.clock_time() as i32;
        for slot in self.queue.iter_mut() {
            if slot.spawn_time == 0 || slot.spawn_time > now {
                continue;
            }
            let client_num = slot.client_num;
            host.client_begin(client_num as usize);
            slot.spawn_time = 0;
            if host.game_type() == crate::behavior::q3::ai_orders::GT_SINGLE_PLAYER {
                let userinfo = host.get_userinfo(client_num as usize);
                let userinfo = userinfo[..userinfo.len().min(1023)].to_string();
                let model = info_value_for_key(&userinfo, "model", MAX_INFO);
                let model = model[..model.len().min(63)].to_string();
                let slash = model.rfind('/');
                let mut skin = match slash {
                    None => model.clone(),
                    Some(index) => model[index + 1..].to_string(),
                };
                if equal(&skin, "default") {
                    skin = match slash {
                        None => model.clone(),
                        Some(index) => model[..index].to_string(),
                    };
                }
                host.append_console_command(&game_format(
                    "play sound/player/announce/%s.wav\n",
                    &[GameFormatArgument::Text(skin)],
                    32_000,
                ));
            }
        }
    }

    fn eligible_client(
        &self,
        number: usize,
        team: i32,
        bot: bool,
        host: &impl CatalogHost,
    ) -> bool {
        let entity = host.entity(number);
        match &entity.player {
            Some(player) => {
                player.connected && entity.bot == bot && (team < 0 || player.team == team)
            }
            None => false,
        }
    }

    pub fn count_human_players(&self, team: i32, host: &impl CatalogHost) -> i32 {
        let mut count = 0;
        for index in 0..host.max_clients() {
            if self.eligible_client(index, team, false, host) {
                count += 1;
            }
        }
        count
    }

    pub fn count_bot_players(&self, team: i32, host: &impl CatalogHost) -> i32 {
        let mut count = 0;
        for index in 0..host.max_clients() {
            if self.eligible_client(index, team, true, host) {
                count += 1;
            }
        }
        let now = host.clock_time() as i32;
        for slot in self.queue.iter() {
            if slot.spawn_time != 0 && slot.spawn_time <= now {
                count += 1;
            }
        }
        count
    }

    fn name_in_use(&self, name: &str, team: i32, host: &impl CatalogHost) -> bool {
        for index in 0..host.max_clients() {
            if self.eligible_client(index, team, true, host)
                && equal(
                    name,
                    host.entity(index)
                        .player
                        .as_ref()
                        .map(|player| player.name.as_str())
                        .unwrap_or(""),
                )
            {
                return true;
            }
        }
        false
    }

    pub fn add_random_bot(
        &self,
        team: i32,
        memory: &crate::behavior::q3::game_memory::GameMemory,
        host: &impl CatalogHost,
    ) -> bool {
        let mut count = 0;
        for index in 0..self.bots_count {
            let info = memory.read_allocation(&self.bots[index]);
            let bot_name = info_value_for_key(&info, "name", MAX_INFO);
            if !self.name_in_use(&bot_name, team, host) {
                count += 1;
            }
        }
        let mut selected = quake_core::numeric::qvm_float_to_int(
            (host.random() % 32768) as f64 / 32768.0 * count as f64,
        );
        for index in 0..self.bots_count {
            let info = memory.read_allocation(&self.bots[index]);
            let bot_name = info_value_for_key(&info, "name", MAX_INFO);
            if self.name_in_use(&bot_name, team, host) {
                continue;
            }
            selected -= 1;
            if selected > 0 {
                continue;
            }
            let skill = host.cvar_value("g_spSkill");
            let team_name = if team == crate::behavior::q3::ai_orders::TEAM_RED {
                "red"
            } else if team == crate::behavior::q3::ai_orders::TEAM_BLUE {
                "blue"
            } else {
                ""
            };
            let clean_name = clean(&bot_name[..bot_name.len().min(35)]);
            host.insert_console_command(&game_format(
                "addbot %s %f %s %i\n",
                &[
                    GameFormatArgument::Text(clean_name),
                    GameFormatArgument::Number(skill),
                    GameFormatArgument::Text(team_name.to_string()),
                    GameFormatArgument::Number(0.0),
                ],
                32_000,
            ));
            return true;
        }
        false
    }

    pub fn add_match_bot(
        &self,
        memory: &crate::behavior::q3::game_memory::GameMemory,
        host: &impl CatalogHost,
    ) -> bool {
        if host.cvar_integer("bot_enable") == 0 {
            return false;
        }
        if host.game_type() >= crate::behavior::q3::ai_orders::GT_TEAM {
            let red = self.count_human_players(crate::behavior::q3::ai_orders::TEAM_RED, host)
                + self.count_bot_players(crate::behavior::q3::ai_orders::TEAM_RED, host);
            let blue = self.count_human_players(crate::behavior::q3::ai_orders::TEAM_BLUE, host)
                + self.count_bot_players(crate::behavior::q3::ai_orders::TEAM_BLUE, host);
            return self.add_random_bot(
                if red <= blue {
                    crate::behavior::q3::ai_orders::TEAM_RED
                } else {
                    crate::behavior::q3::ai_orders::TEAM_BLUE
                },
                memory,
                host,
            );
        }
        self.add_random_bot(crate::behavior::q3::ai_orders::TEAM_FREE, memory, host)
    }

    pub fn remove_random_bot(&self, team: i32, host: &impl CatalogHost) -> bool {
        for index in 0..host.max_clients() {
            if !self.eligible_client(index, team, true, host) {
                continue;
            }
            let name = host
                .entity(index)
                .player
                .map(|player| player.name)
                .unwrap_or_default();
            if name.len() >= 36 {
                panic!("Bot netname exceeds source 36-byte storage");
            }
            host.insert_console_command(&game_format(
                "kick %s\n",
                &[GameFormatArgument::Text(clean(&name))],
                32_000,
            ));
            return true;
        }
        false
    }

    pub fn check_minimum_players(
        &mut self,
        memory: &crate::behavior::q3::game_memory::GameMemory,
        host: &mut impl CatalogHost,
    ) {
        if host.clock_intermission() != 0.0 {
            return;
        }
        let time = host.clock_time() as i32;
        if self.check_minimum_time > time.wrapping_sub(10000) {
            return;
        }
        self.check_minimum_time = time;
        let Some(minimum_players) = self.minimum_players.as_mut() else {
            panic!("G_CheckMinimumPlayers requires G_InitBots");
        };
        minimum_players.update_from(None);
        let mut minimum = minimum_players.integer_value;
        if minimum <= 0 {
            return;
        }
        let max_clients = host.max_clients() as i32;
        let game_type = host.game_type();
        if game_type >= crate::behavior::q3::ai_orders::GT_TEAM {
            let half = max_clients / 2;
            if minimum >= half {
                minimum = half - 1;
            }
            self.check_minimum_team(
                crate::behavior::q3::ai_orders::TEAM_RED,
                crate::behavior::q3::ai_orders::TEAM_RED,
                crate::behavior::q3::ai_orders::TEAM_RED,
                false,
                minimum,
                memory,
                host,
            );
            self.check_minimum_team(
                crate::behavior::q3::ai_orders::TEAM_BLUE,
                crate::behavior::q3::ai_orders::TEAM_BLUE,
                crate::behavior::q3::ai_orders::TEAM_BLUE,
                false,
                minimum,
                memory,
                host,
            );
        } else if game_type == crate::behavior::q3::ai_orders::GT_TOURNAMENT {
            if minimum >= max_clients {
                minimum = max_clients - 1;
            }
            self.check_minimum_team(
                -1,
                crate::behavior::q3::ai_orders::TEAM_FREE,
                -1,
                true,
                minimum,
                memory,
                host,
            );
        } else if game_type == crate::behavior::q3::ai_orders::GT_FFA {
            if minimum >= max_clients {
                minimum = max_clients - 1;
            }
            self.check_minimum_team(
                crate::behavior::q3::ai_orders::TEAM_FREE,
                crate::behavior::q3::ai_orders::TEAM_FREE,
                crate::behavior::q3::ai_orders::TEAM_FREE,
                false,
                minimum,
                memory,
                host,
            );
        }
    }

    fn check_minimum_team(
        &self,
        count_team: i32,
        add_team: i32,
        remove_team: i32,
        tournament: bool,
        minimum: i32,
        memory: &crate::behavior::q3::game_memory::GameMemory,
        host: &mut impl CatalogHost,
    ) {
        let humans = self.count_human_players(count_team, host);
        let bots = self.count_bot_players(count_team, host);
        if humans + bots < minimum {
            self.add_random_bot(add_team, memory, host);
        } else if humans + bots > minimum && bots != 0 {
            if !tournament
                || !self.remove_random_bot(crate::behavior::q3::ai_orders::TEAM_SPECTATOR, host)
            {
                self.remove_random_bot(remove_team, host);
            }
        }
    }
}
