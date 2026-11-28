// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot data schemas. Port of
//! `bots/behavior/rerelease/data/botdata.ts` (all readers: characters,
//! weapons, items, monsters, interactables, game rules, teams, dangers,
//! chats, bot settings).

use super::blockparse::{
    field_flag_list, field_number, field_string, parse_blocks, Block, BlockField,
};

/// `BotDataFormat` (`data/botdata.ts`): which rerelease's
/// bots/*.txt dialect a file uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotDataFormat {
    Q1,
    Q2,
}

impl BotDataFormat {
    /// Source tag (`"q1"` / `"q2"`).
    pub fn as_str(self) -> &'static str {
        match self {
            BotDataFormat::Q1 => "q1",
            BotDataFormat::Q2 => "q2",
        }
    }

    /// `parseWeapons`' `format` argument.
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "q1" => Some(BotDataFormat::Q1),
            "q2" => Some(BotDataFormat::Q2),
            _ => None,
        }
    }
}

/// `BotSourceEntry` (`data/botdata.ts`): every record's base –
/// its source block plus the ordered unknown fields.
pub struct BotSourceEntry {
    pub source: Block,
    pub unknown: Vec<BlockField>,
}

impl Default for BotSourceEntry {
    fn default() -> Self {
        BotSourceEntry {
            source: Block {
                header: Vec::new(),
                fields: Vec::new(),
                line: 0,
            },
            unknown: Vec::new(),
        }
    }
}

/// `BotInteractableBounds` (`data/botdata.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotInteractableBounds {
    pub mins: [f64; 3],
    pub maxs: [f64; 3],
}

/// `BotRuleCondition` (`data/botdata.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct BotRuleCondition {
    pub cvar: String,
    pub value: f64,
}

pub struct CharacterEntry {
    pub fun_name: String,
    pub name: String,
    pub skin: String,
    pub dogtag: String,
    pub shirt_color: f64,
    pub pants_color: f64,
    pub unknown: Vec<BlockField>,
}

impl CharacterEntry {
    pub fn new() -> Self {
        CharacterEntry {
            fun_name: String::new(),
            name: String::new(),
            skin: String::new(),
            dogtag: String::new(),
            shirt_color: 0.0,
            pants_color: 0.0,
            unknown: Vec::new(),
        }
    }
}

pub struct CharactersResult {
    pub entries: Vec<CharacterEntry>,
    pub errors: Vec<String>,
}

fn expect_string(
    errors: &mut Vec<String>,
    key: &str,
    values: &[String],
    line: usize,
) -> Option<String> {
    let s = field_string(values);
    if s.is_none() {
        errors.push(format!(
            "line {}: \"{}\" expects a single string",
            line, key
        ));
    }
    s
}

fn expect_number(
    errors: &mut Vec<String>,
    key: &str,
    values: &[String],
    line: usize,
) -> Option<f64> {
    let n = field_number(values);
    if n.is_none() {
        errors.push(format!(
            "line {}: \"{}\" expects a single number",
            line, key
        ));
    }
    n
}

pub fn parse_characters(text: &str) -> CharactersResult {
    let parsed = parse_blocks(text);
    let mut errors: Vec<String> = parsed
        .errors
        .iter()
        .map(|e| format!("line {}: {}", e.line, e.message))
        .collect();
    let mut entries: Vec<CharacterEntry> = Vec::new();
    for block in parsed.blocks {
        let mut entry = CharacterEntry::new();
        for f in block.fields {
            match f.key.as_str() {
                "fun_name" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.fun_name = s;
                    }
                }
                "name" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.name = s;
                    }
                }
                "skin" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.skin = s;
                    }
                }
                "dogtag" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.dogtag = s;
                    }
                }
                "shirt_color" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.shirt_color = n;
                    }
                }
                "pants_color" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.pants_color = n;
                    }
                }
                _ => {
                    errors.push(format!("line {}: unknown key \"{}\"", f.line, f.key));
                    entry.unknown.push(f);
                }
            }
        }
        entries.push(entry);
    }
    CharactersResult { entries, errors }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BotWeaponIdentity {
    Q1Bit { bit: f64 },
    Q2Classname { classname: String },
}

pub struct WeaponEntry {
    pub identity_bit: f64,
    pub identity_classname: String,
    pub identity_is_q1: bool,
    pub speed: f64,
    pub ideal_fov: f64,
    pub trigger_type: String,
    pub trigger_hold: f64,
    pub trigger_cooldown: f64,
    pub name: String,
    pub number: f64,
    pub damage: f64,
    pub min_range: f64,
    pub max_range: f64,
    pub min_height: f64,
    pub max_height: f64,
    pub priority: f64,
    pub ammo: String,
    pub ammo_name: String,
    pub min_ammo: f64,
    pub max_ammo: f64,
    pub flags: Vec<String>,
    pub aim_point: String,
    pub unknown: Vec<BlockField>,
}

