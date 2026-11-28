// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot knowledge aggregator. Port of
//! `bots/behavior/rerelease/data/knowledge.ts` (constructor + lookups +
//! weapon/item pick-context helpers).

use std::collections::HashMap;

use super::botdata::{
    parse_bot_settings, parse_characters, parse_chats, parse_dangers, parse_game_rules,
    parse_interactables, parse_items, parse_monsters, parse_teams, parse_weapons, BotSkillSettings,
    CharacterEntry, ChatEntry, DangerEntry, GameRuleEntry, InteractableEntry, ItemEntry,
    MonsterEntry, TeamEntry, WeaponEntry,
};

#[path = "knowledge_q1.rs"]
pub mod knowledge_q1;

#[path = "q1_bot_chat.rs"]
pub mod q1_bot_chat;

pub use knowledge_q1::load_quake1_knowledge;

pub const GAME_TYPES: [&str; 5] = ["deathmatch", "tdm", "coop", "horde", "ctf"];

pub struct BotDataFiles {
    pub weapons: String,
    pub settings: String,
    pub characters: String,
    pub items: String,
    pub monsters: String,
    pub interactables: String,
    pub game_rules: String,
    pub teams: String,
    pub chats: String,
    pub dangers: String,
}

pub struct CompiledWeapon {
    pub entry: WeaponEntry,
    pub is_melee: bool,
    pub is_electric: bool,
    pub needs_ammo: bool,
}

pub struct CompiledItem {
    pub entry: ItemEntry,
    pub is_health: bool,
    pub is_armor: bool,
    pub is_ammo: bool,
    pub is_weapon: bool,
    pub is_powerup: bool,
    pub is_mega: bool,
    pub mega_spawnflag: f64,
}

pub struct BotKnowledge {
    pub format: String,
    pub errors: Vec<String>,
    pub weapons: Vec<CompiledWeapon>,
    pub items: Vec<CompiledItem>,
    pub dangers: Vec<DangerEntry>,
    pub monsters: Vec<MonsterEntry>,
    pub interactables: Vec<InteractableEntry>,
    pub game_rules: Vec<GameRuleEntry>,
    pub teams: Vec<TeamEntry>,
    pub chats: Vec<ChatEntry>,
    pub skills: Vec<BotSkillSettings>,
    pub characters: Vec<CharacterEntry>,
    items_by_name: HashMap<String, usize>,
    monsters_by_class: HashMap<String, usize>,
    interactables_by_name: HashMap<String, Vec<usize>>,
    skills_by_name: HashMap<String, usize>,
    weapons_by_name: HashMap<String, usize>,
    weapons_by_number: HashMap<u64, usize>,
    dangers_by_name: HashMap<String, usize>,
}

