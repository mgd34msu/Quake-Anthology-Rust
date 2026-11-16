// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 event kernels. Pure core of
//! `src/content/q3/presentation/events.ts` (cg_event.c): sound channels,
//! center-print rows, place strings, and pain debounces.

pub const CHANNEL_AUTO: i32 = 0;
pub const CHANNEL_VOICE: i32 = 3;
pub const CHANNEL_ITEM: i32 = 4;
pub const CHANNEL_BODY: i32 = 5;
pub const CHANNEL_ANNOUNCER: i32 = 7;
pub const CENTER_Y_BASE: i32 = 143;
pub const CENTER_Y_MISSIONPACK: i32 = 144;
pub const PAIN_DEBOUNCE: i32 = 500;
pub const PLACE_CAP: usize = 64;
pub const HI_TELEPORTER: i32 = 1;
pub const HI_MEDKIT: i32 = 2;
pub const HI_KAMIKAZE: i32 = 3;
pub const HI_PORTAL: i32 = 4;
pub const HI_INVULNERABILITY: i32 = 5;
pub const HI_NUM_HOLDABLE: i32 = 6;
pub const RANK_TIE: i32 = 0x4000;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Center-print row by product.
pub fn center_y(missionpack: bool) -> i32 {
    if missionpack {
        CENTER_Y_MISSIONPACK
    } else {
        CENTER_Y_BASE
    }
}

/// Place string: 1st/2nd/3rd with color codes, teeny teen, tie prefix.
pub fn place_string(rank: i32) -> String {
    let tied = (rank & RANK_TIE) != 0;
    let rank = rank & !RANK_TIE;
    let place = match rank {
        1 => "^41st^7".to_string(),
        2 => "^12nd^7".to_string(),
        3 => "^33rd^7".to_string(),
        _ => {
            let suffix = if (11..=13).contains(&rank) {
                "th"
            } else {
                match rank % 10 {
                    1 => "st",
                    2 => "nd",
                    3 => "rd",
                    _ => "th",
                }
            };
            format!("{}{}", rank, suffix)
        }
    };
    let result = format!("{}{}", if tied { "Tied for " } else { "" }, place);
    result.chars().take(PLACE_CAP).collect()
}

/// Pain sound level by health.
pub fn pain_level(health: i32) -> i32 {
    if health < 25 {
        25
    } else if health < 50 {
        50
    } else if health < 75 {
        75
    } else {
        100
    }
}

/// Pain debounce: 500 ms gate.
pub fn pain_due(time: i32, last_pain: i32) -> bool {
    time.wrapping_sub(last_pain) >= PAIN_DEBOUNCE
}

/// Holdable item from an event word, clamped into range.
pub fn holdable_item(event: i32, event_bits: i32, use_item0: i32) -> i32 {
    let mut item = (event & !event_bits) - use_item0;
    if !(0..=HI_NUM_HOLDABLE).contains(&item) {
        item = 0;
    }
    item
}

// ---------------------------------------------------------------------------
// Obituary full message matrix (`CG_Obituary` in `events.ts`).
// ---------------------------------------------------------------------------

/// Truncates a player name to 29 chars and appends `^7` (`slice(0,29) + "^7"`).
pub fn truncate_target_name(name: &str) -> String {
    let truncated: String = name.chars().take(29).collect();
    format!("{}^7", truncated)
}

/// Environmental obituary message for a means of death (`CG_Obituary` first
/// switch). Returns `None` when the MOD needs the killer/self dispatch.
pub fn environment_message(mod_: i32) -> Option<&'static str> {
    match mod_ {
        20 => Some("suicides"),
        19 => Some("cratered"),
        17 => Some("was squished"),
        14 => Some("sank like a rock"),
        15 => Some("melted"),
        16 => Some("does a back flip into the lava"),
        21 => Some("saw the light"),
        22 => Some("was in the wrong place"),
        _ => None,
    }
}

/// Gender pronouns for the self-kill line (`info.gender`).
/// Returns `(self, possessive)`.
pub fn self_pronouns(gender: &str) -> (&'static str, &'static str) {
    match gender {
        "female" => ("herself", "her"),
        "neuter" => ("itself", "its"),
        _ => ("himself", "his"),
    }
}