impl WeaponEntry {
    pub fn new() -> Self {
        WeaponEntry {
            identity_bit: 0.0,
            identity_classname: String::new(),
            identity_is_q1: true,
            speed: 0.0,
            ideal_fov: 0.0,
            trigger_type: "continuous".to_string(),
            trigger_hold: 0.0,
            trigger_cooldown: 0.0,
            name: String::new(),
            number: 0.0,
            damage: 0.0,
            min_range: 0.0,
            max_range: 0.0,
            min_height: 0.0,
            max_height: 0.0,
            priority: 0.0,
            ammo: String::new(),
            ammo_name: String::new(),
            min_ammo: 0.0,
            max_ammo: 0.0,
            flags: Vec::new(),
            aim_point: String::new(),
            unknown: Vec::new(),
        }
    }
}

pub struct WeaponsResult {
    pub entries: Vec<WeaponEntry>,
    pub errors: Vec<String>,
}

pub fn parse_weapons(text: &str, format: &str) -> WeaponsResult {
    let parsed = parse_blocks(text);
    let mut errors: Vec<String> = parsed
        .errors
        .iter()
        .map(|e| format!("line {}: {}", e.line, e.message))
        .collect();
    let mut entries: Vec<WeaponEntry> = Vec::new();
    for block in parsed.blocks {
        let mut entry = WeaponEntry::new();
        for f in block.fields {
            match f.key.as_str() {
                "name" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.name = s;
                    }
                }
                "speed" => {
                    if let Some(v) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.speed = v;
                    }
                }
                "ideal_fov" => {
                    if let Some(v) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.ideal_fov = v;
                    }
                }
                "trigger_hold" => {
                    if let Some(v) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.trigger_hold = v;
                    }
                }
                "trigger_cooldown" => {
                    if let Some(v) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.trigger_cooldown = v;
                    }
                }
                "trigger_type" => {
                    let v = expect_string(&mut errors, &f.key, &f.values, f.line);
                    match v.as_deref() {
                        Some("continuous") | Some("hold_and_release") => {
                            entry.trigger_type = v.unwrap();
                        }
                        Some(other) => {
                            errors.push(format!(
                                "line {}: unsupported trigger_type \"{}\"",
                                f.line, other
                            ));
                        }
                        None => {}
                    }
                }
                "number" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.number = n;
                    }
                }
                "damage" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.damage = n;
                    }
                }
                "min_range" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.min_range = n;
                    }
                }
                "max_range" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.max_range = n;
                    }
                }
                "min_height" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.min_height = n;
                    }
                }
                "max_height" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.max_height = n;
                    }
                }
                "priority" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.priority = n;
                    }
                }
                "ammo" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.ammo = s;
                    }
                }
                "ammo_name" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.ammo_name = s;
                    }
                }
                "min_ammo" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.min_ammo = n;
                    }
                }
                "max_ammo" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.max_ammo = n;
                    }
                }
                "flags" => {
                    entry.flags = field_flag_list(&f.values);
                }
                "aim_point" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.aim_point = s;
                    }
                }
                _ => {
                    errors.push(format!("line {}: unknown key \"{}\"", f.line, f.key));
                    entry.unknown.push(f);
                }
            }
        }
        if format == "q1" {
            entry.identity_is_q1 = true;
            entry.identity_bit = entry.number;
        } else {
            entry.identity_is_q1 = false;
            entry.identity_classname = entry.name.clone();
        }
        entries.push(entry);
    }
    WeaponsResult { entries, errors }
}

pub struct ItemSpawnflag {
    pub bit: f64,
    pub name: String,
}

pub struct ItemEntry {
    pub sight_dist: f64,
    pub name: String,
    pub spawnflags: Vec<ItemSpawnflag>,
    pub flags: Vec<String>,
    pub team: Option<f64>,
    pub unknown: Vec<BlockField>,
}

impl ItemEntry {
    pub fn new() -> Self {
        ItemEntry {
            sight_dist: 3.4028234663852886e38,
            name: String::new(),
            spawnflags: Vec::new(),
            flags: Vec::new(),
            team: None,
            unknown: Vec::new(),
        }
    }
}

pub struct ItemsResult {
    pub entries: Vec<ItemEntry>,
    pub errors: Vec<String>,
}