impl BotKnowledge {
    pub fn new(
        files: &BotDataFiles,
        format: &str,
        weapon_number: &impl Fn(&str) -> Option<f64>,
    ) -> Self {
        let mut errors: Vec<String> = Vec::new();
        let take = |errors: &mut Vec<String>, label: &str, errs: &[String]| {
            for e in errs {
                errors.push(format!("{}: {}", label, e));
            }
        };
        let chars = parse_characters(&files.characters);
        take(&mut errors, "characters.txt", &chars.errors);
        let characters = chars.entries;

        let parsed_weapons = parse_weapons(&files.weapons, format);
        take(&mut errors, "weapons.txt", &parsed_weapons.errors);
        let mut weapons: Vec<CompiledWeapon> = Vec::new();
        let mut weapons_by_number: HashMap<u64, usize> = HashMap::new();
        let mut weapons_by_name: HashMap<String, usize> = HashMap::new();
        for mut w in parsed_weapons.entries {
            if !w.identity_is_q1 {
                match weapon_number(&w.identity_classname) {
                    Some(bit) => {
                        w.number = bit;
                    }
                    None => {
                        errors.push(format!(
                            "weapons.txt: no inventory binding for Q2 classname \"{}\"",
                            w.identity_classname
                        ));
                        w.number = 0.0;
                    }
                }
            }
            let flags: std::collections::HashSet<&str> =
                w.flags.iter().map(|s| s.as_str()).collect();
            let is_melee = flags.contains("melee");
            let is_electric = flags.contains("electric");
            let needs_ammo = if !w.identity_is_q1 {
                !w.ammo_name.is_empty() && w.ammo_name != "none"
            } else {
                !w.ammo.is_empty() && w.ammo != "none"
            };
            let index = weapons.len();
            if w.number != 0.0 {
                weapons_by_number.insert(w.number.to_bits(), index);
            }
            weapons_by_name.insert(w.name.clone(), index);
            weapons.push(CompiledWeapon {
                entry: w,
                is_melee,
                is_electric,
                needs_ammo,
            });
        }

        let parsed_items = parse_items(&files.items);
        take(&mut errors, "items.txt", &parsed_items.errors);
        let mut items: Vec<CompiledItem> = Vec::new();
        let mut items_by_name: HashMap<String, usize> = HashMap::new();
        for it in parsed_items.entries {
            let flags: std::collections::HashSet<&str> =
                it.flags.iter().map(|s| s.as_str()).collect();
            let mega_spawnflag = it
                .spawnflags
                .iter()
                .find(|sf| sf.name == "mega_item")
                .map(|sf| sf.bit)
                .unwrap_or(0.0);
            let index = items.len();
            items_by_name.insert(it.name.clone(), index);
            items.push(CompiledItem {
                is_health: flags.contains("health"),
                is_armor: flags.contains("armor"),
                is_ammo: flags.contains("ammo"),
                is_weapon: flags.contains("weapon"),
                is_powerup: flags.contains("powerup"),
                is_mega: flags.contains("mega_item"),
                mega_spawnflag,
                entry: it,
            });
        }

        let parsed_dangers = parse_dangers(&files.dangers);
        take(&mut errors, "dangers.txt", &parsed_dangers.errors);
        let mut dangers_by_name: HashMap<String, usize> = HashMap::new();
        for (i, d) in parsed_dangers.entries.iter().enumerate() {
            dangers_by_name.insert(d.name.clone(), i);
        }
        let dangers = parsed_dangers.entries;

        let parsed_monsters = parse_monsters(&files.monsters);
        take(&mut errors, "monsters.txt", &parsed_monsters.errors);
        let mut monsters_by_class: HashMap<String, usize> = HashMap::new();
        for (i, m) in parsed_monsters.entries.iter().enumerate() {
            monsters_by_class.insert(m.classname.clone(), i);
        }
        let monsters = parsed_monsters.entries;

        let parsed_inter = parse_interactables(&files.interactables);
        take(&mut errors, "interactables.txt", &parsed_inter.errors);
        let mut interactables_by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, e) in parsed_inter.entries.iter().enumerate() {
            interactables_by_name
                .entry(e.name.clone())
                .or_default()
                .push(i);
        }
        let interactables = parsed_inter.entries;

        let parsed_rules = parse_game_rules(&files.game_rules);
        take(&mut errors, "game_rules.txt", &parsed_rules.errors);
        let game_rules = parsed_rules.entries;

        let parsed_teams = parse_teams(&files.teams);
        take(&mut errors, "teams.txt", &parsed_teams.errors);
        let teams = parsed_teams.entries;

        let parsed_chats = parse_chats(&files.chats);
        take(&mut errors, "chats.txt", &parsed_chats.errors);
        let chats = parsed_chats.entries;

        let settings = parse_bot_settings(&files.settings);
        take(&mut errors, "settings.txt", &settings.errors);
        let mut skills_by_name: HashMap<String, usize> = HashMap::new();
        for (i, s) in settings.skills.iter().enumerate() {
            skills_by_name.insert(s.skill.clone(), i);
        }
        let skills = settings.skills;