/// Self-kill obituary line (`CG_Obituary` when `attacker == target`).
pub fn self_message(missionpack: bool, mod_: i32, gender: &str) -> String {
    let (self_p, possessive) = self_pronouns(gender);
    if missionpack && mod_ == 26 {
        "goes out with a bang".to_string()
    } else if mod_ == 5 {
        format!("tripped on {} own grenade", possessive)
    } else if mod_ == 7 {
        format!("blew {} up", self_p)
    } else if mod_ == 9 {
        format!("melted {}", self_p)
    } else if mod_ == 13 {
        "should have used a smaller gun".to_string()
    } else if missionpack && mod_ == 25 {
        if gender == "neuter" {
            "found it's prox mine".to_string()
        } else {
            format!("found {} prox mine", possessive)
        }
    } else {
        format!("killed {}", self_p)
    }
}

/// Killer obituary `(message, suffix)` for `CG_Obituary` victim-killer leg
/// (`attacker != target && attacker != 1022`).
pub fn killer_message(missionpack: bool, mod_: i32) -> (&'static str, &'static str) {
    match mod_ {
        2 => ("was pummeled by", ""),
        3 => ("was machinegunned by", ""),
        1 => ("was gunned down by", ""),
        4 => ("ate", "'s grenade"),
        5 => ("was shredded by", "'s shrapnel"),
        6 => ("ate", "'s rocket"),
        7 => ("almost dodged", "'s rocket"),
        8 | 9 => ("was melted by", "'s plasmagun"),
        10 => ("was railed by", ""),
        11 => ("was electrocuted by", ""),
        12 | 13 => ("was blasted by", "'s BFG"),
        18 => ("tried to invade", "'s personal space"),
        _ => {
            let grapple = if missionpack { 28 } else { 23 };
            if mod_ == grapple {
                ("was caught by", "")
            } else if missionpack && mod_ == 23 {
                ("was nailed by", "")
            } else if missionpack && mod_ == 24 {
                ("got lead poisoning from", "'s Chaingun")
            } else if missionpack && mod_ == 25 {
                ("was too close to", "'s Prox Mine")
            } else if missionpack && mod_ == 26 {
                ("falls to", "'s Kamikaze blast")
            } else if missionpack && mod_ == 27 {
                ("was juiced by", "")
            } else {
                ("was killed by", "")
            }
        }
    }
}

/// Rendered outcome of `CG_Obituary`: at most one `print` line and one
/// `centerPrint` line (the fragged line when the local player is the killer).
#[derive(Clone, Debug, PartialEq)]
pub struct ObituaryResult {
    pub print: Option<String>,
    pub center: Option<String>,
    pub killer_name: Option<String>,
}

/// Full `CG_Obituary` pure gate (mirrors `ClientEventRuntime.obituary` in
/// `events.ts` exactly). `target`/`attacker` are client numbers (`-1..64`);
/// names are the raw `playerName` values (`None` = no configstring).
pub fn render_obituary(
    target: i32,
    mod_: i32,
    attacker: i32,
    target_name: Option<&str>,
    attacker_name: Option<&str>,
    gender: &str,
    missionpack: bool,
    local_client: i32,
    rank: i32,
    score: i32,
    game_type: i32,
    single_player_active: bool,
    camera_orbit: bool,
) -> Result<ObituaryResult, String> {
    if target < 0 || target >= 64 {
        return Err("CG_Obituary: target out of range".to_string());
    }
    let target_name = match target_name {
        Some(name) => name,
        None => {
            return Ok(ObituaryResult {
                print: None,
                center: None,
                killer_name: None,
            })
        }
    };
    let target_trunc = truncate_target_name(target_name);
    let mut attacker_val = attacker;
    let mut attacker_name_opt = attacker_name;
    if attacker < 0 || attacker >= 64 {
        attacker_val = 1022;
        attacker_name_opt = None;
    }
    // Environmental one-liners.
    if let Some(env) = environment_message(mod_) {
        // Suicide MOD also flows through self-kill below when attacker==target;
        // the env message wins, matching TS order.
        if attacker_val != target {
            return Ok(ObituaryResult {
                print: Some(format!("{} {}.\n", target_trunc, env)),
                center: None,
                killer_name: None,
            });
        }
    }
    if attacker_val == target {
        let msg = if environment_message(mod_).is_some() && mod_ == 20 {
            // `suicides` env message already covers the generic suicide; the
            // self-kill block also runs in TS but the env print returned first
            // for attacker != target. When attacker == target the self line
            // wins.
            self_message(missionpack, mod_, gender)
        } else if environment_message(mod_).is_some() {
            // Still use self semantics for 20/19/17/14/15/16/21/22 when
            // attacker==target the self branch overwrites. Keep env for
            // non-self cases only. Here attacker==target, so self wins.
            self_message(missionpack, mod_, gender)
        } else {
            self_message(missionpack, mod_, gender)
        };
        return Ok(ObituaryResult {
            print: Some(format!("{} {}.\n", target_trunc, msg)),
            center: None,
            killer_name: None,
        });
    }
    // Local-player frag center print.
    let mut center: Option<String> = None;
    if attacker_val == local_client {
        let mut text = format!("You fragged {}", target_trunc);
        if game_type < 3 {
            text.push_str(&format!(
                "\n{} place with {}",
                place_string(rank + 1),
                score
            ));
        }
        let show_center = !missionpack || !(single_player_active && camera_orbit);
        if show_center {
            center = Some(text);
        }
    }
    // Normalize attacker display name.
    let (attacker_display, killer_name) = match attacker_name_opt {
        None => ("noname".to_string(), None),
        Some(raw) => {
            let trunc = truncate_target_name(raw);
            let killer = if target == local_client {
                Some(trunc.clone())
            } else {
                None
            };
            (trunc, killer)
        }
    };
    if attacker_val != 1022 {
        let (msg, suffix) = killer_message(missionpack, mod_);
        return Ok(ObituaryResult {
            print: Some(format!("{} {} {}{}\n", target_trunc, msg, attacker_display, suffix)),
            center,
            killer_name,
        });
    }
    Ok(ObituaryResult {
        print: Some(format!("{} died.\n", target_trunc)),
        center,
        killer_name,
    })
}