pub fn parse_items(text: &str) -> ItemsResult {
    let parsed = parse_blocks(text);
    let mut errors: Vec<String> = parsed
        .errors
        .iter()
        .map(|e| format!("line {}: {}", e.line, e.message))
        .collect();
    let mut entries: Vec<ItemEntry> = Vec::new();
    for block in parsed.blocks {
        let mut entry = ItemEntry::new();
        for f in block.fields {
            match f.key.as_str() {
                "name" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.name = s;
                    }
                }
                "sight_dist" => {
                    if let Some(v) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.sight_dist = v;
                    }
                }
                "flags" => {
                    entry.flags = field_flag_list(&f.values);
                }
                "spawnflags" => {
                    if f.values.len() == 3 && f.values[1] == "=" {
                        let bit: f64 = f.values[0].parse().unwrap_or(f64::NAN);
                        if !bit.is_finite() || bit.fract() != 0.0 {
                            errors.push(format!(
                                "line {}: \"spawnflags\" bit \"{}\" is not an integer",
                                f.line, f.values[0]
                            ));
                        } else {
                            entry.spawnflags.push(ItemSpawnflag {
                                bit,
                                name: f.values[2].clone(),
                            });
                        }
                    } else {
                        errors.push(format!(
                            "line {}: \"spawnflags\" expects \"BIT = name\"",
                            f.line
                        ));
                    }
                }
                "team" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.team = Some(n);
                    }
                }
                _ => {
                    errors.push(format!("line {}: unknown key \"{}\"", f.line, f.key));
                    entry.unknown.push(f);
                }
            }
        }
        entries.push(entry);
    }
    ItemsResult { entries, errors }
}

pub struct MonsterEntry {
    pub classname: String,
    pub flags: Vec<String>,
    pub unknown: Vec<BlockField>,
}

impl MonsterEntry {
    pub fn new() -> Self {
        MonsterEntry {
            classname: String::new(),
            flags: Vec::new(),
            unknown: Vec::new(),
        }
    }
}

pub struct MonstersResult {
    pub entries: Vec<MonsterEntry>,
    pub errors: Vec<String>,
}

pub fn parse_monsters(text: &str) -> MonstersResult {
    let parsed = parse_blocks(text);
    let mut errors: Vec<String> = parsed
        .errors
        .iter()
        .map(|e| format!("line {}: {}", e.line, e.message))
        .collect();
    let mut entries: Vec<MonsterEntry> = Vec::new();
    for block in parsed.blocks {
        let mut entry = MonsterEntry::new();
        for f in block.fields {
            match f.key.as_str() {
                "classname" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.classname = s;
                    }
                }
                "flags" => {
                    entry.flags = field_flag_list(&f.values);
                }
                _ => {
                    errors.push(format!("line {}: unknown key \"{}\"", f.line, f.key));
                    entry.unknown.push(f);
                }
            }
        }
        entries.push(entry);
    }
    MonstersResult { entries, errors }
}

pub struct InteractableEntry {
    pub name: String,
    pub interaction: String,
    pub spawnflags: Option<f64>,
    pub health: Option<bool>,
    pub targetname: Option<bool>,
    pub logic_op: Option<String>,
    pub bounds: Option<([f64; 3], [f64; 3])>,
    pub unknown: Vec<BlockField>,
}

impl InteractableEntry {
    pub fn new() -> Self {
        InteractableEntry {
            name: String::new(),
            interaction: String::new(),
            spawnflags: None,
            health: None,
            targetname: None,
            logic_op: None,
            bounds: None,
            unknown: Vec::new(),
        }
    }
}

pub struct InteractablesResult {
    pub entries: Vec<InteractableEntry>,
    pub errors: Vec<String>,
}

fn expect_bool(
    errors: &mut Vec<String>,
    key: &str,
    values: &[String],
    line: usize,
) -> Option<bool> {
    let b = super::blockparse::field_bool(values);
    if b.is_none() {
        errors.push(format!(
            "line {}: \"{}\" expects \"true\" or \"false\"",
            line, key
        ));
    }
    b
}