        BotKnowledge {
            format: format.to_string(),
            errors,
            weapons,
            items,
            dangers,
            monsters,
            interactables,
            game_rules,
            teams,
            chats,
            skills,
            items_by_name,
            monsters_by_class,
            interactables_by_name,
            skills_by_name,
            weapons_by_name,
            weapons_by_number,
            dangers_by_name,
            characters,
        }
    }

    pub fn skill(&self, name: &str) -> Option<&BotSkillSettings> {
        self.skills_by_name.get(name).map(|i| &self.skills[*i])
    }
    pub fn skill_names(&self) -> Vec<String> {
        self.skills.iter().map(|s| s.skill.clone()).collect()
    }
    pub fn item(&self, classname: &str) -> Option<&CompiledItem> {
        self.items_by_name.get(classname).map(|i| &self.items[*i])
    }
    pub fn monster(&self, classname: &str) -> Option<&MonsterEntry> {
        self.monsters_by_class
            .get(classname)
            .map(|i| &self.monsters[*i])
    }
    pub fn weapon_by_name(&self, name: &str) -> Option<&CompiledWeapon> {
        self.weapons_by_name.get(name).map(|i| &self.weapons[*i])
    }
    pub fn weapon_by_number(&self, number: f64) -> Option<&CompiledWeapon> {
        self.weapons_by_number
            .get(&number.to_bits())
            .map(|i| &self.weapons[*i])
    }
    pub fn danger(&self, name: &str) -> Option<&DangerEntry> {
        self.dangers_by_name.get(name).map(|i| &self.dangers[*i])
    }
    pub fn interactables_named(&self, name: &str) -> Vec<&InteractableEntry> {
        self.interactables_by_name
            .get(name)
            .map(|v| v.iter().map(|i| &self.interactables[*i]).collect())
            .unwrap_or_default()
    }
    pub fn characters_count(&self) -> usize {
        self.characters.len()
    }
    /// `character(name)`: the character whose name matches
    /// case-insensitively, or `None`. First match wins, like the TS
    /// linear scan.
    pub fn character(&self, name: &str) -> Option<&CharacterEntry> {
        let lower = name.to_lowercase();
        self.characters
            .iter()
            .find(|c| c.name.to_lowercase() == lower)
    }
    /// `replaceWeapons`: swap the whole weapon table and rebuild the
    /// name/number indexes (callers may have loaded data after
    /// construction, e.g. Q3-projected weapons).
    pub fn replace_weapons(&mut self, weapons: Vec<CompiledWeapon>) {
        self.weapons_by_number.clear();
        self.weapons_by_name.clear();
        for (index, weapon) in weapons.iter().enumerate() {
            if weapon.entry.number != 0.0 {
                self.weapons_by_number
                    .insert(weapon.entry.number.to_bits(), index);
            }
            self.weapons_by_name
                .insert(weapon.entry.name.clone(), index);
        }
        self.weapons = weapons;
    }
    pub fn team_index(&self, quakec_team_value: f64) -> i32 {
        let cap = if self.format == "q2" { 2 } else { 4 };
        for (i, t) in self.teams.iter().enumerate() {
            if i >= cap {
                break;
            }
            if t.value == quakec_team_value {
                return i as i32;
            }
        }
        -1
    }
    pub fn chats_of_type(&self, ty: &str) -> Vec<usize> {
        (0..self.chats.len())
            .filter(|i| self.chats[*i].ty == ty)
            .collect()
    }
    fn normalized(name: &str) -> String {
        let after_colon = name.trim().rsplit_once(':').map_or(name, |(_, rest)| rest);
        let after_weapon = after_colon
            .rfind("weapon/")
            .map_or(after_colon, |index| &after_colon[index + "weapon/".len()..]);
        let after_weapon = after_weapon.rfind("weapon_").map_or(after_weapon, |index| {
            &after_weapon[index + "weapon_".len()..]
        });
        after_weapon.replace(['_', '/'], "")
    }

    /// `nativeWeaponItem` projection: the UI item whose display id
    /// matches the known weapon by its normalized display name.
    pub fn native_weapon_item(
        &self,
        number: f64,
        items: &[quake_persistence::unified_frame_values::PlayerUiItem],
    ) -> Option<String> {
        let weapon = self.weapon_by_number(number)?;
        let wanted = Self::normalized(&weapon.entry.name);
        items
            .iter()
            .find(|item| item.kind == "weapon" && Self::normalized(&item.id) == wanted)
            .map(|item| item.id.clone())
    }

    /// `nativeQ3WeaponKnowledge` projection: botlib weapon infos
    /// become the compiled Q3 weapons the native knowledge uses.
    pub fn native_q3_weapon_knowledge(
        infos: &[crate::behavior::library::weapons::WeaponInfo],
    ) -> Vec<CompiledWeapon> {
        const WEAPONS: [(i32, &str, Option<&str>); 13] = [
            (1, "q3:weapon/gauntlet", None),
            (2, "q3:weapon/machinegun", Some("q3:ammo/machinegun")),
            (3, "q3:weapon/shotgun", Some("q3:ammo/shotgun")),
            (
                4,
                "q3:weapon/grenadelauncher",
                Some("q3:ammo/grenadelauncher"),
            ),
            (
                5,
                "q3:weapon/rocketlauncher",
                Some("q3:ammo/rocketlauncher"),
            ),
            (6, "q3:weapon/lightning", Some("q3:ammo/lightning")),
            (7, "q3:weapon/railgun", Some("q3:ammo/railgun")),
            (8, "q3:weapon/plasmagun", Some("q3:ammo/plasmagun")),
            (9, "q3:weapon/bfg", Some("q3:ammo/bfg")),
            (10, "q3:weapon/grapple", None),
            (11, "q3:weapon/nailgun", Some("q3:ammo/nailgun")),
            (12, "q3:weapon/proxlauncher", Some("q3:ammo/proxlauncher")),
            (13, "q3:weapon/chaingun", Some("q3:ammo/chaingun")),
        ];
        let mut weapons = Vec::new();
        for (weapon, item, ammo) in WEAPONS {
            let Some(info) = infos.get(weapon as usize) else {
                continue;
            };
            let damage = info.projectile_info.damage as f64 * info.projectile_count as f64;
            if !info.valid || damage <= 0.0 {
                continue;
            }
            let mut entry = WeaponEntry::new();
            entry.identity_bit = (1_u32 << weapon) as f64;
            entry.identity_classname = item.to_string();
            entry.identity_is_q1 = true;
            entry.name = item.to_string();
            entry.number = entry.identity_bit;
            entry.damage = damage;
            entry.speed = info.speed;
            entry.min_range = info.projectile_info.radius;
            entry.max_range = match weapon {
                1 => 60.0,
                6 => 768.0,
                _ => 4096.0,
            };
            entry.priority = damage / 0.05_f64.max(info.reload);
            entry.ammo_name = ammo.unwrap_or("").to_string();
            entry.ammo = entry.ammo_name.clone();
            entry.min_ammo = info.ammo_amount as f64;
            entry.max_ammo = 200.0;
            entry.flags.push(if weapon == 1 {
                "melee".to_string()
            } else if info.speed == 0.0 {
                "hitscan".to_string()
            } else {
                "projectile".to_string()
            });
            if info.projectile_info.radius > 0.0 {
                entry.flags.push("explosive".to_string());
            }
            if info.projectile_info.gravity > 0.0 {
                entry.flags.push("parabolic".to_string());
            }
            entry.aim_point = if info.projectile_info.radius > 0.0 {
                "feet".to_string()
            } else {
                "center".to_string()
            };
            weapons.push(CompiledWeapon {
                entry,
                is_melee: weapon == 1,
                is_electric: false,
                needs_ammo: ammo.is_some(),
            });
        }
        weapons
    }

    pub fn game_mode(
        &self,
        cvar_value: &impl Fn(&str) -> f64,
    ) -> (String, bool, Option<bool>, Option<bool>) {
        use std::collections::HashSet;
        if self.format == "q2" {
            let mut game_type = "dm".to_string();
            let mut weapon_stay = false;
            let mut has_teams: Option<bool> = None;
            let mut team_damage: Option<bool> = None;
            let mut assigned: HashSet<&str> = HashSet::new();
            for rule in &self.game_rules {
                if let Some(only) = &rule.only_game_type {
                    if &game_type != only {
                        continue;
                    }
                }
                if let Some(not) = &rule.not_game_type {
                    if &game_type == not {
                        continue;
                    }
                }
                let matches: Vec<bool> = rule
                    .conditions
                    .iter()
                    .map(|(c, v)| cvar_value(c) == *v)
                    .collect();
                let ok = if rule.logic_op == "and" {
                    matches.iter().all(|m| *m)
                } else {
                    matches.iter().any(|m| *m)
                };
                if matches.is_empty() || !ok {
                    continue;
                }
                if !rule.game_type.is_empty() && !assigned.contains("gameType") {
                    game_type = rule.game_type.clone();
                    assigned.insert("gameType");
                }
                if rule.weapon_stay_specified && !assigned.contains("weaponStay") {
                    weapon_stay = rule.weapon_stay;
                    assigned.insert("weaponStay");
                }
                if rule.has_teams.is_some() && !assigned.contains("hasTeams") {
                    has_teams = rule.has_teams;
                    assigned.insert("hasTeams");
                }
                if rule.team_damage.is_some() && !assigned.contains("teamDamage") {
                    team_damage = rule.team_damage;
                    assigned.insert("teamDamage");
                }
            }
            (game_type, weapon_stay, has_teams, team_damage)
        } else {
            for rule in &self.game_rules {
                if rule.cvar.is_empty() {
                    continue;
                }
                if cvar_value(&rule.cvar) != rule.value {
                    continue;
                }
                let mut ty = rule.game_type.clone();
                if ty == "deathmatch" && cvar_value("teamplay") == 1.0 {
                    ty = "tdm".to_string();
                }
                return (ty, rule.weapon_stay, None, None);
            }
            ("deathmatch".to_string(), false, None, None)
        }
    }
    pub fn interaction_for(
        &self,
        classname: &str,
        ent_spawnflags: f64,
        has_health: bool,
        has_targetname: bool,
    ) -> Option<String> {
        let indices = self.interactables_by_name.get(classname)?;
        for i in indices {
            let entry = &self.interactables[*i];
            let mut conditions: Vec<bool> = Vec::new();
            if let Some(sf) = entry.spawnflags {
                conditions.push((ent_spawnflags as i64 & sf as i64) == sf as i64);
            }
            if let Some(h) = entry.health {
                conditions.push(h == has_health);
            }
            if let Some(t) = entry.targetname {
                conditions.push(t == has_targetname);
            }
            if conditions.is_empty() {
                return Some(entry.interaction.clone());
            }
            let ok = if entry.logic_op.as_deref() == Some("or") {
                conditions.iter().any(|c| *c)
            } else {
                conditions.iter().all(|c| *c)
            };
            if ok {
                return Some(entry.interaction.clone());
            }
        }
        None
    }
}