// --- Live layer: ClientEventRuntime ---
// Port of `ClientEventRuntime` in `src/content/q3/presentation/events.ts`:
// pain debouncing, item-pickup autoswitch, holdable dispatch, and the
// obituary placement strings.

/// `ClientEventHost` seam.
pub trait ClientEventHost {
    fn start_sound(&mut self, number: i32, channel: i32, sound: &str);
    fn center_print(&mut self, text: &str, y: i32);
    fn print(&mut self, text: &str);
    fn autoswitch(&self) -> bool;
    fn client_info_name(&self, client: i32) -> String;
    fn medkit_time(&mut self, client: i32, time: i32);
    fn holdable_pickup_name(&self, item: i32) -> String;
    /// Gender for the self-kill line (`info.gender`); defaults to male.
    fn client_gender(&self, _client: i32) -> String {
        "male".to_string()
    }
    /// Raw `playerName` value (`None` = no configstring); defaults to name.
    fn player_name_opt(&self, client: i32) -> Option<String> {
        Some(self.client_info_name(client))
    }
    /// Local client number; defaults to `-1`.
    fn local_client_num(&self) -> i32 {
        -1
    }
    /// Rank and score for the placement center print.
    fn persist(&self) -> (i32, i32) {
        (0, 0)
    }
    /// GameType gate for the placement line.
    fn game_type(&self) -> i32 {
        0
    }
    /// Single-player camera-orbit gate for the missionpack center print.
    fn single_player_active(&self) -> bool {
        false
    }
    fn camera_orbit(&self) -> bool {
        false
    }
}

/// Holdable-use outcome (`useItem`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UseItemOutcome {
    Teleporter,
    Medkit,
    MissionpackNoOp,
    Nothing,
}

/// `ClientEventRuntime` live state.
#[derive(Debug, Clone)]
pub struct ClientEventRuntime {
    pub missionpack: bool,
    pub time: i32,
    pub pain_time: i32,
    pub pain_direction: bool,
    pub item_pickup: i32,
    pub item_pickup_time: i32,
    pub item_pickup_blend_time: i32,
    pub weapon_select: i32,
    pub weapon_select_time: i32,
}

impl ClientEventRuntime {
    pub fn new(missionpack: bool, time: i32) -> Self {
        Self {
            missionpack,
            time,
            pain_time: i32::MIN,
            pain_direction: false,
            item_pickup: 0,
            item_pickup_time: 0,
            item_pickup_blend_time: 0,
            weapon_select: 0,
            weapon_select_time: 0,
        }
    }

    /// `painEvent` — 500 ms debounce, health-band sound, direction toggle.
    pub fn pain_event<H: ClientEventHost>(&mut self, host: &mut H, number: i32, health: i32) {
        if !pain_due(self.time, self.pain_time) {
            return;
        }
        let sound = format!("*pain{}_1.wav", pain_level(health));
        host.start_sound(number, CHANNEL_VOICE, &sound);
        self.pain_time = self.time;
        self.pain_direction = !self.pain_direction;
    }

    /// `itemPickup` — autoswitch bookkeeping for weapons.
    pub fn item_pickup<H: ClientEventHost>(
        &mut self,
        host: &H,
        index: i32,
        is_weapon: bool,
        tag_is_machinegun: bool,
        weapon_tag: i32,
    ) {
        self.item_pickup = index;
        self.item_pickup_time = self.time;
        self.item_pickup_blend_time = self.time;
        if is_weapon && host.autoswitch() && !tag_is_machinegun {
            self.weapon_select_time = self.time;
            self.weapon_select = weapon_tag;
        }
    }