pub fn parse_interactables(text: &str) -> InteractablesResult {
    let parsed = parse_blocks(text);
    let mut errors: Vec<String> = parsed
        .errors
        .iter()
        .map(|e| format!("line {}: {}", e.line, e.message))
        .collect();
    let mut entries: Vec<InteractableEntry> = Vec::new();
    for block in parsed.blocks {
        let mut entry = InteractableEntry::new();
        for f in block.fields {
            match f.key.as_str() {
                "name" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.name = s;
                    }
                }
                "interaction" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.interaction = s;
                    }
                }
                "spawnflags" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.spawnflags = Some(n);
                    }
                }
                "health" => {
                    if let Some(b) = expect_bool(&mut errors, &f.key, &f.values, f.line) {
                        entry.health = Some(b);
                    }
                }
                "targetname" => {
                    if let Some(b) = expect_bool(&mut errors, &f.key, &f.values, f.line) {
                        entry.targetname = Some(b);
                    }
                }
                "bounds" => {
                    let v = &f.values;
                    let idx = [1usize, 2, 3, 6, 7, 8];
                    let coords: Vec<f64> = idx
                        .iter()
                        .map(|i| v.get(*i).and_then(|t| t.parse().ok()).unwrap_or(f64::NAN))
                        .collect();
                    let ok = v.len() == 10
                        && v[0] == "{"
                        && v[4] == "}"
                        && v[5] == "{"
                        && v[9] == "}"
                        && coords.len() == 6
                        && coords.iter().all(|c| c.is_finite());
                    if !ok {
                        errors.push(format!(
                            "line {}: \"bounds\" expects {{ x y z }} {{ x y z }}",
                            f.line
                        ));
                    } else {
                        entry.bounds = Some((
                            [coords[0], coords[1], coords[2]],
                            [coords[3], coords[4], coords[5]],
                        ));
                    }
                }
                "logic_op" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.logic_op = Some(s);
                    }
                }
                _ => {
                    errors.push(format!("line {}: unknown key \"{}\"", f.line, f.key));
                    entry.unknown.push(f);
                }
            }
        }
        entries.push(entry);
    }
    InteractablesResult { entries, errors }
}

pub struct GameRuleEntry {
    pub conditions: Vec<(String, f64)>,
    pub only_game_type: Option<String>,
    pub not_game_type: Option<String>,
    pub logic_op: String,
    pub has_teams: Option<bool>,
    pub team_damage: Option<bool>,
    pub weapon_stay_specified: bool,
    pub cvar: String,
    pub value: f64,
    pub weapon_stay: bool,
    pub game_type: String,
    pub unknown: Vec<BlockField>,
}

impl GameRuleEntry {
    pub fn new() -> Self {
        GameRuleEntry {
            conditions: Vec::new(),
            only_game_type: None,
            not_game_type: None,
            logic_op: "or".to_string(),
            has_teams: None,
            team_damage: None,
            weapon_stay_specified: false,
            cvar: String::new(),
            value: 0.0,
            weapon_stay: false,
            game_type: String::new(),
            unknown: Vec::new(),
        }
    }
}

pub struct GameRulesResult {
    pub entries: Vec<GameRuleEntry>,
    pub errors: Vec<String>,
}

pub fn parse_game_rules(text: &str) -> GameRulesResult {
    let parsed = parse_blocks(text);
    let mut errors: Vec<String> = parsed
        .errors
        .iter()
        .map(|e| format!("line {}: {}", e.line, e.message))
        .collect();
    let mut entries: Vec<GameRuleEntry> = Vec::new();
    for block in parsed.blocks {
        let block_line = block.line;
        let mut entry = GameRuleEntry::new();
        let mut cvars: Vec<String> = Vec::new();
        let mut values: Vec<f64> = Vec::new();
        for f in block.fields {
            match f.key.as_str() {
                "cvar" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.cvar = s.clone();
                        cvars.push(s);
                    }
                }
                "value" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.value = n;
                        values.push(n);
                    }
                }
                "weapon_stay" => {
                    if let Some(b) = expect_bool(&mut errors, &f.key, &f.values, f.line) {
                        entry.weapon_stay = b;
                        entry.weapon_stay_specified = true;
                    }
                }
                "has_teams" => {
                    if let Some(v) = expect_bool(&mut errors, &f.key, &f.values, f.line) {
                        entry.has_teams = Some(v);
                    }
                }
                "team_damage" => {
                    if let Some(v) = expect_bool(&mut errors, &f.key, &f.values, f.line) {
                        entry.team_damage = Some(v);
                    }
                }
                "only_gametype" => {
                    if let Some(v) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.only_game_type = Some(v);
                    }
                }
                "not_gametype" => {
                    if let Some(v) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.not_game_type = Some(v);
                    }
                }
                "logic_op" => {
                    let v = expect_string(&mut errors, &f.key, &f.values, f.line);
                    match v.as_deref() {
                        Some("and") | Some("or") => {
                            entry.logic_op = v.unwrap();
                        }
                        Some(other) => {
                            errors.push(format!(
                                "line {}: unsupported logic_op \"{}\"",
                                f.line, other
                            ));
                        }
                        None => {}
                    }
                }
                "game_type" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.game_type = s;
                    }
                }
                _ => {
                    errors.push(format!("line {}: unknown key \"{}\"", f.line, f.key));
                    entry.unknown.push(f);
                }
            }
        }
        if cvars.len() != values.len() || cvars.len() > 2 {
            errors.push(format!(
                "line {}: game rule expects one or two paired cvar/value entries",
                block_line
            ));
        }
        for (index, cvar) in cvars.iter().enumerate() {
            if let Some(value) = values.get(index) {
                entry.conditions.push((cvar.clone(), *value));
            }
        }
        entries.push(entry);
    }
    GameRulesResult { entries, errors }
}