// `loadQuake1Knowledge` (`src/bots/behavior/rerelease/data/knowledge-q1.ts`)
// lives in the `knowledge_q1` submodule and is re-exported at the top of
// this file so `knowledge::load_quake1_knowledge` keeps its path.

/// `BotKnowledgeOptions` (`data/knowledge.ts`): Q2 classname to
/// inventory-bit adapter, with the source format. `weapon_number`
/// resolves a weapons.txt `identity_classname` to its `items`
/// mask bit.
pub struct BotKnowledgeOptions {
    pub format: Option<String>,
    pub weapon_number: Option<Box<dyn Fn(&str) -> Option<f64>>>,
}

impl BotKnowledge {
    /// `BotKnowledge` constructor with a `BotKnowledgeOptions`
    /// (`format` defaults to `"q1"`, like the TS constructor).
    pub fn from_options(files: &BotDataFiles, options: BotKnowledgeOptions) -> Self {
        let format = options.format.unwrap_or_else(|| "q1".to_string());
        let weapon_number = |classname: &str| {
            options
                .weapon_number
                .as_ref()
                .and_then(|binding| binding(classname))
        };
        BotKnowledge::new(files, &format, &weapon_number)
    }
}

pub struct BotWeaponContext {
    pub items: i64,
    pub ammo: HashMap<String, f64>,
    pub range: f64,
    pub height_delta: f64,
    pub in_water: bool,
    pub has_protection: bool,
    pub target_in_water: bool,
    pub allow_melee: bool,
}