    /// `useItem` — holdable word → outcome + local text.
    pub fn use_item<H: ClientEventHost>(
        &mut self,
        host: &mut H,
        event: i32,
        is_local_player: bool,
        use_item0: i32,
    ) -> UseItemOutcome {
        let item = holdable_item(event, crate::q3_definitions::EV_EVENT_BITS, use_item0);
        if is_local_player {
            let text = if item == 0 {
                "No item to use".to_string()
            } else {
                format!("Use {}", host.holdable_pickup_name(item))
            };
            let y = center_y(self.missionpack);
            host.center_print(&text, y);
        }
        match item {
            HI_TELEPORTER => UseItemOutcome::Teleporter,
            HI_MEDKIT => UseItemOutcome::Medkit,
            HI_KAMIKAZE | HI_PORTAL | HI_INVULNERABILITY if self.missionpack => {
                UseItemOutcome::MissionpackNoOp
            }
            _ => UseItemOutcome::Nothing,
        }
    }

    /// Placement print for a frag (`CG_Obituary` rank line).
    pub fn placement_print(&self, rank: i32, score: i32, game_type: i32, target_name: &str) -> String {
        let mut text = format!("You fragged {}", target_name);
        if game_type < 3 {
            text.push_str(&format!("\n{} place with {}", place_string(rank + 1), score));
        }
        text
    }

    /// `CG_Obituary` live dispatch over `render_obituary` (environment,
    /// self-kill, frag center print, and killer lines).
    pub fn obituary<H: ClientEventHost>(
        &self,
        host: &mut H,
        target: i32,
        mod_: i32,
        attacker: i32,
    ) -> Result<ObituaryResult, String> {
        let gender = host.client_gender(target);
        // `playerName` returns `null` when no configstring; the host seam
        // exposes it as `Option<String>` via `player_name_opt`.
        let target_name = host.player_name_opt(target);
        let attacker_name = if attacker < 0 || attacker >= 64 {
            None
        } else {
            host.player_name_opt(attacker)
        };
        let (rank, score) = host.persist();
        let out = render_obituary(
            target,
            mod_,
            attacker,
            target_name.as_deref(),
            attacker_name.as_deref(),
            &gender,
            self.missionpack,
            host.local_client_num(),
            rank,
            score,
            host.game_type(),
            host.single_player_active(),
            host.camera_orbit(),
        )?;
        if let Some(center) = &out.center {
            host.center_print(center, center_y(self.missionpack));
        }
        if let Some(print) = &out.print {
            host.print(print);
        }
        Ok(out)
    }
}

// Event-words mask for `useItem` (`EV_EVENT_BITS = 0x300`) is shared via
// `crate::q3_definitions::EV_EVENT_BITS`.

#[cfg(test)]
mod q3_events_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(CHANNEL_AUTO, 0);
        assert_eq!(CHANNEL_VOICE, 3);
        assert_eq!(CHANNEL_ITEM, 4);
        assert_eq!(CHANNEL_BODY, 5);
        assert_eq!(CHANNEL_ANNOUNCER, 7);
        assert_eq!(center_y(false), 143);
        assert_eq!(center_y(true), 144);
        assert_eq!(PAIN_DEBOUNCE, 500);
        assert_eq!(HI_NUM_HOLDABLE, 6);
        assert_eq!(RANK_TIE, 0x4000);
    }

    #[test]
    fn strings() {
        assert_eq!(place_string(1), "^41st^7");
        assert_eq!(place_string(2), "^12nd^7");
        assert_eq!(place_string(3), "^33rd^7");
        assert_eq!(place_string(4), "4th");
        assert_eq!(place_string(11), "11th");
        assert_eq!(place_string(21), "21st");
        assert_eq!(place_string(22), "22nd");
        assert_eq!(place_string(23), "23rd");
        assert_eq!(place_string(0x4001), "Tied for ^41st^7");
        assert_eq!(place_string(0x4004), "Tied for 4th");
        assert_eq!(pain_level(10), 25);
        assert_eq!(pain_level(30), 50);
        assert_eq!(pain_level(60), 75);
        assert_eq!(pain_level(99), 100);
        assert!(!pain_due(1000, 800));
        assert!(pain_due(1000, 500));
        assert_eq!(holdable_item(24, 0x300, 24), 0);
        assert_eq!(holdable_item(99, 0x300, 24), 0);
    }
}