pub struct TeamEntry {
    pub value: f64,
    pub name: String,
    pub unknown: Vec<BlockField>,
}

impl TeamEntry {
    pub fn new() -> Self {
        TeamEntry {
            value: 0.0,
            name: String::new(),
            unknown: Vec::new(),
        }
    }
}

pub struct TeamsResult {
    pub entries: Vec<TeamEntry>,
    pub errors: Vec<String>,
}

pub fn parse_teams(text: &str) -> TeamsResult {
    let parsed = parse_blocks(text);
    let mut errors: Vec<String> = parsed
        .errors
        .iter()
        .map(|e| format!("line {}: {}", e.line, e.message))
        .collect();
    let mut entries: Vec<TeamEntry> = Vec::new();
    for block in parsed.blocks {
        let mut entry = TeamEntry::new();
        for f in block.fields {
            match f.key.as_str() {
                "value" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.value = n;
                    }
                }
                "name" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.name = s;
                    }
                }
                _ => {
                    errors.push(format!("line {}: unknown key \"{}\"", f.line, f.key));
                    entry.unknown.push(f);
                }
            }
        }
        entries.push(entry);
    }
    TeamsResult { entries, errors }
}

pub struct DangerEntry {
    pub name: String,
    pub sight_dist: f64,
    pub flags: Vec<String>,
    pub unknown: Vec<BlockField>,
}

impl DangerEntry {
    pub fn new() -> Self {
        DangerEntry {
            name: String::new(),
            sight_dist: 3.4028234663852886e38,
            flags: Vec::new(),
            unknown: Vec::new(),
        }
    }
}

pub struct DangersResult {
    pub entries: Vec<DangerEntry>,
    pub errors: Vec<String>,
}

pub fn parse_dangers(text: &str) -> DangersResult {
    let parsed = parse_blocks(text);
    let mut errors: Vec<String> = parsed
        .errors
        .iter()
        .map(|e| format!("line {}: {}", e.line, e.message))
        .collect();
    let mut entries: Vec<DangerEntry> = Vec::new();
    for block in parsed.blocks {
        let mut entry = DangerEntry::new();
        for f in block.fields {
            match f.key.as_str() {
                "name" => {
                    if let Some(v) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.name = v;
                    }
                }
                "sight_dist" => {
                    if let Some(v) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.sight_dist = v;
                    }
                }
                "flags" => {
                    entry.flags = field_flag_list(&f.values);
                }
                _ => {
                    errors.push(format!("line {}: unknown key \"{}\"", f.line, f.key));
                    entry.unknown.push(f);
                }
            }
        }
        entries.push(entry);
    }
    DangersResult { entries, errors }
}

pub struct ChatEntry {
    pub locstring: String,
    pub ty: String,
    pub time: f64,
    pub chance: f64,
    pub team: bool,
    pub unknown: Vec<BlockField>,
}

impl ChatEntry {
    pub fn new() -> Self {
        ChatEntry {
            locstring: String::new(),
            ty: String::new(),
            time: 0.0,
            chance: 0.0,
            team: false,
            unknown: Vec::new(),
        }
    }
}

pub struct ChatsResult {
    pub entries: Vec<ChatEntry>,
    pub errors: Vec<String>,
}

pub fn parse_chats(text: &str) -> ChatsResult {
    let parsed = parse_blocks(text);
    let mut errors: Vec<String> = parsed
        .errors
        .iter()
        .map(|e| format!("line {}: {}", e.line, e.message))
        .collect();
    let mut entries: Vec<ChatEntry> = Vec::new();
    for block in parsed.blocks {
        let mut entry = ChatEntry::new();
        for f in block.fields {
            match f.key.as_str() {
                "locstring" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.locstring = s;
                    }
                }
                "type" => {
                    if let Some(s) = expect_string(&mut errors, &f.key, &f.values, f.line) {
                        entry.ty = s;
                    }
                }
                "time" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.time = n;
                    }
                }
                "chance" => {
                    if let Some(n) = expect_number(&mut errors, &f.key, &f.values, f.line) {
                        entry.chance = n;
                    }
                }
                "team" => {
                    if let Some(b) = expect_bool(&mut errors, &f.key, &f.values, f.line) {
                        entry.team = b;
                    }
                }
                _ => {
                    errors.push(format!("line {}: unknown key \"{}\"", f.line, f.key));
                    entry.unknown.push(f);
                }
            }
        }
        entries.push(entry);
    }
    ChatsResult { entries, errors }
}