pub fn choose_weapon(weapons: &[CompiledWeapon], ctx: &BotWeaponContext) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, w) in weapons.iter().enumerate() {
        let entry = &w.entry;
        if entry.priority <= 0.0 {
            continue;
        }
        if w.is_melee && !ctx.allow_melee {
            continue;
        }
        if (ctx.items & entry.number as i64) == 0 {
            continue;
        }
        if w.needs_ammo {
            let have = ctx.ammo.get(&entry.ammo_name).copied().unwrap_or(0.0);
            if have < entry.min_ammo.max(1.0) {
                continue;
            }
        }
        if ctx.range < entry.min_range {
            continue;
        }
        if entry.max_range > 0.0 && ctx.range > entry.max_range {
            continue;
        }
        if entry.max_height > 0.0 && ctx.height_delta > entry.max_height {
            continue;
        }
        if entry.min_height > 0.0 && -ctx.height_delta > entry.min_height {
            continue;
        }
        if w.is_electric && ctx.in_water && !(ctx.has_protection && ctx.target_in_water) {
            continue;
        }
        let better = match best {
            None => true,
            Some(b) => entry.priority > weapons[b].entry.priority,
        };
        if better {
            best = Some(i);
        }
    }
    best
}

/// `BotWeaponPickT` (`data/knowledge.ts`): the chosen weapon plus
/// the inventory number the binding selects it by.
#[derive(Clone, Copy)]
pub struct BotWeaponPick<'a> {
    pub weapon: &'a CompiledWeapon,
    pub number: f64,
}