pub struct BotAimingSettings2 {
    pub max_acceleration: f64,
    pub spring_stiffness: f64,
    pub damping: f64,
    pub velocity_offset: f64,
    pub lead_targets: bool,
    pub modifier_max_angle: f64,
    pub modifier_apply_time: f64,
    pub modifier_accel_scalar: f64,
    pub modifier_spring_scalar: f64,
    pub modifier_damping_scalar: f64,
}

impl BotAimingSettings2 {
    pub fn new() -> Self {
        BotAimingSettings2 {
            max_acceleration: 0.0,
            spring_stiffness: 0.0,
            damping: 0.0,
            velocity_offset: 0.0,
            lead_targets: false,
            modifier_max_angle: 0.0,
            modifier_apply_time: 0.0,
            modifier_accel_scalar: 0.0,
            modifier_spring_scalar: 0.0,
            modifier_damping_scalar: 0.0,
        }
    }
}

pub struct BotBehaviorSettings {
    pub combat_max_item_dist: f64,
    pub combat_min_health_pct: f64,
    pub combat_min_ammo_pct: f64,
    pub combat_min_armor_pct: f64,
    pub combat_grab_weapons: bool,
    pub react_to_dangers: bool,
    pub allow_combat: bool,
    pub allow_grab_items_in_combat: bool,
    pub allow_melee: bool,
    pub allow_check_six: bool,
    pub allow_grab_items: bool,
    pub allow_grab_power_items: bool,
    pub defer_power_items_to_humans: bool,
    pub min_respawn_time: f64,
    pub max_respawn_time: f64,
}