/// `chooseWeapon` as a `BotWeaponPick` (weapons.txt's five-step
/// rule; `None` keeps whatever is in hand).
pub fn choose_weapon_pick<'a>(
    weapons: &'a [CompiledWeapon],
    ctx: &BotWeaponContext,
) -> Option<BotWeaponPick<'a>> {
    choose_weapon(weapons, ctx).map(|index| BotWeaponPick {
        weapon: &weapons[index],
        number: weapons[index].entry.number,
    })
}

pub fn weapon_for_item(weapons: &[CompiledWeapon], item_name: &str) -> Option<usize> {
    if let Some(i) = weapons.iter().position(|w| w.entry.name == item_name) {
        return Some(i);
    }
    let key: String = item_name
        .strip_prefix("weapon_")
        .unwrap_or(item_name)
        .replace('_', "");
    let mut best: Option<usize> = None;
    for (i, w) in weapons.iter().enumerate() {
        if !w.entry.identity_is_q1 || w.entry.name.is_empty() {
            continue;
        }
        let name = w.entry.name.replace('_', "");
        if !key.starts_with(&name) && !name.starts_with(&key) {
            continue;
        }
        let better = match best {
            None => true,
            Some(b) => name.len() > weapons[b].entry.name.replace('_', "").len(),
        };
        if better {
            best = Some(i);
        }
    }
    best
}

pub struct BotItemContext {
    pub spawnflags: f64,
    pub health: f64,
    pub max_health: f64,
    pub armor: f64,
    pub items: i64,
    pub ammo: HashMap<String, f64>,
    pub weapon_stay: bool,
    pub allow_power_items: bool,
    pub team: f64,
    pub item_team: f64,
    pub objective_at_home: bool,
}

pub fn item_value(item: &CompiledItem, ctx: &BotItemContext, weapons: &[CompiledWeapon]) -> f64 {
    let mega = item.is_mega
        || (item.mega_spawnflag != 0.0
            && (ctx.spawnflags as i64 & item.mega_spawnflag as i64) == item.mega_spawnflag as i64);
    if item.is_powerup || mega {
        if !ctx.allow_power_items {
            return 0.0;
        }
        return if item.is_powerup { 1000.0 } else { 700.0 };
    }
    if item.is_weapon {
        let weapon = weapon_for_item(weapons, &item.entry.name).map(|i| &weapons[i]);
        let number = weapon.map(|w| w.entry.number).unwrap_or(0.0);
        let owned = number != 0.0 && (ctx.items & number as i64) != 0;
        if owned && !ctx.weapon_stay {
            return 200.0;
        }
        if owned {
            return 0.0;
        }
        return 600.0 + weapon.map(|w| w.entry.priority).unwrap_or(0.0) * 10.0;
    }
    if item.is_health {
        let missing = (ctx.max_health - ctx.health).max(0.0);
        if missing <= 0.0 {
            return 0.0;
        }
        return 100.0 + missing * 4.0;
    }
    if item.is_armor {
        if ctx.armor >= 200.0 {
            return 0.0;
        }
        return 300.0 + (200.0 - ctx.armor);
    }
    if item.is_ammo {
        let mut want = 0.0f64;
        for w in weapons {
            if !w.needs_ammo {
                continue;
            }
            let matches = if !w.entry.identity_is_q1 {
                item.entry.name == w.entry.ammo_name
            } else {
                item.entry.flags.contains(&w.entry.ammo)
            };
            if !matches {
                continue;
            }
            let have = ctx.ammo.get(&w.entry.ammo_name).copied().unwrap_or(0.0);
            let room = (w.entry.max_ammo - have).max(0.0);
            let owned = (ctx.items & w.entry.number as i64) != 0;
            let value = (if owned { 150.0 } else { 40.0 })
                * if w.entry.max_ammo > 0.0 {
                    room / w.entry.max_ammo
                } else {
                    0.0
                };
            want = want.max(value);
        }
        return want;
    }
    if item.entry.flags.iter().any(|f| f == "backpack") {
        return 120.0;
    }
    if item.entry.flags.iter().any(|f| f == "objective") {
        if ctx.item_team <= 0.0 || ctx.team <= 0.0 {
            return 900.0;
        }
        if ctx.item_team != ctx.team {
            return 900.0;
        }
        return if ctx.objective_at_home { 0.0 } else { 950.0 };
    }
    if item.entry.flags.iter().any(|f| f == "rune") {
        return 900.0;
    }
    0.0
}