impl BotBehaviorSettings {
    pub fn new() -> Self {
        BotBehaviorSettings {
            combat_max_item_dist: 512.0,
            combat_min_health_pct: 100.0,
            combat_min_ammo_pct: 100.0,
            combat_min_armor_pct: 100.0,
            combat_grab_weapons: true,
            react_to_dangers: false,
            allow_combat: false,
            allow_grab_items_in_combat: false,
            allow_melee: false,
            allow_check_six: false,
            allow_grab_items: false,
            allow_grab_power_items: false,
            defer_power_items_to_humans: false,
            min_respawn_time: 0.0,
            max_respawn_time: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BotMovementSettings {
    pub allow_jumping_in_combat: bool,
    pub jump_chance: f64,
    pub jump_cooldown: f64,
    pub walk_only: bool,
    pub allow_rocket_jumping: bool,
}

impl BotMovementSettings {
    pub fn new() -> Self {
        BotMovementSettings {
            allow_jumping_in_combat: false,
            jump_chance: 0.0,
            jump_cooldown: 0.0,
            walk_only: false,
            allow_rocket_jumping: false,
        }
    }
}

pub struct BotSensesSettings2 {
    pub sight_time: f64,
    pub sight_decay_time: f64,
    pub invis_enemy_sight_scalar: f64,
    pub max_invis_enemy_sight_dist: f64,
    pub fov_angle: f64,
    pub forget_non_vis_enemy_time: f64,
    pub sound_range: f64,
    pub sound_time: f64,
    pub sound_decay_time: f64,
    pub sound_persist_time: f64,
}

impl BotSensesSettings2 {
    pub fn new() -> Self {
        BotSensesSettings2 {
            sight_time: 0.0,
            sight_decay_time: 0.0,
            invis_enemy_sight_scalar: 0.0,
            max_invis_enemy_sight_dist: 0.0,
            fov_angle: 0.0,
            forget_non_vis_enemy_time: 0.0,
            sound_range: 0.0,
            sound_time: 0.0,
            sound_decay_time: 0.0,
            sound_persist_time: 0.0,
        }
    }
}

pub struct BotWeaponSenseSettings2 {
    pub fov_scalar: f64,
    pub decay_time: f64,
    pub fov_angle: f64,
    pub sight_time: f64,
}

impl BotWeaponSenseSettings2 {
    pub fn new() -> Self {
        BotWeaponSenseSettings2 {
            fov_scalar: 0.0,
            decay_time: 0.0,
            fov_angle: 0.0,
            sight_time: 0.0,
        }
    }
}

pub struct BotSkillSettings {
    pub skill: String,
    pub aiming: BotAimingSettings2,
    pub behaviors: BotBehaviorSettings,
    pub movement: BotMovementSettings,
    pub senses: BotSensesSettings2,
    pub weapons: BotWeaponSenseSettings2,
    pub unknown: Vec<(String, Vec<String>)>,
}

impl BotSkillSettings {
    pub fn new() -> Self {
        BotSkillSettings {
            skill: String::new(),
            aiming: BotAimingSettings2::new(),
            behaviors: BotBehaviorSettings::new(),
            movement: BotMovementSettings::new(),
            senses: BotSensesSettings2::new(),
            weapons: BotWeaponSenseSettings2::new(),
            unknown: Vec::new(),
        }
    }
}

fn num(errors: &mut Vec<String>, key: &str, values: &[String], line: usize) -> Option<f64> {
    expect_number(errors, key, values, line)
}

fn boolean(errors: &mut Vec<String>, key: &str, values: &[String], line: usize) -> Option<bool> {
    expect_bool(errors, key, values, line)
}

fn apply_skill_field(
    settings: &mut BotSkillSettings,
    key: &str,
    values: &[String],
    line: usize,
    errors: &mut Vec<String>,
) {
    macro_rules! n {
        ($target:expr, $errors:expr, $key:expr, $values:expr, $line:expr) => {{
            if let Some(v) = num($errors, $key, $values, $line) {
                $target = v;
            }
        }};
    }
    macro_rules! b {
        ($target:expr, $errors:expr, $key:expr, $values:expr, $line:expr) => {{
            if let Some(v) = boolean($errors, $key, $values, $line) {
                $target = v;
            }
        }};
    }
    match key {
        "aiming.lead_targets" => b!(settings.aiming.lead_targets, errors, key, values, line),
        "behaviors.combat.max_item_dist" => {
            n!(
                settings.behaviors.combat_max_item_dist,
                errors,
                key,
                values,
                line
            )
        }
        "behaviors.combat.min_health_pct" => {
            n!(
                settings.behaviors.combat_min_health_pct,
                errors,
                key,
                values,
                line
            )
        }
        "behaviors.combat.min_ammo_pct" => {
            n!(
                settings.behaviors.combat_min_ammo_pct,
                errors,
                key,
                values,
                line
            )
        }
        "behaviors.combat.min_armor_pct" => {
            n!(
                settings.behaviors.combat_min_armor_pct,
                errors,
                key,
                values,
                line
            )
        }
        "behaviors.combat.grab_weapons" => {
            b!(
                settings.behaviors.combat_grab_weapons,
                errors,
                key,
                values,
                line
            )
        }
        "behaviors.react_to_dangers" => {
            b!(
                settings.behaviors.react_to_dangers,
                errors,
                key,
                values,
                line
            )
        }
        "movement.allow_rocket_jumping" => {
            b!(
                settings.movement.allow_rocket_jumping,
                errors,
                key,
                values,
                line
            )
        }
        "weapons.fov_scalar" => n!(settings.weapons.fov_scalar, errors, key, values, line),
        "aiming.max_acceleration" => {
            n!(settings.aiming.max_acceleration, errors, key, values, line)
        }
        "aiming.spring_stiffness" => {
            n!(settings.aiming.spring_stiffness, errors, key, values, line)
        }
        "aiming.damping" => n!(settings.aiming.damping, errors, key, values, line),
        "aiming.velocity_offset" => n!(settings.aiming.velocity_offset, errors, key, values, line),
        "aiming.modifier.max_angle" => n!(
            settings.aiming.modifier_max_angle,
            errors,
            key,
            values,
            line
        ),
        "aiming.modifier.apply_time" => n!(
            settings.aiming.modifier_apply_time,
            errors,
            key,
            values,
            line
        ),
        "aiming.modifier.accel_scalar" => {
            n!(
                settings.aiming.modifier_accel_scalar,
                errors,
                key,
                values,
                line
            )
        }
        "aiming.modifier.spring_scalar" => {
            n!(
                settings.aiming.modifier_spring_scalar,
                errors,
                key,
                values,
                line
            )
        }
        "aiming.modifier.damping_scalar" => {
            n!(
                settings.aiming.modifier_damping_scalar,
                errors,
                key,
                values,
                line
            )
        }
        "behaviors.allow_combat" => b!(settings.behaviors.allow_combat, errors, key, values, line),
        "behaviors.combat.allow_grab_items" | "behaviors.allow_grab_items_in_combat" => {
            b!(
                settings.behaviors.allow_grab_items_in_combat,
                errors,
                key,
                values,
                line
            )
        }
        "behaviors.combat.allow_melee" | "behaviors.allow_melee" => {
            b!(settings.behaviors.allow_melee, errors, key, values, line)
        }
        "behaviors.allow_check_six" => b!(
            settings.behaviors.allow_check_six,
            errors,
            key,
            values,
            line
        ),
        "behaviors.allow_grab_items" => b!(
            settings.behaviors.allow_grab_items,
            errors,
            key,
            values,
            line
        ),
        "behaviors.allow_grab_power_items" => b!(
            settings.behaviors.allow_grab_power_items,
            errors,
            key,
            values,
            line
        ),
        "behaviors.defer_power_items_to_humans" => b!(
            settings.behaviors.defer_power_items_to_humans,
            errors,
            key,
            values,
            line
        ),
        "behaviors.min_respawn_time" => n!(
            settings.behaviors.min_respawn_time,
            errors,
            key,
            values,
            line
        ),
        "behaviors.max_respawn_time" => n!(
            settings.behaviors.max_respawn_time,
            errors,
            key,
            values,
            line
        ),
        "movement.allow_jumping_in_combat" => b!(
            settings.movement.allow_jumping_in_combat,
            errors,
            key,
            values,
            line
        ),
        "movement.jump_chance" => n!(settings.movement.jump_chance, errors, key, values, line),
        "movement.jump_cooldown" => n!(settings.movement.jump_cooldown, errors, key, values, line),
        "movement.walk_only" => b!(settings.movement.walk_only, errors, key, values, line),
        "senses.sight_time" => n!(settings.senses.sight_time, errors, key, values, line),
        "senses.sight_decay_time" => {
            n!(settings.senses.sight_decay_time, errors, key, values, line)
        }
        "senses.invis_enemy_sight_scalar" => n!(
            settings.senses.invis_enemy_sight_scalar,
            errors,
            key,
            values,
            line
        ),
        "senses.max_invis_enemy_sight_dist" => n!(
            settings.senses.max_invis_enemy_sight_dist,
            errors,
            key,
            values,
            line
        ),
        "senses.fov_angle" => n!(settings.senses.fov_angle, errors, key, values, line),
        "senses.forget_non_vis_enemy_time" => n!(
            settings.senses.forget_non_vis_enemy_time,
            errors,
            key,
            values,
            line
        ),
        "senses.sound_range" => n!(settings.senses.sound_range, errors, key, values, line),
        "senses.sound_time" => n!(settings.senses.sound_time, errors, key, values, line),
        "senses.sound_decay_time" => {
            n!(settings.senses.sound_decay_time, errors, key, values, line)
        }
        "senses.sound_persist_time" => n!(
            settings.senses.sound_persist_time,
            errors,
            key,
            values,
            line
        ),
        "weapons.decay_time" => n!(settings.weapons.decay_time, errors, key, values, line),
        "weapons.fov_angle" => n!(settings.weapons.fov_angle, errors, key, values, line),
        "weapons.sight_time" => n!(settings.weapons.sight_time, errors, key, values, line),
        _ => {
            settings.unknown.push((key.to_string(), values.to_vec()));
            errors.push(format!("line {}: unknown key \"{}\"", line, key));
        }
    }
}

pub struct BotSettingsResult {
    pub skills: Vec<BotSkillSettings>,
    pub errors: Vec<String>,
}

pub fn parse_bot_settings(text: &str) -> BotSettingsResult {
    let parsed = parse_blocks(text);
    let mut errors: Vec<String> = parsed
        .errors
        .iter()
        .map(|e| format!("line {}: {}", e.line, e.message))
        .collect();
    let mut skills: Vec<BotSkillSettings> = Vec::new();
    for block in parsed.blocks {
        if block.header.first().map(|s| s.as_str()) != Some("skill") || block.header.len() != 2 {
            // `JSON.stringify(block.header)` in `botdata.ts`: compact
            // `["a","b"]` with no spaces, double-quoted elements.
            let header_json = format!(
                "[{}]",
                block
                    .header
                    .iter()
                    .map(|s| format!("{:?}", s))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            errors.push(format!(
                "line {}: block header is not \"skill <name>\" (got {})",
                block.line, header_json
            ));
            continue;
        }
        let mut settings = BotSkillSettings::new();
        settings.skill = block.header[1].clone();
        for f in block.fields {
            apply_skill_field(&mut settings, &f.key, &f.values, f.line, &mut errors);
        }
        skills.push(settings);
    }
    BotSettingsResult { skills, errors }
}
